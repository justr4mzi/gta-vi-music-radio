//! What the listener has on Spotify, as lists fetched once and kept: playlists, saved podcasts and albums,
//! the songs of a playlist or album, the episodes of a show. Fetched on a thread of its own.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use crate::follow::{Do, Follow};
use crate::player::{self, Player};
use crate::soloist::Now;
use crate::webapi::{Api, Entry};

/// A list older than this is fetched again when it is asked for (what was there shows meanwhile).
const FRESH_FOR: Duration = Duration::from_secs(600);
/// What was played lately changes with every song.
const RECENT_FRESH_FOR: Duration = Duration::from_secs(60);
/// A list the app could not give (it is still opening, say) is asked for again after this.
const AGAIN: Duration = Duration::from_secs(6);
/// Apple Music's playlists as they were read the last time.
const APPLE_LISTS: &str = "apple-lists.txt";
/// So long after the start an app may still say of its library that it is empty.
const SETTLED: Duration = Duration::from_secs(180);
const EMPTY: &str = "nothing there yet";
const IDLE: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Playlists,
    Shows,
    Albums,
    /// The albums and playlists last played from, for Home.
    Recent,
    /// What the service made up for the listener: only where the app keeps it.
    Made,
    /// The episodes of the show with this URI.
    Episodes(String),
    /// The songs of the playlist or album with this URI, or the liked songs.
    Tracks(String),
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub rows: Vec<Entry>,
    /// All of it is there.
    pub done: bool,
    pub failed: Option<String>,
    fetched_at: Option<Instant>,
}

enum Job {
    Fetch(Source),
    Play { context: String, uri: String, device: String },
    /// Told to the app itself: a song, inside `context` if it is one of a list; or all of a list.
    Pick { context: Option<String>, uri: String, shuffle: bool },
    Add(Entry),
    Skip(bool),
}

pub struct Library {
    /// The login. None until there is one: it can be made while the game runs.
    api: Mutex<Option<Arc<Api>>>,
    lists: Mutex<HashMap<Source, Arc<Listing>>>,
    jobs: Mutex<VecDeque<Job>>,
    /// What could not be started inside its playlist: to be started alone.
    not_started: Mutex<Vec<String>>,
    /// Goes up whenever a list changed, so that what is shown can follow.
    version: AtomicU32,
    /// What plays, and the list a picked song is part of. See `follow`.
    playing: OnceLock<Box<dyn Fn() -> Now + Send + Sync>>,
    follow: Mutex<Option<Follow>>,
    news: Mutex<Vec<String>>,
    log: fn(&str),
    /// When this program began to ask.
    made: Instant,
}

impl Library {
    /// `file` holds the login made by `spauth login`; without it there is no library to choose from.
    pub fn new(file: &Path, log: fn(&str)) -> Library {
        let api = if player::direct() { None } else { Api::open(file) };
        log(&match &api {
            Some(api) => format!("Spotify: the library of {} can be read{}", api.user(), if api.may_play() { "" } else { "; a song picked from a playlist plays alone until spauth login is run again" }),
            None if player::direct() => format!("Spotify: the library is read from {}, with no login", player::name()),
            None => format!("Spotify: no library login in {} (spauth login makes it): nothing to choose from", file.display()),
        });
        Library { api: Mutex::new(api.map(Arc::new)), lists: Mutex::default(), jobs: Mutex::default(), not_started: Mutex::default(), version: AtomicU32::new(0), playing: OnceLock::new(), follow: Mutex::default(), news: Mutex::default(), log, made: Instant::now() }
    }

    /// The login, for those who ask Spotify other things than lists.
    pub fn api(&self) -> Option<Arc<Api>> {
        self.api.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    pub fn connected(&self) -> bool {
        player::direct() || self.api().is_some()
    }

    /// Whose library it is.
    pub fn user(&self) -> Option<String> {
        self.api().map(|api| api.user())
    }

    /// A login was made in `file`: the library is read with it from now on, from the start.
    pub fn connect(&self, file: &Path) -> bool {
        let Some(api) = Api::open(file) else {
            return false;
        };
        (self.log)(&format!("Spotify: the library of {} can be read", api.user()));
        *self.api.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(api));
        self.jobs().clear();
        self.lists().clear();
        self.version.fetch_add(1, Ordering::Relaxed);
        true
    }

    pub fn version(&self) -> u32 {
        self.version.load(Ordering::Relaxed)
    }

    /// What was played lately, as far as it is known: asked of Spotify only when the listener agreed to
    /// that at their login.
    pub fn recent(&self) -> Arc<Listing> {
        if player::direct() || self.api().is_some_and(|api| api.may_recent()) { self.get(&Source::Recent) } else { self.lists().get(&Source::Recent).cloned().unwrap_or_default() }
    }

    /// There is a login, and the listener did not agree in it to our seeing what they played lately.
    pub fn lacks_recent(&self) -> bool {
        self.api().is_some_and(|api| !api.may_recent())
    }

    /// The login is an older one, made before something that is asked for now: logging in again mends it.
    pub fn narrow(&self) -> bool {
        self.api().is_some_and(|api| api.narrow())
    }

    /// The id of the listener's app, as the login has it.
    pub fn client_id(&self) -> Option<String> {
        self.api().map(|api| api.client_id()).filter(|id| !id.is_empty())
    }

    /// The liked songs as something to play and to list.
    pub fn liked_songs(&self) -> Option<String> {
        match self.api() {
            Some(api) => api.liked_songs(),
            None if player::direct() => crate::local::liked_songs(),
            // A library kept here (the demo's) has them when it has their list.
            None => self.lists().keys().find_map(|source| match source {
                Source::Tracks(of) if of.ends_with(":collection") => Some(of.clone()),
                _ => None,
            }),
        }
    }

    /// The list as far as it is known, asking for it when it is not there or old.
    pub fn get(&self, source: &Source) -> Arc<Listing> {
        let known = self.lists().get(source).cloned();
        let fresh_for = if *source == Source::Recent { RECENT_FRESH_FOR } else { FRESH_FOR };
        let fresh_for = if player::direct() && known.as_ref().is_some_and(|listing| listing.failed.is_some()) { AGAIN } else { fresh_for };
        if known.as_ref().and_then(|listing| listing.fetched_at).is_none_or(|at| at.elapsed() >= fresh_for) {
            let mut jobs = self.jobs();
            if !jobs.iter().any(|job| matches!(job, Job::Fetch(wanted) if wanted == source)) {
                jobs.push_back(Job::Fetch(source.clone()));
            }
        }
        known.unwrap_or_default()
    }

    /// Starts `uri` inside `context` on `device`, so that the rest of the playlist, album or show follows.
    /// False when that cannot be asked of Spotify: the caller starts `uri` alone.
    pub fn play_in(&self, context: &str, uri: &str, device: &str) -> bool {
        if !self.api().is_some_and(|api| api.may_play()) {
            return false;
        }
        self.jobs().push_front(Job::Play { context: context.to_string(), uri: uri.to_string(), device: device.to_string() });
        true
    }

    /// What `play_in` took but Spotify then refused: to be started alone.
    pub fn take_not_started(&self) -> Vec<String> {
        std::mem::take(&mut *self.not_started.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// Does what was asked, until `stop`. On a thread of its own.
    pub fn run(&self, stop: &AtomicBool) {
        if player::direct() {
            return self.run_direct(stop);
        }
        while !stop.load(Ordering::SeqCst) {
            // Without a login there is nothing to ask; one may come.
            let Some(api) = self.api() else {
                std::thread::sleep(IDLE * 4);
                continue;
            };
            let api = &*api;
            let next = self.jobs().pop_front();
            match next {
                None => std::thread::sleep(IDLE),
                Some(Job::Play { context, uri, device }) => {
                    if let Err(error) = api.play_in(&context, &uri, &device) {
                        (self.log)(&format!("Spotify: could not start it inside {context}: {error}"));
                        self.not_started.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(uri);
                    }
                }
                Some(Job::Fetch(source)) => self.fetch(api, &source),
                Some(Job::Pick { .. } | Job::Add(_) | Job::Skip(_)) => {}
            }
        }
    }

    /// Has `playing` say what plays, for the songs that follow a picked one.
    pub fn follow(&self, playing: impl Fn() -> Now + Send + Sync + 'static) {
        let _ = self.playing.set(Box::new(playing));
    }

    /// The app itself is to play `uri`: one of `context`'s songs, or a whole list.
    pub fn pick(&self, context: Option<String>, uri: &str, shuffle: bool) {
        let mut jobs = self.jobs();
        jobs.retain(|job| !matches!(job, Job::Pick { .. } | Job::Skip(_)));
        jobs.push_front(Job::Pick { context, uri: uri.to_string(), shuffle });
    }

    /// `entry` is to play next.
    pub fn add(&self, entry: Entry) {
        self.jobs().push_front(Job::Add(entry));
    }

    /// Moves in the list a picked song is part of. False when there is none: the app is to move itself.
    pub fn skip(&self, forward: bool) -> bool {
        // The Spotify app has the next song in its queue already.
        let ours = self.following().as_ref().is_some_and(|follow| !(forward && follow.queued().is_some()) && (!follow.native || crate::deezer::shuffle()));
        if ours {
            self.jobs().push_front(Job::Skip(forward));
        }
        ours
    }

    /// What follows in the list a picked song is part of.
    pub fn upcoming(&self) -> Option<Vec<Entry>> {
        self.following().as_ref().map(|follow| follow.upcoming(8))
    }

    /// What the app said to a pick, when it could not be played.
    pub fn take_news(&self) -> Option<String> {
        let mut news = self.news.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (!news.is_empty()).then(|| news.remove(0))
    }

    fn tell(&self, text: String) {
        self.news.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(text);
    }

    fn following(&self) -> MutexGuard<'_, Option<Follow>> {
        self.follow.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn run_direct(&self, stop: &AtomicBool) {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        while !stop.load(Ordering::SeqCst) {
            self.follow_on();
            let next = self.jobs().pop_front();
            match next {
                None => {
                    std::thread::sleep(IDLE);
                    if player::is_apple() {
                        crate::apple_ui::look_after();
                        self.one_cover();
                    }
                }
                Some(Job::Fetch(source)) => self.fetch_direct(&source),
                Some(Job::Play { uri, .. }) => self.start(None, &uri, false),
                Some(Job::Pick { context, uri, shuffle }) => self.start(context, &uri, shuffle),
                Some(Job::Add(entry)) => self.put_next(entry),
                Some(Job::Skip(forward)) => {
                    let shuffle = self.playing.get().is_some_and(|playing| playing().shuffle) || player::is_deezer() && crate::deezer::shuffle();
                    let next = self.following().as_mut().and_then(|follow| follow.skip(forward, shuffle, chance(), Instant::now()));
                    if let Some(next) = next {
                        self.carry(next);
                    }
                }
            }
        }
        // A song put into the app's queue for a list is not left there for later.
        let queued = self.following().take().and_then(|follow| follow.queued());
        if let Some(uri) = queued {
            crate::local::unqueue(&uri);
        }
    }

    fn fetch_direct(&self, source: &Source) {
        let before = self.lists().get(source).cloned().unwrap_or_default();
        if player::missing() {
            return self.set(source, Listing { failed: Some("not installed".into()), done: true, fetched_at: Some(Instant::now()), ..Listing::default() });
        }
        let known = self.lists().get(&Source::Playlists).map(|listing| listing.rows.clone()).unwrap_or_default();
        let mut fresh = Listing { fetched_at: Some(Instant::now()), ..Listing::default() };
        let fetched = crate::local::fetch(source, &known, &mut |mut page| {
            fresh.rows.append(&mut page);
            self.set(source, fresh.clone());
            // What is picked while a long list still arrives does not wait for its end.
            self.picked_meanwhile();
        });
        match fetched {
            Ok(()) => {
                fresh.done = true;
                // An app that only just opened says of a full library that it is empty: it is asked again soon.
                if fresh.rows.is_empty() && (*source == Source::Playlists && !player::is_apple() && !player::is_deezer() || matches!(source, Source::Albums | Source::Shows) && self.made.elapsed() < SETTLED) {
                    fresh.failed = Some(EMPTY.into());
                    if !before.rows.is_empty() {
                        fresh.rows = before.rows.clone();
                    }
                }
                if player::is_apple() && *source == Source::Playlists {
                    let rows: Vec<_> = fresh.rows.iter().map(|row| (row.uri.clone(), row.title.clone())).collect();
                    crate::pictures::write_lists(&crate::folder::data().join(APPLE_LISTS), &rows);
                }
            }
            Err(error) => {
                if before.failed.as_ref() != Some(&error) {
                    (self.log)(&format!("Spotify: {} did not give a list: {error}", player::name()));
                }
                fresh = Listing { rows: if fresh.rows.is_empty() { before.rows.clone() } else { fresh.rows }, done: true, failed: Some(error), fetched_at: Some(Instant::now()) };
            }
        }
        fresh.fetched_at = Some(Instant::now());
        self.set(source, fresh);
    }

    /// Shows the playlists as they were the last time, until Apple Music has told them anew.
    pub fn remember(&self) {
        let rows: Vec<Entry> = crate::pictures::read_lists(&crate::folder::data().join(APPLE_LISTS)).into_iter().map(|(uri, title)| Entry { uri, title, ..Entry::default() }).collect();
        if !rows.is_empty() {
            self.set(&Source::Playlists, Listing { rows, done: true, failed: None, fetched_at: None });
        }
    }

    /// Nothing else is to do: the cover of one playlist that has none is taken from its page.
    fn one_cover(&self) {
        let Some(listing) = self.lists().get(&Source::Playlists).cloned().filter(|listing| listing.done && listing.failed.is_none() && listing.fetched_at.is_some()) else {
            return;
        };
        let Some(uri) = crate::pictures::next_without(listing.rows.iter().map(|row| row.uri.as_str())) else {
            return;
        };
        match crate::local::own_cover(&uri, &|| !self.jobs().is_empty()) {
            Ok(file) => crate::pictures::own_came(&uri, file),
            Err(error) if error == "later" => crate::pictures::later(&uri),
            Err(error) => (self.log)(&format!("Spotify: no cover of a playlist from {}: {error}", player::name())),
        }
    }

    fn picked_meanwhile(&self) {
        self.follow_on();
        loop {
            let next = {
                let mut jobs = self.jobs();
                if matches!(jobs.front(), Some(Job::Pick { .. })) { jobs.pop_front() } else { None }
            };
            let Some(Job::Pick { context, uri, shuffle }) = next else {
                return;
            };
            self.start(context, &uri, shuffle);
        }
    }

    fn start(&self, context: Option<String>, uri: &str, shuffle: bool) {
        // Let go of before the app is asked: the game's thread looks at the list too.
        let queued = self.following().take().and_then(|follow| follow.queued());
        if let Some(uri) = queued {
            crate::local::unqueue(&uri);
        }
        // Apple Music goes on in the playlist by itself, and says nothing that the radio could follow it by.
        let rows = context.filter(|_| !player::is_apple()).and_then(|context| {
            let source = if context.contains(":show:") { Source::Episodes(context) } else { Source::Tracks(context) };
            self.lists().get(&source).map(|listing| listing.rows.clone())
        });
        // Deezer's links start one thing, never a list in the middle or in another order: the radio walks it.
        let (mut rows, mut uri, mut native) = (rows, uri.to_string(), None);
        if player::is_deezer() && crate::deezer::holds_several(&uri) {
            let source = if uri.contains(":show:") { Source::Episodes(uri.clone()) } else { Source::Tracks(uri.clone()) };
            let mut list = self.lists().get(&source).map(|listing| listing.rows.clone()).unwrap_or_default();
            if list.is_empty() {
                let _ = crate::deezer::fetch(&source, &mut |mut page| list.append(&mut page));
            }
            if shuffle {
                crate::deezer::set_shuffle(true);
            }
            if !list.is_empty() {
                // In its own order the app plays all of it by itself, one song straight into the next.
                let first = list[if shuffle { chance() as usize % list.len() } else { 0 }].uri.clone();
                if crate::deezer::shuffle() {
                    uri = first.clone();
                } else {
                    native = Some(first);
                }
                rows = Some(list);
            }
        }
        let uri = uri.as_str();
        let mut follow = rows.and_then(|rows| rows.iter().position(|row| row.uri == native.as_deref().unwrap_or(uri)).map(|at| Follow::new(rows, at, player::current() == Player::Spotify, Instant::now())));
        if let Some(follow) = follow.as_mut() {
            (follow.own, follow.native) = (player::is_deezer(), native.is_some());
        }
        *self.following() = follow;
        // An app that only just opened does not answer yet: it is asked again for a few seconds, unless
        // something else was picked meanwhile.
        let began = Instant::now();
        let mut answer = crate::local::play(uri, shuffle);
        while let Err(error) = &answer
            && is_passing(error)
            && began.elapsed() < WAKES_WITHIN
            && !self.jobs().iter().any(|job| matches!(job, Job::Pick { .. }))
        {
            std::thread::sleep(ASK_AGAIN);
            answer = crate::local::play(uri, shuffle);
        }
        match answer {
            Ok(()) if player::is_apple() => crate::pictures::started(&crate::local::apple_playlist(uri)),
            Ok(()) => (self.log)(&format!("Spotify: {} was told to play {uri}", player::name())),
            Err(error) => {
                self.following().take();
                (self.log)(&format!("Spotify: {} did not play {uri}: {error}", player::name()));
                self.tell(format!("{} did not play it: {error}", player::name()));
            }
        }
    }

    fn put_next(&self, entry: Entry) {
        let title = crate::cues::clean(&entry.title);
        if player::current() == Player::Spotify {
            let put = crate::local::queue(&entry.uri);
            return self.tell(match put {
                Ok(()) => format!("Added to the queue: {title}"),
                Err(error) => format!("Not added: {error}"),
            });
        }
        let now = self.playing.get().map(|playing| playing()).unwrap_or_default();
        self.following().get_or_insert_with(|| Follow::new(vec![Entry { title: now.title.clone(), by: now.by.clone(), ..Entry::default() }], 0, false, Instant::now())).add(entry);
        self.tell(format!("Added to the queue: {title}"));
    }

    /// The song after a picked one, as that one ends.
    fn follow_on(&self) {
        let Some(playing) = self.playing.get() else {
            return;
        };
        if self.following().is_none() {
            return;
        }
        let mut now = playing();
        now.shuffle |= player::is_deezer() && crate::deezer::shuffle();
        let mut unheard = false;
        let next = self.following().as_mut().map(|follow| {
            follow.round = follow.own && crate::deezer::repeat() == crate::modes::Repeat::All;
            unheard = player::is_deezer() && !follow.began();
            follow.look(&now, player::REPEATS_ONE.load(Ordering::Relaxed), chance(), Instant::now())
        });
        if let Some(next) = next {
            // Told to play and nothing came of it: an app no one is signed in to only shows its first page.
            if unheard && matches!(next, Do::Stop(_)) && now.title.is_empty() {
                self.tell("Open Deezer once and sign in".into());
            }
            self.carry(next);
        }
    }

    fn carry(&self, what: Do) {
        let done = match &what {
            Do::Nothing => return,
            // A row that stands for what played before the list has no address.
            Do::Play(uri) if uri.is_empty() => return,
            Do::Play(uri) => crate::local::play(uri, false),
            Do::Queue(uri) => crate::local::queue(uri),
            Do::Stop(queued) => {
                self.following().take();
                if let Some(uri) = queued {
                    crate::local::unqueue(uri);
                }
                Ok(())
            }
        };
        (self.log)(&format!("Spotify: list: {what:?}{}", done.err().map(|error| format!(": {error}")).unwrap_or_default()));
    }

    /// The lists known so far, to be searched in.
    pub fn known(&self) -> Vec<(Source, Vec<Entry>)> {
        self.lists().iter().map(|(source, listing)| (source.clone(), listing.rows.clone())).collect()
    }

    fn fetch(&self, api: &Api, source: &Source) {
        let before = self.lists().get(source).cloned().unwrap_or_default();
        // What was there stays in view until the first page of the new list has come.
        let mut fresh = Listing { fetched_at: Some(Instant::now()), ..Listing::default() };
        let fetched = match source {
            Source::Playlists => api.playlists().map(|rows| fresh.rows = rows),
            Source::Shows => api.shows().map(|rows| fresh.rows = rows),
            Source::Albums => api.albums().map(|rows| fresh.rows = rows),
            Source::Made => Ok(()),
            Source::Recent => {
                let playlists = self.lists().get(&Source::Playlists).map(|listing| listing.rows.clone()).unwrap_or_default();
                api.recent(&playlists).map(|rows| fresh.rows = rows)
            }
            Source::Episodes(show) => api.episodes(show, |mut page| {
                fresh.rows.append(&mut page);
                self.set(source, fresh.clone());
                self.play_waiting(api);
            }),
            Source::Tracks(of) => api.tracks(of, |mut page| {
                fresh.rows.append(&mut page);
                self.set(source, fresh.clone());
                self.play_waiting(api);
            }),
        };
        match fetched {
            Ok(()) => fresh.done = true,
            Err(error) => {
                (self.log)(&format!("Spotify: the library did not answer: {error}"));
                fresh = Listing { rows: if fresh.rows.is_empty() { before.rows.clone() } else { fresh.rows }, done: true, failed: Some(error), fetched_at: Some(Instant::now()) };
            }
        }
        self.set(source, fresh);
    }

    pub(crate) fn set(&self, source: &Source, listing: Listing) {
        let mut lists = self.lists();
        lists.insert(source.clone(), Arc::new(listing));
        // What the lists hold of the heap, about: each row's fields and its texts.
        let rows = lists.values().flat_map(|listing| &listing.rows);
        let bytes = rows.clone().map(|row| size_of::<Entry>() + row.title.len() + row.by.len() + row.uri.len() + row.image.len() + row.thumb.len()).sum();
        crate::mem::hold(crate::mem::Holder::Library, bytes, rows.count());
        drop(lists);
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    fn lists(&self) -> MutexGuard<'_, HashMap<Source, Arc<Listing>>> {
        self.lists.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn jobs(&self) -> MutexGuard<'_, VecDeque<Job>> {
        self.jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// What was picked while a long list is still arriving (the liked songs come in many pages) is started
    /// between its pages, not after its last.
    fn play_waiting(&self, api: &Api) {
        loop {
            let next = {
                let mut jobs = self.jobs();
                if matches!(jobs.front(), Some(Job::Play { .. })) { jobs.pop_front() } else { None }
            };
            let Some(Job::Play { context, uri, device }) = next else {
                return;
            };
            if let Err(error) = api.play_in(&context, &uri, &device) {
                (self.log)(&format!("Spotify: could not start it inside {context}: {error}"));
                self.not_started.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(uri);
            }
        }
    }

    /// A library with these lists and no Spotify behind it, for tests and previews.
    pub fn with(lists: &[(Source, Vec<Entry>)]) -> Library {
        let library = Library { api: Mutex::new(None), lists: Mutex::default(), jobs: Mutex::default(), not_started: Mutex::default(), version: AtomicU32::new(0), playing: OnceLock::new(), follow: Mutex::default(), news: Mutex::default(), log: |_| {}, made: Instant::now() };
        for (source, rows) in lists {
            library.set(source, Listing { rows: rows.clone(), done: true, failed: None, fetched_at: Some(Instant::now()) });
        }
        library
    }
}

/// How long an app that does not answer yet is asked again, and how often.
const WAKES_WITHIN: Duration = Duration::from_secs(12);
const ASK_AGAIN: Duration = Duration::from_millis(1200);

/// What an app says while it is still starting, and will not say for long.
fn is_passing(error: &str) -> bool {
    ["is not running", "did not answer", "link is not known", "not ready", "no window yet", "no playlists yet", "not open yet"].iter().any(|known| error.contains(known))
}

/// Any number, for what comes next when shuffled.
fn chance() -> u64 {
    let mut bytes = [0u8; 8];
    let _ = getrandom::fill(&mut bytes);
    u64::from_le_bytes(bytes)
}

//! The Spotify station in the game: its lines on the radio menu, the pad and the keys while it is tuned in,
//! and the subtitle line. The sound and the link to Spotify are `sound`: the own player, or until that is
//! set up the Spotify app on this PC.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::browse::{Asked, Browser, Key, SETTINGS};
use crate::chord::{Asked as Pressed, Chord};
use crate::config::Config;
use crate::connect::Connect;
use crate::cues::{self, Cue};
use crate::audio::RATE;
use crate::keys::{self, Keyboard};
use crate::paint::clock;
use crate::covers::Covers;
use crate::glass::Did;
use crate::phone::Phone;
use crate::larp::sprite::Picture;
use crate::library::{Library, Source};
use crate::plugin::{FIRST, LINE, RADIO, SPOTIFY_GAIN, SPOTIFY_TUNED};
use crate::sound::Sound;
use crate::prefs::{self, Prefs};
use crate::remote::{Remote, Way};
use crate::screen::{self, HEIGHT, Hints, Look, Screen, WIDTH};
use crate::soloist::{App, Link, Now};
use crate::{folder, larp, subtitles, vicehook};
use crate::grid;
use crate::row;
use crate::stay::{self, Stay};
use crate::wake::{Turn, Wake};
use crate::wish::{Next, Wish, Wishes};

const UPDATE_EVERY: Duration = Duration::from_millis(100);
const SAID_FOR: Duration = Duration::from_millis(2200);
const LINE_SHORTEST: f64 = 300.0;
const LINE_LONGEST: f64 = 30_000.0;
/// Debug: a file with `spotify` in it tunes the car in to this station.
const TUNE_FILE: &str = "tune.txt";
/// Letters of the song's name on the radio menu's own line: more would wrap into the panel.
const TITLE_LETTERS: usize = 40;
/// The rows of the settings that are the account's: the player's and the library's.
const ACCOUNT_ROWS: usize = 2;
/// X kept down this long on a song adds it to the queue.
const QUEUE_HOLD: Duration = Duration::from_millis(600);
/// The D-pad's other directions pressed within this time: the listener walks a menu of the game's.
const WALKED: Duration = Duration::from_millis(1200);
/// A pressed on the radio's row and the menu let go at once: the radio is waited for this long.
const LATE: Duration = Duration::from_millis(700);
/// After the panel closed, the buttons that were down stay kept from the game until they are let go, this
/// long at most, and everything for a frame or two in any case.
const LINGER: Duration = Duration::from_millis(1500);
const LINGER_LEAST: Duration = Duration::from_millis(80);
/// The demo's name for the car's own player among its made-up devices.
const DEMO_DEVICE: &str = "GTA VI car radio";

pub struct Car {
    hash: u32,
    sound: Arc<Sound>,
    library: Arc<Library>,
    /// Given the cover the Spotify app shows for what it plays.
    covers: Arc<Covers>,
    /// Where the listener is in the library, under the radio menu.
    browser: Browser,
    /// None when nothing can be painted (the PC has none of the fonts): the radio menu's lines remain.
    screen: Option<Screen>,
    /// The pictures the game holds of the screen's layers, and which painting of each it has.
    pictures: [Option<(Picture, u32)>; 2],
    /// The radio menu was open on this station at the last frame.
    shown: bool,
    /// A trigger held down, and when it next counts again.
    repeat: Option<(bool, Instant)>,
    subtitles: bool,
    can_say: bool,
    tuned: bool,
    updated_at: Option<Instant>,
    /// What the radio menu's lines were last written for.
    named: Option<(String, bool, bool, Link, App)>,
    chord: Chord,
    /// What was last seen playing, to say what comes next.
    seen: Option<(String, bool)>,
    said_until: Option<Instant>,
    cues: (String, Vec<Cue>),
    /// The words of songs, and whether those of the song that plays are still being looked for.
    lyrics: crate::lyrics::Lyrics,
    awaited: bool,
    line: Option<usize>,
    handle: u32,
    /// `demo = yes`: what is made out to be playing, and since when it has run on from its place.
    demo: Option<(Now, Instant)>,
    /// The account's side of the settings: what is connected, and the steps to connect the rest.
    connect: Connect,
    /// The radio menu was open on the station once since the game started.
    landed: bool,
    /// Debug: the last key pressed was one that stands in for a button of the pad.
    stood_in: bool,
    /// What was just done, said at the foot of the panel until then.
    toast: Option<(String, Instant)>,
    /// What the listener set on the settings, and the file it is kept in.
    prefs: Prefs,
    prefs_file: std::path::PathBuf,
    /// The app on the game's phone; made when it is first wanted.
    phone: Option<Phone>,
    /// The player's side of Spotify: shuffle and repeat, the queue, the devices. Asked on its own thread.
    remote: Arc<Remote>,
    /// The panel kept open after the menu's button was let go, walked with the D-pad.
    stay: Stay,
    /// The game's speed, slow while the panel stays.
    slow: crate::slow::Slow,
    power: crate::power::Power,
    powered: [bool; 2],
    /// The radio plays the station at this very moment; `tuned` waits a little before it says no.
    listening: bool,
    /// The hold of the menu's button that goes on, if one does.
    hold: crate::hold::Hold,
    held: bool,
    /// The panel stays for someone on foot, and not in a vehicle.
    on_foot: bool,
    backdrop: crate::backdrop::Backdrop,
    /// The radio is on the station and switched on, as the game says at this moment, and nothing guessed.
    radio_on: bool,
    on_ours: bool,
    /// Keeps the radio on while the panel stays.
    wake: Wake,
    no_radio: bool,
    /// What was asked for before it could be done.
    wishes: Wishes,
    /// The menu's button went down with the radio off, and it was switched on in that hold.
    switched: bool,
    /// The menu was let go right after A: until when the radio is waited for.
    late: Option<Instant>,
    walked: Option<Instant>,
    /// The panel stayed at the last frame; since when it does not, and the buttons still down from then.
    stayed: bool,
    linger: Option<(Instant, Vec<u32>)>,
    /// The stations walked with the stick while the game's row is kept open, and whether it is.
    roam: row::Roam,
    kept_open: bool,
    /// Where the listener was in the panel when the stick went to another station.
    before_roam: Option<crate::browse::Place>,
}

impl Car {
    #[allow(clippy::too_many_arguments)]
    pub fn new(hash: u32, sound: Arc<Sound>, library: Arc<Library>, covers: Arc<Covers>, can_say: bool, demo: bool, connect: Connect, prefs: Prefs, prefs_file: std::path::PathBuf) -> Car {
        let screen = Screen::new(covers.clone());
        if screen.is_none() {
            vicehook::log("Spotify: none of the fonts we draw with is on this PC: no library on screen, only the radio menu's lines");
        }
        // Asked for now, the lists are there when the radio menu is first opened.
        for source in [Source::Playlists, Source::Shows, Source::Albums] {
            if source == Source::Playlists || !crate::player::is_apple() {
                library.get(&source);
            }
        }
        library.recent();
        let browser = Browser::on(0, ACCOUNT_ROWS + prefs::ROWS);
        SPOTIFY_GAIN.store(prefs.gain().to_bits(), Ordering::SeqCst);
        let remote = Arc::new(if demo {
            // What follows the song the demo makes out to play.
            let next = crate::demo::lists().into_iter().filter(|(source, _)| matches!(source, Source::Tracks(_))).flat_map(|(_, rows)| rows).skip(1).take(8).collect();
            Remote::demo(next, DEMO_DEVICE)
        } else {
            Remote::new(library.clone(), Some(sound.own().clone()), vicehook::log)
        });
        if !demo {
            let remote = remote.clone();
            crate::plugin::work(move || remote.run(&crate::plugin::SHUTDOWN));
        }
        let mut chord = Chord::default();
        chord.long = Some(QUEUE_HOLD);
        chord.both = true;
        Car { hash, sound, library, covers, browser, screen, pictures: [None; 2], shown: false, repeat: None, subtitles: prefs.episodes() || prefs.songs(), can_say, tuned: false, updated_at: None, named: None, chord, seen: None, said_until: None, cues: Default::default(), lyrics: crate::lyrics::Lyrics::new(folder::data().join("lyrics"), vicehook::log), awaited: false, line: None, handle: 0, demo: demo.then(|| (crate::demo::first(), Instant::now())), connect, landed: false, stood_in: false, toast: None, prefs, prefs_file, phone: None, remote, stay: Stay::default(), slow: Default::default(), power: Default::default(), powered: [false; 2], listening: false, hold: Default::default(), held: false, on_foot: false, backdrop: Default::default(), radio_on: false, on_ours: false, wake: Wake::default(), no_radio: false, wishes: Wishes::default(), switched: false, late: None, walked: None, stayed: false, linger: None, roam: Default::default(), kept_open: false, before_roam: None }
    }

    /// What plays right now: what Spotify says, or in the demo what is made out to play.
    fn now(&self) -> Now {
        match &self.demo {
            Some((now, since)) if !now.paused => Now { seconds: (now.seconds + since.elapsed().as_secs_f64()) % now.length.max(1.0), ..now.clone() },
            Some((now, _)) => now.clone(),
            None => self.sound.now(),
        }
    }

    /// One frame of the game.
    pub fn frame(&mut self, keyboard: &Keyboard, config: &Config) {
        let now = self.now();
        // With the app on the phone open the d-pad is the app's: the radio menu is not open then.
        let on_phone = self.on_phone(keyboard, config, &now);
        // The panel kept open after the menu's button was let go: whether it still is.
        let facts = stay::Facts { tuned: self.tuned, in_place: !self.stay.is_open() || larp::phone::in_vehicle() != self.on_foot, on_phone, lasts: self.prefs.stay() };
        if let Some(why) = self.stay.frame(Instant::now(), facts) {
            vicehook::log(&format!("Spotify: stay: the panel no longer stays open: {why:?}"));
            if why == stay::Why::TunedAway && self.keeps_row() && self.roam.begin(Instant::now()) {
                self.before_roam = Some(self.browser.place());
                vicehook::log("Spotify: row: another station: the row stays while the stick is used");
            }
        }
        crate::proxy::frame(keys::buttons());
        self.walk_the_row(keyboard, on_phone);
        // The D-pad, A and B (the arrows, Enter and Backspace) are the panel's while it stays, not the game's.
        let staying = self.stay.is_open();
        let wheel_held = keyboard.menu() && !on_phone && !self.staying();
        // The menu's button let go on the station: the panel stays, and is the listener's to walk.
        let at = Instant::now();
        let on_foot = !larp::phone::in_vehicle();
        if !staying && !on_phone && [keys::UP, keys::DOWN, keys::RIGHT].iter().any(|key| keyboard.fresh().contains(key)) {
            self.walked = Some(at);
        }
        // At the wheel, and walking no menu (nor the game's phone): any press of the button on the station means the radio.
        let plain = !on_foot && self.walked.is_none_or(|walked| at.duration_since(walked) >= WALKED) && (!keyboard.is_down(keys::LEFT) && !self.held || larp::phone::is_up() != Some(true));
        if wheel_held {
            self.hold.frame(on_foot, crate::slow::read(), keyboard.fresh().contains(&keys::ENTER), self.radio_on, at);
            self.late = None;
        }
        // The game's own menu is up: before that the panel would only flash by.
        let menu_up = self.hold.is_up(at);
        // A short press at the wheel opens the panel on a car's radio that is off as well, and that
        // comes on with it. (Held, the button is the game's menu: a radio off there stays off.)
        let tapped = plain && self.on_ours && !self.radio_on && self.hold.is_tap(at);
        let coming_on = self.hold.is_coming_on(at);
        let let_go = std::mem::replace(&mut self.held, wheel_held) && !wheel_held;
        let menu_speed = self.hold.speed();
        let refused = if let_go { self.hold.end(on_foot, plain, at) } else { None };
        let may_stay = wheel_held && self.tuned && self.can_stay();
        if let_go && coming_on && self.can_stay() && !on_phone && keys::game_in_front() {
            self.late = Some(at + LATE);
        }
        self.late = self.late.filter(|until| at < *until && !on_phone);
        let short = plain || self.switched;
        self.switched &= wheel_held;
        let meant = self.listening || tapped;
        let tapped = tapped && let_go && !self.tuned && !staying && !on_phone && self.can_stay() && keys::game_in_front();
        if tapped {
            vicehook::log("Spotify: stay: a short press with the radio off: it is switched on with the panel");
            self.tuned = true;
            SPOTIFY_TUNED.store(true, Ordering::SeqCst);
            self.updated_at = None;
        }
        if tapped || (self.late.is_some() && self.radio_on && self.tuned && !staying) {
            self.late = None;
            self.stay.open(at);
            self.slow.as_in_the_menu(menu_speed);
            self.enter();
        } else if !staying && self.stay.after_the_menu(may_stay, short, at) {
            if let Some(why) = refused {
                vicehook::log(&format!("Spotify: stay: the panel does not stay: {why:?}"));
            }
            if let_go && refused.is_none() && self.tuned && meant && !on_phone && keys::game_in_front() {
                self.slow.as_in_the_menu(menu_speed);
                self.enter();
            } else {
                self.stay.close();
            }
        }
        // On another row of the menu the panel is out of the way.
        let elsewhere = wheel_held && self.hold.elsewhere(at);
        let staying = self.stay.is_open();
        if staying || self.roam.is_on() {
            vicehook::keep_keys_from_game(&stay::KEYS);
            // And with them all the rest, the camera's stick too, where that does not take them from us.
            let all = keyboard.may_hold_all();
            if all {
                vicehook::keep_input_from_game();
            }
            crate::guard::ask(&stay::KEYS, all);
        }
        if self.updated_at.is_none_or(|at| at.elapsed() >= UPDATE_EVERY) {
            self.updated_at = Some(Instant::now());
            self.update(config, &now, wheel_held);
        }
        for uri in self.library.take_not_started() {
            self.sound.play(&uri);
        }
        let shown = ((wheel_held && !elsewhere && menu_up) || staying) && self.tuned;
        if shown != self.shown {
            self.shown = shown;
            vicehook::log(if shown { "Spotify: the radio menu is open on the station: the library is shown" } else { "Spotify: the library is put away" });
            if shown {
                // The first time, with something missing only the listener can bring: the settings, where
                // the account is connected. Later they are where they were.
                if !std::mem::replace(&mut self.landed, true) && self.connect.wants_the_listener() {
                    self.browser = Browser::on(SETTINGS, ACCOUNT_ROWS + prefs::ROWS);
                    vicehook::log("Spotify: settings: something is not connected yet: the menu opens on the settings");
                }
                self.browser.rest(&self.library);
                // Opened at once (a short press, or back from another station): on the library, not on the cover.
                if staying {
                    grid::enter(&mut self.browser, &self.library);
                }
                if let Some(place) = self.before_roam.take() {
                    self.browser.return_to(&place);
                }
            }
        }
        // What the player's side is asked while the panel is up; nothing is asked of Spotify on this thread.
        let own = if self.demo.is_some() { Some(crate::modes::Modes { shuffle: now.shuffle, repeat: Default::default(), can_shuffle: true, can_repeat: true }) } else { self.sound.own().modes() };
        // With the app on the phone open its page of what plays shows the same things.
        self.remote.frame(self.way(), shown || on_phone, self.browser.device.is_some() || self.phone.as_ref().is_some_and(Phone::on_devices), &now.uri, if self.demo.is_some() { DEMO_DEVICE } else { &config.spotify_device }, own);
        self.browser.devices = self.remote.view().devices.len();
        let said = self.act(keyboard, config, wheel_held);
        // After the presses: B may just have closed it.
        let staying = self.stay.is_open();
        // The game's menu is kept open from before its button is let go: it never sees a gap.
        let up = staying || self.roam.is_on();
        self.keep_row(up || (wheel_held && self.on_ours && !elsewhere && self.can_stay()));
        self.slow.frame(up);
        self.linger(keyboard, up);
        if let Some(look) = self.backdrop.frame(&larp::fx::GameEffects, wheel_held && menu_speed.is_some(), up, Instant::now()) {
            vicehook::log(&format!("Spotify: stay: the game's effects behind its menu: {look}"));
        }
        let granted = self.grant(&now);
        let news = granted.or_else(|| self.connect.frame()).or_else(|| self.remote.take_news()).or_else(|| self.library.take_news()).or_else(|| self.take_news(&now, config));
        if let Some(text) = said.or(news) {
            // With the panel up it is said at the panel's foot: the game's subtitle line lies across it.
            if shown && self.screen.is_some() {
                self.toast = Some((text, Instant::now() + SAID_FOR));
            } else if !self.roam.is_on() {
                // (Among the stations the panel is about to come back over the subtitle's place.)
                self.say(&text);
            }
        }
        // While the panel is put away its page is let go; an opening is timed.
        let opening = crate::rest::panel(shown, self.tuned, self.screen.as_mut(), &mut self.pictures, &self.covers);
        if shown {
            self.show(keyboard, config, &now);
        } else {
            self.toast = None;
        }
        crate::rest::opened(opening, self.screen.as_ref());
        self.lines(config, &self.now());
    }

    /// Keeps the listener's buttons from the game while the panel stays, and those that were down as it
    /// closed until they are let go: B closed the panel and got the listener out of the car as well.
    fn linger(&mut self, keyboard: &Keyboard, staying: bool) {
        if staying {
            (self.stayed, self.linger) = (true, None);
            return self.still();
        }
        if std::mem::take(&mut self.stayed) {
            let down = stay::KEYS.iter().chain(&[keys::ESCAPE]).copied().filter(|key| keyboard.is_down(*key)).collect();
            self.linger = Some((Instant::now(), down));
        }
        let Some((since, down)) = &mut self.linger else {
            return;
        };
        down.retain(|key| keyboard.is_down(*key));
        if since.elapsed() < if down.is_empty() { LINGER_LEAST } else { LINGER } {
            vicehook::keep_keys_from_game(&stay::KEYS);
            self.still();
        } else {
            self.linger = None;
        }
    }

    /// Holds the game's actions, except where its own menu is kept open: that one needs them, and the
    /// runner keeps the pad from the game by itself.
    fn still(&mut self) {
        if !self.keeps_row() {
            self.slow.hold();
        }
    }

    fn keeps_row(&self) -> bool {
        crate::runner::keeps_the_menu()
    }

    /// The game's radio menu, and with it its row of stations, is kept open, or let go once.
    fn keep_row(&mut self, open: bool) {
        if open || self.kept_open {
            crate::runner::keep_menu(open);
        }
        if std::mem::replace(&mut self.kept_open, open) != open && self.keeps_row() {
            vicehook::log(if open { "Spotify: row: the game's radio menu is kept open" } else { "Spotify: row: the game's radio menu is let go" });
        }
    }

    /// The stick goes from station to station in the game's row while the panel stays, and after it.
    fn walk_the_row(&mut self, keyboard: &Keyboard, on_phone: bool) {
        if !self.keeps_row() || !(self.stay.is_open() || self.roam.is_on()) {
            return;
        }
        let at = Instant::now();
        if let Some(stick) = keys::right_stick() {
            self.roam.stick(stick, at);
        }
        let leave = on_phone || !keys::game_in_front() || keyboard.fresh().iter().any(|key| *key != keys::LEFT) || larp::phone::in_vehicle() == self.on_foot;
        match self.roam.frame(self.on_ours && self.radio_on && self.tuned, leave, at) {
            row::Turn::Rest => {}
            row::Turn::Over => {
                self.before_roam = None;
                vicehook::log("Spotify: row: the listener stays on the other station");
            }
            row::Turn::Back => {
                vicehook::log("Spotify: row: back on the station");
                self.stay.open(at);
                self.enter();
            }
        }
    }

    /// The app plays what it is told only while it is held for the radio (nobody would hear it in the car).
    fn is_held(&self) -> bool {
        self.demo.is_some() || !crate::player::direct() || self.sound.app_itself().is_some_and(|app| app.holding())
    }

    /// `wish` cannot be done yet: the radio is switched on for it, and it is kept until it can.
    fn later(&mut self, wish: Wish) -> String {
        let opening = self.sound.from() == App::Closed;
        if opening && crate::player::missing() {
            return crate::player::line(App::Closed);
        }
        // With the panel up the radio is seen to in `update`. From the phone it may be on another station.
        if !self.radio_on && !self.stay.is_open() {
            if larp::phone::in_vehicle() {
                larp::switch_on(self.hash, true);
            } else if self.on_ours {
                larp::switch_on(self.hash, false);
            } else {
                return format!("Put the radio on {} first", crate::player::service());
            }
        }
        if let Some(app) = self.sound.app_itself() {
            app.wanted_again();
        }
        vicehook::log(&format!("Spotify: asked for before the radio is heard ({}): kept until it is: {wish:?}", if opening { "the app is not open yet" } else if self.radio_on { "the app is not held yet" } else { "it is switched off" }));
        self.wishes.keep(wish, opening, Instant::now());
        if opening { crate::player::line(App::Closed) } else { "One moment: the radio is still tuning in".to_string() }
    }

    /// Does what was asked for earlier as soon as it can be done: gives what to tell the listener.
    fn grant(&mut self, now: &Now) -> Option<String> {
        if self.demo.is_some() || !crate::player::direct() {
            return None;
        }
        let next = self.wishes.frame(self.is_held(), !now.paused, Instant::now());
        match next {
            Next::Nothing => None,
            Next::Do(wish) => {
                vicehook::log(&format!("Spotify: the radio is heard: now {wish:?}"));
                self.tell_app(&wish)
            }
            Next::Again(wish) => {
                vicehook::log(&format!("Spotify: nothing plays yet: once more {wish:?}"));
                self.tell_app(&wish)
            }
            Next::TooLate(wish) => {
                vicehook::log(&format!("Spotify: the radio was not heard in time: given up {wish:?}"));
                Some(if self.sound.from() == App::Closed { crate::player::line(App::Closed) } else { "The radio does not come on here".to_string() })
            }
            Next::Silent(wish) => {
                vicehook::log(&format!("Spotify: told twice, and nothing plays: {wish:?}"));
                Some(format!("{} did not start it: open it and try there", crate::player::name()))
            }
        }
    }

    fn tell_app(&mut self, wish: &Wish) -> Option<String> {
        match wish {
            Wish::Play { uri, context, title, shuffle } => {
                if let Some(app) = self.sound.app_itself() {
                    app.expect();
                }
                self.library.pick(context.clone(), uri, *shuffle);
                Some(format!("Playing {title}"))
            }
            // Held again, it carries on by itself.
            Wish::Resume => None,
            Wish::Skip(forward) => Some(self.skip(*forward)),
        }
    }

    /// The next or the previous song: the list's, inside one a picked song is part of, else the app's.
    fn skip(&mut self, forward: bool) -> String {
        if !self.is_held() {
            return self.later(Wish::Skip(forward));
        }
        self.wishes.forget();
        if self.demo.is_none() && !self.library.skip(forward) {
            self.sound.skip(forward);
        }
        (if forward { "Next" } else { "Previous" }).to_string()
    }

    /// Which way shuffle and repeat are read and set: by the Spotify app while that is the sound, by the
    /// Web API once the library is connected, else over the own player's link.
    fn way(&self) -> Way {
        if self.demo.is_some() {
            Way::Demo
        } else if self.sound.from() != App::NotUsed {
            Way::App
        } else if self.library.api().is_some_and(|api| api.may_play()) {
            Way::Api
        } else {
            Way::Own
        }
    }

    /// X was kept down: the song or episode the listener is on is to play after what plays.
    fn queue_it(&mut self) -> Option<String> {
        let browser = &self.browser;
        match crate::queue::song_on(browser, &self.library) {
            Some(song) => {
                vicehook::log(&format!("Spotify: queue: asked to add {}", song.title));
                self.remote.add(&song)
            }
            // On a cover, which holds several.
            None if browser.detail.is_none() && !browser.on_now && browser.chip.is_none() && browser.device.is_none() && browser.tab != SETTINGS => Some("Open it and hold on a song to queue that one".to_string()),
            None => None,
        }
    }

    /// Notes whether the car is tuned in to the station and keeps its two lines on the radio menu.
    fn update(&mut self, config: &Config, now: &Now, wheel_held: bool) {
        // Where the sound comes from is chosen anew: the own player may have come up, or gone.
        self.sound.choose();
        crate::search::configure(config.search_pause, self.demo.is_some());
        if let Some((name, file)) = self.sound.take_cover() {
            if crate::player::is_apple() && crate::pictures::came(&name) {
                self.covers.store(&name, &file);
            }
            self.covers.give(&name, file);
        }
        if let Some((uri, name, file)) = crate::pictures::take_ready() {
            self.covers.store(&name, &file);
            crate::pictures::kept(&uri, name.clone());
            self.covers.give(&name, Arc::new(file));
        }
        if config.debug
            && let Ok(asked) = std::fs::read_to_string(folder::data().join(TUNE_FILE))
        {
            let _ = std::fs::remove_file(folder::data().join(TUNE_FILE));
            if asked.trim() == "inplace" {
                vicehook::log("debug: from now on a new painting replaces the picture the game draws from, as before the pictures took turns");
                larp::sprite::replace_in_place(true);
            }
            if asked.trim() == "spotify" {
                vicehook::log(&format!("debug: tuning the car in to Spotify: {}", larp::tune_in(self.hash)));
                // A test begins where a listener begins: on the first kind, nothing opened.
                self.browser = Browser::on(0, ACCOUNT_ROWS + prefs::ROWS);
            }
        }
        let Ok(radio) = RADIO.lock() else {
            return;
        };
        let Some(radio) = radio.as_ref() else {
            return;
        };
        let at = Instant::now();
        let station = radio.tuned();
        let on_ours = station == Some(self.hash);
        self.on_ours = on_ours;
        let powered = if on_ours { larp::powered() } else { self.powered };
        if powered != self.powered {
            self.powered = powered;
            vicehook::log(&format!("Spotify: radio switched on: the car's {}, the player's own {}", powered[0], powered[1]));
        }
        let radio_on = on_ours && (powered[0] || powered[1]);
        self.switched |= radio_on && !self.radio_on && wheel_held;
        self.radio_on = radio_on;
        // While the panel stays its radio is on: off, or for a moment on no station at all, it is switched on.
        // Not so while the stick walks the game's row: then the change is the listener's.
        let staying = self.stay.is_open() && !(self.kept_open && self.roam.is_meant(at)) && (on_ours || radio.lost(self.hash));
        let mut no_radio = false;
        match self.wake.frame(staying, radio_on, at) {
            Turn::Rest => {}
            Turn::On(time) => {
                larp::switch_on(self.hash, time > 1 || !on_ours);
                vicehook::log(&format!("Spotify: stay: the radio is off behind the panel: switched on (try {time}): {:?}", larp::powered()));
            }
            Turn::GaveUp => {
                vicehook::log("Spotify: stay: the radio does not come on: the panel goes");
                (no_radio, self.no_radio) = (true, true);
                self.wishes.forget();
            }
        }
        // Switched off, it still names its station: nobody listens then, and no panel is shown.
        let tuned = if on_ours {
            self.power.on(powered, at)
        } else {
            self.power.leave();
            false
        };
        let tuned = (tuned || staying) && !no_radio;
        self.listening = on_ours && self.power.says_on(powered);
        if tuned != self.tuned {
            self.tuned = tuned;
            SPOTIFY_TUNED.store(tuned, Ordering::SeqCst);
            vicehook::log(if tuned { "Spotify: tuned in" } else { "Spotify: tuned out" });
        }
        let link = if self.demo.is_some() { Link::Ready } else { self.sound.link() };
        // The menu reads its lines when it opens: they are written again then.
        let named = Some((now.uri.clone(), now.paused, wheel_held, link.clone(), now.app));
        if self.named == named {
            return;
        }
        let first = first_line(now, &link, &config.spotify_device);
        // What the buttons do is said in the panel; without one (no font), who it is by.
        let second = if self.screen.is_some() { " ".to_string() } else { now.by.clone() };
        if radio.show_song(self.hash, &cues::clean(&first), &second) {
            self.named = named;
        }
    }

    /// Has the game draw the panel under the radio menu.
    fn show(&mut self, keyboard: &Keyboard, config: &Config, now: &Now) {
        let Some(screen) = &mut self.screen else {
            return;
        };
        let mut hints = if keyboard.pad() || self.stood_in {
            Hints::pad()
        } else {
            let pair = |first: u32, second: u32| [keys::label(first), keys::label(second)];
            Hints { moves: pair(config.back, config.forward), take: keys::label(config.play_pause), back: keys::label(config.panel), hold: Default::default(), track: pair(config.previous, config.next), volume: pair(config.volume_down, config.volume_up), said: String::new() }
        };
        hints.said = self.toast.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(text, _)| crate::lang::tr(text)).unwrap_or_default();
        // Shuffle shows as Spotify says it stands, wherever it shows.
        screen.player = self.remote.view();
        screen.stay = self.stay.foot(keyboard.pad() || self.stood_in, self.prefs.stay());
        let now = &Now { shuffle: screen.player.modes.map_or(now.shuffle, |modes| modes.shuffle), ..now.clone() };
        let taker = match screen.stay {
            stay::Foot::Plain => hints.take.as_str(),
            _ if !(keyboard.pad() || self.stood_in) => "Enter",
            _ if keys::playstation() => "\u{2715}",
            _ => "A",
        };
        // The settings' rows are put together only while they are in view.
        let lines = if self.browser.tab == SETTINGS { screen::lines(&self.connect.rows(taker), &self.prefs) } else { Vec::new() };
        let sprites = screen.panel(&self.browser, &self.library, now, &hints, &lines, Look::of(&self.prefs));
        for (layer, held) in screen.layers.iter().zip(&mut self.pictures) {
            if held.is_none_or(|(_, version)| version != layer.version) {
                let started = Instant::now();
                let picture = Picture::set(layer.name, layer.canvas.width, layer.canvas.height, &layer.canvas.pixels);
                if config.debug {
                    vicehook::log(&format!("Spotify: {} of {} x {} given to the game in {:.1} ms: {}", layer.name, layer.canvas.width, layer.canvas.height, started.elapsed().as_secs_f64() * 1000.0, picture.is_some()));
                }
                // Not taken now (the game still draws from every picture of the layer): the one held
                // stays on the screen and the painting is offered again at the next frame.
                if let Some(picture) = picture {
                    *held = Some((picture, layer.version));
                }
            }
        }
        if self.stay.is_open() && !self.backdrop.is_known() {
            self.slow.shade();
        }
        // The panel is laid out for 16 to 9: on a wider game it keeps its shape in the middle.
        let shape = keys::game_shape() / (WIDTH / HEIGHT);
        let (across, down) = if shape >= 1.0 { (1.0 / shape, 1.0) } else { (1.0, shape) };
        for sprite in sprites {
            let Some((picture, _)) = self.pictures[sprite.layer] else {
                continue;
            };
            let [x, y, w, h] = sprite.area;
            larp::sprite::draw(picture, [0.5 + (x / WIDTH - 0.5) * across, 0.5 + (y / HEIGHT - 0.5) * down, w / WIDTH * across, h / HEIGHT * down], sprite.color, sprite.part);
        }
    }

    /// The panel stays from now: its highlight goes to the library.
    fn enter(&mut self) {
        self.on_foot = !larp::phone::in_vehicle();
        grid::enter(&mut self.browser, &self.library);
        vicehook::log("Spotify: stay: the panel stays open: the D-pad moves, A takes, B goes back and closes");
    }

    /// The panel can be kept open: there is one, and the listener has not switched that off.
    fn can_stay(&self) -> bool {
        self.screen.is_some() && self.prefs.stay().is_some()
    }

    /// The panel stays open by itself: the menu's button is the panel's.
    pub fn staying(&self) -> bool {
        self.stay.is_open() || self.roam.is_on()
    }

    /// The plugin is going: the game gets its speed back, and the phone's home screen what the app took of it.
    pub fn leave(&mut self) {
        self.roam.end();
        self.keep_row(false);
        self.slow.frame(false);
        self.backdrop.frame(&larp::fx::GameEffects, false, false, Instant::now());
        if let Some(phone) = &mut self.phone {
            phone.leave();
        }
    }

    /// The app on the game's phone was open at the last frame.
    pub fn on_the_phone(&self) -> bool {
        self.phone.as_ref().is_some_and(Phone::is_open)
    }

    /// The app on the game's phone, for this frame: gives whether it is open.
    fn on_phone(&mut self, keyboard: &Keyboard, config: &Config, now: &Now) -> bool {
        if !config.phone {
            return false;
        }
        let phone = self.phone.get_or_insert_with(|| Phone::new(self.covers.clone()));
        phone.set_player(self.remote.view());
        let asked = phone.frame(keyboard, config, &self.library, now, Look::of(&self.prefs), self.tuned);
        for did in asked {
            let said = match did {
                Did::Asked(asked) => self.ask(asked, config),
                Did::Skip(forward) => Some(self.skip(forward)),
                Did::Queue(song) => {
                    vicehook::log(&format!("Spotify: queue: asked to add {}", song.title));
                    self.remote.add(&song)
                }
                Did::Nothing | Did::Leave => None,
            };
            if let (Some(said), Some(phone)) = (said, &mut self.phone) {
                vicehook::log(&format!("Spotify: phone: {said}"));
                phone.say(said);
            }
        }
        self.on_the_phone()
    }

    /// One press in the library: gives what to tell the listener.
    fn press(&mut self, key: Key, config: &Config) -> Option<String> {
        let opening = self.browser.device.is_none();
        let asked = grid::press(&mut self.browser, key, &self.library);
        if opening && self.browser.device.is_some() {
            // The devices open on the one that plays.
            self.browser.device = Some(self.remote.view().devices.iter().position(|device| device.active).unwrap_or(0));
        }
        self.ask(asked, config)
    }

    /// Does what was asked of the station, in the panel or on the phone: gives what to tell the listener.
    fn ask(&mut self, asked: Asked, config: &Config) -> Option<String> {
        if let Asked::Chip(_) | Asked::Device(_) = asked {
            vicehook::log(&format!("Spotify: panel: {asked:?}"));
        }
        let chip = matches!(asked, Asked::Chip(_));
        // Shuffle is one thing, on its chip and on an opened playlist's button.
        let asked = match asked {
            Asked::Chip(crate::modes::SHUFFLE) => Asked::Shuffle,
            Asked::Chip(crate::modes::PLAY) => Asked::Pause,
            asked => asked,
        };
        match asked {
            Asked::Setting(row) => return self.set(row),
            Asked::Chip(crate::modes::REPEAT) => return self.remote.step_repeat(),
            Asked::Chip(way @ (crate::modes::PREVIOUS | crate::modes::NEXT)) if self.demo.is_none() => {
                return Some(self.skip(way == crate::modes::NEXT));
            }
            Asked::Device(at) => return self.remote.move_to(at),
            // Apple Music has a button of its own for a playlist shuffled: the chip is for what plays.
            Asked::Shuffle if crate::player::direct() && crate::player::is_apple() && !chip && self.browser.detail.is_some() => {
                let head = self.browser.detail.as_ref().map(|detail| detail.head.clone()).unwrap_or_default();
                let wish = Wish::Play { uri: head.uri.clone(), context: None, title: head.title.clone(), shuffle: true };
                if !self.is_held() {
                    return Some(self.later(wish));
                }
                self.tell_app(&wish);
                self.wishes.told(wish, Instant::now());
                return Some(format!("Shuffling {}", head.title));
            }
            // Asked of Spotify on the other thread: what it says then comes as news.
            Asked::Shuffle if self.way() != Way::Demo => return self.remote.flip_shuffle(),
            _ => {}
        }
        if self.demo.is_some() {
            // Nothing is asked of Spotify: what is made out to play follows the press.
            let now = self.now();
            let (playing, since) = self.demo.as_mut()?;
            let (next, said) = match asked {
                Asked::Play { uri, title, .. } => (Now { shuffle: now.shuffle, ..crate::demo::playing(&uri)? }, format!("Playing {title}")),
                Asked::Shuffle => {
                    let on = !now.shuffle;
                    (Now { shuffle: on, ..now }, format!("Shuffle {}", if on { "on" } else { "off" }))
                }
                Asked::Pause => {
                    let next = Now { paused: !now.paused, ..now };
                    let said = format!("{}  -  {}", if next.paused { "Paused" } else { "Playing" }, place(&next));
                    (next, said)
                }
                Asked::Nothing | Asked::Setting(_) | Asked::Chip(_) | Asked::Device(_) => return None,
            };
            (*playing, *since) = (next, Instant::now());
            return Some(said);
        }
        match asked {
            // The app is told itself. Not held (it is still opening, or the radio is off), it would play on
            // the speakers: the song is kept until the radio is heard.
            Asked::Play { uri, context, title } if crate::player::direct() => {
                vicehook::log(&format!("Spotify: picked {title} ({uri}){}", context.as_ref().map(|context| format!(" in {context}")).unwrap_or_default()));
                let wish = Wish::Play { uri, context, title, shuffle: false };
                if !self.is_held() {
                    return Some(self.later(wish));
                }
                let said = self.tell_app(&wish);
                self.wishes.told(wish, Instant::now());
                said
            }
            Asked::Pause if !self.is_held() => Some(self.later(Wish::Resume)),
            // The Spotify app plays what is picked in it: Windows' media controls start nothing by name.
            Asked::Play { .. } if self.sound.from() != App::NotUsed => Some("Pick it in the Spotify app, or set up the Spotify player in Settings".to_string()),
            Asked::Play { uri, context, title } => {
                vicehook::log(&format!("Spotify: picked {title} ({uri}){}", context.as_ref().map(|context| format!(" in {context}")).unwrap_or_default()));
                if context.is_some_and(|context| self.library.play_in(&context, &uri, &config.spotify_device)) {
                    self.sound.started();
                } else {
                    self.sound.play(&uri);
                }
                Some(format!("Playing {title}"))
            }
            Asked::Shuffle => Some(match self.sound.toggle_shuffle() {
                Some(on) => format!("Shuffle {}", if on { "on" } else { "off" }),
                None => "No shuffle for what is playing".to_string(),
            }),
            Asked::Pause => {
                self.wishes.forget();
                let paused = self.sound.toggle_pause();
                Some(format!("{}  -  {}", if paused { "Paused" } else { "Playing" }, place(&self.sound.now())))
            }
            Asked::Nothing | Asked::Setting(_) | Asked::Chip(_) | Asked::Device(_) => None,
        }
    }

    /// The row of the settings numbered `row` was taken: a step of the account, or a setting's next value.
    fn set(&mut self, row: usize) -> Option<String> {
        if row < ACCOUNT_ROWS {
            return Some(self.connect.take(row));
        }
        let said = self.prefs.step(row - ACCOUNT_ROWS)?;
        if !self.prefs.save(&self.prefs_file) {
            vicehook::log(&format!("Spotify: settings: could not be written to {}", self.prefs_file.display()));
        }
        vicehook::log(&format!("Spotify: settings: {said}"));
        self.subtitles = self.prefs.episodes() || self.prefs.songs();
        // Whose words are wanted may have changed: what plays is looked at anew.
        self.cues.0.clear();
        if !self.subtitles && self.said_until.is_none() {
            self.take_off();
            self.line = None;
        }
        SPOTIFY_GAIN.store(self.prefs.gain().to_bits(), Ordering::SeqCst);
        Some(said)
    }

    /// The pad in the radio menu held open on the station, and the keys: gives what to tell the listener.
    fn act(&mut self, keyboard: &Keyboard, config: &Config, wheel_held: bool) -> Option<String> {
        if !self.tuned {
            self.chord.clear();
            self.repeat = None;
            // The key that tunes the car in, when this is the station it goes to.
            let asked = keyboard.fresh().contains(&config.tune_in) && FIRST.load(Ordering::SeqCst) == self.hash;
            return (asked && !larp::tune_in(self.hash)).then(|| format!("{}: get in a vehicle with a radio first", config.station()));
        }
        let sound = self.sound.clone();
        let seek = |forward: bool| {
            if !sound.seek_by(if forward { config.seek_seconds } else { -config.seek_seconds }) {
                return "This cannot be moved in".to_string();
            }
            format!("{}{} s  -  {}", if forward { '+' } else { '-' }, config.seek_seconds, time(&sound.now()))
        };
        let volume = |up: bool| format!("Volume {}", sound.step_volume(up));
        let mut said = None;
        let staying = self.stay.is_open();
        // The panel is up, held open or staying: the keys that move through a song move through it.
        let panel_up = wheel_held || staying;
        for key in keyboard.fresh() {
            let key = *key;
            // The key that keeps the panel, with the menu held open: the arrows are the panel's from here on.
            // (A pad keeps it with both triggers, further down. Not with A: the game's radio menu takes A
            // for switching the radio off.)
            if wheel_held && key == config.keep && self.can_stay() {
                self.stay.open(Instant::now());
                self.enter();
                continue;
            }
            // The panel's own buttons while it stays are read further down.
            if staying && stay::button(key, keyboard.pad()).is_some() {
                continue;
            }
            if panel_up && self.types(key, config) {
                continue;
            }
            if key == config.previous || key == config.next {
                said = Some(self.skip(key == config.next));
            } else if key == config.volume_down || key == config.volume_up {
                said = Some(volume(key == config.volume_up));
            } else if panel_up && (key == config.back || key == config.forward) {
                // With the menu open the keys that move through a song move through the library.
                said = self.press(if key == config.forward { Key::Next } else { Key::Previous }, config);
            } else if panel_up && (key == config.play_pause || key == config.panel) {
                said = self.press(if key == config.panel { Key::Back } else { Key::Take }, config);
            } else if key == config.play_pause {
                if !self.is_held() {
                    said = Some(self.later(Wish::Resume));
                    continue;
                }
                self.wishes.forget();
                let paused = sound.toggle_pause();
                said = Some(format!("{}  -  {}", if paused { "Paused" } else { "Playing" }, place(&sound.now())));
            } else if key == config.back || key == config.forward {
                said = Some(seek(key == config.forward));
            }
        }
        if staying {
            // Start, or Escape on a keyboard, closes at once; still down in the next frame, it is the game's.
            if keyboard.fresh().contains(&keys::PAD_START) || (!keyboard.pad() && keyboard.fresh().contains(&keys::ESCAPE)) {
                self.stay.close();
                vicehook::log("Spotify: stay: the panel no longer stays open: closed with Start");
                return said;
            }
            // The triggers and X and Y do nothing while the panel stays.
            self.chord.clear();
            self.repeat = None;
            let at = Instant::now();
            let fresh: Vec<stay::Button> = keyboard.fresh().iter().filter_map(|key| stay::button(*key, keyboard.pad())).collect();
            if !fresh.is_empty() {
                self.stay.pressed(at);
                self.stood_in = false;
            }
            for did in self.stay.pad.update(&fresh, |button| stay::is_down(button, |key| keyboard.is_down(key)), at) {
                let told = match did {
                    stay::Did::Move(way) => {
                        self.stay.before = Some(self.browser.place());
                        grid::step(&mut self.browser, way, &self.library);
                        None
                    }
                    stay::Did::Unmove => {
                        if let Some(place) = self.stay.before.take() {
                            self.browser.return_to(&place);
                        }
                        None
                    }
                    stay::Did::Take => self.press(Key::Take, config),
                    stay::Did::Back if grid::at_the_top(&self.browser) => {
                        self.stay.close();
                        vicehook::log("Spotify: stay: the panel no longer stays open: closed with B");
                        None
                    }
                    stay::Did::Back => self.press(Key::Back, config),
                    stay::Did::Queue => self.queue_it(),
                    stay::Did::Track(next) => Some(self.skip(next)),
                    stay::Did::Volume(up) => Some(volume(up)),
                };
                vicehook::log(&format!("Spotify: stay: {did:?}: on {:?}", grid::stop(&self.browser, &self.library)));
                said = told.or(said);
            }
            return said;
        }
        if !wheel_held {
            self.chord.clear();
            self.repeat = None;
            self.stay.let_go();
            return said;
        }
        // The panel is walked once the button is let go: until then the pad is the game's (its triggers
        // drive, its buttons are the radio's), and a press does nothing twice.
        if self.can_stay() {
            self.chord.clear();
            self.repeat = None;
            return said;
        }
        // Debug: the keys that stand in for the pad's buttons are named as the pad's, as a listener
        // with a pad sees them.
        if config.debug && !keyboard.fresh().is_empty() {
            self.stood_in = keyboard.fresh().iter().all(|key| [keys::SPACE, 0x46, 0x55, 0x4F].contains(key));
        }
        let down = |key: u32, stand_in: u32| keyboard.is_down(key) || (config.debug && keyboard.is_down(stand_in));
        let (lt, rt) = (down(keys::PAD_LT, 0x55), down(keys::PAD_RT, 0x4F));
        let mut pulled = false;
        for asked in self.chord.read(keyboard, config.debug) {
            vicehook::log(&format!("Spotify: pad: {asked:?}"));
            said = match asked {
                // Both triggers together keep the panel (the second may come late, with the first still
                // down). It stays once both are let go: the game then does not get them as brake and throttle.
                Pressed::Both => {
                    (pulled, self.repeat) = (self.can_stay(), None);
                    None
                }
                Pressed::Trigger { with: None, .. } if lt && rt => {
                    (pulled, self.repeat) = (self.can_stay(), None);
                    None
                }
                Pressed::Trigger { with: Some(keys::PAD_X), up } => Some(self.skip(up)),
                Pressed::Trigger { with: Some(_), up } => Some(volume(up)),
                Pressed::Trigger { with: None, up } => {
                    self.repeat = self.prefs.repeat().map(|(after, _)| (up, Instant::now() + Duration::from_millis(after)));
                    self.stay.walking = Some(Instant::now());
                    self.press(if up { Key::Next } else { Key::Previous }, config)
                }
                Pressed::Hold(keys::PAD_X) => self.queue_it(),
                // Y kept down: on to the next row or shelf, and on again while it is kept down.
                Pressed::Hold(_) => {
                    self.stay.leaping = Some(Instant::now() + stay::LEAP_EVERY);
                    grid::leap(&mut self.browser, &self.library);
                    None
                }
                Pressed::Tap(keys::PAD_X) => self.press(Key::Take, config),
                Pressed::Tap(_) => self.press(Key::Back, config),
            };
        }
        // Both triggers were pulled and are let go again: the panel stays.
        if self.stay.pull(pulled, lt, rt, Instant::now()) {
            vicehook::log("Spotify: stay: the panel stays open (LT + RT): the D-pad moves, A takes, B goes back and closes");
        }
        // A trigger kept down walks on through the library.
        let with_button = keyboard.is_down(keys::PAD_X) || keyboard.is_down(keys::PAD_Y);
        self.repeat = self.repeat.filter(|(up, _)| !with_button && if *up { rt && !lt } else { lt && !rt });
        if let Some((up, at)) = self.repeat
            && Instant::now() >= at
        {
            // The longer it has walked, the faster it walks.
            let walked = self.stay.walking.map_or(0, |since| since.elapsed().as_millis() as u64);
            self.repeat = self.prefs.repeat().map(|(_, every)| (up, Instant::now() + Duration::from_millis(grid::quicker(every, walked))));
            self.press(if up { Key::Next } else { Key::Previous }, config);
        }
        let y_down = keyboard.is_down(keys::PAD_Y) || (config.debug && keyboard.is_down(0x46));
        self.stay.leaping = self.stay.leaping.filter(|_| y_down);
        if let Some(at) = self.stay.leaping
            && Instant::now() >= at
        {
            self.stay.leaping = Some(Instant::now() + stay::LEAP_EVERY);
            grid::leap(&mut self.browser, &self.library);
        }
        said
    }

    /// What the listener is told without having pressed anything: just tuned in, or the next item began.
    fn take_news(&mut self, now: &Now, config: &Config) -> Option<String> {
        if std::mem::take(&mut self.no_radio) {
            return Some("The radio does not come on here".to_string());
        }
        let state = Some((now.uri.clone(), self.tuned));
        let before = std::mem::replace(&mut self.seen, state.clone())?;
        if !self.tuned || Some(&before) == state.as_ref() || now.uri.is_empty() {
            return None;
        }
        let (uri, tuned) = before;
        if !tuned {
            return Some(format!("{}  -  {}", config.station(), place(now)));
        }
        (uri != now.uri).then(|| place(now))
    }

    fn say(&mut self, text: &str) {
        let text = &crate::lang::tr(text);
        if !self.can_say {
            vicehook::notify(text);
            return;
        }
        self.take_off();
        self.handle = larp::subtitle::show(&cues::clean(text), SAID_FOR.as_millis() as u32);
        LINE.store(self.handle, Ordering::SeqCst);
        self.said_until = Some(Instant::now() + SAID_FOR);
    }

    /// A podcast episode the listener has a subtitle file for gets its lines on the game's subtitle line,
    /// and a song its lyrics, timed by where Spotify is.
    fn lines(&mut self, config: &Config, now: &Now) {
        if self.said_until.is_some_and(|until| Instant::now() < until) {
            return;
        }
        if self.said_until.take().is_some() {
            self.take_off();
        }
        // Under the panel an episode's lines would lie across its foot: they wait until it is put away.
        if !self.subtitles || (self.shown && self.screen.is_some()) {
            self.take_off();
            return;
        }
        if self.cues.0 != now.uri {
            let file = if now.episode && self.prefs.episodes() { subtitles::file(&config.subtitles_folder, &now.by, &now.title) } else { None };
            let lines = if self.demo.is_some() { crate::demo::cues(now) } else { file.as_deref().map(cues::load).unwrap_or_default() };
            if !lines.is_empty() {
                vicehook::log(&format!("Spotify: {} subtitle lines for {}{}", lines.len(), now.title, file.map(|file| format!(", from {}", file.display())).unwrap_or_default()));
            }
            self.cues = (now.uri.clone(), lines);
            // A song's words come from elsewhere and take a moment the first time.
            self.awaited = self.demo.is_none() && !now.episode && !now.uri.is_empty() && self.prefs.songs();
            self.take_off();
        }
        if self.awaited
            && let Some(lines) = self.lyrics.of(&now.uri, &now.title, &now.by, now.length)
        {
            self.cues.1 = lines.as_ref().clone();
            self.awaited = false;
        }
        if !(self.tuned && now.heard && !now.paused) || self.cues.1.is_empty() {
            self.take_off();
            return;
        }
        let behind = f64::from(larp::buffered(self.hash)) / RATE as f64 + config.subtitle_delay / 1000.0;
        let at = ((now.seconds - behind).max(0.0) * 1000.0) as u64;
        let due = cues::at(&self.cues.1, at);
        if due == self.line {
            return;
        }
        self.take_off();
        if let Some(cue) = due.and_then(|due| self.cues.1.get(due)) {
            let shown = ((cue.end - at) as f64).clamp(LINE_SHORTEST, LINE_LONGEST);
            // A song is sung by nobody in particular: the speaker's name is for episodes.
            let named = now.episode && !config.speaker.is_empty() && (config.speaker_always || larp::subtitle::speaker_names());
            self.handle = if named { larp::subtitle::show_spoken(&config.speaker, &config.speaker_color, &cue.text, shown as u32) } else { larp::subtitle::show(&cue.text, shown as u32) };
            LINE.store(self.handle, Ordering::SeqCst);
            if config.debug {
                vicehook::log(&format!("Spotify: line at {:.2}s for {:.0} ms, handle {}: {}", at as f64 / 1000.0, shown, self.handle, cue.text));
            }
        }
        self.line = due;
    }

    fn take_off(&mut self) {
        if self.handle != 0 {
            larp::subtitle::clear(&mut self.handle);
            LINE.store(0, Ordering::SeqCst);
        }
        self.line = None;
    }

    /// Someone at a keyboard, on the letters of the search: a key that has no job of its own here types
    /// its letter, Backspace takes one away, Enter goes down to what was found.
    fn types(&mut self, key: u32, config: &Config) -> bool {
        let has_a_job = [config.previous, config.next, config.volume_down, config.volume_up, config.back, config.forward, config.play_pause, config.panel, config.tune_in, config.keep].contains(&key);
        let stands_in = config.debug && [keys::SPACE, 0x46, 0x55, 0x4F].contains(&key);
        if !self.browser.searching() || has_a_job || stands_in {
            return false;
        }
        crate::search::typed(key).is_some_and(|typed| self.browser.search.key(typed, &self.library))
    }
}

/// The radio menu's own line for the station: the song, or what has to be done before there is one.
fn first_line(now: &Now, link: &Link, device: &str) -> String {
    // One line at most: the panel under the menu says the rest.
    let title = || now.title.chars().take(TITLE_LETTERS).collect::<String>();
    match (now.app, link) {
        (App::Closed, _) => crate::lang::tr(&crate::player::line(App::Closed)),
        (App::Open, _) if now.uri.is_empty() => crate::lang::tr(&crate::player::line(App::Open)),
        (App::Open, _) => title(),
        (App::NotUsed, Link::Ready) if now.uri.is_empty() => "Pick something to play".to_string(),
        (App::NotUsed, Link::Ready) => title(),
        (App::NotUsed, Link::Starting) => "Starting Spotify".to_string(),
        (App::NotUsed, Link::NeedsPairing) => format!("Pick {device} once in the Spotify app's device list"),
        (App::NotUsed, Link::Missing(_)) => "Set up the Spotify player in Settings".to_string(),
        (App::NotUsed, Link::NeedsKey) => "Give Spotify its key in Settings".to_string(),
        (App::NotUsed, Link::Down(_)) => "Spotify is not answering".to_string(),
    }
}

/// "Tame Impala  -  Let It Happen"
fn place(now: &Now) -> String {
    if now.by.is_empty() { now.title.clone() } else { format!("{}  -  {}", now.by, now.title) }
}

/// "1:02 / 7:47"
fn time(now: &Now) -> String {
    format!("{} / {}", clock(now.seconds), clock(now.length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_radio_menus_line_is_the_song_or_what_has_to_be_done_first() {
        let song = Now { uri: "x".into(), title: "A song with a name that goes on and on and on for ever".into(), ..Now::default() };
        let line = |now: &Now, link: Link| first_line(now, &link, "the car");
        assert_eq!(line(&song, Link::Ready), "A song with a name that goes on and on a");
        assert_eq!(line(&Now::default(), Link::Ready), "Pick something to play");
        assert_eq!(line(&Now::default(), Link::Missing("gone".into())), "Set up the Spotify player in Settings");
        assert_eq!(line(&Now::default(), Link::NeedsPairing), "Pick the car once in the Spotify app's device list");
        // With the Spotify app as the sound, the own player missing is nothing to say.
        let from_app = |app: App, now: &Now| Now { app, ..now.clone() };
        assert_eq!(line(&from_app(App::Open, &song), Link::Missing("gone".into())), "A song with a name that goes on and on a");
        assert_eq!(line(&from_app(App::Open, &Now::default()), Link::NeedsKey), "Play something in the Spotify app");
        assert_eq!(line(&from_app(App::Closed, &Now::default()), Link::Missing("gone".into())), "Open Spotify on this PC");
        assert_eq!((place(&song).len(), time(&Now { seconds: 62.0, length: 467.0, ..Now::default() })), (54, "1:02 / 7:47".to_string()));
    }
}

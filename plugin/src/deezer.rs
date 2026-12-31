//! Deezer: the listener's playlists, albums, podcasts and songs from Deezer's public catalogue, which asks for
//! no login, and the Deezer app on this PC told what to play by its own `deezer://` links.
//!
//! Whose playlists they are is learned from the address of the listener's profile, copied once from the app
//! (Share). Until then, what is popular on Deezer stands in.
//!
//! Everything here waits for an answer: never called on the game's own thread.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;
use ureq::ResponseExt;
use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};

use crate::library::Source;
use crate::modes::Repeat;
use crate::search::{Found, Hit, What};
use crate::webapi::Entry;

const API: &str = "https://api.deezer.com/";
const PAGE: usize = 100;
const ROWS_MOST: usize = 2000;
const POPULAR: &str = "chart/0/playlists";
const NOTE: &str = "deezer-profile.txt";

/// The number of the listener's profile, once it is known.
static PROFILE: Mutex<Option<Option<u64>>> = Mutex::new(None);

pub fn profile() -> Option<u64> {
    let mut known = PROFILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    *known.get_or_insert_with(|| std::fs::read_to_string(crate::folder::data().join(NOTE)).ok().and_then(|text| text.trim().parse().ok()))
}

pub fn set_profile(id: Option<u64>) {
    *PROFILE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(id);
}

/// Shuffle and repeat are the radio's own here: the app says and takes neither.
static SHUFFLE: AtomicBool = AtomicBool::new(false);
static REPEAT: Mutex<Repeat> = Mutex::new(Repeat::Off);

pub fn shuffle() -> bool {
    SHUFFLE.load(Ordering::Relaxed)
}

pub fn set_shuffle(on: bool) {
    SHUFFLE.store(on, Ordering::Relaxed);
}

pub fn repeat() -> Repeat {
    *REPEAT.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub fn set_repeat(repeat: Repeat) {
    *REPEAT.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = repeat;
}

/// A playlist, album or show, not one song.
pub fn holds_several(uri: &str) -> bool {
    parts(uri).is_some_and(|(kind, _)| matches!(kind, "playlist" | "album" | "show"))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).timeout_global(Some(Duration::from_secs(15))).build().into()
}

fn ask(path: &str) -> Result<Value, String> {
    let text = agent().get(format!("{API}{path}")).call().map_err(|error| error.to_string())?.body_mut().read_to_string().map_err(|error| error.to_string())?;
    let answer: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    match answer["error"]["message"].as_str() {
        Some(why) => Err(format!("Deezer said: {why}")),
        None => Ok(answer),
    }
}

/// The number in the address of a profile: `https://www.deezer.com/fr/profile/123`.
fn profile_in(text: &str) -> Option<u64> {
    let (before, after) = text.split_once("/profile/")?;
    let host = before.split("://").last()?.split('/').next()?;
    (host == "deezer.com" || host.ends_with(".deezer.com")).then_some(())?;
    after.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

/// Whether `text` is one of the short addresses the app's Share gives.
fn is_short(text: &str) -> bool {
    text.strip_prefix("https://").and_then(|rest| rest.split('/').next()).is_some_and(|host| matches!(host, "link.deezer.com" | "dzr.page.link" | "deezer.page.link"))
}

/// Takes the profile whose address was copied. Gives what to tell the listener.
pub fn take_profile(copied: &str) -> Result<String, String> {
    let copied = copied.trim();
    let id = profile_in(copied).or_else(|| {
        let answer = is_short(copied).then(|| agent().get(copied).call().ok()).flatten()?;
        profile_in(&answer.get_uri().to_string())
    });
    let id = id.ok_or("Copy the link of your Deezer profile first")?;
    let name = ask(&format!("user/{id}"))?["name"].as_str().unwrap_or_default().to_string();
    let _ = std::fs::create_dir_all(crate::folder::data());
    std::fs::write(crate::folder::data().join(NOTE), id.to_string()).map_err(|error| error.to_string())?;
    set_profile(Some(id));
    Ok(format!("The library of {name} is connected"))
}

fn pictures(row: &Value) -> (String, String) {
    let of = |names: [&str; 2], size: &str| names.iter().find_map(|name| row[format!("{name}_{size}")].as_str()).unwrap_or_default().to_string();
    (of(["cover", "picture"], "big"), of(["cover", "picture"], "medium"))
}

fn card(kind: &str, row: &Value) -> Option<Entry> {
    let (image, thumb) = pictures(row);
    let by = ["artist", "creator", "user"].iter().find_map(|name| row[*name]["name"].as_str()).unwrap_or_default().to_string();
    let title = if row["is_loved_track"] == true { crate::webapi::LIKED } else { row["title"].as_str()? };
    Some(Entry { title: title.into(), by, uri: format!("deezer:{kind}:{}", row["id"].as_u64()?), image, thumb, count: row["nb_tracks"].as_u64().unwrap_or(0), ..Entry::default() })
}

/// A song or an episode. An album's own songs come without its cover, which is `whole`.
fn song(row: &Value, whole: &(String, String)) -> Option<Entry> {
    let talk = row["type"] == "episode";
    let (image, thumb) = if talk { pictures(row) } else { pictures(&row["album"]) };
    let (image, thumb) = if image.is_empty() { whole.clone() } else { (image, thumb) };
    // What the listener's country does not have cannot be played.
    (row["readable"] != false).then_some(())?;
    let by = if talk { row["release_date"].as_str().unwrap_or_default().chars().take(10).collect() } else { row["artist"]["name"].as_str().unwrap_or_default().to_string() };
    Some(Entry { title: row["title"].as_str()?.into(), by, uri: format!("deezer:{}:{}", if talk { "episode" } else { "track" }, row["id"].as_u64()?), image, thumb, seconds: row["duration"].as_f64().unwrap_or(0.0), ..Entry::default() })
}

/// Every row under `path`, a page at a time.
fn rows(path: &str, most: usize, read: impl Fn(&Value) -> Option<Entry>, more: &mut dyn FnMut(Vec<Entry>)) -> Result<(), String> {
    let mut at = 0;
    while at < most {
        let answer = ask(&format!("{path}?limit={}&index={at}", PAGE.min(most - at)))?;
        let page = answer["data"].as_array().cloned().unwrap_or_default();
        at += page.len();
        more(page.iter().filter_map(&read).collect());
        if page.is_empty() || !answer["next"].is_string() {
            break;
        }
    }
    Ok(())
}

pub fn fetch(source: &Source, more: &mut dyn FnMut(Vec<Entry>)) -> Result<(), String> {
    let mine = |what: &str| profile().map(|id| format!("user/{id}/{what}"));
    match source {
        Source::Playlists => match mine("playlists") {
            Some(path) => rows(&path, ROWS_MOST, |row| card("playlist", row), more),
            None => rows(POPULAR, 40, |row| card("playlist", row), more),
        },
        Source::Albums => mine("albums").map_or(Ok(()), |path| rows(&path, ROWS_MOST, |row| card("album", row), more)),
        Source::Shows => mine("podcasts").map_or(Ok(()), |path| rows(&path, ROWS_MOST, |row| card("show", row), more)),
        Source::Made if profile().is_some() => rows(POPULAR, 14, |row| card("playlist", row), more),
        Source::Made | Source::Recent => Ok(()),
        Source::Tracks(of) | Source::Episodes(of) => {
            let (kind, id) = parts(of).ok_or("not something of Deezer's")?;
            match kind {
                "playlist" => rows(&format!("playlist/{id}/tracks"), ROWS_MOST, |row| song(row, &Default::default()), more),
                "album" => {
                    let whole = pictures(&ask(&format!("album/{id}"))?);
                    rows(&format!("album/{id}/tracks"), ROWS_MOST, |row| song(row, &whole), more)
                }
                "show" => rows(&format!("podcast/{id}/episodes"), PAGE, |row| song(row, &Default::default()), more),
                _ => Err("it has no songs".into()),
            }
        }
    }
}

/// `deezer:playlist:12` as its kind and its number.
fn parts(uri: &str) -> Option<(&str, u64)> {
    let (kind, id) = uri.strip_prefix("deezer:")?.split_once(':')?;
    Some((kind, id.parse().ok()?))
}

pub fn search(words: &str) -> Result<Found, String> {
    let words: String = words.bytes().map(|byte| if byte.is_ascii_alphanumeric() { (byte as char).to_string() } else { format!("%{byte:02X}") }).collect();
    let hits = |path: &str, what: What| -> Result<Vec<Hit>, String> {
        let answer = ask(&format!("search{path}?q={words}&limit={}", crate::search::OF_A_KIND))?;
        let read = |row: &Value| match what {
            What::Song => song(row, &Default::default()),
            What::Album => card("album", row),
            What::Playlist => card("playlist", row),
            What::Show => card("show", row),
        };
        Ok(answer["data"].as_array().into_iter().flatten().filter_map(read).map(|entry| Hit { what, entry, inside: None }).collect())
    };
    // The songs are what is looked for most: without them there is no answer.
    let songs = hits("", What::Song)?;
    let [albums, playlists, shows] = std::thread::scope(|scope| {
        [("/album", What::Album), ("/playlist", What::Playlist), ("/podcast", What::Show)].map(|(path, what)| scope.spawn(move || hits(path, what).unwrap_or_default())).map(|asked| asked.join().unwrap_or_default())
    });
    Ok(Found { kinds: [songs, albums, playlists, shows] })
}

/// The app's own link that plays `uri`. An app that is started for it takes it with a language, as its pages
/// have one: without, it forgets on the way that it was to play. One that is open only goes to a page
/// named without (its version 8 stays where it is otherwise).
fn link(uri: &str, language: Option<&str>) -> Option<String> {
    let (kind, id) = parts(uri)?;
    let language = language.map(|language| format!("{language}/")).unwrap_or_default();
    Some(format!("{SITE}{language}{kind}/{id}?autoplay=true"))
}

const SITE: &str = "deezer://www.deezer.com/";
/// The app takes what a page plays into its player only as that page is loaded: one that is open is told to
/// load it anew.
const RELOAD: &str = "deezer://www.deezer.com/reload";
/// So long the open app has to go to the page a link names.
const GOES: Duration = Duration::from_millis(700);
/// The page is looked at this often, and its button pressed this long apart: a press takes a moment to be
/// heard, and a second one would pause again.
const LOOKS: Duration = Duration::from_millis(100);
const PRESSES: Duration = Duration::from_millis(1500);
/// From a link to the first press, and to giving up.
const LOADS: Duration = Duration::from_millis(1500);
const GIVES_UP: Duration = Duration::from_secs(25);

/// An app only just started takes no link yet: its page has to know the listener first.
const WAKES: Duration = Duration::from_secs(9);

/// Counts what was asked for: only the last is seen to.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The Deezer app plays, as Windows' media controls have it. None: it has nothing there.
pub fn plays() -> Option<bool> {
    Some(session()?.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == Status::Playing)
}

/// The name of what it plays.
pub fn title() -> Option<String> {
    Some(session()?.TryGetMediaPropertiesAsync().ok()?.join().ok()?.Title().ok()?.to_string())
}

fn session() -> Option<Session> {
    let sessions = Manager::RequestAsync().ok()?.join().ok()?.GetSessions().ok()?;
    sessions.into_iter().find(|session| session.SourceAppUserModelId().is_ok_and(|id| crate::player::owns(&id.to_string())))
}

/// Presses the app's button Play, unless that was done a moment ago: a second press would pause it again.
fn press() {
    static PRESSED: Mutex<Option<Instant>> = Mutex::new(None);
    let mut pressed = PRESSED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if pressed.is_none_or(|at| at.elapsed() >= PRESSES) && crate::apple_ui::deezer_play_button() {
        *pressed = Some(Instant::now());
    }
}

/// Presses the app's button Play until it plays: it has the song in its player then, and does not begin by itself.
fn begin(asked: u64) {
    std::thread::spawn(move || {
        let since = Instant::now();
        while since.elapsed() < GIVES_UP && ASKED.load(Ordering::SeqCst) == asked {
            std::thread::sleep(LOOKS);
            if since.elapsed() < LOADS {
                continue;
            }
            if plays() == Some(true) {
                return crate::vicehook::log(&format!("Spotify: Deezer plays, {} ms after it was asked", since.elapsed().as_millis()));
            }
            press();
        }
        if ASKED.load(Ordering::SeqCst) == asked {
            crate::vicehook::log("Spotify: Deezer does not begin to play: is the listener logged in there?");
        }
    });
}

pub fn play(uri: &str) -> Result<(), String> {
    let running = crate::apple_ui::is_there(crate::apple_ui::DEEZER);
    let language = if crate::lang::french() { "fr" } else { "en" };
    let link = link(uri, (!running).then_some(language)).ok_or("not something of Deezer's")?;
    let asked = ASKED.fetch_add(1, Ordering::SeqCst) + 1;
    // The app shows itself at every link: it goes out of sight again as it comes up.
    crate::apple_ui::app_asked(crate::apple_ui::DEEZER);
    if let Some(young) = crate::apple_ui::deezer_runs_for().and_then(|age| WAKES.checked_sub(age)) {
        std::thread::sleep(young);
        if ASKED.load(Ordering::SeqCst) != asked {
            return Ok(());
        }
        crate::apple_ui::app_asked(crate::apple_ui::DEEZER);
    }
    crate::player::open_link(&link)?;
    if running {
        std::thread::sleep(GOES);
        crate::player::open_link(RELOAD)?;
    }
    begin(asked);
    Ok(())
}

/// Carries on with what the app has in its player, where Windows' media controls have nothing of it yet.
pub fn resume() -> Result<(), String> {
    if !crate::apple_ui::is_there(crate::apple_ui::DEEZER) {
        return Err("the app is not open yet".into());
    }
    if plays() != Some(true) {
        press();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_profile_is_known_by_its_address_and_by_no_other() {
        assert_eq!(profile_in("https://www.deezer.com/fr/profile/123?utm=1"), Some(123));
        assert_eq!((profile_in("https://deezer.com/profile/9"), profile_in("https://deezer.com.evil.example/profile/9"), profile_in("hello")), (Some(9), None, None));
        assert!(is_short("https://link.deezer.com/s/abc") && !is_short("https://example.com/link.deezer.com") && !is_short("http://link.deezer.com/s/abc"));
    }

    #[test]
    fn what_deezer_answers_is_read_as_cards_and_songs() {
        let list = card("playlist", &json!({ "id": 5, "title": "Mine", "picture_big": "b", "picture_medium": "m", "nb_tracks": 3, "creator": { "name": "Me" } })).unwrap();
        assert_eq!((list.uri.as_str(), list.by.as_str(), list.image.as_str(), list.count), ("deezer:playlist:5", "Me", "b", 3));
        assert_eq!(card("playlist", &json!({ "id": 6, "title": "Loved", "is_loved_track": true })).unwrap().title, crate::webapi::LIKED);
        let row = json!({ "id": 7, "title": "Song", "duration": 61, "readable": true, "type": "track", "artist": { "name": "A" }, "album": { "cover_big": "c" } });
        let read = song(&row, &Default::default()).unwrap();
        assert_eq!((read.uri.as_str(), read.by.as_str(), read.seconds, read.image.as_str()), ("deezer:track:7", "A", 61.0, "c"));
        assert_eq!(song(&json!({ "id": 7, "title": "Song", "type": "track" }), &("w".into(), "t".into())).unwrap().image, "w");
        assert_eq!(song(&json!({ "id": 7, "title": "Song", "readable": false }), &Default::default()), None);
    }

    #[test]
    fn a_link_is_only_made_of_deezers_own_things() {
        assert_eq!(link("deezer:album:3", Some("fr")).as_deref(), Some("deezer://www.deezer.com/fr/album/3?autoplay=true"));
        assert_eq!(link("deezer:track:4", None).as_deref(), Some("deezer://www.deezer.com/track/4?autoplay=true"));
        assert_eq!((link("spotify:track:1", None), link("deezer:track:1&x", None)), (None, None));
    }
}

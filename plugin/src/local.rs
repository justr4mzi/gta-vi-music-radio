//! The listener's music as the app on this PC has it, and that app told what to play, with no login:
//! - the Spotify app: through `spotify_cli`, the command line tool Spotify ships with it;
//! - Spotifast: its lists from the files it keeps, its playing through the link it leaves open on this PC
//!   for its own commands (`src/single_instance.rs` of Spotifast);
//! - Apple Music: through its window (`apple_ui`).
//!
//! Everything here waits for an answer: never called on the game's own thread.

use sha2::Digest as _;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::library::Source;
use crate::modes::{Modes, Repeat};
use crate::player::{self, Player};
use crate::search::{Found, Hit, What};
use crate::webapi::{self, Entry};

const NO_WINDOW: u32 = 0x0800_0000;
const TOOL_WAIT: Duration = Duration::from_secs(20);
const LINK_WAIT: Duration = Duration::from_secs(4);
/// Things asked about at once, and rows of a list asked for at once.
const LOOKED_UP: usize = 50;
const PAGE: usize = 100;
const ROWS_MOST: usize = 2000;
const RECENT_MOST: usize = 14;
const DEVICE_FOR: Duration = Duration::from_secs(60);
const PICTURES: &str = "https://i.scdn.co/image/";
const PAGES: &str = "https://open.spotify.com/embed/";
/// A pick that is words to be searched for, not something known: `search:track:some words`.
const SEARCHED: &str = "search:";
/// An Apple Music playlist: this, then its automation id.
const APPLE: &str = "apple:playlist:";

/// A song of an Apple Music playlist: this, the playlist's automation id, a bar, and what the app calls its row.
const APPLE_SONG: &str = "apple:song:";

/// The Apple Music playlist that `uri` is, or that the song it is is in.
pub fn apple_playlist(uri: &str) -> String {
    match uri.strip_prefix(APPLE_SONG).and_then(|rest| rest.split_once('|')) {
        Some((playlist, _)) => format!("{APPLE}{playlist}"),
        None => uri.to_string(),
    }
}

/// The cover on the page of an Apple Music playlist, as a file.
pub fn own_cover(uri: &str, busy: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    crate::apple_ui::cover_of(uri.strip_prefix(APPLE).ok_or("not an Apple Music playlist")?, busy)
}

type Rows = Result<Vec<Entry>, String>;

// ---- lists ----

/// The rows of `source`. `known` are the playlists as far as they were read; `more` is given each page of
/// a long list as it comes.
pub fn fetch(source: &Source, known: &[Entry], more: &mut dyn FnMut(Vec<Entry>)) -> Result<(), String> {
    match (player::current(), source) {
        (Player::Deezer, _) => crate::deezer::fetch(source, more)?,
        (Player::Apple, Source::Playlists) => more(crate::apple_ui::playlists()?.into_iter().map(|(title, id)| Entry { title, uri: format!("{APPLE}{id}"), ..Entry::default() }).collect()),
        (Player::Apple, Source::Tracks(of)) => {
            let id = of.strip_prefix(APPLE).ok_or("not an Apple Music playlist")?;
            crate::apple_ui::songs(id, &mut |songs| more(songs.into_iter().map(|song| Entry { uri: format!("{APPLE_SONG}{id}|{}", song.row), title: song.title, by: song.by, seconds: song.seconds, ..Entry::default() }).collect()))?;
        }
        (Player::Apple, _) => {}
        (Player::Spotify, Source::Playlists) => {
            learn_listener();
            more(saved("playlist")?);
        }
        (Player::Spotify, Source::Shows) => more(saved("show")?),
        (Player::Spotify, Source::Albums) => more(saved("album")?),
        (Player::Spotify, Source::Recent | Source::Made) => {}
        (Player::Spotify, Source::Episodes(of) | Source::Tracks(of)) => listed(of, more)?,
        (Player::Spotifast, Source::Playlists) => more(kept("library")?.as_array().map(|rows| rows.iter().filter_map(kept_card).collect()).unwrap_or_default()),
        (Player::Spotifast, Source::Shows) => more(home_part("podcasts", |row| kept_card(if row.is_array() { &row[0] } else { row }))),
        (Player::Spotifast, Source::Made) => more([home_part("made_for_you", kept_card), home_part("top_mixes", kept_card)].concat()),
        (Player::Spotifast, Source::Recent) => more(recent(known, false)),
        // It keeps no list of saved albums: those lately played from stand in.
        (Player::Spotifast, Source::Albums) => more(recent(known, true)),
        (Player::Spotifast, Source::Tracks(of)) if of.ends_with(":collection") => more(liked()?),
        (Player::Spotifast, Source::Tracks(of)) => match kept_rows(of) {
            Some(rows) => more(rows),
            None => {
                let mut rows = public(of)?;
                with_kept_covers(&mut rows, &kept_part(of).map(|(songs, _)| songs).unwrap_or_default());
                more(rows);
            }
        },
        (Player::Spotifast, Source::Episodes(of)) => more(public(of)?),
    }
    Ok(())
}

/// The liked songs as something to play and to list, where the app can give them.
pub fn liked_songs() -> Option<String> {
    match player::current() {
        Player::Spotifast => {}
        Player::Spotify => return listener().as_deref().and_then(liked_of),
        _ => return None,
    }
    // Asked every frame: read once.
    static FOUND: Mutex<Option<(Instant, Option<String>)>> = Mutex::new(None);
    let mut found = FOUND.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((at, uri)) = &*found
        && (uri.is_some() || at.elapsed() < Duration::from_secs(30))
    {
        return uri.clone();
    }
    let read = newest("liked-songs").and_then(|file| read(&file)).and_then(|kept| kept["account_id"].as_str().map(|user| format!("spotify:user:{user}:collection")));
    *found = Some((Instant::now(), read.clone()));
    read
}

/// Who is signed in to the Spotify app, once it has said so. Its tool gives the liked songs as a playlist,
/// but only by this name in their address.
static LISTENER: Mutex<Option<String>> = Mutex::new(None);

fn listener() -> Option<String> {
    LISTENER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// Asks the app who listens. What is known stays while it does not answer.
fn learn_listener() {
    if let Some(name) = tool(&["me"]).ok().and_then(|me| me["username"].as_str().map(str::to_string)) {
        *LISTENER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(name);
    }
}

fn liked_of(listener: &str) -> Option<String> {
    (!listener.is_empty() && !listener.contains([':', ' '])).then(|| format!("spotify:user:{listener}:collection"))
}

/// What `words` find. Spotifast gives no list of what it finds: what is in the lists read so far, and the
/// words themselves to be played as the best match of each kind.
pub fn search(words: &str, lists: &[(Source, Vec<Entry>)]) -> Result<Found, String> {
    match player::current() {
        Player::Spotify => Ok(found(&tool(&["search", words])?)),
        Player::Apple => Ok(crate::search::in_lists(lists, words)),
        Player::Deezer => crate::deezer::search(words),
        Player::Spotifast => {
            let mut found = crate::search::in_lists(lists, words);
            for (column, kind, by) in [(0, "track", "Play the best song"), (1, "album", "Play the best album"), (2, "playlist", "Play the best playlist")] {
                let entry = Entry { title: words.to_string(), by: by.into(), uri: format!("{SEARCHED}{kind}:{words}"), ..Entry::default() };
                found.kinds[column].truncate(crate::search::OF_A_KIND - 1);
                // Of the kind that is played as it is taken, not opened.
                found.kinds[column].insert(0, Hit { what: What::Song, entry, inside: None });
            }
            Ok(found)
        }
    }
}

// ---- playing ----

/// Starts `uri`: a song, or all of a playlist, album or show.
pub fn play(uri: &str, shuffle: bool) -> Result<(), String> {
    match player::current() {
        Player::Deezer => crate::deezer::play(uri),
        Player::Apple if uri.starts_with(APPLE_SONG) => {
            let (playlist, row) = uri[APPLE_SONG.len()..].split_once('|').ok_or("not an Apple Music song")?;
            crate::apple_ui::play_song(playlist, row)
        }
        Player::Apple => crate::apple_ui::play(uri.strip_prefix(APPLE).ok_or("not an Apple Music playlist")?, shuffle),
        Player::Spotify => {
            // Always on this PC: the account may have other devices, a speaker at home among them.
            let device = this_pc()?;
            tool(&["play", uri, "--device", &device]).map(drop)
        }
        Player::Spotifast => match uri.strip_prefix(SEARCHED).and_then(|rest| rest.split_once(':')) {
            _ if !here()? => Err("the sound of Spotifast is on another device: pick this PC in it".into()),
            Some((kind, words)) => ask(&format!("play-search {kind} {words}")).map(drop),
            None => ask(&format!("play-uri {uri}")).map(drop),
        },
    }
}

/// Carries on with what the app played last, where Windows' media controls have nothing of it yet.
pub fn resume() -> Result<(), String> {
    match player::current() {
        Player::Spotify => {
            let device = this_pc()?;
            tool(&["play", "--device", &device]).map(drop)
        }
        Player::Spotifast if !here()? => Err("the sound of Spotifast is on another device: pick this PC in it".into()),
        Player::Spotifast => ask("play").map(drop),
        Player::Deezer => crate::deezer::resume(),
        Player::Apple => Err("it carries on by the media controls only".into()),
    }
}

/// Puts a song into the Spotify app's own queue.
pub fn queue(uri: &str) -> Result<(), String> {
    tool(&["queue", "add", uri]).map(drop)
}

/// Takes `uri` out of the Spotify app's queue, where it was put for a list no longer followed.
pub fn unqueue(uri: &str) {
    let Ok(queue) = tool(&["queue", "list"]) else {
        return;
    };
    // What comes of a playlist by itself is not ours to take away.
    let at = queue["next_tracks"].as_array().and_then(|next| next.iter().position(|row| row["uri"] == uri && row["provider"] == "queue"));
    if let Some(at) = at {
        let _ = tool(&["queue", "remove", &at.to_string()]);
    }
}

/// What the Spotify app plays next.
pub fn upcoming() -> Rows {
    let queue = tool(&["queue", "list"])?;
    let mut rows: Vec<Entry> = queue["next_tracks"].as_array().map(|rows| rows.iter().take(8).filter_map(named).collect()).unwrap_or_default();
    pictures(&mut rows);
    Ok(rows)
}

pub fn set_shuffle(on: bool) -> Option<Result<(), String>> {
    let word = if on { "on" } else { "off" };
    match player::current() {
        Player::Spotify => Some(tool(&["shuffle", word]).map(drop)),
        Player::Spotifast => Some(ask(&format!("shuffle-set {word}")).map(drop)),
        Player::Deezer => {
            crate::deezer::set_shuffle(on);
            Some(Ok(()))
        }
        Player::Apple => None,
    }
}

pub fn set_repeat(repeat: Repeat) -> Option<Result<(), String>> {
    let word = repeat.api();
    match player::current() {
        Player::Spotify => Some(tool(&["repeat", word]).map(drop)),
        Player::Spotifast => Some(ask(&format!("repeat-set {word}")).map(drop)),
        Player::Deezer => {
            crate::deezer::set_repeat(repeat);
            Some(Ok(()))
        }
        Player::Apple => None,
    }
}

/// How shuffle and repeat stand, where the app says it better itself than Windows' media controls do.
pub fn modes() -> Option<Modes> {
    if player::is_deezer() {
        return Some(Modes { shuffle: crate::deezer::shuffle(), repeat: crate::deezer::repeat(), can_shuffle: true, can_repeat: true });
    }
    if player::current() != Player::Spotifast {
        return None;
    }
    modes_of(&ask("nowplaying").ok()?)
}

/// From Spotifast's line of what plays: state, title, artists, album, place, length, volume, shuffle,
/// repeat, and more, a tab between each.
fn modes_of(line: &str) -> Option<Modes> {
    let parts: Vec<&str> = line.split('\t').collect();
    let on = |word: &str| matches!(word.trim(), "on" | "true" | "1");
    Some(Modes { shuffle: on(parts.get(7)?), repeat: Repeat::from_api(parts.get(8)?.trim()).unwrap_or_default(), can_shuffle: true, can_repeat: true })
}

// ---- the Spotify app's tool ----

fn tool(arguments: &[&str]) -> Result<Value, String> {
    let program = player::spotify_tool().ok_or("this Spotify app has no command line tool: update it")?;
    let mut child = std::process::Command::new(program).args(arguments).args(["--format", "json"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().map_err(|error| error.to_string())?;
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_end(&mut said);
            }
            said
        })
    };
    let (out, err) = (drain(child.stdout.take().map(|pipe| Box::new(pipe) as _)), drain(child.stderr.take().map(|pipe| Box::new(pipe) as _)));
    let until = Instant::now() + TOOL_WAIT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("the Spotify app did not answer to {}", arguments[0]));
            }
        }
    };
    let (out, err) = (out.join().unwrap_or_default(), err.join().unwrap_or_default());
    if !status.success() {
        let said = String::from_utf8_lossy(if err.is_empty() { &out } else { &err }).trim().chars().take(200).collect::<String>();
        return Err(format!("{}: {said}", arguments[0]));
    }
    // Some commands answer with nothing.
    Ok(serde_json::from_slice(&out).unwrap_or(Value::Null))
}

/// This PC among the devices of the account, as the Spotify app names it.
fn this_pc() -> Result<String, String> {
    static KNOWN: Mutex<Option<(Instant, String)>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((_, id)) = known.as_ref().filter(|(at, _)| at.elapsed() < DEVICE_FOR) {
        return Ok(id.clone());
    }
    let answer = tool(&["devices", "list"])?;
    let id = answer["devices"].as_array().and_then(|all| all.iter().find(|one| one["is_self"] == true)).and_then(|one| one["device_id"].as_str()).ok_or("the Spotify app is not ready on this PC yet")?.to_string();
    *known = Some((Instant::now(), id.clone()));
    Ok(id)
}

/// What the app's own volume takes from its sound, to be given back to it on the radio: the listener may
/// have the app low, and the station has the game's volume. As f32 bits.
static LIFT: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

pub fn lift() -> f32 {
    f32::from_bits(LIFT.load(Ordering::Relaxed))
}

/// Reads the app's own volume anew. Takes a moment: not for a thread that is waited for.
pub fn read_lift() {
    let lift = match player::current() {
        Player::Spotify => tool(&["devices", "list"]).ok().and_then(|answer| own_volume(&answer)).map(spotify_lift),
        Player::Spotifast => ask("nowplaying").ok().and_then(|now| now.split('\t').nth(6)?.trim().parse::<f32>().ok()).map(|percent| spotifast_lift(percent / 100.0)),
        // It says its volume nowhere.
        Player::Apple | Player::Deezer => Some(1.0),
    };
    if let Some(lift) = lift {
        LIFT.store(lift.to_bits(), Ordering::Relaxed);
    }
}

/// The volume of this PC among the devices, 0 to 1. Whole hundredths, rounded down.
fn own_volume(answer: &Value) -> Option<f32> {
    let own = answer["devices"].as_array()?.iter().find(|one| one["is_self"] == true)?;
    Some(((own["volume"].as_f64()? as f32 + 0.5) / 100.0).min(1.0))
}

/// Measured on the app: 50 dB from one end of its slider to the other, the same for each step of it.
fn spotify_lift(volume: f32) -> f32 {
    10f32.powf(2.5 * (1.0 - volume.clamp(0.1, 1.0)))
}

/// The cube Spotifast's player has, from a tenth up.
fn spotifast_lift(volume: f32) -> f32 {
    (0.9 * volume.clamp(0.1, 1.0) + 0.1).powi(3).recip()
}

fn names(list: &Value) -> String {
    list.as_array().map(|all| all.iter().filter_map(|one| one.as_str().or_else(|| one["name"].as_str())).collect::<Vec<_>>().join(", ")).unwrap_or_default()
}

/// A picture's address, also where it is given as `spotify:image:<id>`.
fn picture(given: &Value) -> String {
    let given = given.as_str().unwrap_or_default();
    given.strip_prefix("spotify:image:").map_or_else(|| given.to_string(), |id| format!("{PICTURES}{id}"))
}

fn named(row: &Value) -> Option<Entry> {
    let by = match &row["artists"] {
        list @ Value::Array(_) => names(list),
        _ => row["artist"].as_str().unwrap_or_default().to_string(),
    };
    let image = picture(&row["image"]);
    Some(Entry { title: row["name"].as_str().filter(|name| !name.is_empty())?.to_string(), by, uri: row["uri"].as_str()?.to_string(), thumb: image.clone(), image, ..Entry::default() })
}

fn saved(kind: &str) -> Rows {
    let mut rows = Vec::new();
    while rows.len() < ROWS_MOST {
        let answer = tool(&["library", "list", "--type", kind, "--limit", "100", "--offset", &rows.len().to_string()])?;
        let page: Vec<Entry> = answer["items"].as_array().map(|items| items.iter().filter_map(named).collect()).unwrap_or_default();
        let came = page.len();
        rows.extend(page);
        if came == 0 || answer["has_more"] != true {
            break;
        }
    }
    pictures(&mut rows);
    Ok(rows)
}

/// The songs of a playlist or album, or the episodes of a show, a page at a time.
fn listed(of: &str, more: &mut dyn FnMut(Vec<Entry>)) -> Result<(), String> {
    let mut at = 0;
    while at < ROWS_MOST {
        let answer = tool(&["playlist", "get", of, "--limit", &PAGE.to_string(), "--offset", &at.to_string()])?;
        let given = answer["tracks"].as_array().cloned().unwrap_or_default();
        let came = given.len();
        let mut rows: Vec<Entry> = given.iter().filter_map(named).collect();
        pictures(&mut rows);
        more(rows);
        at += came;
        if came == 0 || at as u64 >= answer["track_count"].as_u64().unwrap_or(0) {
            break;
        }
    }
    Ok(())
}

/// Gives `rows` their covers and lengths, as far as the app knows them; they do without otherwise.
fn pictures(rows: &mut [Entry]) {
    for part in rows.chunks_mut(LOOKED_UP) {
        let mut arguments = vec!["lookup"];
        let uris: Vec<String> = part.iter().map(|row| row.uri.clone()).collect();
        arguments.extend(uris.iter().map(String::as_str));
        arguments.extend(["--fields", "duration"]);
        let Ok(answer) = tool(&arguments) else {
            continue;
        };
        for known in answer["entities"].as_array().into_iter().flatten() {
            for row in part.iter_mut().filter(|row| known["uri"] == row.uri.as_str()) {
                let given = picture(&known["image_url"]);
                if !given.is_empty() {
                    (row.image, row.thumb) = (larger(&given), given);
                }
                if row.by.is_empty() {
                    row.by = names(&known["contributors"]);
                }
                if let Some(seconds) = length(known) {
                    row.seconds = seconds;
                }
            }
        }
    }
}

/// The picture of 300 a side for one of 64: Spotify's addresses say the size in their first letters.
fn larger(url: &str) -> String {
    url.replace("/ab67616d00004851", "/ab67616d00001e02")
}

/// How long something is, wherever the answer says it: in milliseconds, or as "5:34" or "1:02:03".
fn length(known: &Value) -> Option<f64> {
    let value = known.get("duration_ms").or_else(|| known.get("duration")).cloned().or_else(|| {
        let all = known["metadata"].as_array()?;
        all.iter().find(|one| [&one["key"], &one["name"], &one["field"], &one["type"], &one["label"]].iter().any(|name| name.as_str().is_some_and(|name| name.to_lowercase().starts_with("dur"))))?.get("value").cloned()
    })?;
    if let Some(ms) = value.as_f64() {
        return Some(ms / 1000.0);
    }
    let text = value.as_str()?;
    if let Ok(ms) = text.parse::<f64>() {
        return Some(ms / 1000.0);
    }
    let parts: Option<Vec<f64>> = text.split(':').map(|part| part.trim().parse().ok()).collect();
    parts.filter(|parts| parts.len() > 1).map(|parts| parts.iter().fold(0.0, |sum, part| sum * 60.0 + part))
}

fn found(answer: &Value) -> Found {
    let hits = |kind: &str, what: What| -> Vec<Hit> {
        let rows = if answer[kind].is_array() { &answer[kind] } else { &answer[kind]["items"] };
        rows.as_array().into_iter().flatten().filter_map(named).take(crate::search::OF_A_KIND).map(|entry| Hit { what, entry, inside: None }).collect()
    };
    Found { kinds: [hits("tracks", What::Song), hits("albums", What::Album), hits("playlists", What::Playlist), hits("shows", What::Show)] }
}

// ---- Spotifast ----

fn folder(path: &str) -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|folder| PathBuf::from(folder).join(r"paolino\spotifast").join(path))
}

const NOTHING: &str = "nothing plays";

/// Tells the running Spotifast `verb`, as its own command line does, and gives what it answers.
fn ask(verb: &str) -> Result<String, String> {
    // What is asked for is one line: nothing in a name may begin another.
    let verb: String = verb.chars().map(|letter| if letter.is_control() { ' ' } else { letter }).collect();
    let key = folder(r"data\instance\instance.key").and_then(|file| std::fs::read_to_string(file).ok()).ok_or("Spotifast is not running")?;
    let mut lines = key.lines();
    let port: u16 = lines.next().and_then(|port| port.trim().parse().ok()).ok_or("Spotifast's link is not known")?;
    let token = lines.next().unwrap_or_default().trim();
    let told = |error: std::io::Error| format!("Spotifast did not answer: {error}");
    let mut link = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), LINK_WAIT).map_err(told)?;
    link.set_read_timeout(Some(LINK_WAIT)).map_err(told)?;
    link.write_all(format!("{token}\nspotifast:{verb}\n").as_bytes()).map_err(told)?;
    let mut answer = Vec::new();
    let mut part = [0u8; 4096];
    while !answer.contains(&b'\n') {
        match link.read(&mut part) {
            Ok(0) => break,
            Ok(read) => answer.extend_from_slice(&part[..read]),
            Err(error) if answer.is_empty() => return Err(told(error)),
            Err(_) => break,
        }
    }
    let answer = String::from_utf8_lossy(&answer).trim_end_matches(['\r', '\n']).to_string();
    match answer.strip_prefix("spotifast:") {
        Some("ok") => Ok(String::new()),
        Some(said) if said.starts_with("now ") => Ok(said[4..].to_string()),
        Some(said) if said.starts_with("devices ") => Ok(said[8..].to_string()),
        Some("stopped") => Err(NOTHING.into()),
        _ => Err("Spotifast did not take that".into()),
    }
}

/// The name Spotifast gives itself among the account's devices, and what it is known by there: made from
/// that name, as its own source has it.
const ITSELF: &str = "Spotifast";
const ITSELF_ID: &str = "c283dc2d102e40096b6f023597d27ba571d81526";

/// Has Spotifast play by itself: with the Spotify app, a speaker or a phone of the same account in the
/// middle of something, it would only tell that one to play what is picked. False when it stays there.
///
/// Where Spotifast is set to play through Soloist, Spotify's own player, that is the one: Spotify lets it
/// play where it refuses Spotifast's built-in one. It takes some seconds to be there after the start.
fn here() -> Result<bool, String> {
    let soloist = soloist_names();
    let ours = |device: &str| if soloist.is_empty() { device == ITSELF } else { soloist.iter().any(|name| name == device) };
    let there = || -> Result<bool, String> {
        match ask("nowplaying") {
            Ok(now) => Ok(device_of(&now).map_or(soloist.is_empty(), ours)),
            Err(error) if error == NOTHING => Ok(soloist.is_empty()),
            Err(error) => Err(error),
        }
    };
    if there()? {
        return Ok(true);
    }
    let id = match soloist.is_empty() {
        true => ITSELF_ID.to_string(),
        false => {
            let until = Instant::now() + SOLOIST_WAIT;
            loop {
                if let Some(id) = ask("devices").ok().and_then(|all| soloist.iter().find_map(|name| device_named(&all, name))) {
                    break id;
                }
                if Instant::now() >= until {
                    return Err("Spotifast's player is not ready yet: try again in a moment".into());
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    };
    ask(&format!("transfer {id}"))?;
    // With nothing on yet the app names no device: what is picked next goes to the one just chosen.
    let idle = || !soloist.is_empty() && ask("nowplaying").is_err_and(|error| error == NOTHING);
    for _ in 0..24 {
        std::thread::sleep(Duration::from_millis(250));
        if there()? || idle() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// How long Soloist may take to be among the account's devices.
const SOLOIST_WAIT: Duration = Duration::from_secs(20);

/// The names this PC's Soloist may have among the account's devices, one for each account Spotifast was
/// signed in to, where it is set to play through Soloist: made as Spotifast makes them, so that the
/// Soloist of another PC of the same account is never taken for it.
fn soloist_names() -> Vec<String> {
    let Some(folder) = player::soloist_on().then(|| folder(r"data\soloist")).flatten() else {
        return Vec::new();
    };
    let Ok(id) = std::fs::read_to_string(folder.join("instance-id")) else {
        return Vec::new();
    };
    let accounts = std::fs::read_dir(folder.join("accounts")).into_iter().flatten().flatten();
    accounts.map(|account| soloist_named(&id, &account.path().to_string_lossy())).collect()
}

fn soloist_named(id: &str, account: &str) -> String {
    let digest = sha2::Sha256::digest(format!("{id}:{account}").as_bytes());
    format!("Spotifast Soloist ({})", digest.iter().take(4).map(|byte| format!("{byte:02x}")).collect::<String>())
}

fn device_named(all: &str, name: &str) -> Option<String> {
    let all: Value = serde_json::from_str(all).ok()?;
    all.as_array()?.iter().find(|one| one["name"] == name)?["id"].as_str().map(str::to_string)
}

/// The device that plays, the last of what Spotifast says of what is on.
fn device_of(now: &str) -> Option<&str> {
    now.split('\t').nth(11).map(str::trim).filter(|device| !device.is_empty())
}

/// The newest file of a kind it keeps: there is one for each account it was signed in to.
fn newest(kind: &str) -> Option<PathBuf> {
    let files = std::fs::read_dir(folder("cache")?.join(kind)).ok()?;
    files.flatten().map(|file| file.path()).filter(|path| path.extension().is_some_and(|end| end == "json")).max_by_key(|path| path.metadata().and_then(|about| about.modified()).ok())
}

fn read(file: &std::path::Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(file).ok()?).ok()
}

fn kept(kind: &str) -> Result<Value, String> {
    newest(kind).and_then(|file| read(&file)).map(|kept| kept["data"].clone()).ok_or(format!("Spotifast keeps no {kind} yet"))
}

fn home_part(name: &str, card: impl Fn(&Value) -> Option<Entry>) -> Vec<Entry> {
    kept("home").ok().and_then(|home| home[name].as_array().map(|rows| rows.iter().filter_map(&card).collect())).unwrap_or_default()
}

/// The pictures of something kept: the one nearest 300 a side, and the smallest.
fn kept_pictures(images: &Value) -> (String, String) {
    let all: Vec<(u64, &str)> = images.as_array().into_iter().flatten().filter_map(|image| Some((image["width"].as_u64().unwrap_or(300), image["url"].as_str()?))).collect();
    let url = |pick: Option<&(u64, &str)>| pick.map(|(_, url)| (*url).to_string()).unwrap_or_default();
    (url(all.iter().min_by_key(|(width, _)| width.abs_diff(300))), url(all.iter().min_by_key(|(width, _)| *width)))
}

/// A playlist, album or show it keeps.
fn kept_card(row: &Value) -> Option<Entry> {
    let (image, thumb) = kept_pictures(&row["images"]);
    let by = [row["owner"]["display_name"].as_str(), row["publisher"].as_str()].into_iter().flatten().next().map(str::to_string).unwrap_or_else(|| names(&row["artists"]));
    let count = ["items", "tracks"].iter().find_map(|name| row[*name]["total"].as_u64()).or(row["total_tracks"].as_u64()).unwrap_or(0);
    Some(Entry { title: row["name"].as_str()?.to_string(), by, uri: row["uri"].as_str()?.to_string(), image, thumb, count, ..Entry::default() })
}

fn kept_song(row: &Value) -> Option<Entry> {
    let (image, thumb) = kept_pictures(if row["album"]["images"].is_array() { &row["album"]["images"] } else { &row["images"] });
    Some(Entry { title: row["name"].as_str()?.to_string(), by: names(&row["artists"]), uri: row["uri"].as_str()?.to_string(), image, thumb, seconds: row["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0, ..Entry::default() })
}

fn liked() -> Rows {
    let kept = newest("liked-songs").and_then(|file| read(&file)).ok_or("Spotifast keeps no liked songs yet")?;
    Ok(kept["items"].as_array().into_iter().flatten().filter_map(|row| kept_song(&row["track"])).collect())
}

/// The songs of a playlist that was opened in Spotifast lately, as far as it keeps them: only where that
/// is all of them, or more than the public page gives.
fn kept_rows(of: &str) -> Option<Vec<Entry>> {
    kept_part(of).filter(|(_, enough)| *enough).map(|(songs, _)| songs)
}

/// The covers it keeps, for the songs of `rows` that are among `kept`: those need not be asked for.
fn with_kept_covers(rows: &mut [Entry], kept: &[Entry]) {
    for row in rows {
        if let Some(known) = kept.iter().find(|known| known.uri == row.uri && !known.thumb.is_empty()) {
            (row.image, row.thumb) = (known.image.clone(), known.thumb.clone());
        }
    }
}

/// The songs it keeps of a playlist, and whether that is all of them or more than the public page gives.
fn kept_part(of: &str) -> Option<(Vec<Entry>, bool)> {
    let id = of.strip_prefix("spotify:playlist:").filter(|id| id.bytes().all(|byte| byte.is_ascii_alphanumeric()))?;
    for account in std::fs::read_dir(folder(r"cache\playlists")?).ok()?.flatten() {
        let Some(about) = read(&account.path().join(format!("{id}.manifest.json"))) else {
            continue;
        };
        let (rows, total) = (about["rows"].as_u64().unwrap_or(0), about["total"].as_u64().unwrap_or(u64::MAX));
        let file = std::fs::read_dir(account.path()).ok()?.flatten().map(|file| file.path()).find(|path| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| name.starts_with(&format!("{id}.rows."))))?;
        // One list for each page it read, written one after the other.
        let text = std::fs::read(file).ok()?;
        let pages = serde_json::Deserializer::from_slice(&text).into_iter::<Value>().map_while(Result::ok);
        let songs: Vec<Entry> = pages.flat_map(|page| page.as_array().cloned().unwrap_or_default()).filter_map(|row| kept_song(if row["item"].is_object() { &row["item"] } else { &row["track"] })).collect();
        return (!songs.is_empty()).then_some((songs, rows >= total.min(PAGE as u64)));
    }
    None
}

/// What was played lately, as the playlists and albums it was played from; only the albums, if asked so.
fn recent(known: &[Entry], albums: bool) -> Vec<Entry> {
    let home = kept("home").unwrap_or_default();
    let named: Vec<Entry> = known.iter().cloned().chain(["made_for_you", "top_mixes"].iter().flat_map(|part| home[*part].as_array().into_iter().flatten().filter_map(kept_card))).collect();
    let mut plays: Vec<Value> = home["recently_played"].as_array().cloned().unwrap_or_default();
    if albums {
        let more = folder(r"data\history.json").and_then(|file| read(&file)).map(|kept| if kept.is_array() { kept } else { ["items", "plays", "data", "entries"].iter().find_map(|name| kept.get(*name).cloned()).unwrap_or_default() });
        plays.extend(more.and_then(|more| more.as_array().cloned()).unwrap_or_default());
    }
    recent_of(&plays, &named, albums)
}

fn recent_of(plays: &[Value], named: &[Entry], albums: bool) -> Vec<Entry> {
    let mut rows: Vec<Entry> = Vec::new();
    for play in plays {
        let from = play["context"]["uri"].as_str().or_else(|| play["context"].as_str()).unwrap_or_default();
        let playlist = named.iter().find(|one| one.uri == from).filter(|_| !albums);
        let entry = playlist.cloned().or_else(|| kept_card(&play["track"]["album"]).map(|album| Entry { by: if album.by.is_empty() { names(&play["track"]["artists"]) } else { album.by.clone() }, ..album }));
        if let Some(entry) = entry.filter(|entry| !rows.iter().any(|row| row.uri == entry.uri)) {
            rows.push(entry);
        }
        if rows.len() >= if albums { 40 } else { RECENT_MOST } {
            break;
        }
    }
    rows
}

/// The songs of a playlist or album, or what is new of a show, as its public page lists them (the first
/// hundred). Only the thing's own id is asked for, and nothing of the listener is told.
fn public(of: &str) -> Rows {
    let mut parts = of.split(':').skip(1);
    let (Some(kind @ ("playlist" | "album" | "show")), Some(id)) = (parts.next(), parts.next()) else {
        return Err("it has no public page".into());
    };
    if !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
        return Err("it has no public page".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder().tls_config(ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build()).timeout_global(Some(Duration::from_secs(15))).build().into();
    let page = agent.get(format!("{PAGES}{kind}/{id}")).call().map_err(|error| error.to_string())?.body_mut().read_to_string().map_err(|error| error.to_string())?;
    let rows = of_page(&page).ok_or("its public page lists nothing")?;
    if rows.is_empty() { Err("its public page lists nothing".into()) } else { Ok(rows) }
}

fn of_page(page: &str) -> Option<Vec<Entry>> {
    let (_, after) = page.split_once("id=\"__NEXT_DATA__\"")?;
    let (text, _) = after.split_once('>')?.1.split_once("</script>")?;
    let data: Value = serde_json::from_str(text).ok()?;
    let of = &data["props"]["pageProps"]["state"]["data"]["entity"];
    let cover = |of: &Value| of["coverArt"]["sources"].as_array().and_then(|all| all.first()).map(|one| picture(&one["url"])).unwrap_or_default();
    let whole = cover(of);
    // The page tells the covers of no songs. An album's have the album's; in a playlist each has its own.
    let own = |uri: &str| if of["type"] == "playlist" && uri.starts_with("spotify:track:") { format!("{}{uri}", crate::covers::SONG) } else { whole.clone() };
    let row = |row: &Value, by: &str| Some(Entry { title: row["title"].as_str().or(row["name"].as_str())?.to_string(), by: by.to_string(), uri: row["uri"].as_str()?.to_string(), image: own(row["uri"].as_str()?), thumb: own(row["uri"].as_str()?), seconds: row["duration"].as_f64().unwrap_or(0.0) / 1000.0, ..Entry::default() });
    if of["type"] == "episode" {
        // Only the newest one is on a show's page; its date is what is said under it.
        let date = of["releaseDate"]["isoString"].as_str().unwrap_or_default().chars().take(10).collect::<String>();
        return Some(row(of, &date).into_iter().collect());
    }
    Some(of["trackList"].as_array()?.iter().filter_map(|track| row(track, track["subtitle"].as_str().unwrap_or_default())).collect())
}

/// The name of the liked songs is the same in both apps.
pub const LIKED: &str = webapi::LIKED;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_low_slider_is_made_up_for_as_measured() {
        // The peaks of one passage at those volumes, against the one at full.
        for (volume, peak) in [(0.12, 0.0033), (0.18, 0.0047), (0.25, 0.0070), (0.30, 0.0093), (0.36, 0.0132), (0.72, 0.1047), (1.0, 0.5245)] {
            let made_up = peak * spotify_lift(volume);
            assert!((0.48..0.58).contains(&made_up), "{volume}: {made_up}");
        }
        assert!((spotifast_lift(1.0) - 1.0).abs() < 0.001 && spotify_lift(0.0) < 200.0);
        let answer: Value = serde_json::from_str(r#"{"devices":[{"volume":51,"is_self":false},{"volume":100,"is_self":true}]}"#).unwrap();
        assert_eq!(own_volume(&answer), Some(1.0));
    }

    #[test]
    fn who_plays_is_the_last_thing_spotifast_says() {
        let now = "paused\tcreeper\tLuther\tshelf\t104635\t160466\t52\ton\toff\thttps://i\tunknown\t";
        assert_eq!(device_of(&format!("{now}Spotifast")), Some(ITSELF));
        let all = r#"[{"active":true,"id":"a1","kind":"Computer","name":"Spotifast"},{"active":false,"id":"b2","kind":"Speaker","name":"Spotifast Soloist (0123abcd)"}]"#;
        assert_eq!(device_named(all, "Spotifast Soloist (0123abcd)").as_deref(), Some("b2"));
        assert_eq!(device_named(all, "Spotifast Soloist (ffff0000)"), None);
        assert_eq!((device_of(&format!("{now}Echo")), device_of(now), device_of("")), (Some("Echo"), None, None));
    }

    #[test]
    fn the_tools_answers_are_read_as_cards_and_songs() {
        let song = named(&json!({ "uri": "spotify:track:1", "name": "Song", "artists": ["One", "Two"], "image": "spotify:image:abc" })).unwrap();
        assert_eq!((song.by.as_str(), song.image.as_str()), ("One, Two", "https://i.scdn.co/image/abc"));
        assert_eq!(named(&json!({ "uri": "spotify:track:1", "name": "" })), None);
        assert_eq!(larger("https://i.scdn.co/image/ab67616d00004851aa"), "https://i.scdn.co/image/ab67616d00001e02aa");
        for (known, seconds) in [(json!({ "duration_ms": 1500 }), 1.5), (json!({ "metadata": [{ "key": "duration", "value": "5:34" }] }), 334.0), (json!({ "duration": "1:00:01" }), 3601.0)] {
            assert_eq!(length(&known), Some(seconds));
        }
        assert_eq!(length(&json!({ "metadata": [] })), None);
    }

    #[test]
    fn the_liked_songs_have_the_address_the_tool_takes() {
        assert_eq!(liked_of("ada_1").as_deref(), Some("spotify:user:ada_1:collection"));
        assert_eq!((liked_of(""), liked_of("a:b")), (None, None));
        assert_eq!(crate::browse::kind_of(&liked_of("ada").unwrap()), crate::browse::Kind::Liked);
    }

    /// Asks the Spotify app of this PC, open and signed in: run by hand.
    #[test]
    #[ignore]
    fn the_spotify_app_gives_all_the_liked_songs() {
        learn_listener();
        let of = listener().as_deref().and_then(liked_of).unwrap();
        let (mut rows, mut pages) = (Vec::new(), 0);
        listed(&of, &mut |mut page| {
            pages += 1;
            rows.append(&mut page);
        })
        .unwrap();
        let total = tool(&["playlist", "get", &of, "--limit", "1"]).unwrap()["track_count"].as_u64().unwrap() as usize;
        println!("{} of {total} in {pages} pages, {} with a cover, {} with a length", rows.len(), rows.iter().filter(|row| !row.image.is_empty()).count(), rows.iter().filter(|row| row.seconds > 0.0).count());
        assert!(rows.len() + 5 >= total.min(ROWS_MOST));
    }

    #[test]
    fn a_public_page_gives_its_songs_with_the_cover_of_the_whole() {
        let data = json!({ "props": { "pageProps": { "state": { "data": { "entity": { "type": "album", "coverArt": { "sources": [{ "url": "https://i/1" }] }, "trackList": [{ "uri": "spotify:track:9", "title": "T", "subtitle": "A", "duration": 2000 }] } } } } } });
        let rows = of_page(&format!("<html><script id=\"__NEXT_DATA__\" type=\"x\">{data}</script>")).unwrap();
        assert_eq!((rows.len(), rows[0].title.as_str(), rows[0].seconds, rows[0].image.as_str()), (1, "T", 2.0, "https://i/1"));
        assert_eq!(of_page("<html></html>"), None);
    }

    #[test]
    fn a_playlists_songs_each_ask_for_their_own_cover() {
        let song = |uri: &str| json!({ "uri": uri, "title": "T", "subtitle": "A", "duration": 2000 });
        let data = json!({ "props": { "pageProps": { "state": { "data": { "entity": { "type": "playlist", "coverArt": { "sources": [{ "url": "https://i/1" }] }, "trackList": [song("spotify:track:9"), song("spotify:episode:8")] } } } } } });
        let rows = of_page(&format!("<html><script id=\"__NEXT_DATA__\" type=\"x\">{data}</script>")).unwrap();
        assert_eq!((rows[0].image.as_str(), rows[0].thumb.as_str(), rows[1].image.as_str()), ("cover:spotify:track:9", "cover:spotify:track:9", "https://i/1"));
    }

    #[test]
    fn a_song_it_keeps_has_the_cover_it_keeps() {
        let song = |uri: &str, cover: &str| Entry { uri: uri.into(), image: cover.into(), thumb: cover.into(), ..Entry::default() };
        let mut rows = [song("spotify:track:1", "cover:1"), song("spotify:track:2", "cover:2"), song("spotify:track:3", "cover:3")];
        with_kept_covers(&mut rows, &[song("spotify:track:2", "https://i/2"), song("spotify:track:3", "")]);
        assert_eq!(rows.map(|row| row.thumb), ["cover:1", "https://i/2", "cover:3"]);
    }

    /// The playlists this PC's Spotifast keeps, only in part: run by hand.
    #[test]
    #[ignore]
    fn a_kept_playlist_gives_most_covers_without_asking() {
        let of = std::env::var("PLAYLIST").unwrap();
        let mut rows = public(&of).unwrap();
        let kept = kept_part(&of).unwrap();
        with_kept_covers(&mut rows, &kept.0);
        let there = rows.iter().filter(|row| row.thumb.starts_with("https://")).count();
        let mut covers: Vec<&str> = rows.iter().take(50).map(|row| row.thumb.as_str()).collect();
        covers.sort();
        covers.dedup();
        println!("{} rows, {} kept (enough: {}), {there} with a kept cover, {} different in the first 50", rows.len(), kept.0.len(), kept.1, covers.len());
        assert!(there >= 40 && covers.len() > 20);
    }

    /// Asks Spotify's public pages: run by hand.
    #[test]
    #[ignore]
    fn the_covers_of_a_real_playlist_differ_and_come_soon() {
        static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let rows = public("spotify:playlist:37i9dQZF1DXcBWIGoYBM5M").unwrap();
        let folder = std::env::temp_dir().join(format!("radio-covers-real-{}", std::process::id()));
        let covers = std::sync::Arc::new(crate::covers::Covers::new(folder.clone()));
        for _ in 0..4 {
            let covers = covers.clone();
            std::thread::spawn(move || covers.run(&STOP));
        }
        let start = Instant::now();
        let page = &rows[std::env::var("FROM").ok().and_then(|from| from.parse().ok()).unwrap_or(0)..][..8];
        let mut half = None;
        while page.iter().any(|row| covers.get(&row.thumb, 48).is_none()) && start.elapsed() < Duration::from_secs(20) {
            if page.iter().filter(|row| covers.get(&row.thumb, 48).is_some()).count() >= 5 {
                half.get_or_insert(start.elapsed().as_secs_f64());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("5 covers in {half:.1?} s, 8 in {:.1} s", start.elapsed().as_secs_f64());
        let mut seen: Vec<Vec<u8>> = page.iter().map(|row| covers.get(&row.thumb, 48).expect(&row.title).as_raw().clone()).collect();
        seen.sort();
        seen.dedup();
        STOP.store(true, Ordering::SeqCst);
        println!("{} different ones", seen.len());
        assert!(seen.len() >= 6);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn lately_played_is_the_playlist_where_it_is_known_and_the_album_otherwise_each_once() {
        let album = json!({ "name": "Album", "uri": "spotify:album:1", "images": [] });
        let play = |context: Value| json!({ "track": { "artists": [{ "name": "Band" }], "album": album }, "context": context });
        let plays = [play(json!({ "uri": "spotify:playlist:1" })), play(Value::Null), play(json!("spotify:playlist:1"))];
        let named = [Entry { title: "Mine".into(), uri: "spotify:playlist:1".into(), ..Entry::default() }];
        let titles = |albums| recent_of(&plays, &named, albums).into_iter().map(|row| (row.title, row.by)).collect::<Vec<_>>();
        assert_eq!(titles(false), [("Mine".to_string(), String::new()), ("Album".to_string(), "Band".to_string())]);
        assert_eq!(titles(true).len(), 1);
    }

    #[test]
    fn spotifasts_line_says_how_shuffle_and_repeat_stand() {
        let modes = modes_of("playing\tT\tA\tAl\t10\t20\t50\ttrue\ttrack\turl\tfalse\tpc").unwrap();
        assert!(modes.shuffle && modes.repeat == Repeat::One);
        assert_eq!(modes_of("playing\tT"), None);
    }
}

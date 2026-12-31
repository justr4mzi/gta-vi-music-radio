//! The covers of Apple Music's playlists. The app's window names the playlists and shows no picture of them
//! that could be read; what it does hand over is the cover of each song it plays. The first four different
//! ones of a playlist started here are kept as its cover, four in one, as Apple Music itself makes the
//! cover of a playlist that was given none. They are on this PC only.
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

const ENOUGH: usize = 4;
/// The cover on a playlist's own page in the app, before the playlist's address: better than the songs'.
const OWN: &str = "applecover:";

#[derive(Default)]
struct Pictures {
    file: Option<PathBuf>,
    of: Vec<(String, Vec<String>)>,
    playing: Option<String>,
    /// Asked for since the game began, whether they came or not.
    asked: Vec<String>,
    /// Come, and not yet handed to the covers.
    ready: Vec<(String, Vec<u8>)>,
}

static PICTURES: Mutex<Pictures> = Mutex::new(Pictures { file: None, of: Vec::new(), playing: None, asked: Vec::new(), ready: Vec::new() });

fn pictures() -> MutexGuard<'static, Pictures> {
    PICTURES.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reads what was kept in `file`, and keeps what comes there.
pub fn open(file: PathBuf) {
    let of = std::fs::read_to_string(&file).map(|text| read(&text)).unwrap_or_default();
    *pictures() = Pictures { file: Some(file), of, ..Pictures::default() };
}

fn read(text: &str) -> Vec<(String, Vec<String>)> {
    text.lines().filter_map(|line| line.split_once('\t')).map(|(uri, names)| (uri.to_string(), names.split(crate::demo::AND).filter(|name| !name.is_empty()).take(ENOUGH).map(str::to_string).collect())).collect()
}

/// `uri` was started: the covers that come now are of its songs.
pub fn started(uri: &str) {
    pictures().playing = Some(uri.to_string());
}

/// The cover of a song came, under `name`. True when it is part of a playlist's now, and has to be kept.
pub fn came(name: &str) -> bool {
    let mut pictures = pictures();
    let Some(playing) = pictures.playing.clone() else {
        return false;
    };
    let at = pictures.of.iter().position(|(uri, _)| *uri == playing).unwrap_or_else(|| {
        pictures.of.push((playing, Vec::new()));
        pictures.of.len() - 1
    });
    let names = &mut pictures.of[at].1;
    if names.len() >= ENOUGH || names.first().is_some_and(|first| first.starts_with(OWN)) || names.iter().any(|known| known == name) {
        return false;
    }
    names.push(name.to_string());
    pictures.write();
    true
}

impl Pictures {
    fn write(&self) {
        if let Some(file) = &self.file {
            let text: String = self.of.iter().map(|(uri, names)| format!("{uri}\t{}\n", names.join(&crate::demo::AND.to_string()))).collect();
            let _ = std::fs::write(file, text);
        }
    }
}

/// The first of `uris` whose own cover is not there and was not asked for yet: it is now.
pub fn next_without<'a>(uris: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut pictures = pictures();
    pictures.file.as_ref()?;
    let next = uris.filter(|uri| !pictures.asked.iter().any(|asked| asked == uri)).find(|uri| !pictures.of.iter().any(|(known, names)| known == uri && names.first().is_some_and(|first| first.starts_with(OWN))))?.to_string();
    pictures.asked.push(next.clone());
    Some(next)
}

/// It was put off, for something the listener picked: it is asked for again.
pub fn later(uri: &str) {
    pictures().asked.retain(|asked| asked != uri);
}

/// The own cover of the playlist `uri` came.
pub fn own_came(uri: &str, file: Vec<u8>) {
    pictures().ready.push((uri.to_string(), file));
}

/// The covers that came, under the names they are to be kept by. `kept` is told of afterwards.
pub fn take_ready() -> Option<(String, String, Vec<u8>)> {
    let (uri, file) = pictures().ready.pop()?;
    let name = format!("{OWN}{:016x}", uri.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)));
    Some((uri, name, file))
}

/// The cover is kept under `name`: the playlist is shown with it from now on.
pub fn kept(uri: &str, name: String) {
    let mut pictures = pictures();
    pictures.of.retain(|(known, _)| known != uri);
    pictures.of.push((uri.to_string(), vec![name]));
    pictures.write();
}

/// The playlists as they were read the last time, for the menu to show until the app has told them.
pub fn read_lists(file: &std::path::Path) -> Vec<(String, String)> {
    std::fs::read_to_string(file).unwrap_or_default().lines().filter_map(|line| line.split_once('\t')).map(|(uri, title)| (uri.to_string(), title.to_string())).collect()
}

pub fn write_lists(file: &std::path::Path, rows: &[(String, String)]) {
    let text: String = rows.iter().map(|(uri, title)| format!("{uri}\t{}\n", title.replace(['\t', '\r', '\n'], " "))).collect();
    if std::fs::read_to_string(file).ok().as_deref() != Some(text.as_str()) {
        let _ = std::fs::write(file, text);
    }
}

/// The cover of the playlist `uri`: four in one, or the first until there are four; empty before that.
pub fn of(uri: &str) -> String {
    let pictures = pictures();
    let Some((_, names)) = pictures.of.iter().find(|(known, _)| known == uri) else {
        return String::new();
    };
    if names.len() >= ENOUGH { names.join(&crate::demo::AND.to_string()) } else { names.first().cloned().unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_gets_the_covers_of_its_first_songs_and_keeps_them() {
        let file = std::env::temp_dir().join(format!("radio-pictures-{}", std::process::id()));
        open(file.clone());
        assert!(!came("a") && of("apple:playlist:1").is_empty());
        started("apple:playlist:1");
        assert!(came("a") && !came("a") && came("b"));
        assert_eq!(of("apple:playlist:1"), "a");
        assert!(came("c") && came("d") && !came("e"));
        assert_eq!(of("apple:playlist:1"), "a|b|c|d");
        open(file.clone());
        assert_eq!((of("apple:playlist:1").as_str(), of("apple:playlist:2").as_str()), ("a|b|c|d", ""));
        assert!(!came("f"));
        // The page's own cover takes the place of the songs', and is not asked for again.
        let both = || ["apple:playlist:1", "apple:playlist:2"].into_iter();
        assert_eq!(next_without(both()).as_deref(), Some("apple:playlist:1"));
        own_came("apple:playlist:1", vec![1]);
        let (uri, name, _) = take_ready().unwrap();
        kept(&uri, name.clone());
        assert_eq!(of("apple:playlist:1"), name);
        started("apple:playlist:1");
        assert!(!came("g"));
        assert_eq!(next_without(both()).as_deref(), Some("apple:playlist:2"));
        assert_eq!(next_without(both()), None);
        later("apple:playlist:2");
        assert_eq!(next_without(both()).as_deref(), Some("apple:playlist:2"));
        open(file.clone());
        assert_eq!(of("apple:playlist:1"), name);
        let rows = vec![("apple:playlist:1".to_string(), "Chill".to_string())];
        write_lists(&file, &rows);
        assert_eq!(read_lists(&file), rows);
        let _ = std::fs::remove_file(file);
    }
}

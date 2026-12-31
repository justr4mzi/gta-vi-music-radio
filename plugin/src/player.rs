//! Which music app on this PC is the station's: Spotifast or the Spotify app for the Spotify station, the
//! Apple Music app for the Apple Music one. Whether it is installed, how it is started in the background,
//! which of the PC's processes are its, and what the panel says while there is nothing to play yet.
//!
//! No account is connected here: the app is the listener's own and already signed in.

use std::path::PathBuf;
use std::process::Stdio;
use std::os::windows::process::CommandExt;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use crate::soloist::App;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Player {
    Spotify,
    Spotifast,
    Apple,
    Deezer,
}

const SPOTIFY_FAMILY: &str = "SpotifyAB.SpotifyMusic_zpdnekdrzrea0";
const APPLE_FAMILY: &str = "AppleInc.AppleMusicWin_nzyj5cx40ttqa";
const DEEZER_FAMILY: &str = "Deezer.62021768415AF_q7m17pa7q8kj0";
const NO_WINDOW: u32 = 0x0800_0000;
const OUT_OF_JOB: u32 = 0x0100_0000;
/// Minimized, and not brought to the front (`SW_SHOWMINNOACTIVE`).
const MINIMIZED: i32 = 7;

static CHOSEN: AtomicU8 = AtomicU8::new(0);
/// The app itself is driven: lists, picks and all, with no login of ours.
static DIRECT: AtomicBool = AtomicBool::new(false);
static MISSING: AtomicBool = AtomicBool::new(false);
/// Repeat one is on: what follows a picked song is then the app's own business.
pub static REPEATS_ONE: AtomicBool = AtomicBool::new(false);

pub fn current() -> Player {
    match CHOSEN.load(Ordering::Relaxed) {
        1 => Player::Spotifast,
        2 => Player::Apple,
        3 => Player::Deezer,
        _ => Player::Spotify,
    }
}

pub fn set(player: Player) {
    CHOSEN.store(match player { Player::Spotify => 0, Player::Spotifast => 1, Player::Apple => 2, Player::Deezer => 3 }, Ordering::SeqCst);
}

pub fn direct() -> bool {
    DIRECT.load(Ordering::Relaxed)
}

pub fn set_direct(on: bool) {
    DIRECT.store(on, Ordering::SeqCst);
}

/// The station's app is not installed.
pub fn missing() -> bool {
    MISSING.load(Ordering::Relaxed)
}

pub fn set_missing(missing: bool) {
    MISSING.store(missing, Ordering::SeqCst);
}

/// Chooses the app of the station: that of its service, or of the two for Spotify the one that is there,
/// Spotifast before the Spotify app. Looked at again while none is installed.
pub fn choose(service: Player) {
    let player = if matches!(service, Player::Apple | Player::Deezer) {
        service
    } else if installed(Player::Spotifast) && !(refused() && installed(Player::Spotify)) {
        Player::Spotifast
    } else {
        Player::Spotify
    };
    set(player);
    set_missing(!installed(player));
}

pub fn name() -> &'static str {
    match current() {
        Player::Spotify => "Spotify",
        Player::Spotifast => "Spotifast",
        Player::Apple => "Apple Music",
        Player::Deezer => "Deezer",
    }
}

/// The name of the service: what the listener's music is on, whichever app plays it.
pub fn service() -> &'static str {
    match current() {
        Player::Apple => "Apple Music",
        Player::Deezer => "Deezer",
        Player::Spotify | Player::Spotifast => "Spotify",
    }
}

pub fn is_apple() -> bool {
    current() == Player::Apple
}

pub fn is_deezer() -> bool {
    current() == Player::Deezer
}

/// Gives one of the Deezer app's own links to it, and waits until it is handed on: where the app is open,
/// what is started for a link only passes it on and ends.
pub fn open_link(link: &str) -> Result<(), String> {
    let Some(program) = program(Player::Deezer) else {
        if !installed(Player::Deezer) {
            return Err("it is not installed".into());
        }
        crate::desktop::shell_start(link, "", MINIMIZED)?;
        std::thread::sleep(HANDED_ON / 3);
        return Ok(());
    };
    let open = crate::apple_ui::is_there(crate::apple_ui::DEEZER);
    let spawn = |flags: u32| std::process::Command::new(&program).arg(link).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn();
    let Ok(mut child) = spawn(NO_WINDOW | OUT_OF_JOB) else {
        crate::desktop::shell_start(&program.display().to_string(), link, MINIMIZED)?;
        std::thread::sleep(HANDED_ON / 3);
        return Ok(());
    };
    let since = std::time::Instant::now();
    while open && since.elapsed() < HANDED_ON && matches!(child.try_wait(), Ok(None)) {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    Ok(())
}

const HANDED_ON: std::time::Duration = std::time::Duration::from_secs(5);

/// Starts `program` outside the game's job, so that it does not go when the game's starter does.
fn run(program: &std::path::Path, with: &str) -> Result<(), String> {
    let spawn = |flags: u32| {
        let mut command = std::process::Command::new(program);
        if !with.is_empty() {
            command.arg(with);
        }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn().is_ok()
    };
    if spawn(NO_WINDOW | OUT_OF_JOB) {
        return Ok(());
    }
    crate::desktop::shell_start(&program.display().to_string(), with, MINIMIZED)
}

fn under(variable: &str, path: &str) -> Option<PathBuf> {
    // An app's alias is a link that cannot be followed: it is only asked whether it is there.
    std::env::var_os(variable).map(|folder| PathBuf::from(folder).join(path)).filter(|path| path.symlink_metadata().is_ok())
}

/// The program that starts the app, where it is a plain file.
pub fn program(player: Player) -> Option<PathBuf> {
    match player {
        Player::Spotifast => under("LOCALAPPDATA", r"Programs\Spotifast\spotifast.exe"),
        Player::Spotify => under("LOCALAPPDATA", r"Microsoft\WindowsApps\Spotify.exe").or_else(|| under("APPDATA", r"Spotify\Spotify.exe")),
        Player::Deezer => under("LOCALAPPDATA", r"Programs\deezer-desktop\Deezer.exe"),
        Player::Apple => None,
    }
}

/// The Spotify app's own command line tool, which comes with it.
pub fn spotify_tool() -> Option<PathBuf> {
    under("LOCALAPPDATA", r"Microsoft\WindowsApps\spotify_cli.exe").or_else(|| under("APPDATA", r"Spotify\spotify_cli.exe"))
}

pub fn installed(player: Player) -> bool {
    match player {
        Player::Spotifast => program(player).is_some(),
        Player::Spotify => program(player).is_some() || has_package(SPOTIFY_FAMILY),
        Player::Apple => has_package(APPLE_FAMILY),
        Player::Deezer => program(player).is_some() || has_package(DEEZER_FAMILY),
    }
}

/// Whether Spotify refuses to let Spotifast play, by what it wrote of itself since it was last opened: it
/// is then there, says it plays, and gives no sound at all. Forgotten after an hour, to be tried again.
pub fn refused() -> bool {
    const FORGOTTEN: std::time::Duration = std::time::Duration::from_secs(3600);
    static KNOWN: std::sync::Mutex<(u64, bool)> = std::sync::Mutex::new((0, false));
    let Some(file) = under("LOCALAPPDATA", r"paolino\spotifast\data\spotifast.log") else {
        return false;
    };
    let Ok(about) = file.metadata() else {
        return false;
    };
    if about.modified().ok().and_then(|at| at.elapsed().ok()).is_some_and(|ago| ago > FORGOTTEN) {
        return false;
    }
    let mut known = KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    // Read again only when something was written.
    if known.0 != about.len() {
        *known = (about.len(), std::fs::read(&file).is_ok_and(|text| says_refused(&String::from_utf8_lossy(&text), soloist_on())));
    }
    known.1
}

/// A song was given up for want of its key; one refusal alone may pass. That is of the built-in player:
/// with Soloist, Spotify's own, it only counts that this one cannot run. That it was stopped is no failure.
fn says_refused(text: &str, soloist: bool) -> bool {
    text.lines().any(|line| if soloist { line.contains("Soloist failed:") && !line.contains("Soloist failed: Stopped") } else { line.contains("without its audio key") })
}

/// Whether Spotifast is set to play through Soloist.
pub fn soloist_on() -> bool {
    let Some(text) = under("APPDATA", r"paolino\spotifast\config\settings.json").and_then(|file| std::fs::read_to_string(file).ok()) else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(&text).is_ok_and(|settings| settings["soloist_enabled"] == true)
}

/// Whether an app of the Store is installed for this user.
fn has_package(family: &str) -> bool {
    let family: Vec<u16> = family.encode_utf16().chain([0]).collect();
    let (mut count, mut length) = (0u32, 0u32);
    unsafe { GetPackagesByPackageFamily(family.as_ptr(), &raw mut count, std::ptr::null_mut(), &raw mut length, std::ptr::null_mut()) };
    count > 0
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetPackagesByPackageFamily(family: *const u16, count: *mut u32, names: *mut *mut u16, length: *mut u32, buffer: *mut u16) -> i32;
}

/// Starts the app out of sight. It is asked for outside the game's job, so that it does not go when the
/// game's starter does.
pub fn start(player: Player) -> Result<(), String> {
    let store = |family: &str, name: &str| crate::desktop::shell_start(&format!(r"shell:AppsFolder\{family}!{name}"), "", MINIMIZED);
    let quiet = match player {
        Player::Apple => {
            crate::apple_ui::started();
            return store(APPLE_FAMILY, "App");
        }
        Player::Spotifast => "--start-hidden",
        Player::Spotify => "--minimized",
        Player::Deezer => "",
    };
    match player {
        Player::Spotify => crate::apple_ui::app_asked(crate::apple_ui::SPOTIFY),
        Player::Deezer => crate::apple_ui::app_asked(crate::apple_ui::DEEZER),
        _ => {}
    }
    let Some(program) = program(player) else {
        return match player {
            Player::Spotify => store(SPOTIFY_FAMILY, "Spotify"),
            Player::Deezer => store(DEEZER_FAMILY, "Deezer.Music"),
            _ => Err("it is not installed".into()),
        };
    };
    run(&program, quiet)
}

/// Opens the app's place in the Microsoft Store: only ever at the listener's own press.
pub fn open_store() {
    let _ = std::process::Command::new("explorer").arg(format!("ms-windows-store://search/?query={}", service().replace(' ', "%20"))).creation_flags(NO_WINDOW).spawn();
}

/// Whether a program that names itself `id` to Windows' media controls is the station's app.
pub fn owns(id: &str) -> bool {
    match current() {
        Player::Spotify => crate::desktop::is_spotify(id),
        Player::Spotifast => {
            let id = id.trim().to_ascii_lowercase();
            id == "spotifast" || id == "spotifast.exe" || id.ends_with("\\spotifast.exe")
        }
        Player::Deezer => {
            let id = id.trim().to_ascii_lowercase();
            id == "com.deezer.deezer-desktop" || id == "deezer.exe" || id.starts_with("deezer.62021768415af") || id.ends_with("\\deezer.exe")
        }
        Player::Apple => id.starts_with(APPLE_FAMILY) || id.trim().eq_ignore_ascii_case("AppleMusic.exe"),
    }
}

/// The app among the processes of the PC: the process whose sound (with that of those it started) is to
/// be taken, and every process of the app.
pub fn among(processes: &[(u32, u32, String)]) -> Option<(u32, Vec<u32>)> {
    let named = |name: &str| processes.iter().filter(|(_, _, program)| program.eq_ignore_ascii_case(name)).map(|(id, ..)| *id).collect::<Vec<_>>();
    match current() {
        Player::Spotify => crate::desktop::app_among(processes),
        Player::Spotifast | Player::Deezer => {
            let all = named(if current() == Player::Deezer { "Deezer.exe" } else { "spotifast.exe" });
            let first = processes.iter().find(|(id, parent, _)| all.contains(id) && !all.contains(parent)).map(|(id, ..)| *id)?;
            // The player it starts beside itself makes the sound in some of its set-ups.
            let mut ours = vec![first];
            let mut at = 0;
            while at < ours.len() {
                let parent = ours[at];
                ours.extend(processes.iter().filter(|(id, of, _)| *of == parent && *id != parent).map(|(id, ..)| *id).filter(|id| !ours.contains(id)).collect::<Vec<_>>());
                at += 1;
            }
            Some((first, ours))
        }
        Player::Apple => {
            let mut all = named("AppleMusic.exe");
            let window = *all.first()?;
            // Apple Music's sound comes out of its helper.
            let helpers = named("AMPLibraryAgent.exe");
            let root = helpers.first().copied().unwrap_or(window);
            all.extend(helpers);
            Some((root, all))
        }
    }
}

/// The name of the file the app's volume is noted in, and back: the guard, a program of its own, learns
/// from it which app it looks after.
pub fn note_name(player: Player) -> &'static str {
    match player {
        Player::Spotify => "spotify-app-volume.txt",
        Player::Spotifast => "spotifast-app-volume.txt",
        Player::Apple => "apple-app-volume.txt",
        Player::Deezer => "deezer-app-volume.txt",
    }
}

pub fn of_note(note: &std::path::Path) -> Option<Player> {
    let name = note.file_name()?.to_str()?;
    [Player::Spotify, Player::Spotifast, Player::Apple, Player::Deezer].into_iter().find(|player| note_name(*player) == name)
}

/// What the panel says while nothing plays: in a few words, and what happens next or what to do.
pub fn words(app: App) -> (String, String) {
    let name = name();
    match app {
        App::NotUsed => ("Nothing is playing".into(), "Pick something on the right".into()),
        _ if !direct() => match app {
            App::Closed => ("Spotify is not open".into(), "Open Spotify on this PC".into()),
            _ => ("Nothing is playing".into(), "Play something in the Spotify app".into()),
        },
        App::Closed if missing() => (format!("{name} is not installed"), format!("Just install {name}")),
        App::Closed => (format!("Opening {name}"), "It opens by itself".into()),
        App::Open => ("Nothing is playing".into(), "Pick something on the right".into()),
    }
}

/// The same for the middle of the panel, where there is more room.
pub fn page_words(app: App) -> (String, String) {
    let name = name();
    if !direct() {
        return match app {
            App::Closed => ("Open Spotify on this PC".into(), "The station plays what the Spotify app plays: start the app and pick something in it.".into()),
            _ => ("Play something in the Spotify app".into(), "The station plays what the Spotify app on this PC plays.".into()),
        };
    }
    match app {
        App::Closed if missing() => (format!("Install {name} to use this station"), format!("Get {name} from the Microsoft Store and sign in once. Nothing else to set up.")),
        App::Closed => (format!("Opening {name}..."), "It opens in the background. Your music shows here in a moment.".into()),
        _ => (format!("Loading your {name} library..."), format!("If nothing shows up, open {name} once and check that you are signed in.")),
    }
}

/// The radio menu's own line while there is no song.
pub fn line(app: App) -> String {
    match app {
        App::Closed if direct() && missing() => format!("Install {} on this PC", name()),
        App::Closed if direct() => format!("Opening {}", name()),
        App::Closed => "Open Spotify on this PC".into(),
        _ if direct() => "Pick something to play".into(),
        _ => "Play something in the Spotify app".into(),
    }
}

/// The two rows of the settings that are the account's in the other set-up: here the app, and that
/// nothing has to be connected.
pub fn rows(app: App, take: &str) -> [crate::setup::Row; 2] {
    let name = name();
    let (state, about, good) = match app {
        App::Open => ("Open".to_string(), format!("Your music plays from {name} on this PC, straight into the car radio."), true),
        _ if missing() => ("Not installed".to_string(), format!("Just install {name}. {take} opens it in the Microsoft Store."), false),
        _ => ("Opening".to_string(), format!("{name} opens by itself in the background. {take} opens it again."), false),
    };
    if is_deezer() {
        let account = match crate::deezer::profile() {
            Some(_) => crate::setup::Row { title: "Your library", state: "Connected".into(), about: "Your public playlists, albums and podcasts. Copy another profile's link to change it.".into(), good: true },
            None => crate::setup::Row { title: "Your library", state: "To connect".into(), about: format!("In Deezer: your profile, Share, Copy link. Then {take} here. No password."), good: false },
        };
        return [crate::setup::Row { title: "Music app", state, about, good }, account];
    }
    [
        crate::setup::Row { title: "Music app", state, about, good },
        crate::setup::Row { title: "Account", state: "Nothing to connect".into(), about: format!("The account you are signed in to in {name} is used."), good: true },
    ]
}

/// The row numbered `row` of those was taken. Gives what to tell the listener.
pub fn take(row: usize, app: App) -> String {
    if row > 0 && is_deezer() {
        return match crate::deezer::take_profile(&crate::clipboard::text().unwrap_or_default()) {
            Ok(said) | Err(said) => said,
        };
    }
    if row > 0 {
        return "Nothing to connect".into();
    }
    match app {
        App::Open => format!("{} is open", name()),
        _ if missing() => {
            open_store();
            format!("{} is shown in the Microsoft Store", service())
        }
        _ => {
            std::thread::spawn(|| start(current()));
            format!("Opening {}", name())
        }
    }
}

/// The choice is one for the whole program: the tests that change it take turns.
#[cfg(test)]
pub static TURNS: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, name: &str) -> (u32, u32, String) {
        (id, parent, name.to_string())
    }

    #[test]
    fn each_app_is_told_by_its_processes_and_its_name_at_the_media_controls() {
        let _turn = TURNS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let all = [process(10, 1, "spotifast.exe"), process(11, 10, "soloist.exe"), process(20, 1, "Spotify.exe"), process(30, 1, "AppleMusic.exe"), process(31, 2, "AMPLibraryAgent.exe")];
        set(Player::Spotifast);
        assert_eq!(among(&all), Some((10, vec![10, 11])));
        assert!(owns("spotifast.exe") && !owns("Spotify.exe"));
        set(Player::Apple);
        assert_eq!(among(&all), Some((31, vec![30, 31])));
        assert_eq!(among(&all[..4]), Some((30, vec![30])));
        // The helper alone is no open app.
        assert_eq!(among(&all[4..]), None);
        assert!(owns("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App") && !owns("spotifast"));
        set(Player::Spotify);
        assert_eq!(among(&all), Some((20, vec![20])));
        assert!(owns("Spotify.exe") && !owns("spotifast.exe"));
    }

    #[test]
    fn the_guard_learns_the_app_from_the_name_of_its_note() {
        for player in [Player::Spotify, Player::Spotifast, Player::Apple, Player::Deezer] {
            assert_eq!(of_note(&PathBuf::from(r"C:\x").join(note_name(player))), Some(player));
        }
        assert_eq!(of_note(std::path::Path::new(r"C:\x\other.txt")), None);
    }

    #[test]
    fn a_missing_app_is_said_to_be_missing_and_only_that() {
        let _turn = TURNS.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (set(Player::Apple), set_direct(true), set_missing(true));
        assert_eq!(words(App::Closed), ("Apple Music is not installed".into(), "Just install Apple Music".into()));
        assert_eq!(line(App::Closed), "Install Apple Music on this PC");
        assert!(!rows(App::Closed, "X")[0].good);
        set_missing(false);
        assert_eq!(line(App::Closed), "Opening Apple Music");
        (set(Player::Spotify), set_direct(false));
    }

    #[test]
    fn a_song_given_up_for_its_key_is_a_refusal_and_a_single_no_is_not() {
        assert!(says_refused("a\n[x ERROR player] Unable to play track <y> without its audio key\n", false));
        assert!(!says_refused("Unable to play track <y> without its audio key", true));
        assert!(!says_refused("[x WARN spotifast::soloist] Soloist failed: Stopped", true));
        assert!(says_refused("[x WARN spotifast::soloist] Soloist failed: The key was not accepted", true));
        assert!(!says_refused("[x WARN audio_key] Spotify refused an audio key, waiting 10s before asking for another", false));
    }
}

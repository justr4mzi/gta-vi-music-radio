//! What the plugin reads from the music app on this PC, without the game.
//!
//!   localcheck <spotify|spotifast|apple> lists      every list, how long it took, its first rows (reads only)
//!   localcheck spotify hide                        hides the app's window first, as after its start by the game
//!   localcheck apple hold                          the same, and leaves the window hidden a few seconds longer
//!   localcheck apple game                          the same behind a window of this program that has the foreground,
//!                                                   as the game has it, and how long the app took it
//!   localcheck <spotify|spotifast|apple> play [n]   HEARD on the speakers: plays the playlist numbered n, then
//!                                                   picks its second song and follows the list, then pauses
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use spotify_radio::library::Source;
use spotify_radio::player::{self, Player};
use spotify_radio::webapi::Entry;
use spotify_radio::local;

fn list(source: &Source, known: &[Entry]) -> Vec<Entry> {
    let started = Instant::now();
    let mut rows = Vec::new();
    let how = local::fetch(source, known, &mut |mut page| rows.append(&mut page));
    let covers = rows.iter().filter(|row: &&Entry| !row.image.is_empty()).count();
    let lengths = rows.iter().filter(|row| row.seconds > 0.0).count();
    println!("{source:?}: {} rows, {covers} covers, {lengths} lengths, {} ms{}", rows.len(), started.elapsed().as_millis(), how.err().map(|error| format!(" -- {error}")).unwrap_or_default());
    for row in rows.iter().take(3) {
        println!("    {} | {} | {}", row.title, row.by, row.uri);
    }
    rows
}

static DONE: AtomicBool = AtomicBool::new(false);

/// A window with the foreground, in the place of the game's; counts who has it.
fn a_game() -> std::thread::JoinHandle<[u32; 3]> {
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DispatchMessageW, GetForegroundWindow, MSG, PM_REMOVE, PeekMessageW, SetForegroundWindow, WINDOW_EX_STYLE, WS_OVERLAPPEDWINDOW, WS_VISIBLE};
    use windows::core::w;
    let made = std::thread::spawn(|| unsafe {
        let game = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!("Essai de la radio"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 200, 700, 400, None, None, None, None).expect("a window");
        let _ = SetForegroundWindow(game);
        let (mut seen, mut message) = ([0u32; 3], MSG::default());
        while !DONE.load(Ordering::SeqCst) {
            while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&raw const message);
            }
            let front = GetForegroundWindow();
            let at = if front == game { 0 } else if spotify_radio::apple_ui::is_the_apps(front) { 1 } else { 2 };
            seen[at] += 1;
            if at > 0 && seen[at] % 50 == 1 {
                println!("  in front: {}", spotify_radio::apple_ui::who_is_in_front());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        seen
    });
    std::thread::sleep(Duration::from_millis(700));
    made
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let player = match args.get(1).map(String::as_str) {
        Some("spotify") => Player::Spotify,
        Some("spotifast") => Player::Spotifast,
        Some("apple") => Player::Apple,
        Some("deezer") => Player::Deezer,
        _ => return eprintln!("usage: localcheck <spotify|spotifast|apple> <lists|play>"),
    };
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let watch = args.get(2).is_some_and(|word| word == "game").then(a_game);
    (player::set(player), player::set_direct(true));
    println!("{}: installed {}", player::name(), player::installed(player));
    if player == Player::Spotify && args.get(2).is_some_and(|word| word == "hide") {
        // As when the game starts the app: its window is hidden, the app stays open.
        spotify_radio::apple_ui::app_asked(spotify_radio::apple_ui::SPOTIFY);
        std::thread::sleep(Duration::from_secs(6));
    }
    if player == Player::Apple && args.get(2).is_some_and(|word| word == "photos") {
        // The window's hiding and its sidebar, tried on Windows' Photos: an app of the same make.
        let game = a_game();
        spotify_radio::apple_ui::started();
        println!("{}", spotify_radio::apple_ui::try_on("\\photos.exe"));
        let (since, mut seen, mut looks) = (Instant::now(), 0, 0);
        while since.elapsed() < Duration::from_secs(24) {
            (looks, seen) = (looks + 1, seen + u32::from(spotify_radio::apple_ui::is_seen()));
            std::thread::sleep(Duration::from_millis(5));
        }
        println!("seen in {seen} of {looks} looks");
        DONE.store(true, Ordering::SeqCst);
        println!("in front, every 10 ms (this window, the app, another): {:?}", game.join());
        spotify_radio::apple_ui::show_again(false);
        return;
    }
    if player == Player::Deezer
        && let Some(link) = args.get(3).filter(|_| args[2] == "link")
    {
        println!("profile: {:?}", spotify_radio::deezer::take_profile(link));
    }
    let playlists = list(&Source::Playlists, &[]);
    if args.get(2).is_some_and(|word| word == "play") {
        let at = args.get(3).and_then(|at| at.parse().ok()).unwrap_or(0);
        let Some(playlist) = playlists.get::<usize>(at) else {
            return println!("no such playlist");
        };
        if player == Player::Deezer {
            // As the library does it: one song of the list, and how long the app's window was to be seen.
            let mut songs = Vec::new();
            let _ = local::fetch(&Source::Tracks(playlist.uri.clone()), &[], &mut |mut page| songs.append(&mut page));
            let game = a_game();
            if args.get(4).is_some_and(|word| word == "started") {
                // As in the game: the radio started the app a moment before.
                println!("started: {:?}", player::start(player));
                std::thread::sleep(Duration::from_secs(2));
            }
            if args.get(4).is_some_and(|word| word == "whole") {
                // All of the playlist, as its card is taken; it is left playing.
                songs = vec![playlist.clone()];
            }
            for song in songs.iter().take(2) {
                println!("play {} | {}: {:?}", song.title, song.by, local::play(&song.uri, false));
                let (since, mut seen, mut looks, mut state) = (Instant::now(), 0, 0, None);
                while since.elapsed() < Duration::from_secs(17) {
                    if looks % 60 == 0 && state != Some(spotify_radio::deezer::plays()) {
                        state = Some(spotify_radio::deezer::plays());
                        println!("  {} ms: plays {:?} {:?}", since.elapsed().as_millis(), state.flatten(), spotify_radio::deezer::title());
                    }
                    looks += 1;
                    seen += u32::from(spotify_radio::apple_ui::in_view(spotify_radio::apple_ui::DEEZER));
                    std::thread::sleep(Duration::from_millis(3));
                }
                println!("the app's window was in view in {seen} of {looks} looks");
            }
            if songs.len() > 1 && spotify_radio::deezer::plays() == Some(true) {
                spotify_radio::apple_ui::deezer_play_button();
                std::thread::sleep(Duration::from_secs(1));
                println!("paused at the end: plays {:?}", spotify_radio::deezer::plays());
            }
            DONE.store(true, Ordering::SeqCst);
            println!("in front, every 10 ms (this window, Apple Music, another): {:?}", game.join());
            return;
        }
        println!("play: {:?}", local::play(&playlist.uri, false));
        std::thread::sleep(Duration::from_secs(4));
        println!("modes: {:?}", local::modes());
        return;
    }
    if player == Player::Apple && args.get(2).is_some_and(|word| word == "essai") {
        // For who has the app: its songs, then one of them for eight seconds, and a whole list for as long.
        let songs = playlists.first().map(|first| list(&Source::Tracks(first.uri.clone()), &[])).unwrap_or_default();
        for uri in songs.get(1).map(|song| song.uri.clone()).into_iter().chain(playlists.first().map(|first| first.uri.clone())) {
            let started = Instant::now();
            println!("play {}: {:?}, {} ms", if uri.contains(":song:") { "a song" } else { "a playlist" }, local::play(&uri, false), started.elapsed().as_millis());
            std::thread::sleep(Duration::from_secs(8));
        }
    }
    if player == Player::Apple {
        // The covers go beside this program; the window is given back at the end.
        for (at, row) in playlists.iter().take(4).enumerate() {
            let started = Instant::now();
            match local::own_cover(&row.uri, &|| false) {
                Ok(file) => println!("cover {at}: {} bytes, {} ms, kept: {}", file.len(), started.elapsed().as_millis(), std::fs::write(format!("apple-cover-{at}.png"), &file).is_ok()),
                Err(error) => println!("cover {at}: {error}, {} ms", started.elapsed().as_millis()),
            }
        }
        if args.get(2).is_some_and(|word| word == "hold" || word == "game") {
            (0..60).for_each(|_| (std::thread::sleep(Duration::from_millis(100)), spotify_radio::apple_ui::look_after()).1);
        }
        if let Some(watch) = watch {
            DONE.store(true, Ordering::SeqCst);
            println!("in front, every 10 ms (this window, Apple Music, another): {:?}", watch.join());
        }
        spotify_radio::apple_ui::show_again(false);
        return;
    }
    let albums = list(&Source::Albums, &playlists);
    let shows = list(&Source::Shows, &[]);
    list(&Source::Recent, &playlists);
    list(&Source::Made, &[]);
    if let Some(liked) = local::liked_songs() {
        println!("liked songs: there");
        list(&Source::Tracks(liked), &[]);
    }
    for of in playlists.iter().take(2).chain(albums.first()) {
        list(&Source::Tracks(of.uri.clone()), &[]);
    }
    if let Some(show) = shows.first() {
        list(&Source::Episodes(show.uri.clone()), &[]);
    }
    let started = Instant::now();
    match local::search("daft punk", &[(Source::Playlists, playlists)]) {
        Ok(found) => println!("search: {:?} hits, {} ms, first {:?}", found.kinds.each_ref().map(Vec::len), started.elapsed().as_millis(), found.kinds[0].first().map(|hit| (&hit.entry.title, &hit.entry.by, &hit.entry.image))),
        Err(error) => println!("search: {error}"),
    }
}

//! Pictures of the panel as the game would draw it, without the game, for each music app:
//!
//!   radioshot <spotify|spotifast|apple> <covers folder> <backdrop.png> <out folder>
//!
//! Spotify and Spotifast show the listener's own library as the plugin reads it; Apple Music, where the app
//! is not here to be read, made-up playlist names. What "plays" is made out: nothing is played.
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use spotify_radio::browse::{Browser, HOME, Key, PLAYLISTS, SEARCH, SETTINGS};
use spotify_radio::covers::Covers;
use spotify_radio::library::{Library, Source};
use spotify_radio::paint::Canvas;
use spotify_radio::player::{self, Player};
use spotify_radio::prefs::Prefs;
use spotify_radio::remote::View;
use spotify_radio::screen::{self, HEIGHT, Hints, Look, Screen, WIDTH, preview};
use spotify_radio::soloist::{App, Now};
use spotify_radio::webapi::Entry;

static STOP: AtomicBool = AtomicBool::new(false);
const MADE_UP: [&str; 11] = ["Ma bibliothèque", "Vice City Nights", "Rap FR", "Road trip", "Summer 2026", "Chill", "Années 80", "Workout", "Late night drive", "Favoris", "R&B"];

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let app = match args.get(1).map(String::as_str) {
        Some("spotify") if args.len() == 5 => Player::Spotify,
        Some("spotifast") if args.len() == 5 => Player::Spotifast,
        Some("apple") if args.len() == 5 => Player::Apple,
        Some("deezer") if args.len() == 5 => Player::Deezer,
        _ => return eprintln!("usage: radioshot <spotify|spotifast|apple> <covers folder> <backdrop.png> <out folder>"),
    };
    (player::set(app), player::set_direct(true));
    spotify_radio::lang::set(true);
    let apple = app == Player::Apple;
    let library = Arc::new(if apple {
        let rows = MADE_UP.iter().map(|name| Entry { title: (*name).into(), uri: format!("apple:playlist:{name}"), ..Entry::default() }).collect();
        let mut lists = vec![(Source::Playlists, rows), (Source::Recent, Vec::new())];
        lists.extend(MADE_UP.iter().map(|name| (Source::Tracks(format!("apple:playlist:{name}")), Vec::new())));
        // As after some listening: the covers of the first songs of most of them, two never played.
        let songs: Vec<String> = spotify_radio::demo::lists().into_iter().filter(|(source, _)| matches!(source, Source::Tracks(_))).flat_map(|(_, rows)| rows).map(|row| row.image).collect();
        let mut songs: Vec<String> = songs.into_iter().filter(|image| image.starts_with("https://")).collect();
        songs.dedup();
        let count = songs.len().max(1);
        for (at, name) in MADE_UP.iter().enumerate().filter(|(at, _)| ![5, 9].contains(at)) {
            spotify_radio::pictures::started(&format!("apple:playlist:{name}"));
            for song in 0..if at % 3 == 1 { 1 } else { 12 } {
                spotify_radio::pictures::came(&songs[(at * 11 + song * 5) % count]);
            }
        }
        Library::with(&lists)
    } else {
        Library::new(Path::new("no login"), |text| println!("{text}"))
    });
    let covers = Arc::new(Covers::new(args[2].clone().into()));
    for _ in 0..4 {
        let covers = covers.clone();
        std::thread::spawn(move || covers.run(&STOP));
    }
    if !apple {
        let library = library.clone();
        std::thread::spawn(move || library.run(&STOP));
    }
    let backdrop = image::open(&args[3]).expect("the backdrop").resize_exact(WIDTH as u32 * 2, HEIGHT as u32 * 2, image::imageops::FilterType::Triangle).to_rgba8();
    // As the game draws its menus: twice as fine as the panel is laid out.
    let mut under = Canvas { width: WIDTH as u32 * 2, height: HEIGHT as u32 * 2, pixels: backdrop.into_raw(), fine: 2 };
    let out = Path::new(&args[4]);
    std::fs::create_dir_all(out).expect("the out folder");
    let mut screen = Screen::new(covers.clone()).expect("a font");
    screen.stay = spotify_radio::stay::Foot::Open { pad: true };
    let prefs = Prefs::first(true, 3.0);
    let pad = Hints::pad();
    let covers_now = covers.clone();
    let mut shoot = |under: &Canvas, name: &str, browser: &Browser, now: &Now, next: &[Entry]| {
        screen.player = Arc::new(View { version: next.len() as u32 + 1, queue: next.to_vec(), queue_known: true, devices_known: true, modes: Some(spotify_radio::modes::Modes { shuffle: false, repeat: Default::default(), can_shuffle: true, can_repeat: true }), ..View::default() });
        let lines = screen::lines(&player::rows(now.app, "X"), &prefs);
        let (started, mut quiet, mut seen) = (Instant::now(), Instant::now(), (u32::MAX, u32::MAX));
        // Until the lists and covers asked for have come.
        while quiet.elapsed() < Duration::from_millis(1800) && started.elapsed() < Duration::from_secs(20) {
            screen.panel(browser, &library, now, &pad, &lines, Look::of(&prefs));
            let state = (library.version(), covers_now.version());
            if state != seen || !covers_now.idle() {
                (seen, quiet) = (state, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        let sprites = screen.panel(browser, &library, now, &pad, &lines, Look::of(&prefs));
        // How long a painting takes, on the game's own thread.
        let started = Instant::now();
        for _ in 0..5 {
            screen.version_forgotten();
            screen.panel(browser, &library, now, &pad, &lines, Look::of(&prefs));
        }
        println!("painted in {:.1} ms", started.elapsed().as_secs_f64() * 200.0);
        let frame = preview(under, &screen.layers, &sprites);
        image::RgbaImage::from_raw(frame.width, frame.height, frame.pixels).map(image::DynamicImage::ImageRgba8).expect("a frame").resize_exact(WIDTH as u32, HEIGHT as u32, image::imageops::FilterType::Triangle).to_rgb8().save(out.join(format!("{name}.png"))).expect("saving");
        println!("{name}");
    };
    let settings = 2 + spotify_radio::prefs::ROWS;
    let nothing = |app: App| Now { app, paused: true, ..Now::default() };
    let until = Instant::now() + Duration::from_secs(30);
    while !apple && !library.get(&Source::Playlists).done && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    // What plays is the first song of the first playlist that has some.
    let mut songs: Vec<Entry> = Vec::new();
    for playlist in library.get(&Source::Playlists).rows.iter().take(4) {
        let of = Source::Tracks(playlist.uri.clone());
        let until = Instant::now() + Duration::from_secs(15);
        while !apple && !library.get(&of).done && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        songs = library.get(&of).rows.clone();
        if !songs.is_empty() {
            break;
        }
    }
    let playing = match songs.first() {
        Some(song) => Now { uri: song.uri.clone(), title: song.title.clone(), by: song.by.clone(), seconds: 47.0, length: song.seconds.max(150.0), cover: song.image.clone(), app: App::Open, ready: true, ..Now::default() },
        None => Now { app: App::Open, ..spotify_radio::demo::first() },
    };
    // The backdrop is a picture of the game with another song on its wheel: the station's own sign and what
    // plays are laid over it.
    for y in 400..592usize {
        for x in 1680..2160usize {
            let (to, from) = ((y * WIDTH as usize * 2 + x) * 4, (y * WIDTH as usize * 2 + x + 520) * 4);
            under.pixels.copy_within(from..from + 4, to);
        }
    }
    if let Some(fonts) = spotify_radio::paint::Fonts::load() {
        use spotify_radio::paint::Face;
        for (text, size, base) in [(player::name().to_uppercase(), 27.0, 229.0), (playing.title.to_uppercase(), 21.0, 261.0), (playing.by.to_uppercase(), 21.0, 288.0)] {
            under.text_mid(&fonts, Face::Bold, size, 960.0, base, [240, 240, 240, 255], &text);
        }
    }
    under.round([906, 36, 108, 108], 0.0, [18, 18, 18, 255]);
    let sign: &[u8] = if apple { include_bytes!("../../assets/apple.png") } else { include_bytes!("../../assets/stream.png") };
    let sign = image::load_from_memory(sign).expect("the sign").resize_exact(216, 216, image::imageops::FilterType::Triangle).to_rgba8();
    under.image(&sign, 906, 36, 0.0);
    let next: Vec<Entry> = if apple { Vec::new() } else { songs.iter().skip(1).take(8).cloned().collect() };
    let mut home = Browser::on(HOME, settings);
    home.rest(&library);
    home.press(Key::Next, &library);
    shoot(&under, "1-home", &home, &playing, &next);
    let mut grid = Browser::on(PLAYLISTS, settings);
    for _ in 0..3 {
        grid.on_now = false;
        grid.press(Key::Next, &library);
    }
    shoot(&under, "2-playlists", &grid, &playing, &next);
    let mut opened = Browser::on(PLAYLISTS, settings);
    (opened.on_now, _) = (false, opened.press(Key::Next, &library));
    opened.go_to(usize::from(library.liked_songs().is_some()));
    opened.on_now = false;
    opened.press(Key::Take, &library);
    if !apple {
        for _ in 0..4 {
            opened.press(Key::Next, &library);
        }
    }
    shoot(&under, "3-opened", &opened, &playing, &next);
    let mut search = Browser::on(SEARCH, settings);
    search.press(Key::Next, &library);
    shoot(&under, "4-search", &search, &playing, &next);
    let mut set = Browser::on(SETTINGS, settings);
    set.press(Key::Next, &library);
    shoot(&under, "5-settings", &set, &playing, &next);
    player::set_missing(true);
    let home = Browser::on(HOME, settings);
    shoot(&under, "6-not-installed", &home, &nothing(App::Closed), &[]);
    STOP.store(true, Ordering::SeqCst);
}

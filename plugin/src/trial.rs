//! Only with the feature `trial`: the pad is a script's, played to the game through VISE (`MUSIC_RADIO_SCRIPT`), so that the mod
//! and the game see the same presses where nobody holds a pad. Lines: `<seconds>s press|down|up <button> [ms]`, `<seconds>s stick l|r x y`.

use std::ffi::c_void;
use std::sync::OnceLock;

use crate::vicehook::PadState;

const NAMES: [(&str, u16); 14] = [("UP", 1), ("DOWN", 2), ("LEFT", 4), ("RIGHT", 8), ("MENU", 0x10), ("VIEW", 0x20), ("LEFT_STICK", 0x40), ("RIGHT_STICK", 0x80), ("LEFT_SHOULDER", 0x100), ("RIGHT_SHOULDER", 0x200), ("A", 0x1000), ("B", 0x2000), ("X", 0x4000), ("Y", 0x8000)];

enum Step {
    Button(u16, bool),
    Stick(usize, [i16; 2]),
}

pub fn pad() -> Option<PadState> {
    static STEPS: OnceLock<Vec<(f64, Step)>> = OnceLock::new();
    let steps = STEPS.get_or_init(|| std::env::var("MUSIC_RADIO_SCRIPT").ok().and_then(|path| std::fs::read_to_string(path).ok()).map(|text| read(&text)).unwrap_or_default());
    if steps.is_empty() {
        return None;
    }
    let now = since_start();
    let mut pad = PadState::default();
    for (_, step) in steps.iter().take_while(|(at, _)| *at <= now) {
        match step {
            Step::Button(bit, true) => pad.buttons |= bit,
            Step::Button(bit, false) => pad.buttons &= !bit,
            Step::Stick(at, way) => pad.sticks[at * 2..at * 2 + 2].copy_from_slice(way),
        }
    }
    Some(pad)
}

fn read(text: &str) -> Vec<(f64, Step)> {
    let mut steps = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(at) = words.first().and_then(|word| word.strip_suffix('s')).and_then(|word| word.parse::<f64>().ok()) else { continue };
        let bit = words.get(2).and_then(|name| NAMES.iter().find(|(known, _)| known.eq_ignore_ascii_case(name))).map(|(_, bit)| *bit);
        match (words.get(1).copied(), bit) {
            (Some("down"), Some(bit)) => steps.push((at, Step::Button(bit, true))),
            (Some("up"), Some(bit)) => steps.push((at, Step::Button(bit, false))),
            (Some("press"), Some(bit)) => {
                let held = words.get(3).and_then(|ms| ms.parse::<f64>().ok()).unwrap_or(150.0) / 1000.0;
                steps.push((at, Step::Button(bit, true)));
                steps.push((at + held, Step::Button(bit, false)));
            }
            (Some("stick"), _) if words.len() == 5 => {
                let way = [words[3], words[4]].map(|way| (way.parse::<f64>().unwrap_or(0.0) * 32767.0) as i16);
                steps.push((at, Step::Stick(usize::from(words[2] == "r"), way)));
            }
            _ => {}
        }
    }
    steps.sort_by(|a, b| a.0.total_cmp(&b.0));
    steps
}

fn since_start() -> f64 {
    let mut times = [0u64; 4];
    let mut now = 0u64;
    let at = times.as_mut_ptr();
    // SAFETY: four FILETIMEs of 8 bytes each, and one more.
    unsafe {
        GetProcessTimes(GetCurrentProcess(), at, at.add(1), at.add(2), at.add(3));
        GetSystemTimeAsFileTime(&mut now);
    }
    now.saturating_sub(times[0]) as f64 / 1e7
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn GetProcessTimes(process: *mut c_void, made: *mut u64, gone: *mut u64, kernel: *mut u64, user: *mut u64) -> i32;
    fn GetSystemTimeAsFileTime(now: *mut u64);
}

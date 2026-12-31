//! The program that runs the game, where it lets the pad be read and held back at the one place all pads
//! come together (`series_pad_read`, `series_pad_hold`: exports of its own). Without them ViceHook holds
//! back an XInput pad only: a PlayStation pad, or one that comes through Steam, still reached the game
//! with every press meant for the panel. With a runner that has no such exports VISE does it (`proxy.rs`).

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::vicehook::PadState;

type Read = unsafe extern "C" fn(*mut PadState) -> u32;
type Hold = unsafe extern "C" fn(u32, u32);

/// The D-pad, A and B, as XInput's bits.
pub const PANEL: u32 = 0x300F;
/// Every button, the triggers and the sticks.
pub const ALL: u32 = 0x0007_FFFF;
/// Held for this long at a time, asked anew in every frame: long enough for a slow frame, and over by
/// itself soon after the last asking.
const FOR_MS: u32 = 400;

/// The right stick: the game's radio menu goes from station to station with it.
pub const STATIONS: u32 = 0x0004_0000;
/// The button of the game's radio menu: the D-pad's Left.
const MENU: u32 = 0x0004;

/// The game's menu is kept open right now.
static OPEN: AtomicBool = AtomicBool::new(false);
static PRESS: OnceLock<Option<Hold>> = OnceLock::new();
static LINK: OnceLock<Option<(Read, Hold)>> = OnceLock::new();

/// One of the runner's exports. The runner is the program itself, or, where the game was made into a program of its own, the library beside it.
unsafe fn export(name: &std::ffi::CStr) -> Option<*mut c_void> {
    let beside = ["hustler_game.dll\0", "tequila_native.dll\0"].map(|name| name.encode_utf16().collect::<Vec<u16>>());
    std::iter::once(std::ptr::null()).chain(beside.iter().map(|name| name.as_ptr())).find_map(|module| unsafe {
        let module = GetModuleHandleW(module);
        let at = if module.is_null() { std::ptr::null_mut() } else { GetProcAddress(module, name.as_ptr()) };
        (!at.is_null()).then_some(at)
    })
}

fn link() -> Option<(Read, Hold)> {
    *LINK.get_or_init(|| unsafe {
        // For trying it: as with a runner that has none of them.
        if std::env::var_os("MUSIC_RADIO_PLAIN").is_some() {
            return None;
        }
        let (read, hold) = (export(c"series_pad_read")?, export(c"series_pad_hold")?);
        Some((std::mem::transmute::<*mut c_void, Read>(read), std::mem::transmute::<*mut c_void, Hold>(hold)))
    })
}

/// The runner has the two exports.
pub fn is_there() -> bool {
    link().is_some()
}

/// The pad as the runner has it, all pads together, whatever is held back from the game. None without a
/// pad, or with a runner that does not say.
pub fn pad() -> Option<PadState> {
    let (read, _) = link()?;
    let mut state = PadState::default();
    (unsafe { read(&mut state) } != 0).then_some(state)
}

fn presser() -> Option<Hold> {
    *PRESS.get_or_init(|| unsafe {
        link()?;
        export(c"series_pad_press").map(|at| std::mem::transmute::<*mut c_void, Hold>(at))
    })
}

/// The runner, or VISE, can show the game its menu's button as pressed: the game's row of stations stays.
pub fn keeps_the_menu() -> bool {
    presser().is_some() || by_vise()
}

/// VISE does it, as the runner has no calls for the pad.
fn by_vise() -> bool {
    link().is_none() && crate::proxy::is_there()
}

pub fn menu_is_kept() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// The game sees its radio menu's button held for a moment more (asked anew in every frame), or let go.
pub fn keep_menu(open: bool) {
    if let Some(press) = presser() {
        OPEN.store(open, Ordering::Relaxed);
        unsafe { press(MENU, if open { FOR_MS } else { 0 }) };
    } else if by_vise() {
        OPEN.store(open, Ordering::Relaxed);
        crate::proxy::press_menu(open);
    }
}

/// Keeps `buttons` (XInput's bits, `ALL` with the sticks and triggers) from the game for a moment, and
/// after that until each is let go. False: the runner cannot.
pub fn hold(buttons: u32) -> bool {
    let Some((_, hold)) = link() else {
        return crate::proxy::hold(buttons);
    };
    unsafe { hold(buttons, FOR_MS) };
    true
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

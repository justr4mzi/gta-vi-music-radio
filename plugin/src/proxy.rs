//! The pad as VISE hands it to the game (its `xinput1_4.dll` beside the game): a button of ours can be added to the
//! listener's, and theirs kept from the game. So the game's radio menu stays open with every program that runs the
//! game and reads its pads there. Used where the program itself has no such calls (`runner.rs`).

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::vicehook::{self, PadState};

type SetPad = unsafe extern "C" fn(*const PadState, i32);
type SetMode = unsafe extern "C" fn(u32) -> i32;

/// The pad of ours and the listener's at once.
const BOTH: u32 = 1;
/// The game's radio menu: the D-pad's Left.
const MENU: u16 = 0x0004;
/// What ViceHook takes to hold back: every button but Start, the triggers, the left stick.
const BUTTONS: u32 = 0xF3EF;
const TRIGGERS: u32 = 0x0003_0000;
const LEFT_STICK: u32 = 0x0004_0000;
const RIGHT_STICK: u32 = 0x0008_0000;

static OPEN: AtomicBool = AtomicBool::new(false);
/// Held back a moment ago: until the listener lets go of them they stay so.
static LINGER: AtomicU32 = AtomicU32::new(0);
static LINK: OnceLock<Option<SetPad>> = OnceLock::new();

fn link() -> Option<SetPad> {
    *LINK.get_or_init(|| {
        let name: Vec<u16> = "xinput1_4.dll\0".encode_utf16().collect();
        // SAFETY: the two calls are VISE's, with these types since the version that has the second of them.
        let set = unsafe {
            // The one in the program's folder: Windows' own library of that name may be loaded too.
            let module = beside(&name).map_or(std::ptr::null_mut(), |path| GetModuleHandleW(path.as_ptr()));
            if module.is_null() || !vicehook::can_hold_pad() {
                None
            } else {
                let (set, mode) = (GetProcAddress(module, c"vise_xinput_set_virtual_pad".as_ptr()), GetProcAddress(module, c"vise_xinput_set_virtual_pad_mode".as_ptr()));
                (!set.is_null() && !mode.is_null() && std::mem::transmute::<*mut c_void, SetMode>(mode)(BOTH) != 0).then(|| std::mem::transmute::<*mut c_void, SetPad>(set))
            }
        };
        vicehook::log(if set.is_some() { "pad: VISE can keep the game's radio menu open" } else { "pad: this VISE cannot keep the game's radio menu open: the panel stays without the row of stations" });
        set
    })
}

/// The library beside the program.
fn beside(name: &[u16]) -> Option<Vec<u16>> {
    let folder = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let mut path: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(folder.as_os_str()).collect();
    path.push(u16::from(b'\\'));
    path.extend_from_slice(name);
    Some(path)
}

pub fn is_there() -> bool {
    link().is_some()
}

/// The game sees its menu's button held, until it is let go here.
pub fn press_menu(open: bool) {
    if OPEN.swap(open, Ordering::Relaxed) != open {
        show();
    }
}

/// Gives VISE the pad of ours as it is now.
fn show() {
    let Some(set) = link() else {
        return;
    };
    let mut pad = PadState::default();
    #[cfg(feature = "trial")]
    if let Some(played) = crate::trial::pad() {
        pad = played;
    }
    let open = OPEN.load(Ordering::Relaxed);
    pad.buttons |= if open { MENU } else { 0 };
    // SAFETY: XInput's pad, 12 bytes; it is copied.
    unsafe { set(&pad, i32::from(open || cfg!(feature = "trial"))) };
}

/// Only for a run nobody plays: the script's pad reaches the game the way a real one does.
#[cfg(feature = "trial")]
pub fn play() {
    std::thread::spawn(|| {
        loop {
            show();
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    });
}

/// Keeps `buttons` (as `runner::hold` has them) from the game in this frame, and after that until each is let go.
pub fn hold(buttons: u32) -> bool {
    if link().is_none() {
        return false;
    }
    let mut mask = buttons & BUTTONS;
    if buttons & TRIGGERS != 0 {
        mask |= buttons & TRIGGERS | LEFT_STICK;
    }
    if buttons & crate::runner::STATIONS != 0 {
        mask |= RIGHT_STICK;
    }
    if OPEN.load(Ordering::Relaxed) {
        mask &= !u32::from(MENU);
    }
    LINGER.fetch_or(mask & BUTTONS, Ordering::Relaxed);
    vicehook::hold_pad(mask)
}

/// Each frame: what was held back and is still down (`down`, the listener's own buttons) stays held back.
pub fn frame(down: Option<u16>) {
    let left = LINGER.load(Ordering::Relaxed) & u32::from(down.unwrap_or(0));
    LINGER.store(left, Ordering::Relaxed);
    let left = if OPEN.load(Ordering::Relaxed) { left & !u32::from(MENU) } else { left };
    if left != 0 {
        vicehook::hold_pad(left);
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
}

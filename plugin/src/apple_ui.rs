//! Drives the Apple Music window through UI Automation: the playlists of its sidebar, and the Play and
//! Shuffle buttons of a playlist's page. The app has no other way in that needs no paid Apple key.
//!
//! The way of doing it (what the sidebar's items and the buttons are called, and how the game keeps the
//! foreground meanwhile) is that of Dow's Apple Music radio (`music_ui.cpp`), MIT licence. What the songs of
//! a playlist's page look like, and that a song is played from its menu, was learnt from ahmetberber's
//! windows-apple-music-remote, the list the sidebar scrolls in from goofery2735's apple-music-remote (MIT both).
//! Call from one thread that has COM started (multithreaded).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, CloseHandle, FILETIME, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{CUIAutomation, ExpandCollapseState_Collapsed, IUIAutomation, IUIAutomationElement, IUIAutomationExpandCollapsePattern, IUIAutomationInvokePattern, IUIAutomationScrollItemPattern, IUIAutomationScrollPattern, IUIAutomationSelectionItemPattern, TreeScope_Children, TreeScope_Descendants, UIA_AutomationIdPropertyId, UIA_ButtonControlTypeId, UIA_ComboBoxControlTypeId, UIA_ControlTypePropertyId, UIA_ExpandCollapsePatternId, UIA_ImageControlTypeId, UIA_InvokePatternId, UIA_IsExpandCollapsePatternAvailablePropertyId, UIA_ListControlTypeId, UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_ProcessIdPropertyId, UIA_ScrollItemPatternId, UIA_ScrollPatternId, UIA_SelectionItemPatternId, UIA_TextControlTypeId, UIA_TreeItemControlTypeId};
use windows::Win32::UI::Input::KeyboardAndMouse::{KEYEVENTF_KEYUP, keybd_event};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{ITaskbarList, TaskbarList};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, HWND_BOTTOM, IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostMessageW, WM_COMMAND, LSFW_LOCK, LSFW_UNLOCK, LWA_ALPHA, LockSetForegroundWindow, SPI_GETWORKAREA, SW_HIDE, SW_SHOWMINNOACTIVE, SW_SHOWNA, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetForegroundWindow, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};
use windows::core::{BOOL, BSTR, PWSTR};

const PROGRAM: &str = "\\applemusic.exe";
pub const SPOTIFY: &str = "\\spotify.exe";
pub const DEEZER: &str = "\\deezer.exe";
/// What the automation id of a playlist in the sidebar has in it.
const PLAYLIST: &str = "IKIND:ePlaylist";
const TRIES: u32 = 40;
const EVERY: Duration = Duration::from_millis(100);
/// How long the sidebar may take to show its playlists, once the window is open.
const SIDEBAR_FOR: Duration = Duration::from_secs(5);
/// A window narrower than this folds its sidebar away: in the app's own units, 96 to the inch.
const WIDE: i32 = 1600;
const TALL: i32 = 860;
/// How wide the sidebar is where it is folded to a column of icons, at most.
const ICONS: i32 = 100;
/// The sidebar's heading the playlists are under, the buttons that open the sidebar in full (the app's own,
/// then the one apps of its make have), and what the sidebar scrolls in.
const HEADING: &str = "Sidebar_Header_Playlists";
const OPENERS: [&str; 2] = ["Hamburger_Button", "TogglePaneButton"];
const SIDEBAR: &str = "MenuItemsScrollViewer";
/// What the ids of the lists of what plays next begin with: they are beside a playlist's songs.
const UP_NEXT: &str = "PlayQueueListView";
/// How long a playlist's songs may take to show, and the most of them that are read.
const SONGS_FOR: Duration = Duration::from_secs(8);
const SONGS_MOST: usize = 2000;
/// How long the game may be without the foreground for a song's menu: it shuts when the app loses it.
const MENU_FOR: Duration = Duration::from_millis(1500);
/// How long the app is watched after its start, for the window it may put in front of the game.
const START_FOR: Duration = Duration::from_secs(20);
/// A playlist's cover as it is kept, and the least and most it measures in the app's window.
const COVER: u32 = 320;
const COVER_LEAST: i32 = 120;
const COVER_MOST: i32 = 900;
const COVER_TRIES: u32 = 30;

/// The app's main window: the largest of those it has.
fn window() -> Option<HWND> {
    let program = *STANDS_IN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    window_of(program)
}

/// The program that is taken for Apple Music: another one of its make, where the app itself is not there
/// to try this on.
static STANDS_IN: Mutex<&'static str> = Mutex::new(PROGRAM);

pub fn try_on(program: &'static str) -> String {
    *STANDS_IN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = program;
    let _keep = KeepFocus::new();
    let Ok(app) = App::open() else {
        return "no window".into();
    };
    let sides = || {
        let whole = unsafe { app.root.CurrentBoundingRectangle() }.unwrap_or_default();
        let dpi = unsafe { GetDpiForWindow(app.window) } as i32;
        let places: Vec<RECT> = app.all(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)).unwrap_or_default().iter().filter_map(|item| unsafe { item.CurrentBoundingRectangle() }.ok()).collect();
        format!("{}x{} at {dpi}, {} items, folded {}", whole.right - whole.left, whole.bottom - whole.top, places.len(), is_folded(&places, whole, dpi))
    };
    std::thread::sleep(EVERY * 15);
    let before = sides();
    let pressed = app.by_id("TogglePaneButton").is_some_and(|button| unsafe { button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|press| press.Invoke()).is_ok() });
    std::thread::sleep(EVERY * 8);
    let folded = sides();
    let opened = app.open_sidebar();
    std::thread::sleep(EVERY * 8);
    format!("{before}; the button pressed {pressed}: {folded}; opened again {opened}: {}", sides())
}

/// Whether the window can be seen at all: open, and not wholly transparent.
pub fn is_seen() -> bool {
    window().is_some_and(|app| !is_hidden(app) && !unsafe { IsIconic(app) }.as_bool())
}

/// The largest window of the program whose path ends with `program`, minimized or shown.
fn window_of(program: &'static str) -> Option<HWND> {
    struct Look(Option<HWND>, i64, &'static str);
    unsafe extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let found = unsafe { &mut *(found.0 as *mut Look) };
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&raw mut pid));
            // The game's own window is never asked for its title: that would wait for the game.
            if pid == std::process::id() || (!IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool()) || GetWindowTextLengthW(window) == 0 {
                return BOOL(1);
            }
            if program_of(pid).to_ascii_lowercase().ends_with(found.2) {
                let mut area = RECT::default();
                let _ = GetWindowRect(window, &raw mut area);
                let size = i64::from(area.right - area.left) * i64::from(area.bottom - area.top);
                if size > found.1 {
                    (found.0, found.1) = (Some(window), size);
                }
            }
        }
        BOOL(1)
    }
    let mut found = Look(None, -1, program);
    unsafe {
        let _ = EnumWindows(Some(look), LPARAM(&raw mut found as isize));
    }
    found.0
}

/// A window of `program` is open on the screen.
pub fn in_view(program: &'static str) -> bool {
    window_of(program).is_some_and(|app| unsafe { IsWindowVisible(app) }.as_bool())
}

pub fn is_the_apps(front: HWND) -> bool {
    window() == Some(front)
}

fn program_of(pid: u32) -> String {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let (mut path, mut length) = ([0u16; 512], 512u32);
        let read = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length).is_ok();
        let _ = CloseHandle(process);
        if read { String::from_utf16_lossy(&path[..length as usize]) } else { String::new() }
    }
}

const NO_KEY: u8 = 0xE8;

/// Gives the foreground back to `window`, which the app took it from.
fn give_front(window: HWND) {
    unsafe {
        // Only the program that had the last key may choose the window in front: a key that no keyboard has
        // and that does nothing, let go of, makes that the game.
        keybd_event(NO_KEY, 0, KEYEVENTF_KEYUP, 0);
        let now = GetForegroundWindow();
        let (mine, theirs) = (GetCurrentThreadId(), GetWindowThreadProcessId(now, None));
        let attached = theirs != 0 && theirs != mine && AttachThreadInput(mine, theirs, true).as_bool();
        let _ = SetForegroundWindow(window);
        if attached {
            let _ = AttachThreadInput(mine, theirs, false);
        }
    }
}

/// The window is ours to hide: this program started the app, or it was minimized already.
static HIDDEN: Mutex<Option<isize>> = Mutex::new(None);

fn hidden() -> std::sync::MutexGuard<'static, Option<isize>> {
    HIDDEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn is_hidden(app: HWND) -> bool {
    unsafe { GetWindowLongPtrW(app, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 }
}

/// Says whether Alt+Tab and the taskbar have the window, and whether it can be seen and clicked at all.
fn listed(app: HWND, listed: bool) {
    unsafe {
        let style = GetWindowLongPtrW(app, GWL_EXSTYLE) as u32;
        let style = if listed { style & !(WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) | WS_EX_APPWINDOW.0 } else { style & !WS_EX_APPWINDOW.0 | WS_EX_TOOLWINDOW.0 | WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0 };
        if listed {
            let _ = SetLayeredWindowAttributes(app, COLORREF(0), 255, LWA_ALPHA);
        }
        SetWindowLongPtrW(app, GWL_EXSTYLE, style as isize);
        if !listed {
            let _ = SetLayeredWindowAttributes(app, COLORREF(0), 0, LWA_ALPHA);
        }
    }
}

/// The main monitor without its taskbar.
fn work_area() -> RECT {
    let mut area = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut area).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    area
}

/// Opens the app's window so that nobody sees it: wholly transparent, letting every click through, behind
/// all others, and neither in Alt+Tab nor in the taskbar. It is open on the monitor all the same: a
/// minimized one shows nothing that could be read, and one beyond the monitors is not drawn any more.
fn hide(app: HWND) {
    unsafe {
        let _ = SetWindowPos(app, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        listed(app, false);
        if IsIconic(app).as_bool() || IsZoomed(app).as_bool() {
            let _ = ShowWindow(app, SW_SHOWNOACTIVATE);
        }
        let area = work_area();
        let (w, h) = wanted(app, area);
        let _ = SetWindowPos(app, Some(HWND_BOTTOM), area.left, area.top, w, h, SWP_NOACTIVATE | SWP_FRAMECHANGED);
        *hidden() = Some(app.0 as isize);
    }
}

/// The size the window needs to show its sidebar in full, on a monitor of any scale.
fn wanted(app: HWND, area: RECT) -> (i32, i32) {
    let dpi = (unsafe { GetDpiForWindow(app) } as i32).max(96);
    ((WIDE * dpi / 96).min(area.right - area.left), (TALL * dpi / 96).min(area.bottom - area.top))
}

/// The window is out of sight before it is worked, however it was before; unless the listener opened it.
fn open_behind(app: HWND) {
    if !BY_LISTENER.load(Ordering::Relaxed) && (!is_hidden(app) || unsafe { IsIconic(app) }.as_bool()) {
        hide(app);
    }
}

/// Takes the window's button off the taskbar, or gives it back. A window that was open once keeps it
/// whatever its style becomes.
fn on_the_taskbar(app: HWND, there: bool) {
    unsafe {
        if let Ok(bar) = CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            && bar.HrInit().is_ok()
        {
            let _ = if there { bar.AddTab(app) } else { bar.DeleteTab(app) };
        }
    }
}

/// The listener opened the app themselves: it stays in view until they are back in the game.
static BY_LISTENER: AtomicBool = AtomicBool::new(false);
/// The game is over, and the window is the listener's again.
static OVER: AtomicBool = AtomicBool::new(false);
static WATCHED: AtomicBool = AtomicBool::new(false);
/// How often the taskbar is told again that the window has no button there.
const TELL_EVERY: Duration = Duration::from_secs(2);

/// Keeps the window out of sight for as long as the game runs, whoever opened it and whenever.
fn watch() {
    if WATCHED.swap(true, Ordering::SeqCst) {
        return;
    }
    let front = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let since = Instant::now();
        let (mut before, mut game) = (HWND(front as *mut _), HWND(front as *mut _));
        let (mut app, mut looked, mut told): (Option<HWND>, Option<Instant>, Option<Instant>) = (None, None, None);
        while !OVER.load(Ordering::Relaxed) {
            let starting = since.elapsed() < START_FOR;
            std::thread::sleep(if starting { EVERY / 5 } else { EVERY });
            if app.is_none_or(|app| !unsafe { IsWindow(Some(app)) }.as_bool()) || looked.is_none_or(|at| at.elapsed() > TELL_EVERY) {
                (app, looked) = (window(), Some(Instant::now()));
            }
            let front = unsafe { GetForegroundWindow() };
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(front, Some(&raw mut pid)) };
            if pid == std::process::id() {
                game = front;
                BY_LISTENER.store(false, Ordering::Relaxed);
            }
            let Some(app) = app else {
                before = front;
                continue;
            };
            if front == app && !BY_LISTENER.load(Ordering::Relaxed) && !MENU.load(Ordering::Relaxed) {
                if !starting && before != app && opens_apps(before) {
                    BY_LISTENER.store(true, Ordering::Relaxed);
                    show_window(app, true);
                } else if !game.is_invalid() && game != app {
                    give_front(game);
                    std::thread::sleep(EVERY / 5);
                    // Windows may refuse that: a window that is put away hands the foreground on by itself.
                    if unsafe { GetForegroundWindow() } == app {
                        unsafe {
                            let _ = ShowWindow(app, SW_HIDE);
                        }
                        for _ in 0..25 {
                            give_front(game);
                            std::thread::sleep(EVERY / 5);
                            if unsafe { GetForegroundWindow() } == game {
                                break;
                            }
                        }
                        unsafe {
                            let _ = ShowWindow(app, SW_SHOWNA);
                            let _ = SetWindowPos(app, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                        told = None;
                    }
                }
            }
            if front != app {
                before = front;
            }
            if BY_LISTENER.load(Ordering::Relaxed) || OVER.load(Ordering::Relaxed) {
                continue;
            }
            if !is_hidden(app) || unsafe { IsIconic(app) }.as_bool() {
                hide(app);
                told = None;
            }
            if told.is_none_or(|at| at.elapsed() > TELL_EVERY) {
                on_the_taskbar(app, false);
                told = Some(Instant::now());
            }
        }
    });
}

/// Whether `front` is of Windows' own menus, from which the listener opens an app.
fn opens_apps(front: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(front, Some(&raw mut pid)) };
    let program = program_of(pid).to_ascii_lowercase();
    ["\\explorer.exe", "\\searchhost.exe", "\\searchapp.exe", "\\startmenuexperiencehost.exe", "\\shellexperiencehost.exe"].iter().any(|end| program.ends_with(end))
}

/// Gives a hidden window back to the listener: on the screen, in Alt+Tab and in the taskbar again;
/// minimized, unless the listener is just opening it. Also for the guard, once the game is gone.
pub fn show_again(open: bool) {
    OVER.store(true, Ordering::Relaxed);
    if let Some(app) = window().filter(|app| is_hidden(*app)) {
        show_window(app, open);
    }
}

fn show_window(app: HWND, open: bool) {
    on_the_taskbar(app, true);
    unsafe {
        listed(app, true);
        let area = work_area();
        let (w, h) = wanted(app, area);
        let _ = SetWindowPos(app, None, area.left + (area.right - area.left - w) / 2, area.top + (area.bottom - area.top - h) / 2, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_FRAMECHANGED);
        if !open {
            let _ = ShowWindow(app, SW_SHOWMINNOACTIVE);
        }
    }
    *hidden() = None;
}

/// The app is being started: its window goes out of sight as soon as it comes up, and the game keeps
/// the foreground.
pub fn started() {
    watch();
}

/// Until when the windows of the Spotify or the Deezer app are kept off the screen, and whether a thread is
/// at it.
static ASKED: Mutex<(Option<Instant>, bool)> = Mutex::new((None, false));
const ASKED_FOR: Duration = Duration::from_secs(6);

/// The Spotify or the Deezer app (`program`) is started or told what to play, and shows its window whatever
/// it is asked: that is hidden as it comes up. The app plays on without it, and shows it again by itself
/// when the listener opens it.
pub fn app_asked(program: &'static str) {
    let long = if is_there(program) { ASKED_FOR } else { START_FOR };
    let mut asked = ASKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    asked.0 = asked.0.max(Some(Instant::now() + long));
    if std::mem::replace(&mut asked.1, true) {
        return;
    }
    drop(asked);
    let game = unsafe { GetForegroundWindow() }.0 as isize;
    std::thread::spawn(move || {
        let game = HWND(game as *mut _);
        loop {
            std::thread::sleep(EVERY / 10);
            {
                let mut asked = ASKED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                if asked.0.is_none_or(|until| until <= Instant::now()) {
                    *asked = (None, false);
                    return;
                }
            }
            let Some(app) = window_of(program) else {
                continue;
            };
            let front = unsafe { GetForegroundWindow() } == app;
            unsafe {
                let _ = ShowWindow(app, SW_HIDE);
            }
            if front && !game.is_invalid() && game != app {
                give_front(game);
            }
        }
    });
}

/// The window of `program` that was hidden by `app_asked`.
fn any_window_of(program: &'static str) -> Option<HWND> {
    struct Look(Option<HWND>, &'static str);
    unsafe extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let found = unsafe { &mut *(found.0 as *mut Look) };
        let mut class = [0u16; 64];
        let long = unsafe { GetClassNameW(window, &mut class) } as usize;
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut pid)) };
        if pid == std::process::id() || String::from_utf16_lossy(&class[..long]) != "Chrome_WidgetWin_1" || unsafe { GetWindowTextLengthW(window) } == 0 {
            return BOOL(1);
        }
        if program_of(pid).to_ascii_lowercase().ends_with(found.1) {
            found.0 = Some(window);
        }
        BOOL(found.0.is_none().into())
    }
    let mut found = Look(None, program);
    unsafe {
        let _ = EnumWindows(Some(look), LPARAM(&raw mut found as isize));
    }
    found.0
}

/// Presses the button Play of the Deezer app's thumbnail in the taskbar, as Windows does for a click on it: the
/// app takes it with its window hidden, and nothing of the game's goes to it. It pauses what already plays.
pub fn deezer_play_button() -> bool {
    /// The app's three buttons count from 40001: the previous song, play or pause, the next.
    const PLAY: usize = 40002;
    const CLICKED: usize = 0x1800;
    any_window_of(DEEZER).is_some_and(|app| unsafe { PostMessageW(Some(app), WM_COMMAND, WPARAM(CLICKED << 16 | PLAY), LPARAM(0)) }.is_ok())
}

/// So long the Deezer app runs already.
pub fn deezer_runs_for() -> Option<Duration> {
    let app = any_window_of(DEEZER)?;
    let mut pid = 0;
    let mut times = [FILETIME::default(); 4];
    let [made, ended, kernel, user] = &mut times;
    unsafe {
        GetWindowThreadProcessId(app, Some(&raw mut pid));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = GetProcessTimes(process, made, ended, kernel, user);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    let ticks = |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    /// From 1601, where Windows counts from, to 1970, in tenths of a microsecond.
    const TO_UNIX: u64 = 116_444_736_000_000_000;
    let began = std::time::UNIX_EPOCH + Duration::from_micros(ticks(times[0]).checked_sub(TO_UNIX)? / 10);
    began.elapsed().ok()
}

/// The program whose window is in front: for trying things out.
pub fn who_is_in_front() -> String {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut pid)) };
    program_of(pid).rsplit('\\').next().unwrap_or_default().to_string()
}

/// The app `program` runs and has its window, hidden or not.
pub fn is_there(program: &'static str) -> bool {
    window_of(program).is_some() || any_window_of(program).is_some()
}

/// Gives the Deezer app's window back, minimized: for the guard, once the game is gone.
pub fn deezer_again() {
    if let Some(app) = any_window_of(DEEZER).filter(|app| !unsafe { IsWindowVisible(*app) }.as_bool()) {
        unsafe {
            let _ = ShowWindow(app, SW_SHOWMINNOACTIVE);
        }
    }
}

/// Looked at now and then by the thread that reads the lists: the window stays out of sight.
pub fn look_after() {
    watch();
}

/// A song's menu is open: the foreground is not taken back until something of it was picked.
static MENU: AtomicBool = AtomicBool::new(false);

struct MenuOpen;

impl MenuOpen {
    fn new() -> MenuOpen {
        MENU.store(true, Ordering::SeqCst);
        MenuOpen
    }
}

impl Drop for MenuOpen {
    fn drop(&mut self) {
        MENU.store(false, Ordering::SeqCst);
    }
}

/// Keeps the game in front while the app's window is worked: no other program may take the foreground
/// meanwhile, and afterwards the game has it. A minimized window is open out of sight from then on.
struct KeepFocus {
    game: HWND,
    app: Option<HWND>,
    locked: bool,
    /// Watches the foreground meanwhile: an app that is worked may ask for it at every step.
    over: Arc<AtomicBool>,
}

impl KeepFocus {
    fn new() -> KeepFocus {
        unsafe {
            let (app, game) = (window(), GetForegroundWindow());
            let keep = KeepFocus { game, app, locked: LockSetForegroundWindow(LSFW_LOCK).is_ok(), over: Arc::default() };
            if let Some(app) = app {
                open_behind(app);
                if !game.is_invalid() && game != app && is_hidden(app) {
                    let (over, game, app) = (keep.over.clone(), game.0 as isize, app.0 as isize);
                    std::thread::spawn(move || {
                        while !over.load(Ordering::Relaxed) {
                            if !MENU.load(Ordering::Relaxed) && GetForegroundWindow().0 as isize == app {
                                give_front(HWND(game as *mut _));
                            }
                            std::thread::sleep(Duration::from_millis(2));
                        }
                    });
                }
            }
            keep
        }
    }
}

impl Drop for KeepFocus {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        unsafe {
            if self.locked {
                let _ = LockSetForegroundWindow(LSFW_UNLOCK);
            }
            let now = GetForegroundWindow();
            // Only what the app took is taken back: the listener may have switched to something else.
            if self.game.is_invalid() || now == self.game || Some(now) != self.app || !IsWindow(Some(self.game)).as_bool() {
                return;
            }
            give_front(self.game);
        }
    }
}

struct App {
    window: HWND,
    automation: IUIAutomation,
    root: IUIAutomationElement,
}

fn told(error: windows::core::Error) -> String {
    error.message()
}

impl App {
    fn open() -> Result<App, String> {
        let window = window().ok_or("Apple Music has no window yet")?;
        unsafe {
            let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(told)?;
            let root = automation.ElementFromHandle(window).map_err(told)?;
            Ok(App { window, automation, root })
        }
    }

    fn by_id(&self, id: &str) -> Option<IUIAutomationElement> {
        unsafe {
            let named = self.automation.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from(BSTR::from(id))).ok()?;
            self.root.FindFirst(TreeScope_Descendants, &named).ok()
        }
    }

    /// The elements whose `property` is `value`.
    fn all(&self, property: windows::Win32::UI::Accessibility::UIA_PROPERTY_ID, value: &VARIANT) -> Result<Vec<IUIAutomationElement>, String> {
        unsafe {
            let wanted = self.automation.CreatePropertyCondition(property, value).map_err(told)?;
            let found = self.root.FindAll(TreeScope_Descendants, &wanted).map_err(told)?;
            Ok((0..found.Length().unwrap_or(0)).filter_map(|at| found.GetElement(at).ok()).collect())
        }
    }

    /// The playlists the sidebar shows: the name and the automation id of each, folders left out.
    fn shown(&self) -> Result<Vec<(String, String)>, String> {
        let items = self.all(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0))?;
        Ok(items.iter().map(names).filter(|(name, id)| id.contains(PLAYLIST) && !name.is_empty()).collect())
    }

    /// Unfolds what is folded of the sidebar's playlists. False when nothing was.
    fn unfold(&self) -> bool {
        let folding = self.all(UIA_IsExpandCollapsePatternAvailablePropertyId, &VARIANT::from(true)).unwrap_or_default();
        let folded: Vec<_> = folding
            .iter()
            .filter_map(|item| unsafe {
                let kind = item.CurrentControlType().ok()?;
                let fold: IUIAutomationExpandCollapsePattern = item.GetCurrentPatternAs(UIA_ExpandCollapsePatternId).ok()?;
                let closed = fold.CurrentExpandCollapseState().ok()? == ExpandCollapseState_Collapsed;
                // Those open menus over the window, they fold nothing of it.
                (closed && kind != UIA_MenuItemControlTypeId && kind != UIA_ComboBoxControlTypeId).then(|| {
                    let (name, id) = names(item);
                    let playlists = about_playlists(&name) || about_playlists(&id);
                    (fold, playlists, kind == UIA_ListItemControlTypeId || kind == UIA_TreeItemControlTypeId)
                })
            })
            .collect();
        let sure = folded.iter().any(|(_, playlists, _)| *playlists);
        let mut any = false;
        for (fold, playlists, item) in &folded {
            // The heading may be called something else in another language: then every item is unfolded.
            if *playlists || (!sure && *item) {
                any |= unsafe { fold.Expand() }.is_ok();
            }
        }
        any
    }

    /// Opens the sidebar in full where the app shows it as a column of icons, or not at all: what is
    /// unfolded there opens beside it and is gone again. False when it is open.
    fn open_sidebar(&self) -> bool {
        let whole = unsafe { self.root.CurrentBoundingRectangle() }.unwrap_or_default();
        let dpi = (unsafe { GetDpiForWindow(self.window) } as i32).max(96);
        let places: Vec<RECT> = self.all(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)).unwrap_or_default().iter().filter_map(|item| unsafe { item.CurrentBoundingRectangle() }.ok()).collect();
        let heading = self.by_id(HEADING).and_then(|heading| unsafe { heading.CurrentBoundingRectangle() }.ok()).map_or(0, |area| area.right - area.left);
        let folded = if heading > 0 { heading <= ICONS * dpi / 96 } else { is_folded(&places, whole, dpi) };
        folded && OPENERS.iter().filter_map(|id| self.by_id(id)).any(|button| press(&button))
    }

    /// The playlists of the sidebar from its top to its end: those far down are there only once it is scrolled
    /// to them. Stops at the one `until` names.
    fn scrolled(&self, until: Option<&str>) -> Result<Vec<(String, String)>, String> {
        let mut found = self.shown()?;
        let there = |found: &[(String, String)]| until.is_some_and(|until| found.iter().any(|(_, id)| id == until));
        let Some(scroll) = self.by_id(SIDEBAR).and_then(|pane| scroll_of(&pane)) else {
            return Ok(found);
        };
        let mut at = 0.0;
        let step = (unsafe { scroll.CurrentVerticalViewSize() }.unwrap_or(100.0) * 0.7).max(4.0);
        while !there(&found) && at < 100.0 {
            at = f64::min(at + step, 100.0);
            if unsafe { scroll.SetScrollPercent(-1.0, at) }.is_err() {
                break;
            }
            std::thread::sleep(EVERY * 2);
            for row in self.shown()? {
                if !found.iter().any(|(_, id)| *id == row.1) {
                    found.push(row);
                }
            }
        }
        if until.is_none() {
            let _ = unsafe { scroll.SetScrollPercent(-1.0, 0.0) };
        }
        Ok(found)
    }

    /// The page of the playlist `name` is the one that shows.
    fn page_is(&self, name: &str) -> bool {
        self.by_id("PageHeaderTitle").is_some_and(|title| names(&title).0.trim() == name.trim()) || self.songs_of(name).is_some()
    }

    /// The list of the songs on the page of the playlist `name`: its first row is the page's head, named so.
    fn songs_of(&self, name: &str) -> Option<IUIAutomationElement> {
        self.all(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListControlTypeId.0)).ok()?.into_iter().find(|list| {
            !names(list).1.starts_with(UP_NEXT) && unsafe { self.automation.CreateTrueCondition().and_then(|any| list.FindFirst(TreeScope_Children, &any)) }.is_ok_and(|head| !name.trim().is_empty() && names(&head).0.trim().starts_with(name.trim()))
        })
    }

    /// The elements of `kind` within `scope` of `of`.
    fn within(&self, of: &IUIAutomationElement, scope: windows::Win32::UI::Accessibility::TreeScope, kind: i32) -> Vec<IUIAutomationElement> {
        unsafe {
            let Ok(found) = self.automation.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(kind)).and_then(|wanted| of.FindAll(scope, &wanted)) else {
                return Vec::new();
            };
            (0..found.Length().unwrap_or(0)).filter_map(|at| found.GetElement(at).ok()).collect()
        }
    }

    /// The songs of `list` that are there at the place it is scrolled to.
    fn songs_there(&self, list: &IUIAutomationElement, playlist: &str) -> Vec<Song> {
        let texts = |row: &IUIAutomationElement| self.within(row, TreeScope_Descendants, UIA_TextControlTypeId.0).iter().map(|text| names(text).0).collect::<Vec<_>>();
        self.within(list, TreeScope_Children, UIA_ListItemControlTypeId.0).iter().filter_map(|row| song_of(&names(row).0, &texts(row), playlist)).collect()
    }

    /// Opens the page of the playlist `id` and waits for its songs. Gives the playlist's name and the list.
    fn songs_page(&self, id: &str) -> Result<(String, IUIAutomationElement, IUIAutomationSelectionItemPattern), String> {
        let item = self.playlist(id)?;
        let name = names(&item).0;
        let select: IUIAutomationSelectionItemPattern = unsafe { item.GetCurrentPatternAs(UIA_SelectionItemPatternId) }.map_err(told)?;
        let there = unsafe { select.CurrentIsSelected() }.is_ok_and(|selected| selected.as_bool()) && self.songs_of(&name).is_some();
        if !there {
            unsafe { select.Select() }.map_err(told)?;
            // The page before may have a name that begins the same.
            std::thread::sleep(EVERY * 3);
        }
        let since = Instant::now();
        loop {
            if let Some(list) = self.songs_of(&name).filter(|list| !self.songs_there(list, &name).is_empty()) {
                return Ok((name, list, select));
            }
            if since.elapsed() > SONGS_FOR {
                self.describe();
                return Err("the playlist's songs did not show".into());
            }
            std::thread::sleep(EVERY);
        }
    }

    /// The menu's entry that plays the song `title`; the menu may be a window of its own.
    fn play_entry(&self, title: &str) -> Option<IUIAutomationElement> {
        let mut roots = vec![self.root.clone()];
        unsafe {
            if let (Ok(desktop), Ok(pid)) = (self.automation.GetRootElement(), self.root.CurrentProcessId())
                && let Ok(ours) = self.automation.CreatePropertyCondition(UIA_ProcessIdPropertyId, &VARIANT::from(pid))
                && let Ok(found) = desktop.FindAll(TreeScope_Children, &ours)
            {
                roots.extend((0..found.Length().unwrap_or(0)).filter_map(|at| found.GetElement(at).ok()));
            }
        }
        roots.iter().find_map(|root| self.within(root, TreeScope_Descendants, UIA_MenuItemControlTypeId.0).into_iter().find(|entry| plays(&names(entry).0, title)))
    }

    /// The sidebar's playlists, unfolded and waited for.
    fn playlists(&self) -> Result<Vec<(String, String)>, String> {
        let since = Instant::now();
        let (mut unfolds, mut opened) = (0, 0);
        loop {
            let found = self.shown()?;
            if found.is_empty() && opened < 3 && self.open_sidebar() {
                opened += 1;
                std::thread::sleep(EVERY * 6);
                continue;
            }
            let more = unfolds < 6 && self.unfold();
            unfolds += u32::from(more);
            if !found.is_empty() && !more {
                return self.scrolled(None);
            }
            if since.elapsed() > SIDEBAR_FOR {
                if found.is_empty() {
                    self.describe();
                    return Err("Apple Music shows no playlists yet".into());
                }
                return Ok(found);
            }
            std::thread::sleep(EVERY * 3);
        }
    }

    /// The playlist `id` in the sidebar, unfolding it where it is folded away.
    fn playlist(&self, id: &str) -> Result<IUIAutomationElement, String> {
        if let Some(item) = self.by_id(id) {
            return Ok(item);
        }
        self.playlists()?;
        if self.by_id(id).is_none() {
            self.scrolled(Some(id))?;
        }
        self.by_id(id).ok_or_else(|| "the playlist is not in Apple Music's sidebar".into())
    }

    /// Says in the log how the window is built, where it is not as expected: kinds and ids, no names.
    fn describe(&self) {
        let whole = unsafe { self.root.CurrentBoundingRectangle() }.unwrap_or_default();
        let mut said = format!(" {}x{} at {}", whole.right - whole.left, whole.bottom - whole.top, unsafe { GetDpiForWindow(self.window) });
        if let Some(heading) = self.by_id(HEADING) {
            let area = unsafe { heading.CurrentBoundingRectangle() }.unwrap_or_default();
            let state = unsafe { heading.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(UIA_ExpandCollapsePatternId).and_then(|fold| fold.CurrentExpandCollapseState()) }.map(|state| state.0);
            said += &format!(", the playlists' heading {} wide, unfolded {state:?}", area.right - area.left);
        }
        said += &format!(", buttons to open it {:?}", OPENERS.map(|id| self.by_id(id).is_some()));
        for list in self.all(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListControlTypeId.0)).unwrap_or_default() {
            said += &format!(", a list {:?} of {}", without_numbers(&names(&list).1), self.within(&list, TreeScope_Children, UIA_ListItemControlTypeId.0).len());
        }
        for kind in [UIA_ListItemControlTypeId, UIA_TreeItemControlTypeId, UIA_ImageControlTypeId] {
            let items = self.all(UIA_ControlTypePropertyId, &VARIANT::from(kind.0)).unwrap_or_default();
            said += &format!(" [{} of kind {}:", items.len(), kind.0);
            for item in items.iter().take(25) {
                let class = unsafe { item.CurrentClassName() }.map(|class| class.to_string()).unwrap_or_default();
                said += &format!(" {}/{class}", without_numbers(&names(item).1));
            }
            said.push(']');
        }
        say_once(&format!("Spotify: Apple Music's window:{said}"));
    }

    /// Where the cover of the playlist's page is in the window, in the window's own pixels.
    fn cover_at(&self, shot: &image::RgbImage) -> Option<[u32; 4]> {
        let whole = unsafe { self.root.CurrentBoundingRectangle() }.ok()?;
        let mut places: Vec<RECT> = Vec::new();
        for item in self.all(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ImageControlTypeId.0)).ok()? {
            places.extend(unsafe { item.CurrentBoundingRectangle() }.ok());
        }
        cover_among(&places, whole, shot.dimensions())
    }
}

/// Whether the sidebar's items at `places` in the window `whole` are icons only, or none is there.
fn is_folded(places: &[RECT], whole: RECT, dpi: i32) -> bool {
    let mut side = places.iter().filter(|area| area.right > area.left && area.bottom > area.top && area.left - whole.left < 24 * dpi / 96).peekable();
    side.peek().is_none() || side.all(|area| area.right - area.left <= ICONS * dpi / 96)
}

fn press(button: &IUIAutomationElement) -> bool {
    unsafe { button.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|press| press.Invoke()).is_ok() }
}

/// What scrolls `pane`, where there is more of it than shows.
fn scroll_of(pane: &IUIAutomationElement) -> Option<IUIAutomationScrollPattern> {
    let scroll: IUIAutomationScrollPattern = unsafe { pane.GetCurrentPatternAs(UIA_ScrollPatternId) }.ok()?;
    unsafe { scroll.CurrentVerticallyScrollable() }.is_ok_and(|more| more.as_bool()).then_some(scroll)
}

/// A song of a playlist: `row` is what the app calls its row, by which it is found again.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub row: String,
    pub title: String,
    pub by: String,
    pub seconds: f64,
}

/// The song of the row called `row` that shows `texts`: its title, who it is by, the album, how long it is.
/// None for the page's head and for a row that has not come yet.
fn song_of(row: &str, texts: &[String], playlist: &str) -> Option<Song> {
    // Signs such as the one of explicit songs are letters of the app's own.
    let sign = |text: &str| text.chars().all(|letter| matches!(letter as u32, 0xE000..=0xF8FF | 0xF0000..));
    let mut texts: Vec<&str> = texts.iter().map(|text| text.trim()).filter(|text| !text.is_empty() && !sign(text)).collect();
    let long = texts.last().and_then(|text| seconds_of(text));
    if long.is_some() {
        texts.pop();
    }
    let head = long.is_none() && row.trim().starts_with(playlist.trim());
    let title = *texts.first()?;
    (!row.trim().is_empty() && !head).then(|| Song { row: row.to_string(), title: title.to_string(), by: texts.get(1).copied().unwrap_or_default().to_string(), seconds: long.unwrap_or(0.0) })
}

/// "3:07" or "1:02:33".
fn seconds_of(text: &str) -> Option<f64> {
    let parts: Vec<&str> = text.split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|part| part.is_empty() || part.len() > 2 || !part.bytes().all(|digit| digit.is_ascii_digit())) {
        return None;
    }
    parts.iter().try_fold(0.0, |all, part| part.parse::<f64>().ok().map(|part| all * 60.0 + part))
}

/// Whether the menu's entry `entry` plays the song `title`, in any language: it is the one that names it.
fn plays(entry: &str, title: &str) -> bool {
    let begin: String = title.trim().chars().take(12).collect();
    !begin.is_empty() && entry.contains(['“', '"', '«', '‘', '„', '\'', '’']) && entry.contains(&begin)
}

fn names(item: &IUIAutomationElement) -> (String, String) {
    unsafe { (item.CurrentName().map(|name| name.to_string()).unwrap_or_default(), item.CurrentAutomationId().map(|id| id.to_string()).unwrap_or_default()) }
}

fn about_playlists(text: &str) -> bool {
    let text = text.to_lowercase();
    ["playlist", "listes de lecture", "wiedergabelist", "listas de reproducci"].iter().any(|word| text.contains(word))
}

fn without_numbers(id: &str) -> String {
    let mut out = String::new();
    for letter in id.chars() {
        match letter.is_ascii_digit() {
            true if out.ends_with('#') => {}
            true => out.push('#'),
            false => out.push(letter),
        }
    }
    out
}

fn say_once(text: &str) {
    static SAID: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let mut said = SAID.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if said.len() < 4 && !said.iter().any(|known| known == text) {
        said.push(text.to_string());
        crate::vicehook::log(text);
    }
}

/// Of the pictures at `places` in the window `whole`, the page's cover: square, neither a song's small one
/// nor a backdrop, the highest and then the largest. Given as x, y, width and height in a shot of `size`.
fn cover_among(places: &[RECT], whole: RECT, size: (u32, u32)) -> Option<[u32; 4]> {
    let wide = |area: &RECT| (area.right - area.left, area.bottom - area.top);
    let (window_w, window_h) = wide(&whole);
    if window_w <= 0 || window_h <= 0 {
        return None;
    }
    let inside = |area: &RECT| area.left >= whole.left && area.top >= whole.top && area.right <= whole.right && area.bottom <= whole.bottom;
    let square = |area: &RECT| {
        let (w, h) = wide(area);
        (COVER_LEAST..=COVER_MOST).contains(&w) && (w - h).abs() * 20 <= w
    };
    let best = places.iter().filter(|area| inside(area) && square(area)).min_by_key(|area| (area.top / 40, -wide(area).0))?;
    let (w, h) = wide(best);
    let (x_of, y_of) = (|x: i32| (i64::from(x) * i64::from(size.0) / i64::from(window_w)) as u32, |y: i32| (i64::from(y) * i64::from(size.1) / i64::from(window_h)) as u32);
    Some([x_of(best.left - whole.left), y_of(best.top - whole.top), x_of(w), y_of(h)])
}

/// The window as it would be on the screen, also while the game is in front of it.
fn shot_of(window: HWND) -> Option<image::RgbImage> {
    unsafe {
        let mut area = RECT::default();
        GetWindowRect(window, &raw mut area).ok()?;
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        if !(1..=8192).contains(&w) || !(1..=8192).contains(&h) {
            return None;
        }
        let screen = GetDC(None);
        let (ink, sheet) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
        let before = SelectObject(ink, sheet.into());
        // 2: with what the window draws by the graphics card (PW_RENDERFULLCONTENT).
        let drawn = PrintWindow(window, ink, PRINT_WINDOW_FLAGS(2)).as_bool();
        SelectObject(ink, before);
        let mut told = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..BITMAPINFOHEADER::default() }, ..BITMAPINFO::default() };
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        let rows = GetDIBits(ink, sheet, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &raw mut told, DIB_RGB_COLORS);
        let _ = DeleteObject(sheet.into());
        let _ = DeleteDC(ink);
        ReleaseDC(None, screen);
        if !drawn || rows != h {
            return None;
        }
        image::RgbImage::from_raw(w as u32, h as u32, pixels.chunks_exact(4).flat_map(|dot| [dot[2], dot[1], dot[0]]).collect())
    }
}

/// Whether the picture has anything on it: one that has not come yet is of one colour.
fn has_something(picture: &image::RgbImage) -> bool {
    let (mut least, mut most) = ([255u8; 3], [0u8; 3]);
    for dot in picture.pixels() {
        for at in 0..3 {
            least[at] = least[at].min(dot.0[at]);
            most[at] = most[at].max(dot.0[at]);
        }
    }
    (0..3).any(|at| most[at] - least[at] > 24)
}

/// The playlists of the sidebar, in its order: the name and the automation id of each.
pub fn playlists() -> Result<Vec<(String, String)>, String> {
    let _keep = KeepFocus::new();
    App::open()?.playlists()
}

/// Opens the playlist's page, which leaves what plays alone, and takes its cover off it as a PNG.
/// Gives up as soon as `busy`: something was picked, and that goes first.
pub fn cover_of(id: &str, busy: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
    let _keep = KeepFocus::new();
    let app = App::open()?;
    let item = app.playlist(id)?;
    let old = shot_of(app.window).and_then(|shot| app.cover_at(&shot).map(|[x, y, w, h]| image::imageops::crop_imm(&shot, x, y, w, h).to_image()));
    let there = unsafe {
        let select: IUIAutomationSelectionItemPattern = item.GetCurrentPatternAs(UIA_SelectionItemPatternId).map_err(told)?;
        let there = select.CurrentIsSelected().is_ok_and(|selected| selected.as_bool());
        if !there {
            select.Select().map_err(told)?;
        }
        there
    };
    let mut last: Option<image::RgbImage> = None;
    let mut why = "its page shows no cover";
    for _ in 0..COVER_TRIES {
        std::thread::sleep(EVERY);
        if busy() {
            return Err("later".into());
        }
        let Some(shot) = shot_of(app.window) else {
            why = "the window could not be read";
            continue;
        };
        let Some([x, y, w, h]) = app.cover_at(&shot) else {
            continue;
        };
        let cover = image::imageops::crop_imm(&shot, x, y, w, h).to_image();
        // Not there yet, or still the page before.
        if !has_something(&cover) || (!there && old.as_ref() == Some(&cover)) {
            (why, last) = ("its cover did not come", None);
            continue;
        }
        // The same twice: it has faded in.
        if last.as_ref() != Some(&cover) {
            last = Some(cover);
            continue;
        }
        let mut file = std::io::Cursor::new(Vec::new());
        image::imageops::resize(&cover, COVER, COVER, image::imageops::FilterType::CatmullRom).write_to(&mut file, image::ImageFormat::Png).map_err(|error| error.to_string())?;
        return Ok(file.into_inner());
    }
    app.describe();
    Err(why.into())
}

/// Opens the playlist's page and presses its Play button, or its Shuffle button.
pub fn play(id: &str, shuffle: bool) -> Result<(), String> {
    let _keep = KeepFocus::new();
    let app = App::open()?;
    let item = app.playlist(id)?;
    let button = if shuffle { "ShuffleButtonElement" } else { "PlayButtonElement" };
    unsafe {
        let select: IUIAutomationSelectionItemPattern = item.GetCurrentPatternAs(UIA_SelectionItemPatternId).map_err(told)?;
        // On this playlist's page already, its button is the one that is there.
        let there = select.CurrentIsSelected().is_ok_and(|selected| selected.as_bool());
        let old = if there { None } else { app.by_id(button) };
        let name = names(&item).0;
        if !there {
            select.Select().map_err(told)?;
        }
        for tried in 0..TRIES {
            std::thread::sleep(EVERY);
            let Some(found) = app.by_id(button) else {
                continue;
            };
            // Still the button of the page before; the app may also keep the button and change the page around it.
            if old.as_ref().is_some_and(|old| app.automation.CompareElements(old, &found).is_ok_and(|same| same.as_bool())) && !(tried > 10 && app.page_is(&name)) {
                continue;
            }
            if found.GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId).and_then(|press| press.Invoke()).is_ok() {
                return Ok(());
            }
        }
    }
    app.describe();
    Err("the playlist's page did not come up".into())
}

/// The songs of the playlist `id`, read off its page; `more` is given them as they come.
pub fn songs(id: &str, more: &mut dyn FnMut(Vec<Song>)) -> Result<(), String> {
    let keep = KeepFocus::new();
    let app = App::open()?;
    let (name, list, select) = app.songs_page(id)?;
    let scroll = scroll_of(&list);
    let (mut seen, mut at) = (std::collections::HashSet::new(), 0.0);
    if let Some(scroll) = &scroll {
        let _ = unsafe { scroll.SetScrollPercent(-1.0, 0.0) };
        std::thread::sleep(EVERY * 3);
    }
    loop {
        let there = app.songs_there(&list, &name);
        let fresh: Vec<Song> = there.iter().filter(|song| seen.insert(song.row.clone())).cloned().collect();
        if !fresh.is_empty() {
            more(fresh);
            // Something may have been picked meanwhile, and the app be on another page.
            if !unsafe { select.CurrentIsSelected() }.is_ok_and(|selected| selected.as_bool()) {
                return Err("later".into());
            }
        }
        let Some(scroll) = scroll.as_ref().filter(|_| at < 100.0 && seen.len() < SONGS_MOST) else {
            break;
        };
        // Less than what shows at once, so that no song is passed over.
        at = f64::min(at + (unsafe { scroll.CurrentVerticalViewSize() }.unwrap_or(10.0) * 0.8).max(0.2), 100.0);
        if unsafe { scroll.SetScrollPercent(-1.0, at) }.is_err() {
            break;
        }
        std::thread::sleep(EVERY * 2);
    }
    if let Some(scroll) = &scroll {
        let _ = unsafe { scroll.SetScrollPercent(-1.0, 0.0) };
    }
    drop(keep);
    Ok(())
}

/// Plays the song whose row is called `row`, in the playlist `id`: by the menu of its row, as only that plays it.
pub fn play_song(id: &str, row: &str) -> Result<(), String> {
    let _keep = KeepFocus::new();
    let app = App::open()?;
    let (name, list, _) = app.songs_page(id)?;
    let find = || app.within(&list, TreeScope_Children, UIA_ListItemControlTypeId.0).into_iter().find(|item| names(item).0 == row);
    let mut found = find();
    if let (None, Some(scroll)) = (&found, scroll_of(&list)) {
        let mut at = 0.0;
        loop {
            let _ = unsafe { scroll.SetScrollPercent(-1.0, at) };
            std::thread::sleep(EVERY * 2);
            found = find();
            if found.is_some() || at >= 100.0 {
                break;
            }
            at = f64::min(at + (unsafe { scroll.CurrentVerticalViewSize() }.unwrap_or(10.0) * 0.8).max(0.2), 100.0);
        }
    }
    let item = found.ok_or("the song is not in the playlist any more")?;
    let _ = unsafe { item.GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId).and_then(|scroll| scroll.ScrollIntoView()) };
    std::thread::sleep(EVERY * 2);
    let title = app.within(&item, TreeScope_Descendants, UIA_TextControlTypeId.0).iter().map(|text| names(text).0).collect::<Vec<_>>();
    let title = song_of(row, &title, &name).map(|song| song.title).ok_or("the song's row is empty")?;
    // The menu's button is the last of the row, and is there only once the row shows.
    let button = app.within(&item, TreeScope_Descendants, UIA_ButtonControlTypeId.0).pop().ok_or("the song has no menu")?;
    let _open = MenuOpen::new();
    if !press(&button) {
        return Err("the song's menu did not open".into());
    }
    let since = Instant::now();
    while since.elapsed() < MENU_FOR {
        if let Some(entry) = app.play_entry(&title) {
            return if press(&entry) { Ok(()) } else { Err("the song's menu did not take it".into()) };
        }
        std::thread::sleep(EVERY / 4);
    }
    app.describe();
    Err("the song's menu did not say how to play it".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT { left, top, right: left + w, bottom: top + h }
    }

    #[test]
    fn the_cover_is_the_square_at_the_head_of_the_page() {
        let window = area(100, 50, 1280, 860);
        let places = [area(400, 130, 270, 270), area(400, 500, 40, 40), area(380, 60, 900, 300), area(420, 600, 300, 300), area(2000, 90, 270, 270)];
        assert_eq!(cover_among(&places, window, (1280, 860)), Some([300, 80, 270, 270]));
        // The shot may be of another scale than the places told.
        assert_eq!(cover_among(&places, window, (640, 430)), Some([150, 40, 135, 135]));
        assert_eq!(cover_among(&places[1..3], window, (1280, 860)), None);
    }

    #[test]
    fn a_sidebar_of_icons_is_told_from_an_open_one_at_any_scale() {
        let window = area(100, 50, 1280, 860);
        let icons = [area(104, 100, 40, 36), area(104, 140, 40, 36), area(300, 200, 600, 60)];
        assert!(is_folded(&icons, window, 96) && is_folded(&icons[2..], window, 96));
        assert!(!is_folded(&[area(104, 100, 240, 36), icons[2]], window, 96));
        assert!(is_folded(&[area(106, 100, 120, 54)], window, 144));
    }

    #[test]
    fn a_picture_of_one_colour_has_not_come_yet() {
        let mut picture = image::RgbImage::from_pixel(8, 8, image::Rgb([40, 40, 40]));
        assert!(!has_something(&picture));
        picture.put_pixel(3, 3, image::Rgb([200, 40, 40]));
        assert!(has_something(&picture));
    }

    #[test]
    fn a_song_is_told_from_the_texts_of_its_row() {
        let texts = |all: &[&str]| all.iter().map(|text| text.to_string()).collect::<Vec<_>>();
        let song = song_of("Titre Artiste", &texts(&["Titre", "\u{f0a1}", "Artiste", "Album", "3:07"]), "Chill").unwrap();
        assert_eq!((song.title.as_str(), song.by.as_str(), song.seconds), ("Titre", "Artiste", 187.0));
        // The page's head has no length, and a song may be called as its playlist is.
        assert_eq!(song_of("Chill, playlist", &texts(&["Chill", "Moi"]), "Chill"), None);
        assert!(song_of("Chill Artiste", &texts(&["Chill", "Artiste", "2:00"]), "Chill").is_some());
        assert_eq!(song_of("Titre", &[], "Chill"), None);
        assert_eq!((seconds_of("1:02:33"), seconds_of("12"), seconds_of("a:bc"), seconds_of("Live: 3")), (Some(3753.0), None, None, None));
    }

    #[test]
    fn the_entry_that_plays_a_song_names_it_in_any_language() {
        assert!(plays("Play “Uptown Girl”", "Uptown Girl") && plays("Lire « Uptown Girl »", "Uptown Girl"));
        assert!(!plays("Play Next", "Uptown Girl") && !plays("Lire ensuite", "") && !plays("Partager le morceau", "Uptown Girl"));
    }

    #[test]
    fn the_heading_is_known_by_its_name_and_ids_are_told_without_numbers() {
        assert!(about_playlists("Playlists") && about_playlists("Listes de lecture") && !about_playlists("Radio"));
        assert_eq!(without_numbers("PID:12345,IKIND:ePlaylist"), "PID:#,IKIND:ePlaylist");
    }
}

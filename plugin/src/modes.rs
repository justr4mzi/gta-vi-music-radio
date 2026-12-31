//! Shuffle and repeat: what they are set to as Spotify itself says it, the two ways of asking for another
//! setting (the Web API for the own player, Windows' media controls for the Spotify app on this PC), and
//! the chips above what is playing that show them and let the listener flip them. A third chip opens the
//! devices. Nothing here waits on Spotify from the game's thread: `remote` asks on a thread of its own.

use serde_json::Value;
use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager};
use windows::Media::MediaPlaybackAutoRepeatMode as AppRepeat;

use crate::browse::{Asked, Browser, Key};
use crate::paint::{Canvas, Color, Face, Fonts, WHITE};
use crate::remote::View;
use crate::screen::{NOW, NOW_COVER, NOW_PAD};
use crate::soloist::Now;

/// The player's buttons under what is playing, from the left; the devices under them.
pub const SHUFFLE: usize = 0;
pub const PREVIOUS: usize = 1;
pub const PLAY: usize = 2;
pub const NEXT: usize = 3;
pub const REPEAT: usize = 4;
pub const DEVICES: usize = 5;
pub const CHIPS: usize = 6;
/// The middle of the row of buttons, and what is left and right of it: the cover's edges.
const ROW_MIDDLE: i32 = 506;
const EDGES: [i32; 2] = [NOW[0] + NOW_PAD, NOW[0] + NOW_PAD + NOW_COVER as i32];
/// A button's own square, and the round one in the middle.
const SIDE: i32 = 40;
const PLAY_SIDE: i32 = 52;
const DEVICES_AT: [i32; 4] = [EDGES[0] - 10, 540, 160, 34];
/// A chip that cannot be flipped right now.
const DIM: Color = [104, 104, 108, 255];
const LIT: Color = [225, 225, 228, 255];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    /// The playlist or album over again.
    All,
    /// The one song over again.
    One,
}

impl Repeat {
    /// What a press goes to: off, all, one, off.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    /// As the Web API names it.
    pub fn api(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "context",
            Repeat::One => "track",
        }
    }

    pub fn from_api(word: &str) -> Option<Repeat> {
        [Repeat::Off, Repeat::All, Repeat::One].into_iter().find(|repeat| repeat.api() == word)
    }

    /// On its chip.
    pub fn words(self) -> &'static str {
        match self {
            Repeat::Off => "Repeat",
            Repeat::All => "Repeat all",
            Repeat::One => "Repeat one",
        }
    }

    /// Told to the listener once it is so.
    pub fn said(self) -> &'static str {
        if self == Repeat::Off { "Repeat off" } else { self.words() }
    }

    fn app(self) -> AppRepeat {
        match self {
            Repeat::Off => AppRepeat::None,
            Repeat::All => AppRepeat::List,
            Repeat::One => AppRepeat::Track,
        }
    }
}

/// How shuffle and repeat stand, as read from Spotify, and whether they can be set for what plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes {
    pub shuffle: bool,
    pub repeat: Repeat,
    pub can_shuffle: bool,
    pub can_repeat: bool,
}

/// Read from the Web API's answer about the player (`GET /me/player`); None when it says nothing of them.
pub fn of_player(player: &Value) -> Option<Modes> {
    let shuffle = player["shuffle_state"].as_bool()?;
    let repeat = Repeat::from_api(player["repeat_state"].as_str()?)?;
    let not = |what: &str| player["actions"]["disallows"][what].as_bool() == Some(true);
    Some(Modes { shuffle, repeat, can_shuffle: !not("toggling_shuffle"), can_repeat: !(not("toggling_repeat_context") && not("toggling_repeat_track")) })
}

/// Windows' media controls, to be asked for once on the thread that uses them.
pub fn app_manager() -> Option<Manager> {
    Manager::RequestAsync().and_then(|asked| asked.join()).ok()
}

/// The Spotify app's part of them, when the app runs and has one.
pub fn app_session(manager: &Manager) -> Option<Session> {
    let sessions = manager.GetSessions().ok()?;
    (0..sessions.Size().ok()?).filter_map(|at| sessions.GetAt(at).ok()).find(|session| session.SourceAppUserModelId().is_ok_and(|id| crate::player::owns(&id.to_string())))
}

/// How shuffle and repeat stand in the Spotify app, as it tells Windows.
pub fn app_read(session: &Session) -> Option<Modes> {
    let info = session.GetPlaybackInfo().ok()?;
    let controls = info.Controls().ok()?;
    let repeat = match info.AutoRepeatMode().and_then(|mode| mode.Value()) {
        Ok(AppRepeat::Track) => Repeat::One,
        Ok(AppRepeat::List) => Repeat::All,
        _ => Repeat::Off,
    };
    Some(Modes { shuffle: info.IsShuffleActive().and_then(|shuffle| shuffle.Value()).unwrap_or(false), repeat, can_shuffle: controls.IsShuffleEnabled().unwrap_or(false), can_repeat: controls.IsRepeatEnabled().unwrap_or(false) })
}

/// Asks the app for shuffle on or off. False when it did not take that.
pub fn app_set_shuffle(session: &Session, on: bool) -> bool {
    session.TryChangeShuffleActiveAsync(on).and_then(|asked| asked.join()).unwrap_or(false)
}

/// Asks the app for another way of repeating. False when it did not take that.
pub fn app_set_repeat(session: &Session, repeat: Repeat) -> bool {
    session.TryChangeAutoRepeatModeAsync(repeat.app()).and_then(|asked| asked.join()).unwrap_or(false)
}

/// Where the button numbered `chip` is in the panel.
pub fn chip_rect(chip: usize) -> [f32; 4] {
    if chip >= DEVICES {
        return DEVICES_AT.map(|value| value as f32);
    }
    let side = if chip == PLAY { PLAY_SIDE } else { SIDE };
    // The outer two end with the cover: what is drawn of them is smaller than their square.
    let (first, last) = (EDGES[0] + 12, EDGES[1] - 12);
    let middle = first + (last - first) * chip as i32 / (DEVICES as i32 - 1);
    [(middle - side / 2) as f32, (ROW_MIDDLE - side / 2) as f32, side as f32, side as f32]
}

/// A press while the listener is on a chip or on the devices, or one that takes them there: gives what
/// was asked for. None: the press is the library's, as before.
///
/// The chips come before what is playing in the one line the triggers walk: from what is playing the
/// button that moves back goes to Devices, Repeat, Shuffle, and the one that moves on comes back. So the
/// way from what is playing into the library is as short as it was.
pub fn press(browser: &mut Browser, key: Key) -> Option<Asked> {
    if let Some(at) = browser.device {
        let last = browser.devices.saturating_sub(1).min(crate::devices::TILES - 1);
        let at = at.min(last);
        match key {
            Key::Previous => browser.device = Some(at.saturating_sub(1)),
            Key::Next => browser.device = Some((at + 1).min(last)),
            Key::Take if browser.devices > 0 => return Some(Asked::Device(at)),
            Key::Take => {}
            // Back on the chip the devices were opened from.
            Key::Back => browser.device = None,
        }
        return Some(Asked::Nothing);
    }
    match (browser.chip, key) {
        // The next kind, as from what is playing.
        (Some(_), Key::Back) => {
            (browser.chip, browser.on_now) = (None, true);
            None
        }
        (Some(chip), Key::Previous) => {
            browser.chip = Some(chip.saturating_sub(1));
            Some(Asked::Nothing)
        }
        (Some(chip), Key::Next) if chip + 1 < CHIPS => {
            browser.chip = Some(chip + 1);
            Some(Asked::Nothing)
        }
        (Some(_), Key::Next) => {
            (browser.chip, browser.on_now) = (None, true);
            Some(Asked::Nothing)
        }
        (Some(DEVICES), Key::Take) => {
            browser.device = Some(0);
            Some(Asked::Nothing)
        }
        (Some(chip), Key::Take) => Some(Asked::Chip(chip)),
        (None, Key::Previous) if browser.on_now => {
            (browser.chip, browser.on_now) = (Some(CHIPS - 1), false);
            Some(Asked::Nothing)
        }
        _ => None,
    }
}

/// Where the highlight is while the listener is on a chip (a ring around it: true) or on a device (a
/// ground under it); None when they are elsewhere. Around the round buttons the ring is a circle.
pub fn focus(browser: &Browser) -> Option<([f32; 4], bool)> {
    if let Some(at) = browser.device {
        let tile = if browser.devices == 0 { [0.0; 4] } else { crate::devices::tile_rect(at.min(browser.devices - 1).min(crate::devices::TILES - 1)) };
        return Some((tile, false));
    }
    browser.chip.map(|chip| {
        let [x, y, w, h] = chip_rect(chip);
        ([x - 4.0, y - 4.0, w + 8.0, h + 8.0], true)
    })
}

/// The player's buttons: in the listener's colour when on, faint when they cannot be used right now.
pub fn paint(canvas: &mut Canvas, fonts: &Fonts, view: &View, now: &Now, accent: Color) {
    let (modes, playing) = (view.modes.unwrap_or(Modes { shuffle: false, repeat: Repeat::Off, can_shuffle: false, can_repeat: false }), !now.uri.is_empty());
    let colour = |lit: bool, can: bool| if lit { accent } else if can { LIT } else { DIM };
    let at = |chip: usize| {
        let [x, y, w, h] = chip_rect(chip);
        (x + w / 2.0, y + h / 2.0)
    };
    let looks = [(SHUFFLE, Sign::Shuffle, colour(modes.shuffle, modes.can_shuffle)), (PREVIOUS, Sign::Previous, colour(false, playing)), (NEXT, Sign::Next, colour(false, playing)), (REPEAT, if modes.repeat == Repeat::One { Sign::RepeatOne } else { Sign::Repeat }, colour(modes.repeat != Repeat::Off, modes.can_repeat))];
    for (chip, sign, colour) in looks {
        let (x, y) = at(chip);
        draw(canvas, fonts, sign, x, y, 24.0, colour);
        // A dot under what is on, for who does not tell the colours apart.
        if (chip == SHUFFLE && modes.shuffle) || (chip == REPEAT && modes.repeat != Repeat::Off) {
            canvas.circle(x, y + 18.0, 2.0, accent);
        }
    }
    let (x, y) = at(PLAY);
    canvas.circle(x, y, PLAY_SIDE as f32 / 2.0, if playing { WHITE } else { DIM });
    draw(canvas, fonts, if playing && !now.paused { Sign::Pause } else { Sign::Play }, x, y, 24.0, [14, 14, 15, 255]);
    let [x, y, _, h] = chip_rect(DEVICES);
    let colour = colour(view.elsewhere.is_some(), true);
    draw(canvas, fonts, Sign::Devices, x + 21.0, y + h / 2.0, 20.0, colour);
    canvas.text(fonts, Face::Bold, 15.0, x + 40.0, y + h / 2.0 + 5.5, colour, &crate::lang::tr("Devices"));
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Sign {
    Shuffle,
    Previous,
    Play,
    Pause,
    Next,
    Repeat,
    RepeatOne,
    Devices,
}

/// A sign of `side` around its middle, drawn on a field of 24 by 24.
fn draw(canvas: &mut Canvas, fonts: &Fonts, sign: Sign, cx: f32, cy: f32, side: f32, colour: Color) {
    let of = side / 24.0;
    let put = |points: &[[f32; 2]]| points.iter().map(|[x, y]| [cx + (x - 12.0) * of, cy + (y - 12.0) * of]).collect::<Vec<_>>();
    let thick = 2.0 * of;
    match sign {
        Sign::Shuffle => {
            for line in [&[[2.0, 17.5], [6.0, 17.5], [15.5, 6.5], [20.5, 6.5]][..], &[[2.0, 6.5], [6.0, 6.5], [8.8, 9.8]], &[[12.7, 14.3], [15.5, 17.5], [20.5, 17.5]], &[[17.8, 3.6], [20.8, 6.5], [17.8, 9.4]], &[[17.8, 14.6], [20.8, 17.5], [17.8, 20.4]]] {
                canvas.line(&put(line), thick, colour);
            }
        }
        Sign::Previous => {
            canvas.area_of(&put(&[[19.0, 4.5], [19.0, 19.5], [7.5, 12.0]]), colour);
            canvas.line(&put(&[[5.5, 5.5], [5.5, 18.5]]), thick * 1.2, colour);
        }
        Sign::Next => {
            canvas.area_of(&put(&[[5.0, 4.5], [16.5, 12.0], [5.0, 19.5]]), colour);
            canvas.line(&put(&[[18.5, 5.5], [18.5, 18.5]]), thick * 1.2, colour);
        }
        Sign::Play => canvas.area_of(&put(&[[7.0, 3.5], [20.5, 12.0], [7.0, 20.5]]), colour),
        Sign::Pause => {
            canvas.line(&put(&[[8.0, 5.5], [8.0, 18.5]]), thick * 2.1, colour);
            canvas.line(&put(&[[16.0, 5.5], [16.0, 18.5]]), thick * 2.1, colour);
        }
        Sign::Repeat | Sign::RepeatOne => {
            let bend = |x: f32, y: f32, from: f32| (0..=6).map(move |at| (from + at as f32 * 15.0).to_radians()).map(move |turn| [x + 4.0 * turn.cos(), y + 4.0 * turn.sin()]);
            let mut upper = vec![[3.0, 11.5]];
            upper.extend(bend(7.0, 9.5, 180.0));
            upper.push([20.0, 5.5]);
            let mut lower = vec![[21.0, 12.5]];
            lower.extend(bend(17.0, 14.5, 0.0));
            lower.push([4.0, 18.5]);
            for line in [&upper[..], &lower, &[[17.4, 2.6], [20.4, 5.5], [17.4, 8.4]], &[[6.6, 15.6], [3.6, 18.5], [6.6, 21.4]]] {
                canvas.line(&put(line), thick, colour);
            }
            if sign == Sign::RepeatOne {
                canvas.text_mid(fonts, Face::Bold, 11.0 * of, cx, cy + 4.0 * of, colour, "1");
            }
        }
        // A loudspeaker's box with its two cones.
        Sign::Devices => {
            canvas.line(&put(&[[5.0, 2.5], [19.0, 2.5], [19.0, 21.5], [5.0, 21.5], [5.0, 2.5]]), thick, colour);
            canvas.circle(cx, cy + 3.0 * of, 3.6 * of, colour);
            canvas.circle(cx, cy - 5.0 * of, 1.7 * of, colour);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Library, Source};
    use crate::screen::{LEFT, NOW};
    use crate::webapi::Entry;
    use serde_json::json;

    #[test]
    fn repeat_goes_round_and_is_named_as_the_api_names_it() {
        assert_eq!((Repeat::Off.next(), Repeat::All.next(), Repeat::One.next()), (Repeat::All, Repeat::One, Repeat::Off));
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            assert_eq!(Repeat::from_api(repeat.api()), Some(repeat));
        }
        assert_eq!((Repeat::All.api(), Repeat::One.api(), Repeat::from_api("loud")), ("context", "track", None));
        assert_eq!((Repeat::Off.said(), Repeat::One.said(), Repeat::Off.words()), ("Repeat off", "Repeat one", "Repeat"));
    }

    #[test]
    fn the_modes_are_read_from_what_the_player_says_and_what_it_forbids() {
        let player = json!({"shuffle_state": true, "repeat_state": "context", "actions": {"disallows": {"resuming": true}}});
        assert_eq!(of_player(&player), Some(Modes { shuffle: true, repeat: Repeat::All, can_shuffle: true, can_repeat: true }));
        let episode = json!({"shuffle_state": false, "repeat_state": "off", "actions": {"disallows": {"toggling_shuffle": true, "toggling_repeat_context": true, "toggling_repeat_track": true}}});
        assert_eq!(of_player(&episode), Some(Modes { shuffle: false, repeat: Repeat::Off, can_shuffle: false, can_repeat: false }));
        assert_eq!((of_player(&Value::Null), of_player(&json!({"shuffle_state": true}))), (None, None));
    }

    #[test]
    fn the_chips_come_before_what_is_playing_and_the_way_into_the_library_is_as_short_as_ever() {
        let library = Library::with(&[(Source::Playlists, vec![Entry { title: "One".into(), uri: "spotify:playlist:1".into(), ..Entry::default() }])]);
        let mut browser = Browser::on(crate::browse::PLAYLISTS, 0);
        // One press from what is playing into the library, as before.
        browser.press(Key::Next, &library);
        assert_eq!((browser.on_now, browser.chip, browser.at()), (false, None, 0));
        browser.press(Key::Previous, &library);
        assert!(browser.on_now);
        // Back from what is playing: Devices, Repeat, Next, Play, Previous, Shuffle, and no further.
        let mut seen = Vec::new();
        for _ in 0..7 {
            browser.press(Key::Previous, &library);
            seen.push((browser.chip, browser.on_now));
        }
        assert_eq!(seen, [DEVICES, REPEAT, NEXT, PLAY, PREVIOUS, SHUFFLE, SHUFFLE].map(|chip| (Some(chip), false)));
        assert_eq!(browser.press(Key::Take, &library), Asked::Chip(SHUFFLE));
        for chip in [PREVIOUS, PLAY, NEXT, REPEAT] {
            browser.press(Key::Next, &library);
            assert_eq!(browser.press(Key::Take, &library), Asked::Chip(chip));
        }
        browser.press(Key::Next, &library);
        // Devices opens its page; there the triggers walk the devices and the button takes one.
        browser.devices = 3;
        assert_eq!(browser.press(Key::Take, &library), Asked::Nothing);
        assert_eq!((browser.device, browser.back_goes_to()), (Some(0), "Back"));
        for _ in 0..5 {
            browser.press(Key::Next, &library);
        }
        assert_eq!(browser.press(Key::Take, &library), Asked::Device(2));
        assert_eq!(focus(&browser), Some((crate::devices::tile_rect(2), false)));
        browser.press(Key::Previous, &library);
        assert_eq!(browser.device, Some(1));
        browser.press(Key::Back, &library);
        assert_eq!((browser.device, browser.chip, browser.tab), (None, Some(DEVICES), crate::browse::PLAYLISTS));
        // On from the last chip: what is playing, where the button pauses as ever.
        browser.press(Key::Next, &library);
        assert_eq!((browser.chip, browser.on_now, browser.press(Key::Take, &library)), (None, true, Asked::Pause));
        // The button that goes to the next kind does so from a chip too.
        browser.press(Key::Previous, &library);
        browser.press(Key::Back, &library);
        assert_eq!((browser.chip, browser.tab), (None, crate::browse::PLAYLISTS + 1));
        // The menu opened again: on what is playing, the devices put away.
        browser.press(Key::Previous, &library);
        browser.press(Key::Take, &library);
        browser.rest(&library);
        assert_eq!((browser.on_now, browser.chip, browser.device), (true, None, None));
        // With no device listed there is nothing to take.
        browser.device = Some(4);
        browser.devices = 0;
        assert_eq!((browser.press(Key::Take, &library), focus(&browser)), (Asked::Nothing, Some(([0.0; 4], false))));
    }

    #[test]
    fn the_players_buttons_stand_beside_each_other_in_the_block_of_what_is_playing() {
        for chip in 0..CHIPS {
            let [x, y, w, h] = chip_rect(chip);
            assert!(x >= NOW[0] as f32 && x + w <= LEFT as f32 && y > NOW[1] as f32 && w > 0.0 && h > 0.0, "{chip}");
        }
        for chip in 1..DEVICES {
            let (before, this) = (chip_rect(chip - 1), chip_rect(chip));
            assert!(this[0] >= before[0] + before[2], "{chip}");
        }
        assert!(chip_rect(DEVICES)[1] >= chip_rect(PLAY)[1] + chip_rect(PLAY)[3]);
        assert_eq!(focus(&Browser::default()), None);
    }
}

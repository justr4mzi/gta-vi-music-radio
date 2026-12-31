//! The panel kept on screen after the radio menu's button is let go, so that the left thumb is free and
//! the D-pad can move over the panel in four directions (`grid` says where each press lands).
//!
//! The panel stays when the menu's button is let go on the station (or at once with a key of its own,
//! `keep` in the settings file). While the button is held the game's radio menu takes A for switching the
//! radio off and the stick for the next station, so nothing of the panel's is asked for there. From then on the
//! D-pad, A and B are kept from the game and are the panel's: the D-pad moves, A takes, B goes back one
//! step and, with nothing left to go back from, closes the panel. Hold A with Left or Right for the
//! previous or the next track, hold B with Up or Down for the volume, keep A down on a song to queue it.
//! Everything else on the pad does nothing meanwhile, and the game is slow and blurred (`slow`,
//! `backdrop`), as it is while its menu is held. It is so in a vehicle and on foot alike.
//! The panel closes by B, by Start (Escape on a keyboard), when the radio is switched off or on another
//! station, when the listener is put out of the vehicle or into one, when the game stood still, when the
//! phone app opens, and after a time without a press that the listener sets.

use std::time::{Duration, Instant};

use crate::browse::Place;
use crate::grid::Way;
use crate::keys;

/// The keys kept from the game while the panel stays: the arrows (the D-pad on a keyboard), Enter (A)
/// and Backspace (B). The pad's own D-pad, A and B are kept from it with them.
pub const KEYS: [u32; 6] = [keys::LEFT, keys::UP, keys::RIGHT, keys::DOWN, keys::ENTER, BACKSPACE];
pub const BACKSPACE: u32 = 0x08;
/// A direction pressed this long before A or B, and still down, was meant with that button.
pub const TOGETHER: Duration = crate::chord::TOGETHER;
/// A direction kept down moves on after this long, and then this often.
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(110);
/// A kept down this long on a song adds it to the queue, as X does with the menu held open.
const LONG: Duration = Duration::from_millis(600);
/// No frame of the game for this long: it stood still (its pause menu was open).
const STOOD_STILL: Duration = Duration::from_millis(500);
/// The menu held open on the station at least this long: the listener means it, and is not passing by.
/// At the wheel any press on the station means it (`short` below).
const MEANT: Duration = Duration::from_millis(350);
/// With nothing pressed at all the panel goes by itself after this long, where the listener set a time.
const UNTOUCHED: Duration = Duration::from_secs(7);
/// Y kept down with the menu held open leaps on this often.
pub const LEAP_EVERY: Duration = Duration::from_millis(450);

/// What was pressed: a direction of the D-pad, A, or B.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Move(Way),
    Take,
    Back,
}

/// The button a key of this frame is, if any. `pad`: the press came from a pad, whose B the loader
/// names as Escape; a keyboard's Escape is the game's own.
pub fn button(key: u32, pad: bool) -> Option<Button> {
    match key {
        keys::LEFT => Some(Button::Move(Way::Left)),
        keys::RIGHT => Some(Button::Move(Way::Right)),
        keys::UP => Some(Button::Move(Way::Up)),
        keys::DOWN => Some(Button::Move(Way::Down)),
        keys::ENTER => Some(Button::Take),
        BACKSPACE => Some(Button::Back),
        keys::ESCAPE if pad => Some(Button::Back),
        _ => None,
    }
}

/// Whether `button` is down, given which keys are.
pub fn is_down(button: Button, down: impl Fn(u32) -> bool) -> bool {
    match button {
        Button::Move(Way::Left) => down(keys::LEFT),
        Button::Move(Way::Right) => down(keys::RIGHT),
        Button::Move(Way::Up) => down(keys::UP),
        Button::Move(Way::Down) => down(keys::DOWN),
        Button::Take => down(keys::ENTER),
        Button::Back => down(BACKSPACE) || down(keys::ESCAPE),
    }
}

/// What the presses come to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Did {
    Move(Way),
    /// The move of a moment ago was meant with the button that followed it: it is taken back.
    Unmove,
    Take,
    Back,
    /// A kept down: the song the listener is on is to be queued.
    Queue,
    /// The next (true) or the previous track; louder (true) or quieter.
    Track(bool),
    Volume(bool),
}

/// The D-pad, A and B while the panel stays open. A and B count when they are let go, so that either
/// can be held with a direction; which of the two lands first does not matter.
#[derive(Default)]
pub struct Pad {
    /// A (false) or B while it is held, whether it was used with a direction, and since when.
    held: Option<(bool, bool, Instant)>,
    /// The direction last pressed alone, and when.
    moved: Option<(Way, Instant)>,
    /// A direction kept down, and when it next moves on.
    repeat: Option<(Way, Instant)>,
}

impl Pad {
    pub fn update(&mut self, fresh: &[Button], down: impl Fn(Button) -> bool, now: Instant) -> Vec<Did> {
        let mut did = Vec::new();
        for pressed in fresh {
            match *pressed {
                Button::Move(way) => match &mut self.held {
                    Some((back, used, _)) => {
                        *used = true;
                        did.extend(with(*back, way));
                    }
                    None => {
                        did.push(Did::Move(way));
                        (self.moved, self.repeat) = (Some((way, now)), Some((way, now + REPEAT_AFTER)));
                    }
                },
                Button::Take | Button::Back if self.held.is_some() => {}
                pressed => {
                    let back = pressed == Button::Back;
                    // The direction of a moment ago, still down, was meant with this button.
                    let meant = self.moved.take().filter(|(way, at)| now.duration_since(*at) <= TOGETHER && down(Button::Move(*way))).and_then(|(way, _)| with(back, way));
                    if let Some(meant) = meant {
                        did.extend([Did::Unmove, meant]);
                    }
                    (self.held, self.repeat) = (Some((back, meant.is_some(), now)), None);
                }
            }
        }
        self.repeat = self.repeat.filter(|(way, _)| self.held.is_none() && down(Button::Move(*way)));
        if let Some((way, at)) = self.repeat
            && now >= at
        {
            did.push(Did::Move(way));
            (self.repeat, self.moved) = (Some((way, now + REPEAT_EVERY)), None);
        }
        if let Some((false, false, since)) = self.held
            && down(Button::Take)
            && now.duration_since(since) >= LONG
        {
            self.held = Some((false, true, since));
            did.push(Did::Queue);
        }
        if let Some((back, used, _)) = self.held
            && !down(if back { Button::Back } else { Button::Take })
        {
            self.held = None;
            if !used {
                did.push(if back { Did::Back } else { Did::Take });
            }
        }
        did
    }
}

/// A direction with A held: the track before or after. With B held: the volume. The other two
/// directions do nothing with either.
fn with(back: bool, way: Way) -> Option<Did> {
    match (back, way) {
        (false, Way::Left) => Some(Did::Track(false)),
        (false, Way::Right) => Some(Did::Track(true)),
        (true, Way::Down) => Some(Did::Volume(false)),
        (true, Way::Up) => Some(Did::Volume(true)),
        _ => None,
    }
}

/// Why the panel no longer stays open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The listener switched staying open off in the settings.
    SwitchedOff,
    /// The car is no longer on the station.
    TunedAway,
    /// The app on the game's phone was opened.
    Phone,
    /// The game stood still: its pause menu.
    Paused,
    /// Out of the vehicle, or into one.
    Moved,
    /// No press for as long as the listener set.
    Quiet,
}

/// What a frame knows of the game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    pub tuned: bool,
    /// Still in the vehicle, or still on foot, as when the panel began to stay.
    pub in_place: bool,
    pub on_phone: bool,
    /// The listener's setting: None, the panel is not kept open at all; Some(None), until it is closed;
    /// else for this many seconds without a press.
    pub lasts: Option<Option<u64>>,
}

/// What the foot of the panel says about staying open.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Foot {
    /// Nothing: staying open is switched off.
    #[default]
    Plain,
    /// The menu is held open: letting go of its button leaves the panel.
    Offer { pad: bool },
    /// The panel stays: its own buttons, by their names on a pad or on a keyboard.
    Open { pad: bool },
}

#[derive(Default)]
pub struct Stay {
    open: bool,
    /// Both triggers were pulled with the menu held open: the panel stays once they are let go, so that
    /// the game does not get them as the brake and the throttle.
    armed: bool,
    pub pad: Pad,
    /// The last press while it stays.
    pressed_at: Option<Instant>,
    /// Nothing was pressed yet since it stays: someone who only changed the station is not kept waiting.
    untouched: bool,
    /// Since when the menu has been held open on the station.
    held_since: Option<Instant>,
    /// The game's last frame.
    frame_at: Option<Instant>,
    /// Where the highlight was before the last move, to take the move back.
    pub before: Option<Place>,
    /// With the menu held open: since when a trigger kept down has walked, and when Y kept down next leaps.
    pub walking: Option<Instant>,
    pub leaping: Option<Instant>,
}

impl Stay {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The panel stays from now.
    pub fn open(&mut self, now: Instant) {
        (self.open, self.armed, self.pressed_at, self.pad, self.before) = (true, false, Some(now), Pad::default(), None);
        self.untouched = true;
    }

    pub fn close(&mut self) {
        (self.open, self.armed, self.pad, self.before) = (false, false, Pad::default(), None);
    }

    /// With the menu held open. `pulled`: both triggers were pulled together just now; `lt`, `rt`: whether
    /// each is down. Gives true at the moment the panel begins to stay: when, after that, both are let go.
    pub fn pull(&mut self, pulled: bool, lt: bool, rt: bool, now: Instant) -> bool {
        self.armed |= pulled && !self.open;
        if !self.armed || lt || rt {
            return false;
        }
        self.open(now);
        true
    }

    /// Each frame, `held`: the menu is held open on the station and may stay. Gives true at the moment its
    /// button is let go after long enough to have meant the station: the panel stays from there. `short`:
    /// however short the press was, it can only have meant the station.
    pub fn after_the_menu(&mut self, held: bool, short: bool, now: Instant) -> bool {
        if held {
            self.held_since.get_or_insert(now);
            return false;
        }
        let stays = self.held_since.take().is_some_and(|since| short || now.duration_since(since) >= MEANT) && !self.open;
        if stays {
            self.open(now);
        }
        stays
    }

    /// The menu's button was let go without the panel staying: triggers pulled before that count for nothing.
    pub fn let_go(&mut self) {
        self.armed = false;
    }

    /// A button of the panel's was pressed: the time without a press begins again.
    pub fn pressed(&mut self, now: Instant) {
        (self.pressed_at, self.untouched) = (Some(now), false);
    }

    /// One frame of the game. Gives why the panel no longer stays open, when it did until now.
    pub fn frame(&mut self, now: Instant, facts: Facts) -> Option<Why> {
        let stood_still = self.frame_at.replace(now).is_some_and(|at| now.duration_since(at) > STOOD_STILL);
        if !self.open {
            return None;
        }
        let quiet = self.pressed_at.map_or(Duration::ZERO, |at| now.duration_since(at));
        let why = match facts.lasts {
            None => Some(Why::SwitchedOff),
            _ if !facts.tuned => Some(Why::TunedAway),
            _ if facts.on_phone => Some(Why::Phone),
            _ if stood_still => Some(Why::Paused),
            _ if !facts.in_place => Some(Why::Moved),
            Some(Some(_)) if self.untouched && quiet >= UNTOUCHED => Some(Why::Quiet),
            Some(Some(seconds)) if quiet >= Duration::from_secs(seconds) => Some(Why::Quiet),
            _ => None,
        };
        if why.is_some() {
            self.close();
        }
        why
    }

    /// What the foot of the panel says. `pad`: the last press came from a pad.
    pub fn foot(&self, pad: bool, lasts: Option<Option<u64>>) -> Foot {
        match lasts {
            None => Foot::Plain,
            Some(_) if self.open => Foot::Open { pad },
            Some(_) => Foot::Offer { pad },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_millis(33);
    const LEFT: Button = Button::Move(Way::Left);
    const RIGHT: Button = Button::Move(Way::Right);
    const UP: Button = Button::Move(Way::Up);
    const DOWN: Button = Button::Move(Way::Down);

    #[test]
    fn the_d_pad_moves_at_once_and_a_and_b_count_when_let_go() {
        let (mut pad, start) = (Pad::default(), Instant::now());
        assert_eq!(pad.update(&[DOWN], |button| button == DOWN, start), [Did::Move(Way::Down)]);
        assert_eq!(pad.update(&[], |_| false, start + FRAME), []);
        assert_eq!(pad.update(&[RIGHT, UP], |_| false, start + 2 * FRAME), [Did::Move(Way::Right), Did::Move(Way::Up)]);
        assert_eq!(pad.update(&[Button::Take], |button| button == Button::Take, start + 20 * FRAME), []);
        assert_eq!(pad.update(&[], |button| button == Button::Take, start + 22 * FRAME), []);
        assert_eq!(pad.update(&[], |_| false, start + 23 * FRAME), [Did::Take]);
        assert_eq!(pad.update(&[Button::Back], |button| button == Button::Back, start + 30 * FRAME), []);
        assert_eq!(pad.update(&[], |_| false, start + 32 * FRAME), [Did::Back]);
        // Pressed and let go within one frame: it still counts.
        assert_eq!(pad.update(&[Button::Take], |_| false, start + 40 * FRAME), [Did::Take]);
    }

    #[test]
    fn a_direction_kept_down_moves_on_after_a_moment() {
        let (mut pad, start) = (Pad::default(), Instant::now());
        let held = |button| button == DOWN;
        assert_eq!(pad.update(&[DOWN], held, start), [Did::Move(Way::Down)]);
        assert_eq!(pad.update(&[], held, start + REPEAT_AFTER - FRAME), []);
        assert_eq!(pad.update(&[], held, start + REPEAT_AFTER), [Did::Move(Way::Down)]);
        assert_eq!(pad.update(&[], held, start + REPEAT_AFTER + FRAME), []);
        assert_eq!(pad.update(&[], held, start + REPEAT_AFTER + REPEAT_EVERY), [Did::Move(Way::Down)]);
        assert_eq!(pad.update(&[], |_| false, start + REPEAT_AFTER + 2 * REPEAT_EVERY), []);
        assert_eq!(pad.update(&[], held, start + REPEAT_AFTER + 9 * REPEAT_EVERY), []);
    }

    #[test]
    fn a_held_with_left_or_right_is_the_track_and_b_with_up_or_down_the_volume_whichever_lands_first() {
        let (mut pad, start) = (Pad::default(), Instant::now());
        // The button first, as one holds a modifier.
        assert_eq!(pad.update(&[Button::Take], |button| button == Button::Take, start), []);
        assert_eq!(pad.update(&[RIGHT], |button| button == Button::Take || button == RIGHT, start + 5 * FRAME), [Did::Track(true)]);
        assert_eq!(pad.update(&[LEFT], |button| button == Button::Take || button == LEFT, start + 9 * FRAME), [Did::Track(false)]);
        // Let go: no take. A direction it has no use for does nothing, and still it is no take.
        assert_eq!(pad.update(&[], |_| false, start + 12 * FRAME), []);
        assert_eq!(pad.update(&[Button::Take], |button| button == Button::Take, start + 20 * FRAME), []);
        assert_eq!(pad.update(&[UP], |button| button == Button::Take, start + 22 * FRAME), []);
        assert_eq!(pad.update(&[], |_| false, start + 24 * FRAME), []);
        assert_eq!(pad.update(&[Button::Back], |button| button == Button::Back, start + 30 * FRAME), []);
        assert_eq!(pad.update(&[UP], |button| button == Button::Back, start + 32 * FRAME), [Did::Volume(true)]);
        assert_eq!(pad.update(&[DOWN], |button| button == Button::Back, start + 34 * FRAME), [Did::Volume(false)]);
        assert_eq!(pad.update(&[], |_| false, start + 36 * FRAME), []);
        // The direction a moment before the button, and still down: the move is taken back and it is the chord.
        let later = start + Duration::from_secs(5);
        assert_eq!(pad.update(&[RIGHT], |button| button == RIGHT, later), [Did::Move(Way::Right)]);
        assert_eq!(pad.update(&[Button::Take], |button| button == RIGHT || button == Button::Take, later + 3 * FRAME), [Did::Unmove, Did::Track(true)]);
        assert_eq!(pad.update(&[], |_| false, later + 9 * FRAME), []);
        // In the same frame, either order.
        assert_eq!(pad.update(&[UP, Button::Back], |button| button == UP || button == Button::Back, later + 20 * FRAME), [Did::Move(Way::Up), Did::Unmove, Did::Volume(true)]);
        assert_eq!(pad.update(&[], |_| false, later + 22 * FRAME), []);
        assert_eq!(pad.update(&[Button::Back, DOWN], |button| button == DOWN || button == Button::Back, later + 30 * FRAME), [Did::Volume(false)]);
        assert_eq!(pad.update(&[], |_| false, later + 32 * FRAME), []);
        // A direction let go before the button, or long before it, was a move of its own.
        assert_eq!(pad.update(&[RIGHT], |button| button == RIGHT, later + 40 * FRAME), [Did::Move(Way::Right)]);
        assert_eq!(pad.update(&[Button::Take], |button| button == Button::Take, later + 42 * FRAME), []);
        assert_eq!(pad.update(&[], |_| false, later + 44 * FRAME), [Did::Take]);
        assert_eq!(pad.update(&[RIGHT], |button| button == RIGHT, later + 60 * FRAME), [Did::Move(Way::Right)]);
        assert_eq!(pad.update(&[Button::Take], |button| button == RIGHT || button == Button::Take, later + 60 * FRAME + TOGETHER + FRAME), []);
        // A direction is not kept moving on while a button is held with it.
        assert_eq!(pad.update(&[], |button| button == RIGHT || button == Button::Take, later + 60 * FRAME + 2 * REPEAT_AFTER), []);
    }

    #[test]
    fn a_kept_down_queues_and_is_no_take() {
        let (mut pad, start) = (Pad::default(), Instant::now());
        let held = |button| button == Button::Take;
        assert_eq!(pad.update(&[Button::Take], held, start), []);
        assert_eq!(pad.update(&[], held, start + LONG - FRAME), []);
        assert_eq!(pad.update(&[], held, start + LONG), [Did::Queue]);
        assert_eq!(pad.update(&[], held, start + 2 * LONG), []);
        assert_eq!(pad.update(&[], |_| false, start + 3 * LONG), []);
        // B kept down is still B when let go.
        assert_eq!(pad.update(&[Button::Back], |button| button == Button::Back, start + 4 * LONG), []);
        assert_eq!(pad.update(&[], |button| button == Button::Back, start + 6 * LONG), []);
        assert_eq!(pad.update(&[], |_| false, start + 7 * LONG), [Did::Back]);
    }

    #[test]
    fn the_keys_are_the_buttons_and_a_keyboards_escape_is_not_b() {
        assert_eq!((button(keys::LEFT, false), button(keys::ENTER, true), button(BACKSPACE, false)), (Some(LEFT), Some(Button::Take), Some(Button::Back)));
        assert_eq!((button(keys::ESCAPE, true), button(keys::ESCAPE, false), button(keys::SPACE, true)), (Some(Button::Back), None, None));
        assert!(is_down(Button::Back, |key| key == keys::ESCAPE) && is_down(UP, |key| key == keys::UP) && !is_down(Button::Take, |key| key == keys::SPACE));
        assert!(KEYS.iter().all(|key| button(*key, false).is_some()) && !KEYS.contains(&keys::ESCAPE));
    }

    #[test]
    fn letting_go_of_the_menu_leaves_the_panel_and_passing_by_does_not() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let facts = Facts { tuned: true, in_place: true, on_phone: false, lasts: Some(Some(20)) };
        let mut stay = Stay::default();
        assert!(!stay.after_the_menu(true, false, at(0)) && !stay.after_the_menu(false, false, at(200)) && !stay.is_open());
        assert!(!stay.after_the_menu(true, false, at(1000)) && !stay.after_the_menu(true, false, at(1300)));
        assert!(stay.after_the_menu(false, false, at(1400)) && stay.is_open() && !stay.after_the_menu(false, false, at(1430)));
        // At the wheel a short press is enough.
        let mut quick = Stay::default();
        assert!(!quick.after_the_menu(true, true, at(0)) && quick.after_the_menu(false, true, at(80)) && quick.is_open());
        // Nothing pressed: it goes soon. After a press it has the time that was set.
        let gone = |stay: &mut Stay, from: u64| (from..from + 60_000).step_by(33).find(|ms| stay.frame(at(*ms), facts).is_some()).map(|ms| (ms - from) / 1000);
        assert_eq!(gone(&mut stay, 1400), Some(7));
        let mut stay = Stay::default();
        stay.open(at(100_000));
        stay.pressed(at(100_000));
        assert_eq!(gone(&mut stay, 100_000), Some(20));
    }

    #[test]
    fn the_panel_stays_until_it_is_closed_or_the_car_or_the_time_says_so() {
        let start = Instant::now();
        let at = |seconds: f64| start + Duration::from_secs_f64(seconds);
        let facts = Facts { tuned: true, in_place: true, on_phone: false, lasts: Some(Some(20)) };
        let mut stay = Stay::default();
        assert_eq!((stay.frame(at(0.0), facts), stay.is_open(), stay.foot(true, facts.lasts)), (None, false, Foot::Offer { pad: true }));
        assert_eq!((stay.foot(false, facts.lasts), stay.foot(true, None)), (Foot::Offer { pad: false }, Foot::Plain));
        // Both triggers pulled: it stays once both are let go again, whichever is let go last.
        assert!(!stay.pull(false, true, false, at(0.0)) && !stay.pull(false, false, false, at(0.0)));
        assert!(!stay.pull(true, true, true, at(0.01)) && !stay.pull(false, true, false, at(0.02)) && !stay.is_open());
        assert!(stay.pull(false, false, false, at(0.03)) && stay.is_open() && !stay.pull(false, false, false, at(0.04)));
        assert_eq!(stay.foot(false, facts.lasts), Foot::Open { pad: false });
        stay.pressed(at(0.03));
        // Frames go by; a press begins the time again.
        let frames = |stay: &mut Stay, from: f64, to: f64, facts: Facts| {
            let mut seconds = from;
            while seconds < to {
                seconds += 0.033;
                if let Some(why) = stay.frame(at(seconds), facts) {
                    return Some((why, (seconds - from).round() as u64));
                }
            }
            None
        };
        assert_eq!(frames(&mut stay, 0.03, 15.0, facts), None);
        stay.pressed(at(15.0));
        assert_eq!(frames(&mut stay, 15.0, 60.0, facts), Some((Why::Quiet, 20)));
        assert!(!stay.is_open());
        // Until closed: no time ends it; the listener's B does (`close`).
        let until_closed = Facts { lasts: Some(None), ..facts };
        assert_eq!(stay.frame(at(60.0), until_closed), None);
        // Not even when nothing was pressed yet.
        stay.open(at(60.0));
        assert_eq!((frames(&mut stay, 60.0, 600.0, until_closed), stay.foot(true, until_closed.lasts)), (None, Foot::Open { pad: true }));
        stay.close();
        assert_eq!((stay.is_open(), frames(&mut stay, 600.0, 601.0, until_closed)), (false, None));
        // Pulled, but the menu's button let go before the triggers: nothing stays, then or later.
        assert!(!stay.pull(true, true, true, at(600.5)));
        stay.let_go();
        assert!(!stay.pull(false, false, false, at(600.6)) && !stay.is_open());
        // Each of the other ends.
        for (facts, why) in [(Facts { tuned: false, ..facts }, Why::TunedAway), (Facts { in_place: false, ..facts }, Why::Moved), (Facts { on_phone: true, ..facts }, Why::Phone), (Facts { lasts: None, ..facts }, Why::SwitchedOff)] {
            stay.open(at(601.0));
            assert_eq!((stay.frame(at(601.1), facts), stay.is_open()), (Some(why), false));
        }
        // The game stood still for a while (its pause menu): closed at the first frame after.
        assert_eq!(stay.frame(at(602.0), facts), None);
        stay.open(at(602.0));
        assert_eq!((stay.frame(at(602.03), facts), stay.frame(at(604.0), facts), stay.is_open()), (None, Some(Why::Paused), false));
    }
}

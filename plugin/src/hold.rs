//! One hold of the radio menu's button: whether the panel may stay when it is let go.
//!
//! The game's menu has more rows than the radio's (the vehicle's roof and doors, the podcasts), and the
//! same button walks other menus of the game's (a garage's, a shop's). The panel is to stay only when the
//! listener was on the radio. Two things tell: the game slows down for its menu, and for nothing else the
//! button does; and A on the radio's row switches the radio, while on another row the radio stays as it is.

use std::time::{Duration, Instant};

/// Below this the game's speed is its menu's (0.10 on 1.0.2.1).
const SLOWED: f32 = 0.9;
/// A pressed, and the radio neither switched on nor off within this long: it was meant for another row.
const ANSWER: Duration = Duration::from_millis(600);
/// The game's menu comes up only when its button was down for about this long: a shorter hold tells
/// nothing about which menu it was.
const SHOWS: Duration = Duration::from_millis(400);
const COMES_UP: Duration = Duration::from_millis(650);

#[derive(Default)]
pub struct Hold {
    /// The game was seen to slow down for its menu, in a vehicle and on foot: from then on a hold
    /// without that is another menu's.
    proven: [bool; 2],
    slowest: Option<f32>,
    on: Option<bool>,
    asked: Option<Instant>,
    since: Option<Instant>,
}

/// Why the panel does not stay after this hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// A was used on another row of the menu.
    AnotherRow,
    /// The game's menu was not open: the button walked something else.
    NoMenu,
}

impl Hold {
    /// Each frame while the button is held. `speed`: the game's; `take`: A was pressed just now; `on`:
    /// the radio plays the station right now.
    pub fn frame(&mut self, on_foot: bool, speed: f32, take: bool, on: bool, at: Instant) {
        self.since.get_or_insert(at);
        if speed > 0.0 && speed < SLOWED {
            self.proven[usize::from(on_foot)] = true;
            self.slowest = Some(self.slowest.map_or(speed, |slowest| slowest.min(speed)));
        }
        if self.on.replace(on).is_some_and(|was| was != on) {
            self.asked = None;
        }
        if take {
            self.asked = Some(at);
        }
    }

    /// The listener is on another row of the menu: the panel is out of the way.
    pub fn elsewhere(&self, at: Instant) -> bool {
        self.asked.is_some_and(|asked| at.duration_since(asked) >= ANSWER)
    }

    /// The speed the game gave its menu in this hold.
    pub fn speed(&self) -> Option<f32> {
        self.slowest
    }

    /// The game's own menu is up, as far as can be told: it slowed down for it, or was never seen to and
    /// the button is down long enough.
    pub fn is_up(&self, at: Instant) -> bool {
        self.slowest.is_some() || (self.proven == [false; 2] && self.since.is_some_and(|since| at.duration_since(since) >= SHOWS))
    }

    /// So far a press too short for the game's menu, with nothing else pressed: at the wheel it can only
    /// have meant the station, even with its radio off.
    pub fn is_tap(&self, at: Instant) -> bool {
        self.slowest.is_none() && self.asked.is_none() && self.since.is_some_and(|since| at.duration_since(since) < COMES_UP)
    }

    /// A was pressed a moment ago with the radio off, and the radio has not answered yet.
    pub fn is_coming_on(&self, at: Instant) -> bool {
        self.on == Some(false) && self.asked.is_some_and(|asked| at.duration_since(asked) < ANSWER)
    }

    /// The button was let go. The next hold begins anew. `plain`: the listener drives and walks no menu,
    /// so that a short press can only have meant the radio.
    pub fn end(&mut self, on_foot: bool, plain: bool, at: Instant) -> Option<Refused> {
        let short = self.since.is_some_and(|since| at.duration_since(since) < COMES_UP);
        let refused = if self.asked.is_some() {
            Some(Refused::AnotherRow)
        } else if self.proven[usize::from(on_foot)] && self.slowest.is_none() && !(plain && short) {
            Some(Refused::NoMenu)
        } else {
            None
        };
        (self.slowest, self.on, self.asked, self.since) = (None, None, None, None);
        refused
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(3);

    fn hold(hold: &mut Hold, foot: bool, speed: f32, frames: u64, start: Instant, take: impl Fn(u64) -> bool, on: impl Fn(u64) -> bool) {
        for frame in 0..frames {
            hold.frame(foot, speed, take(frame), on(frame), start + Duration::from_millis(frame * 33));
        }
    }

    #[test]
    fn the_panel_stays_after_the_radios_row_and_not_after_another() {
        let (mut one, start) = (Hold::default(), Instant::now());
        let never = |_| false;
        hold(&mut one, false, 0.1, 40, start, never, |_| true);
        assert_eq!((one.speed(), one.end(false, false, start + LONG)), (Some(0.1), None));
        // The roof: A, and the radio plays on.
        hold(&mut one, false, 0.1, 40, start, |frame| frame == 10, |_| true);
        assert!(!one.elsewhere(start + Duration::from_millis(800)) && one.elsewhere(start + Duration::from_millis(1300)));
        assert_eq!(one.end(false, false, start + LONG), Some(Refused::AnotherRow));
        // Nothing of it is left for the next hold.
        hold(&mut one, false, 0.1, 40, start, never, |_| true);
        assert_eq!(one.end(false, false, start + LONG), None);
        // Switched off and on again, and switched on from off: the radio's own row.
        hold(&mut one, false, 0.1, 60, start, |frame| frame == 10 || frame == 30, |frame| !(13..33).contains(&frame));
        assert_eq!(one.end(false, false, start + LONG), None);
        hold(&mut one, true, 0.1, 60, start, |frame| frame == 10, |frame| frame > 14);
        assert_eq!(one.end(true, false, start + LONG), None);
        // The roof first, then another station and back: on the radio again.
        hold(&mut one, false, 0.1, 90, start, |frame| frame == 5, |frame| !(40..60).contains(&frame));
        assert_eq!(one.end(false, false, start + LONG), None);
    }

    #[test]
    fn a_garage_or_a_shop_is_no_radio_menu_once_the_game_has_shown_its_own() {
        let (mut one, start) = (Hold::default(), Instant::now());
        let (never, always) = (|_| false, |_| true);
        // Never seen slow: the button decides, as before.
        hold(&mut one, false, 1.0, 40, start, never, always);
        assert_eq!(one.end(false, false, start + LONG), None);
        hold(&mut one, false, 0.1, 40, start, never, always);
        assert_eq!(one.end(false, false, start + LONG), None);
        hold(&mut one, false, 1.0, 40, start, never, always);
        assert_eq!(one.end(false, false, start + LONG), Some(Refused::NoMenu));
        // Foot and car are learned apart, and a speed that cannot be read (0) proves nothing.
        hold(&mut one, true, 1.0, 40, start, never, always);
        assert_eq!(one.end(true, false, start + LONG), None);
        let mut blind = Hold::default();
        hold(&mut blind, false, 0.0, 40, start, never, always);
        assert_eq!((blind.speed(), blind.end(false, false, start + LONG)), (None, None));
    }

    #[test]
    fn a_short_press_at_the_wheel_means_the_radio_and_a_long_one_without_the_menu_does_not() {
        let (mut one, start) = (Hold::default(), Instant::now());
        let (never, always) = (|_| false, |_| true);
        hold(&mut one, false, 0.1, 40, start, never, always);
        assert_eq!(one.end(false, true, start + LONG), None);
        // The presses of the listener's log, all let go before the game's menu came up.
        for ms in [80u64, 227, 256, 300, 301, 350, 600] {
            hold(&mut one, false, 1.0, ms / 33 + 1, start, never, always);
            assert!(!one.is_up(start + LONG) && one.is_tap(start + Duration::from_millis(ms)));
            assert_eq!(one.end(false, true, start + Duration::from_millis(ms)), None, "{ms}");
            // In a menu of the game's the same press is that menu's.
            hold(&mut one, false, 1.0, ms / 33 + 1, start, never, always);
            assert_eq!(one.end(false, false, start + Duration::from_millis(ms)), Some(Refused::NoMenu), "{ms}");
        }
        hold(&mut one, false, 1.0, 30, start, never, always);
        assert!(!one.is_tap(start + Duration::from_millis(990)));
        assert_eq!(one.end(false, true, start + Duration::from_millis(990)), Some(Refused::NoMenu));
    }

    #[test]
    fn let_go_right_after_a_the_radio_is_waited_for() {
        let (mut one, start) = (Hold::default(), Instant::now());
        hold(&mut one, false, 0.1, 21, start, |frame| frame == 20, |_| false);
        assert!(one.is_coming_on(start + Duration::from_millis(700)) && !one.is_coming_on(start + Duration::from_millis(1400)));
        // With the radio on already, A was for another row.
        hold(&mut one, false, 0.1, 21, start, |frame| frame == 20, |_| true);
        assert!(!one.is_coming_on(start + Duration::from_millis(700)));
    }
}

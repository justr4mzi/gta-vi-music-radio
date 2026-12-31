//! The game's own row of stations, kept on the screen while the panel stays.
//!
//! The game shows the row only while its menu's button is held, so that it went as soon as the button was let
//! go and our panel stood there alone. Where the runner can show the game a button as pressed
//! (`runner::press`), the game is told that it still is: its menu stays open behind the panel, with its row,
//! its blur and its slow clock, and the stick still goes from station to station in it, as on any station.
//!
//! Gone to another station that way, the panel is put away and the row stays while the listener looks on
//! (`Roam`): back on the station the panel is there again, and with the stick left alone the menu closes on
//! the station it is on, as it does when its button is let go.

use std::time::{Duration, Instant};

/// How far the stick is moved (of 32767) to count.
const MOVED: i32 = 12_000;
/// The station changed so soon after the stick was moved: the listener changed it.
const MEANT: Duration = Duration::from_millis(2000);
/// The stick left alone this long on another station: that one is wanted.
const DONE: Duration = Duration::from_millis(1500);
/// The stick left alone this long on ours: the panel comes back, and does not flash by.
const RESTS: Duration = Duration::from_millis(300);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Rest,
    /// On our station again: the panel stays.
    Back,
    /// The menu is let go.
    Over,
}

#[derive(Default)]
pub struct Roam {
    moved: Option<Instant>,
    /// Among the other stations, the panel put away, since then.
    since: Option<Instant>,
}

impl Roam {
    /// Each frame, with where the stick is.
    pub fn stick(&mut self, [x, y]: [i16; 2], at: Instant) {
        if i32::from(x).abs().max(i32::from(y).abs()) >= MOVED {
            self.moved = Some(at);
        }
    }

    /// The stick was moved a moment ago: a change of the radio's is the listener's.
    pub fn is_meant(&self, at: Instant) -> bool {
        self.moved.is_some_and(|moved| at.duration_since(moved) <= MEANT)
    }

    /// The panel went because another station was tuned in to. True when the row stays for it.
    pub fn begin(&mut self, at: Instant) -> bool {
        if self.is_meant(at) {
            self.since = Some(at);
        }
        self.since.is_some()
    }

    pub fn is_on(&self) -> bool {
        self.since.is_some()
    }

    pub fn end(&mut self) {
        self.since = None;
    }

    /// Each frame. `ours`: the radio plays our station; `leave`: a button was pressed, or the menu cannot go on.
    pub fn frame(&mut self, ours: bool, leave: bool, at: Instant) -> Turn {
        let Some(since) = self.since else {
            return Turn::Rest;
        };
        let still = at.duration_since(self.moved.map_or(since, |moved| moved.max(since)));
        let turn = if leave {
            Turn::Over
        } else if ours && still >= RESTS {
            Turn::Back
        } else if !ours && still >= DONE {
            Turn::Over
        } else {
            Turn::Rest
        };
        if turn != Turn::Rest {
            self.since = None;
        }
        turn
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAR: [i16; 2] = [i16::MIN, 0];

    fn roam() -> (Roam, impl Fn(u64) -> Instant) {
        let start = Instant::now();
        (Roam::default(), move |ms| start + Duration::from_millis(ms))
    }

    #[test]
    fn the_row_stays_only_for_a_station_changed_with_the_stick() {
        let (mut roam, at) = roam();
        roam.stick([9000, -9000], at(0));
        assert!(!roam.begin(at(10)) && !roam.is_on());
        assert_eq!(roam.frame(false, false, at(20)), Turn::Rest);
        roam.stick(FAR, at(100));
        assert!(roam.begin(at(400)) && roam.is_on());
        // Long after the stick it was something else that changed it.
        roam.end();
        assert!(!roam.begin(at(2200)));
    }

    #[test]
    fn the_menu_closes_on_the_other_station_once_the_stick_is_left_alone() {
        let (mut roam, at) = roam();
        roam.stick(FAR, at(0));
        roam.begin(at(100));
        roam.stick(FAR, at(1500));
        assert_eq!((roam.frame(false, false, at(2900)), roam.frame(false, false, at(3000)), roam.is_on()), (Turn::Rest, Turn::Over, false));
    }

    #[test]
    fn back_on_ours_the_panel_comes_back_and_passing_by_it_does_not() {
        let (mut roam, at) = roam();
        roam.stick(FAR, at(0));
        roam.begin(at(100));
        roam.stick(FAR, at(500));
        assert_eq!(roam.frame(true, false, at(600)), Turn::Rest);
        assert_eq!(roam.frame(false, false, at(700)), Turn::Rest);
        assert_eq!((roam.frame(true, false, at(800)), roam.is_on()), (Turn::Back, false));
        roam.begin(at(900));
        assert_eq!(roam.frame(true, true, at(910)), Turn::Over);
    }
}

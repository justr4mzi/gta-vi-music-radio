//! While the panel stays, the radio is on. It could be off behind an open panel (switched off in a car just
//! entered, or by a press that reached the game as well), and then nothing taken in the panel was heard.
//! The game is asked to switch it on again, a few times, before the panel gives up.

use std::time::{Duration, Instant};

/// Off for this long before it is switched on: the game lets go of a radio for a moment when it is tuned.
const AFTER: Duration = Duration::from_millis(100);
const EVERY: Duration = Duration::from_millis(700);
/// Still off after this long: this radio does not come on.
const GIVE_UP: Duration = Duration::from_secs(5);
/// Switched on this often for one stay of the panel: something of the game's keeps switching it off.
const MOST: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// Nothing to do: it is on, or not wanted, or was asked for a moment ago.
    Rest,
    /// Switch it on; the number of the try since it went off, from 1.
    On(u32),
    GaveUp,
}

#[derive(Default)]
pub struct Wake {
    off_since: Option<Instant>,
    asked: Option<Instant>,
    tries: u32,
    total: u32,
}

impl Wake {
    /// `wanted`: the panel stays on the station. `on`: its radio is on, as the game says.
    pub fn frame(&mut self, wanted: bool, on: bool, at: Instant) -> Turn {
        if !wanted {
            *self = Wake::default();
            return Turn::Rest;
        }
        if on {
            (self.off_since, self.asked, self.tries) = (None, None, 0);
            return Turn::Rest;
        }
        let off = at.duration_since(*self.off_since.get_or_insert(at));
        if off >= GIVE_UP {
            return Turn::GaveUp;
        }
        if off < AFTER || self.asked.is_some_and(|asked| at.duration_since(asked) < EVERY) {
            return Turn::Rest;
        }
        if self.total >= MOST {
            return Turn::GaveUp;
        }
        (self.asked, self.tries, self.total) = (Some(at), self.tries + 1, self.total + 1);
        Turn::On(self.tries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_radio_that_is_off_is_switched_on_and_one_that_stays_off_is_given_up() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut wake = Wake::default();
        assert_eq!((wake.frame(true, true, at(0)), wake.frame(true, false, at(100)), wake.frame(true, false, at(200))), (Turn::Rest, Turn::Rest, Turn::On(1)));
        assert_eq!((wake.frame(true, false, at(300)), wake.frame(true, true, at(400))), (Turn::Rest, Turn::Rest));
        // Off again, and it never comes on.
        let turns: Vec<Turn> = (0..60).map(|tenth| wake.frame(true, false, at(1000 + tenth * 100))).filter(|turn| *turn != Turn::Rest).collect();
        assert_eq!(turns[..7], [Turn::On(1), Turn::On(2), Turn::On(3), Turn::On(4), Turn::On(5), Turn::On(6), Turn::On(7)]);
        assert!(turns[7..].iter().all(|turn| *turn == Turn::GaveUp) && turns.len() > 7);
        // The next stay begins anew; without a stay nothing is switched on.
        assert_eq!((wake.frame(false, false, at(9000)), wake.frame(true, false, at(9100)), wake.frame(true, false, at(9300))), (Turn::Rest, Turn::Rest, Turn::On(1)));
    }

    #[test]
    fn a_radio_the_game_keeps_switching_off_is_not_fought_for_ever() {
        let start = Instant::now();
        let mut wake = Wake::default();
        let mut switched = 0;
        for tenth in 0..400u64 {
            // On right after it was switched on, off again half a second later.
            match wake.frame(true, tenth % 7 == 3, start + Duration::from_millis(tenth * 100)) {
                Turn::On(_) => switched += 1,
                Turn::GaveUp => return assert_eq!(switched, MOST),
                Turn::Rest => {}
            }
        }
        panic!("never given up");
    }
}

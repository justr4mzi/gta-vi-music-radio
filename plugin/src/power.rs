//! Whether the radio the listener hears is switched on. The game keeps naming the station of a radio that
//! was switched off, so that the panel stayed on the screen for a silent one.
//!
//! The game has two answers, and only one of them speaks at a time: in a vehicle the car's radio says on
//! and the player's own says off; on foot it is the other way round. So the radio is on when either says
//! so. (Asking for both, once both had been seen on, took the panel away for good at the first change
//! between foot and car: the game's log of 2026-12-24, 14:24:07.)

use std::time::{Duration, Instant};

/// Both say off for this long: switched off. The game lets go of a radio for a moment when it is tuned.
const OFF_AFTER: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Power {
    /// One of the answers has said on since the game started. Until then they are not believed: an
    /// answer that never comes must not take the station away.
    seen: bool,
    on: bool,
    silent: Option<Instant>,
}

impl Power {
    /// `now`: the car's radio, the player's own. Gives whether the radio counts as on.
    pub fn on(&mut self, now: [bool; 2], at: Instant) -> bool {
        if now[0] || now[1] {
            (self.seen, self.on, self.silent) = (true, true, None);
        } else if self.on && at.duration_since(*self.silent.get_or_insert(at)) >= OFF_AFTER {
            self.leave();
        }
        self.on || !self.seen
    }

    /// Whether it counts as on this very moment, without waiting for `OFF_AFTER`.
    pub fn says_on(&self, now: [bool; 2]) -> bool {
        now[0] || now[1] || !self.seen
    }

    /// Another station plays, or none.
    pub fn leave(&mut self) {
        (self.on, self.silent) = (false, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CAR: [bool; 2] = [true, false];
    const FOOT: [bool; 2] = [false, true];
    const OFF: [bool; 2] = [false, false];

    /// The answers as the game gave them in the listener's own session, in its order: each held for a
    /// second, read every 100 ms. `None`: another station, or none.
    #[test]
    fn the_session_that_broke_it_replayed() {
        let (mut power, start) = (Power::default(), Instant::now());
        let session = [
            (Some(FOOT), true), // 14:23:51 on foot, switched on
            (Some(OFF), false), // 14:23:58 switched off
            (None, false),
            (Some(FOOT), true), // 14:23:58 on again
            (Some(OFF), false), // 14:24:04 in the car, its radio off
            (Some(CAR), true),  // 14:24:07 on in the car: from here on version 4 never came back
            (Some(OFF), false), // 14:24:10
            (Some(CAR), true),
            (Some(OFF), false), // 14:24:12
            (Some(CAR), true),
            (None, false),      // 14:24:15 out of the car
            (Some(CAR), true),  // 14:24:36
            (Some(OFF), false),
            (None, false),
            (Some(FOOT), true), // 14:25:01 on foot
            (None, false),
            (Some(FOOT), true), // 14:25:09
            (None, false),
            (Some(FOOT), true), // 14:25:16
            (Some(OFF), false), // 14:25:21 in the car
            (Some(CAR), true),  // 14:25:25
            (Some(OFF), false), // 14:25:29
            (Some(CAR), true),  // 14:25:39
        ];
        for (step, (answer, wanted)) in session.into_iter().enumerate() {
            for tenth in 0..10 {
                let at = start + Duration::from_millis(step as u64 * 1000 + tenth * 100);
                let on = match answer {
                    Some(answer) => power.on(answer, at),
                    None => {
                        power.leave();
                        false
                    }
                };
                // On counts at once; off within the quarter of a second.
                if wanted || tenth >= 3 {
                    assert_eq!(on, wanted, "step {step}, {tenth}");
                }
            }
        }
    }

    #[test]
    fn every_order_of_foot_car_and_off_ends_where_the_radio_stands() {
        let states = [CAR, FOOT, OFF, [true, true]];
        for order in 0..4usize.pow(6) {
            let (mut power, mut at, mut seen) = (Power::default(), Instant::now(), false);
            for place in 0..6 {
                let state = states[order / 4usize.pow(place) % 4];
                seen |= state != OFF;
                let mut on = false;
                for _ in 0..5 {
                    at += Duration::from_millis(100);
                    on = power.on(state, at);
                }
                assert_eq!(on, state != OFF || !seen, "order {order}, place {place}");
            }
        }
    }

    #[test]
    fn a_moment_off_while_tuning_is_no_switching_off_and_silence_never_is() {
        let (mut power, start) = (Power::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Neither has ever said on: not believed.
        assert!(power.on(OFF, at(0)) && power.on(OFF, at(5000)) && power.says_on(OFF));
        assert!(power.on(CAR, at(6000)) && power.on(OFF, at(6100)) && power.on(OFF, at(6300)) && !power.says_on(OFF));
        assert!(power.on(CAR, at(6340)) && power.on(OFF, at(6400)) && !power.on(OFF, at(6700)));
        // Back on the station with its radio off: not even for a moment.
        power.leave();
        assert!(!power.on(OFF, at(9000)));
    }
}

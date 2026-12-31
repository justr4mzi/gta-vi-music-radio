//! What the listener asked for before it can be done: a song taken while the radio was still off or the
//! app still opening. It used to be answered with "one moment" and forgotten. Now it is kept, done as soon
//! as the app is held, and looked after until something plays.

use std::time::{Duration, Instant};

/// How long a wish is kept: the radio is on within a second or two, an app that has to open takes longer.
const SOON: Duration = Duration::from_secs(15);
const OPENING: Duration = Duration::from_secs(50);
/// Told to play, and still silent after this long: told once more, and then the listener is told.
const PLAYS_WITHIN: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    Play { uri: String, context: Option<String>, title: String, shuffle: bool },
    /// Carry on with what was on.
    Resume,
    Skip(bool),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    Nothing,
    /// The app is held: do it now.
    Do(Wish),
    /// It stayed silent: do it once more.
    Again(Wish),
    /// The radio or the app never came.
    TooLate(Wish),
    /// Told twice, and nothing plays.
    Silent(Wish),
}

#[derive(Default)]
pub struct Wishes {
    waiting: Option<(Wish, Instant)>,
    /// A song the app was told to play: when, and whether that was the second time.
    told: Option<(Wish, Instant, bool)>,
}

impl Wishes {
    /// Keeps `wish` for when the app is held; the latest one counts. `opening`: the app is not open yet.
    pub fn keep(&mut self, wish: Wish, opening: bool, at: Instant) {
        (self.waiting, self.told) = (Some((wish, at + if opening { OPENING } else { SOON })), None);
    }

    /// The app is told right now: looked after from here.
    pub fn told(&mut self, wish: Wish, at: Instant) {
        (self.waiting, self.told) = (None, Some((wish, at, false)));
    }

    /// The listener did something else with what plays: nothing is asked for again.
    pub fn forget(&mut self) {
        (self.waiting, self.told) = (None, None);
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Each frame. `held`: the app is held for the radio; `playing`: it plays.
    pub fn frame(&mut self, held: bool, playing: bool, at: Instant) -> Next {
        if let Some((wish, until)) = self.waiting.take() {
            if held {
                self.told = matches!(wish, Wish::Play { .. }).then(|| (wish.clone(), at, false));
                return Next::Do(wish);
            }
            if at >= until {
                return Next::TooLate(wish);
            }
            self.waiting = Some((wish, until));
            return Next::Nothing;
        }
        let Some((wish, since, again)) = self.told.take() else {
            return Next::Nothing;
        };
        // The song before it may play on for a moment: that is not yet the one asked for.
        let waited = at.duration_since(since);
        if !held || (playing && waited >= Duration::from_secs(2)) {
            return Next::Nothing;
        }
        if waited < PLAYS_WITHIN {
            self.told = Some((wish, since, again));
            return Next::Nothing;
        }
        if again {
            return Next::Silent(wish);
        }
        self.told = Some((wish.clone(), at, true));
        Next::Again(wish)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(title: &str) -> Wish {
        Wish::Play { uri: title.into(), context: None, title: title.into(), shuffle: false }
    }

    #[test]
    fn a_song_taken_with_the_radio_off_plays_once_it_is_on() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut wishes = Wishes::default();
        wishes.keep(song("one"), false, at(0));
        assert_eq!(wishes.frame(false, false, at(500)), Next::Nothing);
        // Another one is taken meanwhile: that is the one.
        wishes.keep(song("two"), false, at(600));
        assert_eq!((wishes.frame(true, false, at(1500)), wishes.is_waiting()), (Next::Do(song("two")), false));
        assert_eq!((wishes.frame(true, false, at(3000)), wishes.frame(true, true, at(4000)), wishes.frame(true, false, at(60_000))), (Next::Nothing, Next::Nothing, Next::Nothing));
    }

    #[test]
    fn a_wish_that_cannot_be_done_is_said_and_not_lost() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let mut wishes = Wishes::default();
        wishes.keep(song("one"), false, at(0));
        assert_eq!((wishes.frame(false, false, at(14)), wishes.frame(false, false, at(15)), wishes.frame(true, false, at(16))), (Next::Nothing, Next::TooLate(song("one")), Next::Nothing));
        // The app has to open first.
        wishes.keep(Wish::Resume, true, at(20));
        assert_eq!((wishes.frame(false, false, at(60)), wishes.frame(true, false, at(61)), wishes.frame(true, false, at(90))), (Next::Nothing, Next::Do(Wish::Resume), Next::Nothing));
        // Told, and silent: once more, and then said.
        wishes.told(song("two"), at(100));
        assert_eq!((wishes.frame(true, false, at(111)), wishes.frame(true, false, at(112)), wishes.frame(true, false, at(123)), wishes.frame(true, false, at(124)), wishes.frame(true, false, at(140))), (Next::Nothing, Next::Again(song("two")), Next::Nothing, Next::Silent(song("two")), Next::Nothing));
        // Paused by the listener, or the radio left: not asked again.
        wishes.told(song("two"), at(200));
        wishes.forget();
        assert_eq!(wishes.frame(true, false, at(230)), Next::Nothing);
        wishes.told(song("two"), at(300));
        assert_eq!((wishes.frame(false, false, at(301)), wishes.frame(true, false, at(330))), (Next::Nothing, Next::Nothing));
    }
}

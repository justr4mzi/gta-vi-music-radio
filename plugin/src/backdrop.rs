//! The game's own look behind its radio menu (the blur, the dark edges), kept while the panel stays.
//!
//! The menus of the game's play a screen effect named in their data files, not in the exe. So the name is
//! not guessed: while the menu is held open the effects that play and did not before are the menu's, and
//! those same ones are kept playing until the panel closes. The game then lets them fade as it always does.

use std::time::{Duration, Instant};

/// An effect that plays this long with the menu open is the menu's, and no hit or flash of the moment.
const LASTS: Duration = Duration::from_millis(200);
/// What plays without the menu is looked at only this long after it: its effects fade for half a second.
const SETTLED: Duration = Duration::from_millis(1500);
const LOOK_EVERY: Duration = Duration::from_millis(250);
/// Asked for again at most this often: the game takes a request up a moment later.
const ASK_EVERY: Duration = Duration::from_millis(150);

/// The game's screen effects, by the hash of their names.
pub trait Effects {
    fn playing(&self) -> Vec<u32>;
    /// Plays, and is not fading out.
    fn is_playing(&self, effect: u32) -> bool;
    fn play(&self, effect: u32);
    fn stop(&self, effect: u32);
}

#[derive(Default)]
pub struct Backdrop {
    /// What plays without any menu; None until it was seen.
    usual: Option<Vec<u32>>,
    looked: Option<Instant>,
    busy: Option<Instant>,
    /// What plays since the menu is held open, and since when.
    fresh: Vec<(u32, Instant)>,
    /// The menu's effects.
    menus: Vec<u32>,
    kept: bool,
    /// Those asked for by us, and when last: only these are stopped by us.
    asked: Vec<(u32, Instant)>,
}

impl Backdrop {
    /// Each frame. `held`: the game's menu is open; `staying`: the panel stays. Gives a line for the log.
    pub fn frame(&mut self, effects: &impl Effects, held: bool, staying: bool, at: Instant) -> Option<String> {
        if held || staying {
            self.busy = Some(at);
        }
        if staying {
            let began = !std::mem::replace(&mut self.kept, true);
            for effect in &self.menus {
                if effects.is_playing(*effect) {
                    continue;
                }
                match self.asked.iter_mut().find(|(asked, _)| asked == effect) {
                    Some((_, last)) if at.duration_since(*last) < ASK_EVERY => continue,
                    Some((_, last)) => *last = at,
                    None => self.asked.push((*effect, at)),
                }
                effects.play(*effect);
            }
            return began.then(|| if self.menus.is_empty() { "none found playing: a shade of ours instead".to_string() } else { named(&self.menus) });
        }
        if std::mem::take(&mut self.kept) {
            for (effect, _) in self.asked.drain(..) {
                effects.stop(effect);
            }
            self.busy = Some(at);
        }
        if held {
            let Some(usual) = &self.usual else {
                return None;
            };
            let playing = effects.playing();
            self.fresh.retain(|(effect, _)| playing.contains(effect));
            for effect in playing {
                if !usual.contains(&effect) && !self.fresh.iter().any(|(known, _)| *known == effect) {
                    self.fresh.push((effect, at));
                }
            }
            let found: Vec<u32> = self.fresh.iter().filter(|(_, since)| at.duration_since(*since) >= LASTS).map(|(effect, _)| *effect).collect();
            if !found.is_empty() && found != self.menus {
                self.menus = found;
            }
            return None;
        }
        self.fresh.clear();
        if self.busy.is_none_or(|busy| at.duration_since(busy) >= SETTLED) && self.looked.is_none_or(|looked| at.duration_since(looked) >= LOOK_EVERY) {
            (self.looked, self.usual) = (Some(at), Some(effects.playing()));
        }
        None
    }

    /// The menu's own look is known; without it a shade of ours stands in.
    pub fn is_known(&self) -> bool {
        !self.menus.is_empty()
    }
}

fn named(effects: &[u32]) -> String {
    effects.iter().map(|effect| format!("{effect:08x}")).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const RAIN: u32 = 1;
    const BLUR: u32 = 2;
    const EDGES: u32 = 3;
    const HIT: u32 = 4;

    /// What plays, and whether it is fading out.
    #[derive(Default)]
    struct Game {
        playing: RefCell<Vec<(u32, bool)>>,
        stopped: RefCell<Vec<u32>>,
        asked: RefCell<usize>,
    }

    impl Effects for Game {
        fn playing(&self) -> Vec<u32> {
            self.playing.borrow().iter().map(|(effect, _)| *effect).collect()
        }
        fn is_playing(&self, effect: u32) -> bool {
            self.playing.borrow().iter().any(|(known, fading)| *known == effect && !fading)
        }
        fn play(&self, effect: u32) {
            *self.asked.borrow_mut() += 1;
            self.playing.borrow_mut().retain(|(known, _)| *known != effect);
            self.playing.borrow_mut().push((effect, false));
        }
        fn stop(&self, effect: u32) {
            self.stopped.borrow_mut().push(effect);
            self.playing.borrow_mut().iter_mut().filter(|(known, _)| *known == effect).for_each(|(_, fading)| *fading = true);
        }
    }

    fn set(game: &Game, effects: &[(u32, bool)]) {
        *game.playing.borrow_mut() = effects.to_vec();
    }

    #[test]
    fn the_menus_effects_are_found_kept_and_given_back() {
        let (game, mut backdrop, start) = (Game::default(), Backdrop::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        set(&game, &[(RAIN, false)]);
        assert_eq!(backdrop.frame(&game, false, false, at(0)), None);
        // The menu opens: its two effects, and a hit that passes.
        set(&game, &[(RAIN, false), (BLUR, false), (EDGES, false), (HIT, false)]);
        for ms in (1000..1160).step_by(33) {
            backdrop.frame(&game, true, false, at(ms));
        }
        assert!(!backdrop.is_known());
        set(&game, &[(RAIN, false), (BLUR, false), (EDGES, false)]);
        for ms in (1200..1500).step_by(33) {
            backdrop.frame(&game, true, false, at(ms));
        }
        assert_eq!(backdrop.menus, [BLUR, EDGES]);
        // Let go: the game fades them out, and in that same frame they are asked for again.
        set(&game, &[(RAIN, false), (BLUR, true), (EDGES, true)]);
        assert_eq!(backdrop.frame(&game, false, true, at(1533)).unwrap(), "00000002 00000003");
        assert!(game.is_playing(BLUR) && game.is_playing(EDGES));
        for ms in (1566..9000).step_by(33) {
            assert_eq!(backdrop.frame(&game, false, true, at(ms)), None);
        }
        assert_eq!(*game.asked.borrow(), 2);
        // Closed: ours are stopped, once, and never the rain.
        backdrop.frame(&game, false, false, at(9000));
        backdrop.frame(&game, false, false, at(9033));
        assert_eq!(*game.stopped.borrow(), [BLUR, EDGES]);
        // Still fading when the menu is opened again at once: they are still known as the menu's.
        for ms in (9100..9700).step_by(33) {
            backdrop.frame(&game, true, false, at(ms));
        }
        assert_eq!(backdrop.menus, [BLUR, EDGES]);
    }

    #[test]
    fn a_game_that_is_slow_to_take_it_up_is_not_flooded_and_nothing_known_stops_nothing() {
        struct Deaf(RefCell<usize>);
        impl Effects for Deaf {
            fn playing(&self) -> Vec<u32> {
                vec![BLUR]
            }
            fn is_playing(&self, _: u32) -> bool {
                false
            }
            fn play(&self, _: u32) {
                *self.0.borrow_mut() += 1;
            }
            fn stop(&self, _: u32) {}
        }
        let (deaf, start) = (Deaf(RefCell::new(0)), Instant::now());
        let mut backdrop = Backdrop { menus: vec![BLUR], ..Backdrop::default() };
        for ms in (0..990).step_by(33) {
            backdrop.frame(&deaf, false, true, start + Duration::from_millis(ms));
        }
        assert!((5..=7).contains(&*deaf.0.borrow()));
        // Opened before anything was seen without a menu: nothing is taken for the menu's.
        let (game, mut unsure) = (Game::default(), Backdrop::default());
        set(&game, &[(RAIN, false)]);
        for ms in (0..600).step_by(33) {
            unsure.frame(&game, true, false, start + Duration::from_millis(ms));
        }
        assert!(unsure.frame(&game, false, true, start + Duration::from_millis(633)).unwrap().starts_with("none found") && !unsure.is_known());
        unsure.frame(&game, false, false, start + Duration::from_millis(700));
        assert!(game.stopped.borrow().is_empty() && *game.asked.borrow() == 0);
    }
}

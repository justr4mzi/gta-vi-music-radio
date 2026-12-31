//! The game kept slow while the panel stays open by itself, as its own radio menu keeps it slow while that
//! is held open: without this the car drove on at full speed behind the panel as soon as the menu's
//! button was let go. The camera and the car are held still as well: the camera does not follow the game's
//! speed, and turned as fast as ever.

use std::time::{Duration, Instant};

use crate::larp::{action, name_hash, sprite};
use crate::vicehook;

/// `MISC::SET_TIME_SCALE(scale)` and `MISC::_GET_SCRIPT_TIME_SCALE() -> f32` on 1.0.2.1.
const SET_TIME_SCALE: u64 = 0xAF7A_B7A9_697D_509F;
const GET_TIME_SCALE: u64 = 0xAC6F_A543_38A2_1472;
/// The speed the game gives its own radio menu; what it was seen to give is taken over it. Never 0: the
/// game locks its clock at that.
const SLOW: f32 = 0.1;
const SLOWEST: f32 = 0.02;
const LEAST_SLOW: f32 = 0.5;
const FULL: f32 = 1.0;
/// `PAD::DISABLE_CONTROL_ACTION(set, action, for this frame)`.
const DISABLE_CONTROL_ACTION: u64 = 0xF863_0943_0166_4992;
/// What the listener's other buttons and sticks do in a vehicle and on foot: none of it while they choose.
/// All of these stand in the exe's action table (`tools/actions.py`). The whole table is held where it can
/// be read (`larp::action::all`): a pad ViceHook does not hold back opened the phone with the D-pad's Up.
/// These are what is held without it, and never the pause menu.
const HELD: [&str; 131] = [
    "INPUT_LOOK_LR", "INPUT_LOOK_UD", "INPUT_LOOK_UP_ONLY", "INPUT_LOOK_DOWN_ONLY", "INPUT_LOOK_LEFT_ONLY", "INPUT_LOOK_RIGHT_ONLY", "INPUT_LOOK_BEHIND", "INPUT_NEXT_CAMERA",
    "INPUT_CINEMATIC_CAM", "INPUT_CINEMATIC_CAM_UD", "INPUT_CINEMATIC_CAM_LR", "INPUT_MOVE_LR", "INPUT_MOVE_UD", "INPUT_MOVE_UP_ONLY", "INPUT_MOVE_DOWN_ONLY", "INPUT_MOVE_LEFT_ONLY",
    "INPUT_MOVE_RIGHT_ONLY", "INPUT_SPRINT", "INPUT_JUMP", "INPUT_ENTER", "INPUT_ATTACK", "INPUT_AIM", "INPUT_DUCK", "INPUT_COVER",
    "INPUT_COVER_AIM", "INPUT_DIVE", "INPUT_RELOAD", "INPUT_PICKUP", "INPUT_TALK", "INPUT_DETONATE", "INPUT_TOGGLE_HOLSTER", "INPUT_SPECIAL_ABILITY",
    "INPUT_SWITCH_SHOULDER", "INPUT_SNIPER_ZOOM", "INPUT_SURRENDER", "INPUT_SELECT_NEXT_WEAPON", "INPUT_SELECT_PREV_WEAPON", "INPUT_OPEN_WHEEL_MENU", "INPUT_CHARACTER_WHEEL", "INPUT_SWITCH_CHARACTER",
    "INPUT_CONTEXT", "INPUT_CONTEXT_SECONDARY", "INPUT_CONTEXT_A", "INPUT_CONTEXT_B", "INPUT_CONTEXT_X", "INPUT_CONTEXT_Y", "INPUT_CONTEXT_LT", "INPUT_CONTEXT_RT",
    "INPUT_LOOT", "INPUT_LOOT2", "INPUT_LOOT3", "INPUT_MELEE_ATTACK", "INPUT_MELEE_ATTACK_LIGHT", "INPUT_MELEE_ATTACK_HEAVY", "INPUT_MELEE_BLOCK", "INPUT_MELEE_GRAPPLE",
    "INPUT_VEH_MOVE_LR", "INPUT_VEH_MOVE_UD", "INPUT_VEH_MOVE_UP_ONLY", "INPUT_VEH_MOVE_DOWN_ONLY", "INPUT_VEH_MOVE_LEFT_ONLY", "INPUT_VEH_MOVE_RIGHT_ONLY", "INPUT_VEH_GUN_LR", "INPUT_VEH_GUN_UD",
    "INPUT_VEH_AIM", "INPUT_VEH_ATTACK", "INPUT_VEH_RELOAD", "INPUT_VEH_TOGGLE_HOLSTER", "INPUT_VEH_ACCELERATE", "INPUT_VEH_BRAKE", "INPUT_VEH_DUCK", "INPUT_VEH_HEADLIGHT",
    "INPUT_VEH_EXIT", "INPUT_VEH_HANDBRAKE", "INPUT_VEH_HORN", "INPUT_VEH_ROOF", "INPUT_VEH_JUMP", "INPUT_VEH_SHUFFLE", "INPUT_VEH_PASSENGER_AIM", "INPUT_VEH_PASSENGER_ATTACK",
    "INPUT_VEH_SELECT_NEXT_WEAPON", "INPUT_VEH_SELECT_PREV_WEAPON", "INPUT_VEH_CAR_ACCELERATE", "INPUT_VEH_CAR_BRAKE", "INPUT_VEH_CAR_AIM", "INPUT_VEH_CAR_ATTACK", "INPUT_VEH_BOAT_ACCELERATE", "INPUT_VEH_BOAT_BRAKE",
    "INPUT_VEH_BOAT_AIM", "INPUT_VEH_BOAT_ATTACK", "INPUT_VEH_FLY_THROTTLE_UP", "INPUT_VEH_FLY_THROTTLE_DOWN", "INPUT_VEH_FLY_YAW_LEFT", "INPUT_VEH_FLY_YAW_RIGHT", "INPUT_VEH_FLY_ROLL_LR", "INPUT_VEH_FLY_PITCH_UD",
    "INPUT_PHONE", "INPUT_CELLPHONE_CANCEL", "INPUT_MAP", "INPUT_HUD_SPECIAL", "INPUT_MULTIPLAYER_INFO", "INPUT_FEED_INTERACT", "INPUT_DROP_WEAPON", "INPUT_VEH_NEXT_RADIO",
    "INPUT_VEH_PREV_RADIO", "INPUT_VEH_NEXT_RADIO_TRACK", "INPUT_VEH_PREV_RADIO_TRACK", "INPUT_SCRIPT_PAD_UP", "INPUT_SCRIPT_PAD_DOWN", "INPUT_SCRIPT_PAD_LEFT", "INPUT_SCRIPT_PAD_RIGHT", "INPUT_SCRIPT_RDOWN",
    "INPUT_SCRIPT_RRIGHT", "INPUT_SCRIPT_RLEFT", "INPUT_SCRIPT_RUP", "INPUT_SCRIPT_SELECT", "INPUT_FRONTEND_ACCEPT", "INPUT_FRONTEND_CANCEL", "INPUT_FRONTEND_UP", "INPUT_FRONTEND_DOWN",
    "INPUT_FRONTEND_LEFT", "INPUT_FRONTEND_RIGHT", "INPUT_FRONTEND_RDOWN", "INPUT_FRONTEND_RRIGHT", "INPUT_FRONTEND_RLEFT", "INPUT_FRONTEND_RUP", "INPUT_FRONTEND_SELECT",
    "INPUT_VEH_FLY_ATTACK", "INPUT_VEH_SUB_PITCH_UD", "INPUT_VEH_SUB_THROTTLE_UP", "INPUT_VEH_SUB_THROTTLE_DOWN",
];
/// So many frames are timed; longer than this each, and only the ones of `HELD` are held.
const TIMED: u32 = 60;
const TOO_LONG: Duration = Duration::from_micros(1500);
/// The shade that stands in where the game's own look behind its menu cannot be had: how dark in the
/// middle and at the edges, of 255 (measured in the game's menu: 7 and 25 percent).
const SHADE: [f32; 2] = [18.0, 64.0];
const SHADE_SIZE: u32 = 64;

#[derive(Default)]
pub struct Slow {
    on: bool,
    speed: Option<f32>,
    shade: Option<sprite::Picture>,
    /// The game's actions held while the panel stays; put together when first wanted.
    held: Vec<u32>,
    /// How long holding them took in the first frames, and in how many.
    took: (Duration, u32),
}

impl Slow {
    /// The speed the game's own menu had: the panel's from now on.
    pub fn as_in_the_menu(&mut self, speed: Option<f32>) {
        self.speed = speed.filter(|speed| (SLOWEST..=LEAST_SLOW).contains(speed)).or(self.speed);
    }

    /// Each frame, `wanted`: the panel stays open. Script thread only.
    pub fn frame(&mut self, wanted: bool) {
        let turned = self.on != wanted;
        if let Some(scale) = self.step(wanted) {
            let before = if turned { read() } else { 0.0 };
            vicehook::native(SET_TIME_SCALE, &[u64::from(scale.to_bits())]);
            if turned {
                vicehook::log(&format!("Spotify: stay: the game is {} (its speed was {before:.2}, is {:.2})", if wanted { "slowed down" } else { "at full speed again" }, read()));
            }
        }
    }

    /// Keeps every button and stick of the listener's from the game for this frame, the pause menu's aside:
    /// with the panel up, and until the button that closed it is let go. Script thread only.
    pub fn hold(&mut self) {
        if self.held.is_empty() {
            self.held = action::all();
            let whole = !self.held.is_empty();
            if !whole {
                self.held = HELD.iter().map(|name| name_hash(name)).collect();
            }
            vicehook::log(&format!("Spotify: stay: {} actions of the game are held{}", self.held.len(), if whole { ", all but its pause menu" } else { ": its table of them was not found" }));
        }
        let began = Instant::now();
        for held in &self.held {
            vicehook::native(DISABLE_CONTROL_ACTION, &[0, u64::from(*held), 1]);
        }
        if self.took.1 < TIMED {
            self.took = (self.took.0 + began.elapsed(), self.took.1 + 1);
            if self.took.1 == TIMED {
                let each = self.took.0 / TIMED;
                vicehook::log(&format!("Spotify: stay: holding them takes {:.2} ms a frame", each.as_secs_f64() * 1000.0));
                if each > TOO_LONG {
                    self.held = HELD.iter().map(|name| name_hash(name)).collect();
                }
            }
        }
    }

    /// Darkens the game for this frame: drawn before the panel, which lies on it.
    pub fn shade(&mut self) {
        if self.shade.is_none() {
            self.shade = sprite::Picture::set("spotify_radio_shade", SHADE_SIZE, SHADE_SIZE, &shade());
        }
        if let Some(shade) = self.shade {
            sprite::draw(shade, [0.0, 0.0, 1.0, 1.0], [255; 4], [0.0, 0.0, 1.0, 1.0]);
        }
    }

    /// The speed to set in this frame, if any: the slow one in every frame, since the game's scripts may
    /// set theirs, and the full one once. Never the one from before: with the menu just let go that may
    /// still be the menu's own slow one, and the game would stay slow.
    fn step(&mut self, wanted: bool) -> Option<f32> {
        let was = std::mem::replace(&mut self.on, wanted);
        match (was, wanted) {
            (_, true) => Some(self.speed.unwrap_or(SLOW)),
            (true, false) => Some(FULL),
            (false, false) => None,
        }
    }
}

/// Black, clearer in the middle than at the edges.
fn shade() -> Vec<u8> {
    let middle = (SHADE_SIZE - 1) as f32 / 2.0;
    let away = |at: u32| (at as f32 - middle) / middle;
    (0..SHADE_SIZE * SHADE_SIZE).flat_map(|at| {
        let far = (away(at % SHADE_SIZE).powi(2) + away(at / SHADE_SIZE).powi(2)).min(1.0);
        [0, 0, 0, (SHADE[0] + (SHADE[1] - SHADE[0]) * far).round() as u8]
    }).collect()
}

/// The game's speed right now, as its scripts set it.
pub fn read() -> f32 {
    f32::from_bits(vicehook::native(GET_TIME_SCALE, &[])[0] as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_slow_while_wanted_and_given_its_speed_back_once() {
        let mut slow = Slow::default();
        assert_eq!([false, true, true, false, false, true, false].map(|wanted| slow.step(wanted)), [None, Some(SLOW), Some(SLOW), Some(FULL), None, Some(SLOW), Some(FULL)]);
        assert!(SLOW >= 0.01);
        // The game's own speed for its menu, and nothing that would stop it or not slow it.
        slow.as_in_the_menu(Some(0.2));
        assert_eq!((slow.step(true), slow.step(false)), (Some(0.2), Some(FULL)));
        for no in [None, Some(0.0), Some(1.0), Some(f32::NAN)] {
            slow.as_in_the_menu(no);
            assert_eq!((slow.step(true), slow.step(false)), (Some(0.2), Some(FULL)));
        }
    }

    #[test]
    fn the_shade_is_clear_in_the_middle_and_every_action_is_held_once() {
        let shade = shade();
        let alpha = |x: u32, y: u32| shade[((y * SHADE_SIZE + x) * 4 + 3) as usize];
        assert!(alpha(32, 32) <= 19 && alpha(0, 32) >= 63 && alpha(0, 0) == 64 && alpha(32, 63) >= 63);
        let mut names = HELD.map(name_hash).to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), HELD.len());
        assert!(!HELD.iter().any(|name| name.contains("PAUSE")));
    }
}

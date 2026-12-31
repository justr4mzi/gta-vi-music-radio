//! The game's screen effects (its "AnimPostFX"): which play right now, read from the game's own list, and
//! the natives that play and stop one by the hash of its name.

use super::memory::{image, matches, read};
use crate::backdrop::Effects;
use crate::vicehook;

const IS_PLAYING: u64 = 0x651F_95D8_1107_C58A;
const PLAY: u64 = 0x4750_A74C_6472_A2B3;
const STOP: u64 = 0x0A91_EC79_125A_3413;

/// The game's search for a playing effect by its name, which is where the list's layout is from: with
/// other code there it is another build, and the list is left alone.
const FIND: u64 = 0x028E_0010;
const FIND_CODE: [u8; 36] = [
    0x56, 0x48, 0x83, 0xec, 0x20, 0x89, 0xce, 0xe8, 0x14, 0x0c, 0x8a, 0x02, 0x48, 0x8d, 0x15, 0xdd, 0x60, 0x29, 0x08, 0x85, 0xc0, 0x48, 0x8b, 0x82, 0x68, 0x01, 0x00, 0x00, 0x0f, 0x9e, 0xc1, 0x48, 0x81, 0xc2, 0x70, 0x01,
];
const EFFECTS: u64 = 0x0AB7_6100;
const FIRST: u64 = 0x168;
const END: u64 = 0x170;
const NEXT: u64 = 0x108;
/// More than this is no list.
const MOST: usize = 64;

pub struct GameEffects;

impl Effects for GameEffects {
    fn playing(&self) -> Vec<u32> {
        static SAME: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let same = *SAME.get_or_init(|| {
            let same = matches(image(FIND), &FIND_CODE);
            if !same {
                vicehook::log("the game's screen effects cannot be read on this build: a shade of ours behind the panel");
            }
            same
        });
        if same { listed(image(EFFECTS), |at| read(at)) } else { Vec::new() }
    }

    fn is_playing(&self, effect: u32) -> bool {
        vicehook::native(IS_PLAYING, &[u64::from(effect)])[0] & 0xFF != 0
    }

    fn play(&self, effect: u32) {
        vicehook::native(PLAY, &[u64::from(effect)]);
    }

    fn stop(&self, effect: u32) {
        vicehook::native(STOP, &[u64::from(effect)]);
    }
}

/// The names in the list at `effects`: each entry points to its data, whose first word is the name. The
/// game changes the list on a thread of its own, so every step may find nothing there; a list that does
/// not come to its end is not believed.
fn listed(effects: u64, word: impl Fn(u64) -> Option<u64>) -> Vec<u32> {
    let mut names = Vec::new();
    let Some(mut at) = word(effects + FIRST) else {
        return names;
    };
    for _ in 0..MOST {
        if at == effects + END {
            return names;
        }
        let name = word(at).and_then(&word).and_then(&word).map(|name| name as u32);
        let (Some(name), Some(next)) = (name, word(at + NEXT)) else {
            return Vec::new();
        };
        if name != 0 && !names.contains(&name) {
            names.push(name);
        }
        at = next;
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn the_list_is_walked_to_its_end_and_a_broken_one_gives_nothing() {
        let list = 0x1000;
        let mut memory = HashMap::from([(list + FIRST, 0x5000), (0x5000, 0x6000), (0x6000, 0x7000), (0x7000, 0xFFFF_FFFF_0000_00AAu64), (0x5000 + NEXT, 0x5200), (0x5200, 0x6100), (0x6100, 0x7100), (0x7100, 0xBB), (0x5200 + NEXT, list + END)]);
        assert_eq!(listed(list, |at| memory.get(&at).copied()), [0xAA, 0xBB]);
        // In a ring that never ends, or with an entry gone meanwhile.
        memory.insert(0x5200 + NEXT, 0x5000);
        assert!(listed(list, |at| memory.get(&at).copied()).is_empty());
        memory.remove(&0x6100);
        assert!(listed(list, |at| memory.get(&at).copied()).is_empty());
        // Empty, and not there at all.
        assert!(listed(list, |at| (at == list + FIRST).then_some(list + END)).is_empty() && listed(list, |_| None).is_empty());
    }
}

//! The game's own control actions, read as the game reads them: an action is pressed only where the game
//! gives its button that meaning, whichever pad or key it is on.

use crate::vicehook;

/// `PAD::IS_CONTROL_PRESSED(pad, action) -> bool` on 1.0.2.1.
const IS_CONTROL_PRESSED: u64 = 0x6A8D_A5B5_0C5D_E432;
/// The radio's actions, by the hash of their names: INPUT_VEH_NEXT_RADIO, INPUT_VEH_PREV_RADIO,
/// INPUT_VEH_NEXT_RADIO_TRACK, INPUT_VEH_PREV_RADIO_TRACK. All four stand in the exe's action table
/// (`tools/actions.py`); the build has no action for the radio menu itself.
const RADIO: [u32; 4] = [0x22E0_F7E7, 0x9785_CE13, 0xF7FA_2DDC, 0x0A94_C4FF];

/// The exe's table of its control actions (hashes of their names, in .rdata), and how many it holds.
const TABLE: u64 = 0x0619_1240;
const ACTIONS: usize = 858;
/// What stays the game's while the panel is up: its pause menu.
const LEFT_TO_THE_GAME: [&str; 2] = ["INPUT_FRONTEND_PAUSE", "INPUT_FRONTEND_PAUSE_ALTERNATE"];

/// Every action of the game but the pause menu's, read from the table; empty when it does not stand there.
pub fn all() -> Vec<u32> {
    let found = super::memory::read_all::<u32>(super::memory::image(TABLE), ACTIONS).unwrap_or_default();
    without_pause(found)
}

fn without_pause(found: Vec<u32>) -> Vec<u32> {
    let pause = LEFT_TO_THE_GAME.map(super::name_hash);
    let is_it = pause.iter().chain(&RADIO).all(|known| found.contains(known)) && !found.contains(&0);
    if is_it { found.into_iter().filter(|action| !pause.contains(action)).collect() } else { Vec::new() }
}

/// The radio's actions that are pressed right now, one bit each in the order above. Script thread only.
/// Nothing pressed is also the answer where natives cannot be called.
pub fn radio() -> u8 {
    RADIO.iter().enumerate().fold(0, |pressed, (bit, action)| pressed | (u8::from(vicehook::native(IS_CONTROL_PRESSED, &[0, u64::from(*action)])[0] & 0xFF != 0) << bit))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_believed_only_when_it_is_the_games() {
        let pause = LEFT_TO_THE_GAME.map(super::super::name_hash);
        let table: Vec<u32> = pause.into_iter().chain(RADIO).chain([7, 8, 9]).collect();
        let held = without_pause(table.clone());
        assert_eq!(held.len(), table.len() - 2);
        assert!(!held.iter().any(|action| pause.contains(action)));
        assert!(without_pause(table[1..].to_vec()).is_empty() && without_pause(vec![0; 9]).is_empty() && without_pause(Vec::new()).is_empty());
    }
}

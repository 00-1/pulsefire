//! Fixed foveation policy (XR_FB_foveation + fragment density map).
//!
//! The renderer binds the runtime's density map; this picks how strong it
//! is per screen. Level changes are visible, so they only happen on screen
//! transitions, and Play/Pause share a level so resuming never pops.

use pulsefire_game::Screen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Medium,
}

impl Level {
    /// `XrFoveationLevelFB` value.
    pub fn raw(self) -> i32 {
        match self {
            Level::Low => 1,
            Level::Medium => 2,
        }
    }
}

/// MEDIUM where the GPU works hardest (gameplay: particles, tracers, 4x
/// MSAA at up to 120 Hz); LOW in menus, which are cheap and need their
/// small bitmap text sharp across the panel.
pub fn level_for(screen: Screen) -> Level {
    match screen {
        Screen::Playing | Screen::Paused | Screen::Replay => Level::Medium,
        // Menus, results, calibration and any screen added later.
        _ => Level::Low,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_and_pause_share_a_level_menus_stay_sharp() {
        assert_eq!(level_for(Screen::Playing), Level::Medium);
        assert_eq!(level_for(Screen::Paused), level_for(Screen::Playing));
        assert_eq!(level_for(Screen::Replay), Level::Medium);
        for s in [Screen::Title, Screen::Welcome, Screen::SongSelect, Screen::Settings, Screen::Results, Screen::Calibrate] {
            assert_eq!(level_for(s), Level::Low);
        }
        assert_eq!((Level::Low.raw(), Level::Medium.raw()), (1, 2));
    }
}

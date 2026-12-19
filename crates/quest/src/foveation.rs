//! Fixed foveation policy (XR_FB_foveation + fragment density map).
//!
//! The renderer binds the runtime's density map; this picks how strong it
//! is per screen. Level changes are visible, so they happen on screen
//! transitions, and Play/Pause share a level so resuming never pops. The one
//! exception is a GPU that misses frames in a song (`quality`).

use pulsefire_game::Screen;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Low,
    Medium,
    High,
}

impl Level {
    /// `XrFoveationLevelFB` value.
    pub fn raw(self) -> i32 {
        match self {
            Level::Low => 1,
            Level::Medium => 2,
            Level::High => 3,
        }
    }
}

/// MEDIUM where the GPU works hardest (gameplay: particles, tracers, 4x
/// MSAA at up to 120 Hz); LOW in menus, which are cheap and need their
/// small bitmap text sharp across the panel. `strong` is a GPU that cannot
/// hold the frame rate at MEDIUM.
pub fn level_for(screen: Screen, strong: bool) -> Level {
    match screen {
        Screen::Playing | Screen::Paused | Screen::Replay if strong => Level::High,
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
        assert_eq!(level_for(Screen::Playing, false), Level::Medium);
        assert_eq!(level_for(Screen::Paused, false), level_for(Screen::Playing, false));
        assert_eq!(level_for(Screen::Replay, false), Level::Medium);
        for s in [Screen::Title, Screen::Welcome, Screen::SongSelect, Screen::Settings, Screen::Results, Screen::Calibrate] {
            assert_eq!([false, true].map(|strong| level_for(s, strong)), [Level::Low; 2]);
        }
        for s in [Screen::Playing, Screen::Paused, Screen::Replay] {
            assert_eq!(level_for(s, true), Level::High);
        }
        assert_eq!([Level::Low, Level::Medium, Level::High].map(Level::raw), [1, 2, 3]);
    }
}

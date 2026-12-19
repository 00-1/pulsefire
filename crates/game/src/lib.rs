//! Pulsefire front end, platform-free: menus driven by laser pointers and
//! the thumbstick, the player profile (settings, best scores, atomic save),
//! stars and unlocks. Renders as world-space boxes so the Quest host can
//! draw it with its existing instanced cube mesh.

pub mod aim;
pub mod authored;
pub mod calib;
pub mod catalogue;
pub mod font;
pub mod icon;
pub mod menu;
pub mod missions;
pub mod practice;
pub mod profile;
pub mod progress;
pub mod snapshot;
pub mod tutorial;
pub mod ui;

pub use menu::{Act, AudioFault, Command, Feedback, FrontEnd, MenuInput, Screen, SettingsGroup};
pub use profile::{Key, Profile, Settings};
pub use progress::{RunResult, SongInfo};
pub use ui::Quad;

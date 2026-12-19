//! Pulsefire core: everything that decides *what happened* in a song, with no
//! platform, audio-device or graphics dependency. All timing is in integer
//! song frames (audio sample frames since song frame zero) so judgement is
//! tied to the audio clock, never to render frame time.

pub mod autoplay;
pub mod calibration;
pub mod chart;
pub mod clock;
pub mod geom;
pub mod input;
pub mod judge;
pub mod knobs;
pub mod modifier;
pub mod obstacle;
pub mod pace;
pub mod rating;
pub mod replay;
pub mod score;
pub mod sha256;
pub mod tempo;

pub use chart::{Chart, ChartError, Hand, Note, NoteKind, Shape};
pub use judge::{Input, InputKind, Judge, Judgement, Outcome, Part, Shot, Windows};
pub use replay::Replay;
pub use score::{Grade, ScoreState};
pub use tempo::TempoMap;

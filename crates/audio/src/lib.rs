//! Pulsefire audio: a device-free procedural synth and sequencer.
//!
//! * [`song`] generates original music from a seed and derives every
//!   difficulty's chart from the same event schedule (one source of truth).
//! * [`mixer::Mixer`] renders interleaved stereo f32 in arbitrary block sizes,
//!   sample-accurately splitting at scheduled events. It never allocates,
//!   locks or logs inside `render`, so the same code can run in an AAudio
//!   callback on Quest and offline in CI.
//! * [`queue::SfxQueue`] is a bounded lock-free SPSC queue for gameplay
//!   feedback one-shots; overflow is dropped and counted.

pub mod ambience;
pub mod body;
pub mod flow;
pub mod heat;
pub mod kit;
pub mod mixer;
pub mod queue;
mod reverb;
pub mod rng;
pub mod song;
pub mod space;
pub mod speaker;
pub mod synth;
pub mod wav;

pub use mixer::Mixer;
pub use queue::{SfxCmd, SfxQueue};
pub use song::{Song, SongSpec};
pub use synth::Instr;

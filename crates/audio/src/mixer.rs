//! Real-time mixer: scheduled music + immediate feedback one-shots.

use crate::ambience::Ambience;
use crate::body::HitBodies;
use crate::heat::LAYERS;
use crate::queue::{SfxCmd, SfxQueue};
use crate::reverb::Reverb;
use crate::space::{self, Space};
use crate::speaker::SpeakerStage;
use crate::synth::thump::Thumps;
use crate::synth::{midi_to_hz, Charge, Gunship, Instr, ObstacleCue, Patch, Sfx, Voice, SFX_TAIL_SECS};
use pulsefire_core::knobs::{self, Knob};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;

/// Lock-free controls written by gameplay/UI threads and read by the mixer
/// once per callback. Floating point values are stored as bits.
pub struct MixerControls {
    music_gain: AtomicU32,
    sfx_gain: AtomicU32,
    warnings_muted: AtomicBool,
    entrances: Arc<AtomicU32>,
    sweep: AtomicU64,
    speaker: AtomicBool,
    /// Soundscape: bed in the top byte, level (of 2^24 - 1) below it.
    ambience: AtomicU32,
    /// Highest song layer that may sound (`heat`).
    heat: AtomicU8,
    /// Whether effects are placed by `space` instead of their pan.
    placed: AtomicBool,
    /// The way the head faces, in radians to the right.
    facing: AtomicU32,
    bodies: HitBodies,
}

const AMBIENCE_FULL: f32 = 0xFF_FFFF as f32;

/// Cutoff at or above which the music low-pass is bypassed.
pub const LOWPASS_OPEN_HZ: f32 = 18_000.0;
/// Music low-pass target when a run ends in failure.
pub const FAIL_SWEEP_HZ: f32 = 150.0;

impl Default for MixerControls {
    fn default() -> Self {
        MixerControls {
            music_gain: AtomicU32::new(1.0f32.to_bits()),
            sfx_gain: AtomicU32::new(1.0f32.to_bits()),
            warnings_muted: AtomicBool::new(false),
            entrances: Arc::new(AtomicU32::new(0)),
            sweep: AtomicU64::new(u64::from(20_000.0f32.to_bits())),
            speaker: AtomicBool::new(false),
            ambience: AtomicU32::new(0),
            heat: AtomicU8::new(0),
            placed: AtomicBool::new(false),
            facing: AtomicU32::new(0),
            bodies: HitBodies::default(),
        }
    }
}

/// A level as 0..=1; NaN is silence.
fn unit(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(0.0, 1.0) }
}

/// The game may pause during a timestamp gap, or resume on a new audio
/// device. Keep just the old stream's entrance count alive across either.
pub struct BossEntrance {
    count: Arc<AtomicU32>,
    before: u32,
}

impl BossEntrance {
    /// The mixer crossed the cue, even if a higher priority sound won.
    pub fn reached(&self) -> bool {
        self.count.load(Ordering::Relaxed) != self.before
    }
}

impl MixerControls {
    /// Take before posting a fight. Only the callback advances the count.
    pub fn next_entrance(&self) -> BossEntrance {
        BossEntrance { count: self.entrances.clone(), before: self.entrances.load(Ordering::Relaxed) }
    }

    /// Settings volume for music, 0..=1 (smoothed by the mixer).
    pub fn set_music_volume(&self, v: f32) {
        self.music_gain.store(unit(v).to_bits(), Ordering::Relaxed);
    }
    /// Settings volume for feedback sounds, 0..=1.
    pub fn set_sfx_volume(&self, v: f32) {
        self.sfx_gain.store(unit(v).to_bits(), Ordering::Relaxed);
    }
    /// Suppress movement cues and the boss entrance while a failed run plays out.
    /// Loading or seeking a song restores them.
    pub fn mute_warnings(&self, muted: bool) {
        self.warnings_muted.store(muted, Ordering::Release);
    }
    pub fn warnings_muted(&self) -> bool {
        self.warnings_muted.load(Ordering::Acquire)
    }
    /// Sweep the music low-pass to `hz` over `ms` (exponential). Use e.g.
    /// `(150.0, 1500.0)` for the fail sweep, `(900.0, 200.0)` for a menu
    /// preview, and `open(300.0)` to restore.
    pub fn set_music_lowpass(&self, hz: f32, ms: f32) {
        if hz.is_finite() && ms.is_finite() {
            // One snapshot even when a recovery interrupts a danger sweep.
            let bits = u64::from(hz.clamp(40.0, 20_000.0).to_bits()) | (u64::from(ms.max(0.0).to_bits()) << 32);
            self.sweep.store(bits, Ordering::Relaxed);
        }
    }
    fn sweep(&self) -> (f32, f32) {
        let bits = self.sweep.load(Ordering::Relaxed);
        (f32::from_bits(bits as u32), f32::from_bits((bits >> 32) as u32))
    }
    pub fn open(&self, ms: f32) {
        self.set_music_lowpass(20_000.0, ms);
    }
    /// The bass stage for small speakers (see `speaker`); crossfades.
    pub fn set_speaker(&self, on: bool) {
        self.speaker.store(on, Ordering::Relaxed);
    }
    /// The sound of the world around the player (`ambience`): bed and level
    /// 0..=1. Follows the music volume; the mixer fades every change.
    pub fn set_ambience(&self, bed: u8, level: f32) {
        let level = (unit(level) * AMBIENCE_FULL) as u32;
        self.ambience.store(u32::from(bed) << 24 | level, Ordering::Relaxed);
    }
    /// How many of the song's layers play, 0..=`heat::LAYERS`. A new layer
    /// starts with its next note; a lost one fades out.
    pub fn set_heat(&self, heat: u8) {
        self.heat.store(heat, Ordering::Relaxed);
    }
    pub fn heat(&self) -> u8 {
        self.heat.load(Ordering::Relaxed)
    }
    /// Place effects around the head (`space`) instead of panning them.
    /// Counts from the next sound.
    pub fn set_placed(&self, on: bool) {
        self.placed.store(on, Ordering::Relaxed);
    }
    pub fn placed(&self) -> bool {
        self.placed.load(Ordering::Relaxed)
    }
    /// The way the head faces, in radians to the right of any fixed line.
    /// Placed sounds stay where they are as it turns.
    pub fn set_facing(&self, angle: f32) {
        if angle.is_finite() {
            self.facing.store(angle.to_bits(), Ordering::Relaxed);
        }
    }
    /// Hit notes waiting for their beat.
    pub fn bodies(&self) -> &HitBodies {
        &self.bodies
    }
    fn ambience(&self) -> (usize, f32) {
        let v = self.ambience.load(Ordering::Relaxed);
        ((v >> 24) as usize, (v & 0xFF_FFFF) as f32 / AMBIENCE_FULL)
    }
    pub fn speaker(&self) -> bool {
        self.speaker.load(Ordering::Relaxed)
    }
    fn get(a: &AtomicU32) -> f32 {
        f32::from_bits(a.load(Ordering::Relaxed))
    }
}

/// Music-bus low-pass with an exponential cutoff glide.
struct MasterFilter {
    cur: f64,
    target: f32,
    step: f64,
    remaining: u32,
    wet: f32,
    st: [[f32; 2]; 2],
}

impl MasterFilter {
    fn retarget(&mut self, target: f32, ms: f32, rate: u32) {
        if target == self.target {
            return;
        }
        self.target = target;
        if self.wet == 0.0 && target >= LOWPASS_OPEN_HZ {
            self.cur = f64::from(target);
            self.remaining = 0;
            return;
        }
        // Count samples explicitly. Even a small retarget whose multiplier
        // rounds to unity in f32 must arrive on time.
        self.remaining = ((ms * rate as f32 / 1000.0).round() as u32).max(1);
        self.step = (f64::from(target) / self.cur).powf(1.0 / f64::from(self.remaining));
    }

    #[inline]
    fn process(&mut self, buf: &mut [f32], dt: f32) {
        // Blend over 3 ms so switching to a cold filter or removing its
        // phase shift never steps the signal at a callback boundary.
        let delta = dt / 0.003;
        for fr in buf.chunks_exact_mut(2) {
            if self.remaining > 0 {
                self.remaining -= 1;
                self.cur = if self.remaining == 0 { f64::from(self.target) } else { self.cur * self.step };
            }
            let fc = self.cur as f32;
            if self.remaining == 0 && self.target >= LOWPASS_OPEN_HZ {
                self.wet = (self.wet - delta).max(0.0);
                if self.wet == 0.0 {
                    self.st = [[0.0; 2]; 2];
                    return;
                }
            } else {
                self.wet = (self.wet + delta).min(1.0);
            }
            for (x, st) in fr.iter_mut().zip(&mut self.st) {
                let filtered = crate::synth::svf_lp(st, *x, fc.min(LOWPASS_OPEN_HZ), 0.707, dt);
                *x += self.wet * (filtered - *x);
            }
        }
    }
}

/// High-pass on the music. It rests at [`LOW_CUT_HZ`], under anything the
/// headset or headphones play but in the way of the limiter. Under a riser it
/// climbs, thinning the build out until the drop brings the low end back.
struct LowCut {
    /// Song frames of the riser it follows.
    rise: (i64, i64),
    fc: f32,
    st: [[f32; 2]; 2],
}

/// The music's high-pass at rest (its top is the `RiseCut` knob).
const LOW_CUT_HZ: f32 = 30.0;
/// How fast it opens on the drop: quick enough for the kick to land whole.
const LOW_CUT_GLIDE_SECS: f32 = 0.001;

// Bound seek work even on arbitrary schedules. Two bars of catalogue
// notes (including heat) leave ample room for clicks and warnings.
const RISE_LOOKBACK: usize = 512;

impl LowCut {
    fn reset(&mut self) {
        *self = LowCut { rise: (0, 0), fc: LOW_CUT_HZ, st: [[0.0; 2]; 2] };
    }

    /// `first` is the song frame of the first sample in `buf`.
    fn process(&mut self, buf: &mut [f32], first: i64, dt: f32) {
        let glide = 1.0 - (-dt / LOW_CUT_GLIDE_SECS).exp();
        let (from, to) = self.rise;
        let top = knobs::get(Knob::RiseCut);
        for (frame, fr) in (first..).zip(buf.chunks_exact_mut(2)) {
            let target = if frame > from && frame < to {
                let k = (frame - from) as f32 / (to - from) as f32;
                LOW_CUT_HZ + (top - LOW_CUT_HZ) * k * k
            } else {
                LOW_CUT_HZ
            };
            self.fc += (target - self.fc) * glide;
            // Trapezoidal state-variable filter, Butterworth; tan(x) = x here.
            let g = core::f32::consts::PI * self.fc * dt;
            let a1 = 1.0 / (1.0 + g * (g + core::f32::consts::SQRT_2));
            for (x, st) in fr.iter_mut().zip(&mut self.st) {
                let v3 = *x - st[1];
                let v1 = a1 * (st[0] + g * v3);
                let v2 = st[1] + g * v1;
                *st = [2.0 * v1 - st[0], 2.0 * v2 - st[1]];
                *x -= core::f32::consts::SQRT_2 * v1 + v2;
            }
        }
    }
}

pub const MUSIC_VOICES: usize = 32;
/// GAME_DESIGN §8: at most 8 SFX voices at once (tails end within 120 ms,
/// so 8 covers a shot and a hit per hand on every 16th with room to spare).
pub const SFX_VOICES: usize = 8;
/// GAME_DESIGN §8: the SFX bus is high-passed here; the kick and bass own
/// the low end.
pub const SFX_HIGHPASS_HZ: f32 = 250.0;
/// A combo accent this close to a hit counts as the same tick (GAME_DESIGN §8).
pub const DUCK_WINDOW_SECS: f32 = 0.03;
/// Combo accents under a hit play 6 dB down.
pub const DUCK_GAIN: f32 = 0.5;
/// How far each kick pushes the bass and pads down (GAME_DESIGN §8: the
/// kick owns the low end), and how fast they come back.
const KICK_DUCK: f32 = 0.55;
const KICK_DUCK_SECS: f32 = 0.09;
/// Music is rendered in chunks of at most this many frames (send scratch size).
pub const MAX_CHUNK: usize = 1024;

/// From a hit's start until its room is 70 dB under it, and stopped.
const HIT_ROOM_SECS: f32 = 1.4;

// One millisecond of output at 48 kHz. Only the final feedback pass
// needs this granularity, leaving music synthesis in long runs.
const PICKUP_FRAMES: usize = 48;
/// Time constant of the declick tail left by a cut (`Mixer::seek`).
const DECLICK_SECS: f32 = 0.002;
/// Time constant of a song layer's fade when the multiplier that brought it
/// is lost, and the level at which its voices end.
const LAYER_FADE_SECS: f32 = 0.06;
const LAYER_SILENT: f32 = 1e-3;
/// Voices a song layer leaves free for the song.
const LAYER_RESERVE: usize = 8;
/// Longest supported delay time, seconds.
pub const MAX_DELAY_SECS: f32 = 2.0;

/// A sequencer event compiled to an absolute song frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameEvent {
    pub frame: i64,
    pub patch: Patch,
    /// Hz, or the number of a drum's `kit`.
    pub freq: f32,
    pub vel: f32,
    pub gate: f32,
    pub pan: f32,
    pub var: f32,
    /// 0 = the song itself; 1.. plays only at that heat or more (`heat`).
    pub layer: u8,
}

impl FrameEvent {
    fn gate_end(self, rate: u32) -> i64 {
        self.frame.saturating_add((self.gate * rate as f32) as i64)
    }

    /// Pan towards the opening, keeping the cue audible in both channels.
    pub fn obstacle(frame: i64, cue: ObstacleCue) -> Self {
        let pan = match cue {
            ObstacleCue::Left => -0.6,
            ObstacleCue::Right => 0.6,
            ObstacleCue::Duck | ObstacleCue::Slug => 0.0,
        };
        Self { frame, patch: Patch::Sfx(Sfx::Obstacle(cue)), freq: 0.0, vel: 0.9, gate: 0.0, pan, var: 0.0, layer: 0 }
    }

    /// The boss rises on the song clock, independently of input calibration.
    pub fn boss_rise(frame: i64, gain: f32) -> Self {
        Self { frame, patch: Patch::Sfx(Sfx::BossRise), freq: 0.0, vel: gain, gate: 0.0, pan: 0.0, var: 0.0, layer: 0 }
    }

    /// A gunship swoops in on the side it fires from.
    pub fn gunship(frame: i64, pan: f32) -> Self {
        Self { frame, patch: Patch::Sfx(Sfx::Gunship(Gunship::Swoop)), freq: 0.0, vel: 0.6, gate: 0.0, pan, var: 0.0, layer: 0 }
    }

    /// Count-in metronomes stay on the music bus. Gameplay cues use the
    /// SFX bus and wait until the callback containing their first sample.
    fn scheduled_sfx(self) -> Option<Sfx> {
        match self.patch {
            Patch::Sfx(s @ (Sfx::Obstacle(_) | Sfx::BossRise | Sfx::Gunship(_) | Sfx::Rush)) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixerStats {
    pub music_steals: u32,
    pub sfx_dropped_voices: u32,
}

// Keep one millisecond of the outgoing waveform, including its pan.
// Sum simultaneous releases into one buffer so repeated steals never
// increase the number of running voices or delay the incoming attack.
struct SfxRelease {
    samples: Box<[f32]>,
    read: usize,
}

impl SfxRelease {
    fn new(rate: u32) -> Self {
        let n = 2 * (rate as usize / 1000).max(2);
        Self { samples: vec![0.0; n].into_boxed_slice(), read: n }
    }

    fn add(&mut self, voice: &mut Voice, space: &mut Space, dt: f32, gain: f32, facing: f32) {
        if voice.age() == 0.0 {
            return; // Replaced in the same pickup, never heard.
        }
        let n = self.samples.len();
        if self.read != 0 {
            self.samples.copy_within(self.read.., 0);
            self.samples[n - self.read..].fill(0.0);
            self.read = 0;
        }
        let step = 1.0 / (n / 2 - 1) as f32;
        for (i, frame) in self.samples.chunks_exact_mut(2).enumerate() {
            let mut pair = [0.0; 2];
            space.render_add(voice, &mut pair, dt, facing);
            // Smoothstep has zero slope at both ends.
            let x = i as f32 * step;
            let g = gain * (1.0 - x * x * (3.0 - 2.0 * x));
            frame[0] += pair[0] * g;
            frame[1] += pair[1] * g;
        }
    }

    fn mix(&mut self, out: &mut [f32]) {
        let tail = &self.samples[self.read..];
        for (o, s) in out.iter_mut().zip(tail) {
            *o += s;
        }
        self.read += tail.len().min(out.len());
    }
}

pub struct Mixer {
    rate: u32,
    dt: f32,
    events: Arc<[FrameEvent]>,
    next: usize,
    /// Song frame of the next sample to be rendered (negative during pre-roll).
    frame: i64,
    playing: bool,
    /// Music fades from full at song frame `.0` to silence at `.1` (section
    /// loop tails); outside the span the music is untouched.
    fade: Option<(i64, i64)>,
    /// Music bus level of the last rendered frame (L, R).
    last: [f32; 2],
    /// What a cut left standing on the music bus, decaying to zero so the
    /// jump to silence (or to new material) does not click.
    declick: [f32; 2],
    /// Total frames rendered since creation (the device stream position).
    stream: i64,
    music: Box<[Voice]>,
    sfx: Box<[Voice]>,
    /// Where each of those stands.
    spaces: Box<[Space]>,
    /// The controls' `facing`, read once per callback.
    facing: f32,
    release: SfxRelease,
    sfx_hp: Biquad2,
    /// The low end of hits and shots, added after that filter.
    thumps: Thumps,
    drain_frames: usize,
    serial: u64,
    /// Start order of layer voices. Apart from `serial`, which seeds the noise
    /// voices: the song under the layers sounds the same at any heat.
    layer_serial: u64,
    queue: Arc<SfxQueue>,
    send: Box<[f32]>,
    room_send: Box<[f32]>,
    /// One song layer and its echo and room sends, before its gain.
    layer_bus: [Box<[f32]>; 3],
    /// Gain of each layer: 1 while its heat is reached, else fading to 0.
    layer_gain: [f32; LAYERS],
    /// Level of a tune note whose target is not hit yet (LAB: TUNE WAITS).
    tune_wait: f32,
    /// Scratch for the voices that dip under the kick.
    duck_bus: Box<[f32]>,
    /// Kick and bass on their own, for `speaker` (unused while it is off).
    kick_bus: Box<[f32]>,
    bass_bus: Box<[f32]>,
    speaker: SpeakerStage,
    ambience: Ambience,
    /// Current dip (0 = none), and where the last kick is pushing it.
    duck: f32,
    duck_target: f32,
    stroke_left: usize,
    stroke_depth: f32,
    delay: Delay,
    reverb: Reverb,
    /// The same room behind the hits, which are mixed after the music. It
    /// keeps running while the song is paused.
    hit_room: Reverb,
    /// Frames until it has died away.
    hit_room_left: usize,
    /// Tests of a hit's own sound do without the room.
    #[cfg(test)]
    pub(crate) dry_hits: bool,
    low_cut: LowCut,
    controls: Arc<MixerControls>,
    filter: MasterFilter,
    gains: [f32; 2],
    pub music_gain: f32,
    /// Per-song level match (`SongSpec::music_trim`), times `music_gain`.
    trim: f32,
    /// Longest tail of a timed feedback sound: [`SFX_TAIL_SECS`] or one 16th
    /// of the current song, whichever is shorter (GAME_DESIGN §8).
    sfx_tail: f32,
    pub sfx_gain: f32,
    pub stats: MixerStats,
    /// Keeps time and makes no sound (simulated players in tests).
    silent: bool,
}

/// Stereo 2nd-order Butterworth high- or low-pass (RBJ biquad, transposed
/// direct form II).
pub(crate) struct Biquad2 {
    b: [f32; 3],
    a: [f32; 2],
    z: [[f32; 2]; 2],
}

impl Biquad2 {
    pub(crate) fn highpass(fc: f32, rate: u32) -> Self {
        let w = core::f32::consts::TAU * fc / rate as f32;
        let (sn, cs) = w.sin_cos();
        let alpha = sn / (2.0 * core::f32::consts::FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 + cs) / 2.0 / a0;
        Biquad2 { b: [b0, -2.0 * b0, b0], a: [-2.0 * cs / a0, (1.0 - alpha) / a0], z: [[0.0; 2]; 2] }
    }

    pub(crate) fn lowpass(fc: f32, rate: u32) -> Self {
        let w = core::f32::consts::TAU * fc / rate as f32;
        let b0 = (1.0 - w.cos()) / 2.0 / (1.0 + w.sin() / (2.0 * core::f32::consts::FRAC_1_SQRT_2));
        // Same poles as the high-pass, other zeros.
        Biquad2 { b: [b0, 2.0 * b0, b0], ..Self::highpass(fc, rate) }
    }

    /// One sample of channel `c`.
    #[inline]
    pub(crate) fn run(&mut self, c: usize, x: f32) -> f32 {
        let (b, a, z) = (self.b, self.a, &mut self.z[c]);
        let y = b[0] * x + z[0];
        z[0] = b[1] * x - a[0] * y + z[1];
        z[1] = b[2] * x - a[1] * y;
        y
    }

    pub(crate) fn reset(&mut self) {
        self.z = [[0.0; 2]; 2];
    }

    /// Filters interleaved stereo in place.
    #[inline]
    fn process(&mut self, buf: &mut [f32]) {
        for fr in buf.chunks_exact_mut(2) {
            fr[0] = self.run(0, fr[0]);
            fr[1] = self.run(1, fr[1]);
        }
    }
}

/// A silent buffer whose pages are already mapped. Plain zeroed memory is
/// mapped on first use, which would be on the audio thread.
pub(crate) fn touched(len: usize) -> Box<[f32]> {
    let mut b = vec![0.0; len].into_boxed_slice();
    std::hint::black_box(&mut b).fill(0.0);
    b
}

/// Ping-pong stereo delay fed by per-instrument sends.
struct Delay {
    l: Box<[f32]>,
    r: Box<[f32]>,
    len: usize,
    pos: usize,
    /// Written since the last clear, from the start. The rest counts as
    /// silence, so a clear on the audio thread costs nothing.
    filled: usize,
    feedback: f32,
    wet: f32,
    damp: f32,
}

impl Delay {
    fn new(rate: u32) -> Self {
        let cap = (rate as f32 * MAX_DELAY_SECS) as usize + 1;
        Delay {
            l: touched(cap),
            r: touched(cap),
            len: (rate as f32 * 0.375) as usize,
            pos: 0,
            filled: 0,
            feedback: 0.38,
            wet: 0.55,
            damp: 0.0,
        }
    }

    fn clear(&mut self) {
        self.pos = 0;
        self.filled = 0;
        self.damp = 0.0;
    }

    /// Adds the echoes of `send` into `out`.
    #[inline]
    fn process(&mut self, send: &[f32], out: &mut [f32]) {
        for (s, o) in send.chunks_exact(2).zip(out.chunks_exact_mut(2)) {
            let (yl, yr) = if self.pos < self.filled {
                (self.l[self.pos], self.r[self.pos])
            } else {
                self.filled = self.pos + 1;
                (0.0, 0.0)
            };
            // Darken repeats so they sit behind the dry signal.
            self.damp += (yr - self.damp) * 0.35;
            self.l[self.pos] = (s[0] + s[1]) * 0.5 + self.damp * self.feedback;
            self.r[self.pos] = yl;
            o[0] += yl * self.wet;
            o[1] += yr * self.wet;
            self.pos += 1;
            if self.pos >= self.len {
                self.pos = 0;
            }
        }
    }
}

impl Mixer {
    pub fn new(rate: u32, queue: Arc<SfxQueue>) -> Self {
        Mixer {
            rate,
            dt: 1.0 / rate as f32,
            events: Arc::from(Vec::new()),
            next: 0,
            frame: 0,
            playing: false,
            fade: None,
            last: [0.0; 2],
            declick: [0.0; 2],
            stream: 0,
            music: vec![Voice::default(); MUSIC_VOICES].into_boxed_slice(),
            sfx: vec![Voice::default(); SFX_VOICES].into_boxed_slice(),
            spaces: vec![Space::default(); SFX_VOICES].into_boxed_slice(),
            facing: 0.0,
            release: SfxRelease::new(rate),
            sfx_hp: Biquad2::highpass(SFX_HIGHPASS_HZ, rate),
            thumps: Thumps::default(),
            drain_frames: 0,
            serial: 0,
            layer_serial: 0,
            queue,
            send: vec![0.0; 2 * MAX_CHUNK].into_boxed_slice(),
            room_send: vec![0.0; 2 * MAX_CHUNK].into_boxed_slice(),
            layer_bus: std::array::from_fn(|_| vec![0.0; 2 * MAX_CHUNK].into_boxed_slice()),
            layer_gain: [0.0; LAYERS],
            tune_wait: 1.0,
            duck_bus: vec![0.0; 2 * MAX_CHUNK].into_boxed_slice(),
            kick_bus: vec![0.0; 2 * MAX_CHUNK].into_boxed_slice(),
            bass_bus: vec![0.0; 2 * MAX_CHUNK].into_boxed_slice(),
            speaker: SpeakerStage::new(rate),
            ambience: Ambience::new(rate),
            duck: 0.0,
            duck_target: 0.0,
            stroke_left: 0,
            stroke_depth: 0.0,
            delay: Delay::new(rate),
            reverb: Reverb::new(rate),
            hit_room: Reverb::new(rate),
            hit_room_left: 0,
            #[cfg(test)]
            dry_hits: false,
            low_cut: LowCut { rise: (0, 0), fc: LOW_CUT_HZ, st: [[0.0; 2]; 2] },
            controls: Arc::new(MixerControls::default()),
            filter: MasterFilter { cur: 20_000.0, target: 20_000.0, step: 1.0, remaining: 0, wet: 0.0, st: [[0.0; 2]; 2] },
            gains: [1.0, 1.0],
            music_gain: 0.8,
            trim: 1.0,
            sfx_tail: SFX_TAIL_SECS,
            sfx_gain: 0.9,
            stats: MixerStats::default(),
            silent: false,
        }
    }

    /// For tests that judge play and not sound: the song clock, the schedule
    /// and boss entrances go on as ever, but nothing is synthesised, which is
    /// most of a simulated frame's cost. On-beat hits need a sounding mixer.
    pub fn set_silent(&mut self, silent: bool) {
        self.silent = silent;
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Shared controls (volumes, low-pass sweeps) for other threads.
    pub fn controls(&self) -> Arc<MixerControls> {
        self.controls.clone()
    }

    /// Delay time in seconds (e.g. `Song::delay_secs`, a dotted eighth).
    ///
    /// The echo is always a dotted eighth, so this also sets the song's 16th
    /// (a third of it) as the cap on feedback tails (GAME_DESIGN §8: tails end
    /// at 120 ms or the next 16th if sooner; 94 ms at 160 BPM).
    pub fn set_delay(&mut self, secs: f32) {
        self.sfx_tail = (secs / 3.0).clamp(0.05, SFX_TAIL_SECS);
        let len = (secs.clamp(0.01, MAX_DELAY_SECS) * self.rate as f32) as usize;
        self.delay.len = len.clamp(1, self.delay.l.len());
        self.delay.clear();
    }

    /// Install a compiled song schedule (built off the audio thread) and
    /// position the cursor at `start_frame` (negative = count-in pre-roll).
    /// Load off the callback thread. Replacing the last Arc may free the old schedule.
    pub fn load(&mut self, events: Arc<[FrameEvent]>, start_frame: i64) {
        self.events = events;
        self.seek(start_frame);
    }

    /// Replace future warnings on the same song. Keep the transport, voices
    /// and echo intact. As for `load`, the caller keeps the old Arc alive.
    pub fn revise_warnings(&mut self, events: Arc<[FrameEvent]>) {
        // At the callback boundary the music notes may already have been
        // started. Warnings at that frame always wait for its first sample.
        let armed = self.events[..self.next].last().is_some_and(|e| e.frame == self.frame);
        self.next = events.partition_point(|e| {
            e.frame < self.frame || (armed && e.frame == self.frame && e.scheduled_sfx().is_none())
        });
        self.events = events;
    }

    /// The loaded schedule (whoever replaces it must keep this alive if the
    /// replacement happens on the audio thread).
    pub fn events(&self) -> &Arc<[FrameEvent]> {
        &self.events
    }

    /// Cut to song frame `frame`: voices and echo stop at once, with a few
    /// milliseconds of decay from the last level so the cut does not click.
    pub fn seek(&mut self, frame: i64) {
        self.controls.mute_warnings(false);
        self.stop_boss_rise();
        self.declick = self.last;
        self.stroke_left = 0;
        self.stroke_depth = 0.0;
        (self.duck, self.duck_target) = (0.0, 0.0);
        // The declick tail replaces the low-pass ringing out on its own.
        self.filter.st = [[0.0; 2]; 2];
        self.speaker.reset();
        self.frame = frame;
        self.next = self.events.partition_point(|e| e.frame < frame);
        for v in self.music.iter_mut() {
            v.active = false;
        }
        self.delay.clear();
        self.reverb.clear();
        self.low_cut.reset();
        // A four-beat rewind can land halfway through an eight-beat build.
        // Leave events exactly at the cursor to the normal scheduler.
        if let Some(&e) = self.events[..self.next].iter().rev().take(RISE_LOOKBACK)
            .find(|e| e.layer == 0 && e.patch == Patch::Instr(Instr::Riser))
        {
            if frame < e.gate_end(self.rate) {
                self.start_music(e);
            }
        }
    }

    /// Move the cursor like a DAW loop: sounding voices and the echo ring on
    /// across the jump instead of being cut (preview wraps). Use `seek` for
    /// pause rewinds and song changes, where tails must stop.
    pub fn wrap(&mut self, frame: i64) {
        self.frame = frame;
        self.next = self.events.partition_point(|e| e.frame < frame);
    }

    /// Per-song music level trim (linear), applied at once.
    pub fn set_trim(&mut self, g: f32) {
        self.trim = g;
    }

    pub fn trim(&self) -> f32 {
        self.trim
    }

    /// Fade the music (with its echo) linearly to silence between song
    /// frames `from` and `to`, silent at and after `to`; None = no fade.
    /// Feedback SFX are unaffected.
    pub fn set_music_fade(&mut self, span: Option<(i64, i64)>) {
        self.fade = span.filter(|(a, b)| b > a);
        // A pause starts fading now. Section loops install a future fade
        // at load time and must still get their entrance.
        if self.fade.is_some_and(|(from, _)| from <= self.frame) {
            self.stop_boss_rise();
        }
    }

    /// A long growl belongs to its fight, and an engine to what comes next.
    /// Let the other feedback ring out.
    fn stop_boss_rise(&mut self) {
        for v in self.sfx.iter_mut().filter(|v| v.active && matches!(v.patch, Patch::Sfx(s) if s.stops_with_music())) {
            self.release.add(v, &mut Space::default(), self.dt, 1.0, 0.0);
            v.active = false;
        }
    }

    pub fn set_playing(&mut self, p: bool) {
        self.playing = p;
    }
    pub fn playing(&self) -> bool {
        self.playing
    }
    /// Song frame of the next sample `render` will write.
    pub fn frame(&self) -> i64 {
        self.frame
    }
    /// Frames rendered since creation; matches the device stream frame
    /// position if the mixer feeds the stream from its first callback.
    pub fn stream_frame(&self) -> i64 {
        self.stream
    }
    /// Stream frame corresponding to song frame zero, valid while playing
    /// (changes on pause/seek). Published with presentation anchors so input
    /// timestamps map to song frames (see `pulsefire_core::clock`).
    pub fn song_origin(&self) -> i64 {
        self.stream - self.frame
    }
    pub fn song_done(&self) -> bool {
        if self.silent {
            // No voice tells when the last note has rung out.
            let end = self.events.last().map_or(0, |e| e.gate_end(self.rate) + 2 * i64::from(self.rate));
            return self.frame >= end;
        }
        self.next >= self.events.len() && self.music.iter().all(|v| !v.active)
    }

    fn start_music(&mut self, e: FrameEvent) {
        if e.layer > 0 {
            // A layer is an extra: it keeps clear of the voices the song may
            // need while the layer's note rings.
            let gain = self.layer_gain.get(usize::from(e.layer) - 1);
            if gain == Some(&1.0) {
                let mut free = (0..MUSIC_VOICES).filter(|&i| !self.music[i].active);
                if let (Some(slot), Some(_)) = (free.next(), free.nth(LAYER_RESERVE - 1)) {
                    self.layer_serial += 1;
                    self.music[slot].start(e.patch, e.freq, e.vel, e.gate, e.pan, e.var, self.layer_serial);
                    self.music[slot].layer = e.layer;
                }
            }
            return;
        }
        self.serial += 1;
        if let Patch::Instr(i) = e.patch {
            if i == Instr::Kick {
                self.duck_target = self.duck_target.max(KICK_DUCK * e.vel);
            }
            if i == Instr::Riser {
                self.low_cut.rise = (e.frame, e.gate_end(self.rate));
            }
            if i.mono() {
                if let Some(v) = self.music.iter_mut().find(|v| v.active && v.patch_is(e.patch)) {
                    v.retrigger(e.freq, e.vel, e.gate, self.serial);
                    return;
                }
            }
        }
        let slot = match self.music.iter().position(|v| !v.active) {
            Some(i) => i,
            None => {
                self.stats.music_steals += 1;
                // Layers give way first, then the oldest voice.
                (0..MUSIC_VOICES).min_by_key(|&i| (self.music[i].layer == 0, self.music[i].serial)).unwrap_or(0)
            }
        };
        self.music[slot].start(e.patch, e.freq, e.vel, e.gate, e.pan, e.var, self.serial);
        if self.tune_wait < 1.0 && matches!(e.patch, Patch::Instr(Instr::Lead | Instr::Bell | Instr::Pulse | Instr::Pluck)) {
            // The tune's note on a target is the player's to play: faint until
            // the target is hit, unless it is about to be (`body`).
            if let Some(hit) = self.controls.bodies.tune(e.frame, e.freq) {
                let level = if hit { 1.0 } else { self.tune_wait };
                self.music[slot].asked = Some(e.frame);
                self.music[slot].set_level(Some(level), level);
            }
        }
        if e.patch == Patch::Instr(Instr::Riser) && e.frame < self.frame {
            self.music[slot].resume_riser((self.frame - e.frame) as f32 * self.dt);
        }
    }

    /// Opens the tune notes whose targets were hit since the last callback,
    /// and all that still wait once TUNE WAITS is turned off.
    fn open_tune(&mut self) {
        for v in self.music.iter_mut().filter(|v| v.active) {
            if v.asked.is_some_and(|at| self.tune_wait >= 1.0 || self.controls.bodies.earned(at)) {
                v.asked = None;
                v.set_level(None, 1.0);
            }
        }
    }

    /// The shot that the tune note at song frame `at` started in full for has
    /// not come, unless another target there answers it. A late shot still
    /// opens it.
    fn close_tune(&mut self, at: i64) {
        if self.controls.bodies.answered(at) {
            return;
        }
        for v in self.music.iter_mut().filter(|v| v.active && v.asked == Some(at)) {
            v.set_level(None, self.tune_wait);
        }
    }

    /// Scheduled and immediate feedback share the same eight voices. Drop
    /// a cosmetic sound first, counting both steals and outright drops.
    /// Movement warnings can also replace the oldest ordinary feedback.
    fn sfx_slot(&mut self, sfx: Sfx) -> Option<usize> {
        if let Some(i) = self.sfx.iter().position(|v| !v.active) {
            self.spaces[i].clear();
            return Some(i);
        }
        self.stats.sfx_dropped_voices += 1;
        self.queue.count_voice_drop();
        if sfx.cosmetic() {
            return None;
        }
        let warning = matches!(sfx, Sfx::Obstacle(_));
        let slot = self.sfx.iter().enumerate().filter_map(|(i, voice)| match voice.patch {
            Patch::Sfx(old) if old.cosmetic() => Some((0, voice.serial, i)),
            Patch::Sfx(Sfx::Obstacle(_)) => None,
            Patch::Sfx(_) if warning => Some((1, voice.serial, i)),
            _ => None,
        }).min().map(|(_, _, i)| i)?;
        self.release.add(&mut self.sfx[slot], &mut self.spaces[slot], self.dt, 1.0, self.facing);
        self.spaces[slot].clear();
        Some(slot)
    }

    fn drain_sfx(&mut self, remaining: &mut usize) -> bool {
        let mut started = false;
        // Concurrent refills cannot extend callback work indefinitely.
        while *remaining > 0 {
            let Some(c) = self.queue.pop() else { break };
            *remaining -= 1;
            started |= self.start_sfx(c).is_some();
        }
        started
    }

    /// Start a feedback sound on the next sample. Returns its voice, or None
    /// if it was dropped.
    fn start_sfx(&mut self, c: SfxCmd) -> Option<usize> {
        if let Sfx::Beam { hand, ms } = c.sfx {
            for (v, space) in self.sfx.iter_mut().zip(self.spaces.iter_mut()) {
                if v.active && matches!(v.patch, Patch::Sfx(Sfx::Beam { hand: h, .. }) if h == hand) {
                    self.release.add(v, space, self.dt, 1.0, self.facing);
                    v.active = false;
                }
            }
            if ms == 0 {
                return None;
            }
        }
        let slot = self.sfx_slot(c.sfx)?;
        self.start_sfx_in(slot, c);
        Some(slot)
    }

    /// The same in a voice from [`Self::sfx_slot`].
    fn start_sfx_in(&mut self, slot: usize, c: SfxCmd) {
        self.serial += 1;
        let var = (c.variant.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
        let freq = match c.sfx {
            Sfx::Reward(_) | Sfx::Recover => midi_to_hz(60.0 + (c.variant & 15) as f32),
            Sfx::Charge(what) => midi_to_hz(if what == Charge::Spent { 72.0 } else { 60.0 } + (c.variant & 15) as f32),
            Sfx::Milestone => {
                let root = midi_to_hz(60.0 + (c.variant & 15) as f32);
                if c.variant & crate::SfxCmd::HIGH_OCTAVE != 0 { root * 2.0 } else { root }
            },
            Sfx::Shot => Sfx::shot_pitch(c.variant),
            Sfx::Whoosh => Sfx::whoosh_hz(c.variant),
            Sfx::UiMove => Sfx::ui_move_hz(c.variant),
            Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood | Sfx::Stroke { .. } | Sfx::Answer | Sfx::Beam { .. } | Sfx::Bullseye | Sfx::Split | Sfx::HoldTick | Sfx::Miss => Sfx::tuned_hz(c.variant),
            _ => 0.0,
        };
        let var = match c.sfx {
            Sfx::HoldTick => (c.variant & 255) as f32 / 255.0,
            Sfx::Clang => (c.variant == Sfx::BIG_CLANG) as u8 as f32,
            Sfx::Metronome => (c.variant == 1) as u8 as f32,
            Sfx::Reward(_) | Sfx::Milestone => ((c.variant >> 8) & 1) as f32,
            Sfx::Gunship(_) => Gunship::tone_of(c.variant),
            Sfx::Whoosh => Sfx::whoosh_var(c.variant),
            Sfx::Smash => Sfx::smash_var(c.variant),
            _ => var,
        };
        let pan = if self.controls.placed() && space::placed(c.sfx) {
            self.spaces[slot].place(c.pan, self.facing);
            0.0
        } else {
            c.pan
        };
        self.sfx[slot].start(Patch::Sfx(c.sfx), freq, c.gain * self.sfx_gain, 0.0, pan, var, self.serial);
        if matches!(c.sfx, Sfx::Stroke { .. }) && c.gain * self.sfx_gain > 0.0 {
            self.stroke_left = self.rate as usize / 14;
        }
        if c.sfx != Sfx::HitPerfect || freq == 0.0 || crate::synth::Impact::from_variant(c.variant) != crate::synth::Impact::Plain {
            self.thumps.start(c.sfx, freq, c.gain * self.sfx_gain, pan);
        }
        if matches!(c.sfx, Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood) {
            self.sfx[slot].set_impact(c.variant);
            if knobs::get(Knob::HitRoom) > 0.0 {
                self.hit_room_left = (HIT_ROOM_SECS * self.rate as f32) as usize;
            }
            #[cfg(test)]
            if self.dry_hits {
                self.hit_room_left = 0;
            }
        }
        // The mine crunch and an obstacle's smash under it, accents and the
        // fail keep their own §8 lengths.
        if !matches!(c.sfx, Sfx::Beam { .. } | Sfx::Answer | Sfx::Reward(_) | Sfx::MineHit | Sfx::Milestone | Sfx::Recover | Sfx::Fail | Sfx::BossRise | Sfx::BossSink | Sfx::Charge(_) | Sfx::Gunship(_) | Sfx::Smash) {
            self.sfx[slot].cap_len(self.sfx_tail);
        }
        // GAME_DESIGN §8: combo accents duck under a hit on the same tick,
        // in whichever order the two arrive.
        let accent = |v: &Voice| v.active && matches!(v.patch, Patch::Sfx(a) if a.is_accent()) && v.age() < DUCK_WINDOW_SECS;
        let hit = |v: &Voice| v.active && matches!(v.patch, Patch::Sfx(h) if h.is_hit()) && v.age() < DUCK_WINDOW_SECS;
        if c.sfx.is_hit() || (c.sfx.is_accent() && self.sfx.iter().any(hit)) {
            for v in self.sfx.iter_mut().filter(|v| accent(&**v)) {
                // Fade just the removed fraction. An accent starting
                // on this sample already attacks at its ducked level.
                if !v.ducked && v.age() > 0.0 {
                    let mut old = *v;
                    self.release.add(&mut old, &mut Space::default(), self.dt, 1.0 - DUCK_GAIN, 0.0);
                }
                v.duck(DUCK_GAIN);
            }
        }
    }

    /// Opens the layers `heat` has reached, and starts the fade of those it
    /// has not. A layer that comes back mid-fade opens once that is over, so
    /// its old notes never jump back up.
    fn set_layers(&mut self, heat: u8) {
        for (i, g) in self.layer_gain.iter_mut().enumerate() {
            if usize::from(heat) > i {
                if *g < 1.0 && !self.music.iter().any(|v| v.active && usize::from(v.layer) == i + 1) {
                    *g = 1.0;
                }
            } else if *g == 1.0 {
                // Below 1 is fading: no new notes.
                *g = 1.0 - f32::EPSILON;
            }
        }
    }

    /// Adds the decaying remainder of the last cut to the music bus (before
    /// feedback is mixed in) and remembers the level it ends on.
    fn add_declick(&mut self, out: &mut [f32]) {
        if self.declick != [0.0; 2] {
            let k = (-self.dt / DECLICK_SECS).exp();
            for fr in out.chunks_exact_mut(2) {
                for (x, d) in fr.iter_mut().zip(self.declick.iter_mut()) {
                    // Stop well below audibility, at the same sample for any block size.
                    *d = if d.abs() < 1e-6 { 0.0 } else { *d * k };
                    *x += *d;
                }
            }
        }
        if let [.., l, r] = *out {
            self.last = [l, r];
        }
    }

    /// Render interleaved stereo into `out` (len = 2 * frames). Real-time
    /// safe: no allocation, locking or I/O.
    pub fn render(&mut self, out: &mut [f32]) {
        if self.silent {
            return self.keep_time(out);
        }
        self.render_block(out, |_| {});
    }

    /// `render` for a silent mixer.
    fn keep_time(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        while self.queue.pop().is_some() {}
        let frames = (out.len() / 2) as i64;
        if self.playing {
            self.frame += frames;
            while let Some(&e) = self.events.get(self.next).filter(|e| e.frame < self.frame) {
                let muted = self.fade.is_some_and(|(from, _)| e.frame >= from) || self.controls.warnings_muted();
                if e.scheduled_sfx() == Some(Sfx::BossRise) && !muted {
                    self.controls.entrances.fetch_add(1, Ordering::Relaxed);
                }
                self.next += 1;
            }
        }
        self.stream += frames;
    }

    // Tests can publish at a deterministic point without racing the mixer.
    pub(crate) fn render_block(&mut self, out: &mut [f32], mut before_pickup: impl FnMut(usize)) {
        out.fill(0.0);
        self.facing = MixerControls::get(&self.controls.facing);
        // Keep the original pickup for queue headroom and voice seed order.
        let mut remaining = crate::queue::CAPACITY;
        self.drain_sfx(&mut remaining);
        let c = &self.controls;
        let (hz, ms) = c.sweep();
        self.filter.retarget(hz, ms, self.rate);
        let (music_target, sfx_target) = (MixerControls::get(&c.music_gain), MixerControls::get(&c.sfx_gain));
        let heat = c.heat();
        self.speaker.set(c.speaker());
        self.set_layers(heat);
        let split_low = self.speaker.active();
        // Before the music, so that a hit opens its note in this callback.
        self.tune_wait = match knobs::get(Knob::LeadDuck) {
            db if db > 0.0 => 10f32.powf(-db / 20.0),
            _ => 1.0,
        };
        self.open_tune();
        let frames = (out.len() / 2) as i64;
        let mut pos = 0i64;
        let first_frame = self.frame;
        let mut warnings = None;
        if self.playing {
            while pos < frames {
                let block_end = self.frame + (frames - pos);
                let split = match self.events.get(self.next) {
                    Some(e) if e.frame < block_end => e.frame.max(self.frame),
                    _ => block_end,
                };
                let n = (split - self.frame).min(MAX_CHUNK as i64);
                if n > 0 {
                    let seg = &mut out[(2 * pos) as usize..(2 * (pos + n)) as usize];
                    let send = &mut self.send[..2 * n as usize];
                    send.fill(0.0);
                    let room = &mut self.room_send[..2 * n as usize];
                    room.fill(0.0);
                    let bus = &mut self.duck_bus[..2 * n as usize];
                    bus.fill(0.0);
                    let (kick, bass) = (&mut self.kick_bus[..2 * n as usize], &mut self.bass_bus[..2 * n as usize]);
                    if split_low {
                        kick.fill(0.0);
                        bass.fill(0.0);
                    }
                    for v in self.music.iter_mut().filter(|v| v.active && v.layer == 0) {
                        let to = match v.patch {
                            Patch::Instr(Instr::Kick | Instr::SubDrop) if split_low => &mut *kick,
                            Patch::Instr(Instr::Bass | Instr::Reese) if split_low => &mut *bass,
                            Patch::Instr(i) if i.ducks() => &mut *bus,
                            _ => &mut *seg,
                        };
                        v.render_add_sends(to, send, room, self.dt);
                    }
                    for (i, gain) in self.layer_gain.iter_mut().enumerate() {
                        let mut voices = self.music.iter_mut().filter(|v| v.active && usize::from(v.layer) == i + 1).peekable();
                        if voices.peek().is_none() {
                            continue;
                        }
                        let [dry, wet, far] = self.layer_bus.each_mut().map(|b| &mut b[..2 * n as usize]);
                        dry.fill(0.0);
                        wet.fill(0.0);
                        far.fill(0.0);
                        let k = if *gain == 1.0 { 1.0 } else { (-self.dt / LAYER_FADE_SECS).exp() };
                        let end = *gain * k.powi(n as i32);
                        for v in voices {
                            v.render_add_sends(dry, wet, far, self.dt);
                            v.active &= end > LAYER_SILENT;
                        }
                        for (to, from) in [(&mut *send, &*wet), (&mut *room, &*far)] {
                            add_fading(to, from, &mut gain.clone(), k);
                        }
                        add_fading(seg, dry, gain, k);
                    }
                    // 3 ms down, then back up; per sample, so any block size renders the same.
                    let (down, up) = (1.0 - (-self.dt / 0.003).exp(), (-self.dt / KICK_DUCK_SECS).exp());
                    for (i, (o, b)) in seg.chunks_exact_mut(2).zip(bus.chunks_exact(2)).enumerate() {
                        self.duck_target *= up;
                        self.duck += (self.duck_target - self.duck) * down;
                        o[0] += b[0] * (1.0 - self.duck);
                        o[1] += b[1] * (1.0 - self.duck);
                        if split_low {
                            for c in 0..2 {
                                let low = &mut bass[2 * i + c];
                                *low *= 1.0 - self.duck;
                                o[c] += kick[2 * i + c] + *low;
                            }
                        }
                    }
                    self.delay.process(send, seg);
                    self.reverb.process(room, seg);
                    if split_low {
                        for ((o, k), b) in seg.chunks_exact_mut(2).zip(kick.chunks_exact(2)).zip(bass.chunks_exact(2)) {
                            self.speaker.run(o, k, b);
                        }
                    }
                    self.low_cut.process(seg, self.frame, self.dt);
                    if let Some((from, to)) = self.fade {
                        fade_music(seg, self.frame, from, to);
                    }
                    pos += n;
                    self.frame += n;
                }
                while let Some(&e) = self.events.get(self.next) {
                    if e.frame > self.frame {
                        break;
                    }
                    if e.scheduled_sfx().is_some() {
                        // The deck can pause or seek before the next block.
                        // Never arm a warning until its first sample is due.
                        if e.frame == block_end {
                            break;
                        }
                        warnings.get_or_insert(self.next);
                    } else {
                        self.start_music(e);
                    }
                    self.next += 1;
                }
            }
            self.filter.process(out, self.dt);
            ramp_gain(out, &mut self.gains[0], music_target, self.music_gain * self.trim);
        }
        self.add_declick(out);
        // The world goes on while the music is paused, and no cut touches it.
        let (bed, level) = self.controls.ambience();
        self.ambience.render_add(out, bed, level * music_target);
        // No SFX samples have been written yet. A press during music or
        // ambience synthesis can still start at sample zero of this buffer.
        before_pickup(0);
        self.drain_sfx(&mut remaining);
        if self.controls.warnings_muted() {
            self.stop_boss_rise();
        }
        // A warning belongs to the exact song sample but uses SFX volume,
        // high-pass and voice limits. Keep pickups aligned to the callback
        // even when a warning splits a chunk. Finish clipping each chunk
        // before polling again so arrivals during limiting also get in.
        let controls = self.controls.clone();
        let cut = controls.bodies.take_cancelled(|at| self.close_tune(at));
        let mut done = 0;
        let mut start = 0;
        let mut finish_to = |m: &mut Self, end: usize| {
            // Scan once per warning interval. Once idle, only a new
            // command can wake this bus before the next warning.
            let mut active = m.release.read < m.release.samples.len() || m.thumps.active() || m.sfx.iter().any(|v| v.active);
            let mut first = true;
            while start < end {
                let step = 2 * PICKUP_FRAMES;
                let next = end.min(start + step - start % step);
                let chunk = &mut out[start..next];
                if first || active || m.drain_frames > 0 || m.hit_room_left > 0 {
                    m.render_sfx(chunk, sfx_target, active);
                    first = false;
                }
                for s in chunk {
                    *s = soft_clip(*s);
                }
                start = next;
                // As at frame zero, admit live commands before a warning
                // on the same sample, never at the end of the callback.
                if start < 2 * frames as usize && start % step == 0 {
                    before_pickup(start / 2);
                    active |= m.drain_sfx(&mut remaining);
                }
            }
        };
        for i in 0..self.sfx.len() {
            if self.sfx[i].active && self.sfx[i].body.is_some_and(|b| cut & 1 << b != 0) {
                self.release.add(&mut self.sfx[i], &mut self.spaces[i], self.dt, 1.0, self.facing);
                self.sfx[i].active = false;
            }
        }
        // The deck can still be playing after movement has ended.
        let muted = |m: &Self, frame: i64| m.fade.is_some_and(|(from, _)| frame >= from) || m.controls.warnings_muted();
        let mut next = warnings.unwrap_or(self.next);
        loop {
            while next < self.next && self.events[next].scheduled_sfx().is_none() {
                next += 1;
            }
            let warning = (next < self.next).then(|| self.events[next]);
            let end = if self.playing { first_frame + frames } else { first_frame };
            // Read again at every stop, so a hand that just left its target counts.
            let body = controls.bodies.due(first_frame + (done / 2) as i64, end);
            let at = |frame: i64| 2 * (frame - first_frame).max(0) as usize;
            if let Some((frame, i)) = body.filter(|b| warning.is_none_or(|w| b.0 < w.frame)) {
                done = at(frame);
                finish_to(self, done);
                // The slot's last note may still ring. It is on its own now.
                for v in self.sfx.iter_mut().filter(|v| v.body == Some(i as u8)) {
                    v.body = None;
                }
                let voice = if muted(self, frame) || !controls.bodies.wants_voice(i) { None } else { self.sfx_slot(Sfx::HitPerfect) };
                let Some(voice) = voice else {
                    controls.bodies.skip(i);
                    self.close_tune(frame);
                    continue;
                };
                if let Some(c) = controls.bodies.start(i) {
                    self.start_sfx_in(voice, c);
                    self.sfx[voice].body = Some(i as u8);
                } else {
                    // Given up this very moment. The voice was made free for it.
                    self.sfx[voice].active = false;
                    self.close_tune(frame);
                }
                continue;
            }
            let Some(e) = warning else { break };
            next += 1;
            let Some(sfx) = e.scheduled_sfx() else { continue };
            if muted(self, e.frame) {
                continue;
            }
            done = at(e.frame);
            finish_to(self, done);
            if sfx == Sfx::BossRise {
                self.controls.entrances.fetch_add(1, Ordering::Relaxed);
            }
            if let Some(slot) = self.sfx_slot(sfx) {
                // These deterministic cues need no random seed. Leave
                // the serial used for instrument timbres unchanged.
                self.sfx[slot].start(e.patch, e.freq, e.vel * self.sfx_gain, e.gate, e.pan, e.var, self.serial);
                if !matches!(sfx, Sfx::BossRise | Sfx::Gunship(_) | Sfx::Rush) {
                    self.sfx[slot].cap_len(self.sfx_tail);
                }
            }
        }
        finish_to(self, 2 * frames as usize);
        self.stream += frames;
    }

    fn render_sfx(&mut self, out: &mut [f32], sfx_target: f32, active: bool) {
        // Feedback rides on top, unaffected by pause and the music filter.
        // A faded voice can leave the biquad ringing. Feed it silence in
        // subsequent callbacks, for at most 20 ms (960 frames at 48 kHz).
        // Check both delays on both channels to avoid stopping at a zero crossing.
        // Keep filtering through the original segment if a voice ends mid-chunk.
        let samples = if active {
            self.drain_frames = self.rate as usize / 50;
            out.len()
        } else if self.hit_room_left > 0 {
            out.len()
        } else if self.drain_frames > 0 && self.sfx_hp.z.iter().flatten().any(|x| x.abs() > 1e-9) {
            let n = self.drain_frames.min(out.len() / 2);
            self.drain_frames -= n;
            2 * n
        } else {
            0
        };
        if samples > 0 {
            // Render SFX into scratch so the settings volume can ramp.
            let scratch = &mut self.send[..samples];
            scratch.fill(0.0);
            // Counted in frames, so any block size renders the same.
            let wet = samples.min(2 * self.hit_room_left);
            let hits = &mut self.room_send[..samples];
            hits.fill(0.0);
            for (v, s) in self.sfx.iter_mut().zip(self.spaces.iter_mut()) {
                let hit = matches!(v.patch, Patch::Sfx(Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood));
                s.render_add(v, if hit && wet > 0 { &mut *hits } else { &mut *scratch }, self.dt, self.facing);
            }
            if wet > 0 {
                let send = knobs::get(Knob::HitRoom);
                for (s, h) in scratch.iter_mut().zip(hits.iter_mut()) {
                    *s += *h;
                    *h *= send;
                }
            }
            self.release.mix(scratch);
            self.sfx_hp.process(scratch);
            self.thumps.mix(scratch, self.dt);
            if wet > 0 {
                self.hit_room.process(&hits[..wet], &mut scratch[..wet]);
                self.hit_room_left -= wet / 2;
                if self.hit_room_left == 0 {
                    self.hit_room.clear();
                }
            }
            ramp_gain(scratch, &mut self.gains[1], sfx_target, 1.0);
            // The output still holds music only. A 2 ms attack and a
            // linear return in 70 ms. No stacking on two-handed shots.
            let span = self.rate as usize / 14;
            for frame in out.chunks_exact_mut(2).take(self.stroke_left) {
                let rise = self.stroke_depth + 500.0 * self.dt;
                self.stroke_depth = rise.min((self.stroke_left - 1) as f32 / span as f32);
                let gain = 1.0 - 0.29 * self.stroke_depth * sfx_target;
                frame[0] *= gain;
                frame[1] *= gain;
                self.stroke_left -= 1;
            }
            for (o, s) in out.iter_mut().zip(scratch.iter()) {
                *o += s;
            }
        }
        if !active && (samples == 0 || self.drain_frames == 0) {
            self.gains[1] = sfx_target;
            self.drain_frames = 0;
            self.sfx_hp.reset();
        }
    }
}

/// Adds stereo `from` to `to` at `gain`, which shrinks by `k` every frame.
#[inline]
fn add_fading(to: &mut [f32], from: &[f32], gain: &mut f32, k: f32) {
    for (t, f) in to.chunks_exact_mut(2).zip(from.chunks_exact(2)) {
        t[0] += f[0] * *gain;
        t[1] += f[1] * *gain;
        *gain *= k;
    }
}

/// Linear fade on interleaved stereo whose first frame is song frame
/// `first`: gain 1 up to `from`, 0 from `to` on.
#[inline]
fn fade_music(seg: &mut [f32], first: i64, from: i64, to: i64) {
    if first + (seg.len() / 2) as i64 <= from {
        return;
    }
    let span = (to - from) as f32;
    for (k, fr) in seg.chunks_exact_mut(2).enumerate() {
        let f = first + k as i64;
        let g = ((to - f) as f32 / span).clamp(0.0, 1.0);
        fr[0] *= g;
        fr[1] *= g;
    }
}

/// Multiply interleaved stereo by a gain ramping from `*cur` toward
/// `target` (about 5 ms per 10% at 48 kHz), times a fixed `base`.
#[inline]
fn ramp_gain(buf: &mut [f32], cur: &mut f32, target: f32, base: f32) {
    for fr in buf.chunks_exact_mut(2) {
        *cur += (target - *cur) * 0.002;
        let g = *cur * base;
        fr[0] *= g;
        fr[1] *= g;
    }
}

/// Under this the master leaves the mix exactly as it is. The songs alone are
/// over it for well under 0.06% of their samples, so neither music nor hits are
/// bent by each other, and no look-ahead (which would delay both) is needed.
const CLIP_KNEE: f32 = 0.8;

/// Keeps peaks under full scale: straight up to [`CLIP_KNEE`], then a rational
/// tanh that leaves the line without a corner (slope and curvature match).
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    if x.is_nan() {
        return 0.0; // a fault is better silent than at full scale
    }
    let over = x.abs() - CLIP_KNEE;
    if over <= 0.0 {
        return x;
    }
    let room = 1.0 - CLIP_KNEE;
    let u = (over / room).min(3.0);
    (CLIP_KNEE + room * u * (27.0 + u * u) / (27.0 + 9.0 * u * u)).copysign(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::SfxCmd;
    use crate::synth::Instr;

    /// Level of a steady 60 Hz tone through the music's low cut, with a riser
    /// over song frames 48 000 to 96 000.
    #[test]
    fn a_cleared_echo_answers_like_a_new_one_at_any_length() {
        let send: Vec<f32> = (0..60_000).map(|i| ((i * 7919) % 200) as f32 / 100.0 - 1.0).collect();
        // Longer, shorter and unchanged: nothing of the last song comes back.
        for (before, after) in [(9_000, 4_000), (4_000, 9_000), (5_000, 5_000)] {
            let (mut used, mut new) = (Delay::new(48_000), Delay::new(48_000));
            used.len = before;
            used.process(&send[..25_002], &mut [0.0; 25_002]);
            used.clear();
            (used.len, new.len) = (after, after);
            let (mut a, mut b) = (vec![0.0; send.len()], vec![0.0; send.len()]);
            used.process(&send, &mut a);
            new.process(&send, &mut b);
            assert!(b.iter().any(|x| *x != 0.0));
            assert_eq!(a, b, "{before} to {after}");
        }
    }

    #[test]
    fn a_riser_thins_the_low_end_out_until_its_drop() {
        let mut c = LowCut { rise: (48_000, 96_000), fc: LOW_CUT_HZ, st: [[0.0; 2]; 2] };
        let mut buf: Vec<f32> = (0..3 * 48_000).flat_map(|i| [(i as f32 * 60.0 / 48_000.0 * core::f32::consts::TAU).sin(); 2]).collect();
        for (i, b) in buf.chunks_mut(2 * 480).enumerate() {
            c.process(b, i as i64 * 480, 1.0 / 48_000.0);
        }
        let peak = |from: usize| buf[2 * from..2 * (from + 1_600)].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        assert!(peak(40_000) > 0.9, "cuts the bass at rest: {}", peak(40_000));
        assert!(peak(94_000) < 0.1, "no thinner before the drop: {}", peak(94_000));
        assert!(peak(96_500) > 0.9, "the drop stays thin: {}", peak(96_500));
        // The way back does not click: no step beyond what the tone can do.
        let step = |r: core::ops::Range<usize>| r.map(|i| (buf[2 * i + 2] - buf[2 * i]).abs()).fold(0.0f32, f32::max);
        assert!(step(95_900..96_300) < 0.05, "{}", step(95_900..96_300));
    }

    /// The boss's growl plays over verse targets: heard, but well under a hit
    /// where hits are told apart.
    #[test]
    fn the_boss_rises_under_the_hits() {
        let level = |sfx, gain| {
            let q = Arc::new(SfxQueue::new());
            q.push(SfxCmd { sfx, pan: 0.0, gain, variant: 7 });
            let mut buf = vec![0.0f32; 2 * 96_000];
            Mixer::new(48_000, q).render(&mut buf);
            // Loudest 20 ms of everything, and above about 700 Hz (two poles).
            let mut lp = [0.0f32; 2];
            let k = core::f32::consts::TAU * 700.0 / 48_000.0;
            let high: Vec<f32> = buf.chunks(2).map(|c| {
                lp[0] += (c[0] - lp[0]) * k;
                let x = c[0] - lp[0];
                lp[1] += (x - lp[1]) * k;
                x - lp[1]
            }).collect();
            let rms = |x: &[f32]| x.chunks(960).map(|b| (b.iter().map(|v| v * v).sum::<f32>() / 960.0).sqrt()).fold(0.0, f32::max);
            let all: Vec<f32> = buf.chunks(2).map(|c| c[0]).collect();
            [rms(&all), rms(&high)].map(|v| 20.0 * v.max(1e-9).log10())
        };
        let (rise, hit) = (level(Sfx::BossRise, 0.6), level(Sfx::HitPerfect, 0.7));
        eprintln!("rise {rise:.1?} dB, hit {hit:.1?} dB (all, over 700 Hz)");
        assert!(rise[1] < hit[1] - 12.0, "masks hits: {rise:.1?} against {hit:.1?}");
        assert!(rise[0] > hit[0] - 14.0, "too faint: {rise:.1?} against {hit:.1?}");
    }

    #[test]
    fn nan_settings_never_reach_the_output() {
        let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
        m.load(Arc::from([kick(0), kick(12_000)]), 0);
        m.set_playing(true);
        let c = m.controls();
        c.set_music_volume(f32::NAN);
        c.set_sfx_volume(f32::NAN);
        c.set_ambience(1, f32::NAN);
        c.set_music_lowpass(f32::NAN, f32::NAN);
        c.set_music_lowpass(900.0, f32::NAN);
        let mut buf = vec![0.0f32; 9_600];
        m.render(&mut buf);
        assert!(buf.iter().all(|x| x.is_finite()));
        c.set_music_volume(1.0);
        c.open(0.0);
        m.render(&mut buf);
        m.render(&mut buf);
        assert!(buf.iter().all(|x| x.is_finite()) && buf.iter().any(|x| x.abs() > 0.01));
    }

    #[test]
    fn rewind_preserves_the_build_and_releases_the_drop() {
        let rate = 48_000;
        let rise = FrameEvent { patch: Patch::Instr(Instr::Riser), gate: 4.0, ..kick(0) };
        let mut m = Mixer::new(rate, Arc::new(SfxQueue::new()));
        m.load(Arc::from([rise]), 0);
        m.set_playing(true);
        m.render(&mut [0.0; 2]);
        let mut continuous = LowCut { rise: m.low_cut.rise, fc: LOW_CUT_HZ, st: [[0.0; 2]; 2] };
        let mut tone: Vec<_> = (0..200_000).flat_map(|i| [(i as f32 * core::f32::consts::TAU / 800.0).sin(); 2]).collect();
        m.seek(96_000);
        let mut resumed = tone[192_000..].to_vec();
        continuous.process(&mut tone, 0, m.dt);
        m.low_cut.process(&mut resumed, 96_000, m.dt);
        let peak = |buf: &[f32]| buf.iter().fold(0.0f32, |p, x| p.max(x.abs()));
        let before = peak(&resumed[188_800..192_000]);
        assert!(before < 0.1 && (before - peak(&tone[380_800..384_000])).abs() < 0.001);
        assert!(peak(&resumed[196_000..]) > 0.9);
    }

    #[test]
    fn catalogue_builds_fit_the_seek_budget() {
        for &spec in crate::song::CATALOGUE.iter() {
            let events = crate::heat::schedule(&crate::song::Song::generate(spec), 48_000);
            for (i, e) in events.iter().enumerate().filter(|(_, e)| e.patch == Patch::Instr(Instr::Riser)) {
                let count = events[i..].partition_point(|x| x.frame < e.gate_end(48_000));
                assert!(count + 64 <= RISE_LOOKBACK, "{}: {count}", spec.id);
            }
        }
    }

    #[test]
    fn seeking_into_a_riser_fades_in_only_its_remaining_sweep() {
        let rise = FrameEvent { patch: Patch::Instr(Instr::Riser), gate: 4.0, ..kick(0) };
        for rate in [44_100, 48_000] {
            let mut m = Mixer::new(rate, Arc::new(SfxQueue::new()));
            let hz = rate as usize;
            m.load(Arc::from([rise, kick(100)]), 3 * rate as i64);
            m.set_playing(true);
            let out = render_all(&mut m, hz / 10, 137);
            assert_eq!(&out[..2], &[0.0, 0.0]);
            assert!(out.iter().any(|x| x.abs() > 0.01));
            assert!((m.music[0].age() - 3.1).abs() < 0.001);
            render_all(&mut m, hz, 192);
            assert!(m.music.iter().all(|v| !v.active));
            m.seek(0);
            m.render(&mut [0.0; 2]);
            assert_eq!(m.music.iter().filter(|v| v.active).count(), 1);
            m.seek(4 * rate as i64);
            assert!(m.music.iter().all(|v| !v.active));
            assert_eq!(m.low_cut.rise, (0, 0));
        }
    }

    fn kick(frame: i64) -> FrameEvent {
        FrameEvent { frame, patch: Patch::Instr(Instr::Kick), freq: 0.0, vel: 1.0, gate: 0.1, pan: 0.0, var: 0.5, layer: 0 }
    }

    fn render_all(m: &mut Mixer, total: usize, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; total * 2];
        for c in out.chunks_mut(block * 2) {
            m.render(c);
        }
        out
    }

    #[test]
    fn stroke_and_duck_follow_samples_and_beams_stop_per_hand() {
        for rate in [44100, 48000, 96000] {
            let play = |mut seed: u32, music, stroke| {
                let q = Arc::new(SfxQueue::new());
                let mut m = Mixer::new(rate, q.clone());
                if music {
                    m.load(Arc::from([FrameEvent { vel: 0.3, ..kick(0) }]), 0);
                    m.set_playing(true);
                }
                if stroke {
                    let sfx = Sfx::Stroke { left: true, layers: 2 };
                    assert!(q.push(SfxCmd { sfx, variant: Sfx::tuned_variant(81, 7), gain: 0.5, pan: 0.0 }));
                }
                let mut out = vec![0.0; rate as usize / 4];
                let mut rest = &mut out[..];
                while !rest.is_empty() {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    let (chunk, more) = rest.split_at_mut(rest.len().min(2 * (1 + seed as usize % 769)));
                    m.render(chunk);
                    rest = more;
                }
                out
            };
            let mix = play(1, true, true);
            for seed in [0, 17, u32::MAX] {
                let other = play(seed, true, true);
                assert!(mix.iter().zip(other).all(|(a, b)| (a - b).abs() < 1e-5));
            }
            let dry = play(1, true, false);
            let drum = play(1, false, true);
            let ratio = |ms| {
                let i = rate as usize * ms / 500;
                let energy = |x: &[f32]| x.iter().map(|v| v * v).sum::<f32>();
                let music: Vec<_> = (i..i + 128).map(|j| mix[j] - drum[j]).collect();
                energy(&music) / energy(&dry[i..i + 128])
            };
            assert!((0.48..0.61).contains(&ratio(3usize)));
            assert!((0.99..1.01).contains(&ratio(80usize)));

            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(rate, q.clone());
            let beam = |hand, ms| SfxCmd { sfx: Sfx::Beam { hand, ms }, gain: 0.5, pan: 0.0, variant: Sfx::tuned_variant(76, 0) };
            for hand in 0..2 { q.push(beam(hand, 250)); }
            m.render(&mut [0.0; 128]);
            q.push(beam(0, 0));
            render_all(&mut m, rate as usize / 50, 13);
            let mut live = m.sfx.iter().filter(|v| v.active);
            assert_eq!(live.next().unwrap().patch, Patch::Sfx(beam(1, 250).sfx));
            assert!(live.next().is_none());
        }
    }

    fn onset(buf: &[f32]) -> usize {
        buf.chunks(2).position(|f| f[0].abs() > 1e-6).unwrap()
    }

    #[test]
    fn events_are_sample_accurate_for_any_block_size() {
        let events: Arc<[FrameEvent]> = Arc::from(vec![kick(1000), kick(5003)]);
        let mut reference = None;
        for block in [1usize, 37, 64, 192, 480, 4096] {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            m.load(events.clone(), -200);
            m.set_playing(true);
            let out = render_all(&mut m, 8192, block);
            // Song frame 1000 = buffer frame 1200 (pre-roll of 200).
            assert_eq!(onset(&out), 1200, "block {block}");
            match &reference {
                None => reference = Some(out),
                Some(r) => {
                    let diff = r.iter().zip(&out).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                    assert!(diff < 1e-6, "block {block} differs by {diff}");
                }
            }
        }
    }

    #[test]
    fn obstacle_cues_point_to_the_opening_and_remain_distinct_in_mono() {
        use ObstacleCue::*;
        for cue in [Left, Right, Duck, Slug] {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            m.set_delay(0.75 * 60.0 / 174.0); // Shortest tail in the catalogue.
            m.load(Arc::from([FrameEvent::obstacle(0, cue)]), 0);
            m.set_playing(true);
            let out = render_all(&mut m, 4_800, 192);
            let energy = |ch| out.chunks_exact(2).map(|f| f[ch] * f[ch]).sum::<f32>();
            let ratio = energy(0) / energy(1);
            let range = match cue {
                Left => 8.0..12.0,
                Right => 0.08..0.13,
                Duck | Slug => 0.99..1.01,
            };
            assert!(range.contains(&ratio), "{cue:?} L/R energy ratio {ratio}");
            let mono: Vec<_> = out.chunks_exact(2).map(|f| (f[0] + f[1]) * 0.5).collect();
            let crossings = |ms: usize| mono[ms * 48..(ms + 24) * 48].windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            let (early, late) = (crossings(9), crossings(52));
            match cue {
                Left => assert!((12..=15).contains(&early) && late > early),
                Right => assert!((26..=29).contains(&early) && late > early),
                Duck => assert!(early > late * 3 / 2),
                // Far below the chirps, all the way down.
                Slug => {
                    assert!(early < 12 && late < early, "{early} {late}");
                    continue;
                }
            }
            let level = |ms: usize| mono[(ms - 3) * 48..(ms + 3) * 48].iter().map(|s| s * s).sum::<f32>();
            let weaker = level(22).min(level(64));
            assert!(weaker > 0.1, "both halves audible for {cue:?}");
            assert_eq!(level(43) < weaker * 0.1, cue == Right, "only Right has two pulses");
        }
    }

    #[test]
    fn boss_entrance_keeps_its_full_swell_and_leaves_the_downbeat_clear() {
        let at = 1152;
        let downbeat = at + 86_400;
        let play = |block, muted| {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            m.controls().set_music_volume(0.0);
            m.controls().set_sfx_volume(if muted { 0.0 } else { 1.0 });
            m.load(Arc::from([FrameEvent::boss_rise(at as i64, 0.6)]), 0);
            m.set_playing(true);
            render_all(&mut m, downbeat + 480, block)
        };
        // Compare with the full-length one-shot at exactly the scheduled
        // sample. One callback ends there, the other straddles it.
        let q = Arc::new(SfxQueue::new());
        q.push(SfxCmd { sfx: Sfx::BossRise, pan: 0.0, gain: 0.6, variant: 0 });
        let reference = render_all(&mut Mixer::new(48_000, q), downbeat + 480 - at, 192);
        for block in [192, 517] {
            let pcm = play(block, false);
            assert!(pcm[..2 * at].iter().all(|&x| x == 0.0));
            assert!(pcm[2 * at..].iter().zip(&reference).all(|(x, y)| (x - y).abs() < 1e-6));
            assert!(pcm[2 * (at + 48_000)..].iter().any(|x| x.abs() > 0.01));
            assert!(pcm[2 * (downbeat - 480)..].iter().all(|x| x.abs() < 1e-6));
        }
        assert!(play(192, true).iter().all(|&x| x == 0.0));
    }

    #[test]
    fn a_gunship_command_carries_its_biome_tone_to_the_voice() {
        let play = |tone: f32| {
            let q = Arc::new(SfxQueue::new());
            q.push(SfxCmd { sfx: Sfx::Gunship(Gunship::Leave), pan: 0.0, gain: 0.35, variant: Gunship::tone_variant(tone) });
            render_all(&mut Mixer::new(48_000, q), 9_600, 192).chunks(2).map(|f| f[0]).collect::<Vec<f32>>()
        };
        // How sharply it turns, against how loud it is: the gritty one is harder.
        let edge = |x: &[f32]| {
            let turn: f32 = x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).powi(2)).sum();
            (turn / x.iter().map(|s| s * s).sum::<f32>()).sqrt()
        };
        let (airy, plain, gritty) = (play(-1.0), play(0.0), play(1.0));
        assert!(plain.iter().any(|s| s.abs() > 0.001));
        assert!(edge(&airy) < edge(&plain) && edge(&plain) < edge(&gritty), "{} {} {}", edge(&airy), edge(&plain), edge(&gritty));
    }

    #[test]
    fn boss_entrance_yields_to_shots_and_movement_warnings() {
        for shots in [SFX_VOICES - 1, SFX_VOICES] {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            let entrance = m.controls().next_entrance();
            m.load(Arc::from([FrameEvent::boss_rise(96, 0.6), FrameEvent::obstacle(192, ObstacleCue::Left)]), 0);
            m.set_playing(true);
            for i in 0..shots {
                assert!(q.push(sfx(Sfx::Shot, i as u32)));
            }
            m.render(&mut [0.0; 192]);
            assert!(!entrance.reached());
            m.render(&mut [0.0; 192]);
            // Even a dropped entrance stays behind us on a pause rewind.
            assert!(entrance.reached());
            let voices = |m: &Mixer, s| m.sfx.iter().filter(|v| v.active && v.patch == Patch::Sfx(s)).count();
            assert_eq!(voices(&m, Sfx::Shot), shots);
            assert_eq!(voices(&m, Sfx::BossRise), SFX_VOICES - shots);
            m.render(&mut [0.0; 192]);
            assert_eq!(voices(&m, Sfx::BossRise), 0);
            assert_eq!(voices(&m, Sfx::Shot), SFX_VOICES - 1);
            assert_eq!(voices(&m, Sfx::Obstacle(ObstacleCue::Left)), 1);
        }
    }

    #[test]
    fn pause_failure_and_seek_release_only_the_boss_voice() {
        for stop in 0..3 {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            m.load(Arc::from([FrameEvent::boss_rise(0, 0.6)]), 0);
            m.set_playing(true);
            render_all(&mut m, 48_000, 192);
            let rise = |v: &&Voice| v.active && v.patch == Patch::Sfx(Sfx::BossRise);
            assert_eq!(m.sfx.iter().filter(rise).count(), 1);
            match stop {
                0 => m.set_music_fade(Some((48_000, 52_800))),
                1 => m.controls().mute_warnings(true),
                _ => m.seek(48_000),
            }
            let tail = render_all(&mut m, 2400, 13);
            assert!(tail[..96].iter().any(|x| x.abs() > 1e-4), "release {stop}");
            assert!(tail[2400..].iter().all(|x| x.abs() < 1e-6), "silence {stop}");
            assert_eq!(m.sfx.iter().filter(rise).count(), 0);
            q.push(sfx(Sfx::UiSelect, 1));
            assert!(render_all(&mut m, 48, 48).iter().any(|x| x.abs() > 0.01));
        }
    }

    #[test]
    fn scheduled_warnings_follow_the_song_clock_and_sfx_controls() {
        let render = |block, mute, fade| {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            m.controls().set_music_volume(0.0);
            m.controls().set_sfx_volume(if mute { 0.0 } else { 1.0 });
            m.load(Arc::from([FrameEvent::obstacle(960, ObstacleCue::Left), FrameEvent::obstacle(6137, ObstacleCue::Duck)]), -192);
            m.set_music_fade(fade);
            m.set_playing(true);
            render_all(&mut m, 11_520, block)
        };
        let reference = render(192, false, None);
        // The rounded attack starts at zero. First nonzero sample one frame later.
        assert_eq!(onset(&reference), 1153);
        assert_eq!(onset(&reference[2 * 6000..]), 330);
        for block in [37, 480, 4096, 11_520] {
            let other = render(block, false, None);
            assert!(reference.iter().zip(other).all(|(a, b)| (a - b).abs() < 1e-6), "block {block}");
        }
        assert!(render(192, true, None).iter().all(|&s| s == 0.0));
        assert!(render(192, false, Some((900, 7000))).iter().all(|&s| s == 0.0));
    }

    #[test]
    fn adding_lesson_warnings_does_not_restart_notes_at_a_callback_boundary() {
        let render = |revise| {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            let lesson: Arc<[FrameEvent]> = Arc::from([
                kick(0), kick(192), FrameEvent::obstacle(192, ObstacleCue::Right),
                FrameEvent::obstacle(5900, ObstacleCue::Duck), kick(7300),
            ]);
            let plain: Arc<[FrameEvent]> = Arc::from([kick(0), kick(192), kick(7300)]);
            m.load(if revise { plain } else { lesson.clone() }, 0);
            m.set_playing(true);
            m.render(&mut [0.0; 384]);
            if revise {
                m.revise_warnings(lesson);
            }
            render_all(&mut m, 9000, 192)
        };
        assert_eq!(render(true), render(false));
    }

    #[test]
    fn fail_at_the_warning_boundary_cancels_the_cue_but_muffled_play_does_not() {
        let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
        m.load(Arc::from([FrameEvent::obstacle(192, ObstacleCue::Right)]), 0);
        m.set_playing(true);
        m.render(&mut [0.0; 384]);
        m.controls().mute_warnings(true);
        assert!(render_all(&mut m, 4800, 192).iter().all(|&s| s == 0.0));
        m.seek(0);
        m.controls().set_music_lowpass(FAIL_SWEEP_HZ, 1500.0);
        assert_eq!(onset(&render_all(&mut m, 4800, 192)), 193);
    }

    #[test]
    fn layers_follow_the_heat_and_fade_without_a_step() {
        let tone = |frame, layer| FrameEvent { frame, patch: Patch::Instr(Instr::Pad), freq: 330.0, vel: 0.8, gate: 1.0, pan: 0.0, var: 0.0, layer };
        let peak = |b: &[f32]| b.iter().fold(0f32, |m, s| m.max(s.abs()));
        let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
        m.load(Arc::from(vec![tone(0, 1), tone(48_000, 2), tone(96_000, 1), tone(96_000, 3)]), 0);
        m.set_playing(true);
        m.controls().set_heat(1);
        let loud = peak(&render_all(&mut m, 24_000, 192));
        assert!(loud > 0.02, "layer 1 plays at heat 1");
        let echo = 0.05 * loud; // 26 dB down
        // Combo lost in the middle of the note.
        m.controls().set_heat(0);
        let out = render_all(&mut m, 24_000, 192);
        let step = out.chunks(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0f32, f32::max);
        assert!(step < 0.05, "{step}");
        assert!(peak(&out[..2 * 480]) > 0.01, "it fades");
        assert!(peak(&out[2 * 23_500..]) < echo, "and ends but for its echo");
        m.controls().set_heat(1);
        assert!(peak(&render_all(&mut m, 48_000, 192)[48_000..]) < echo, "layer 2 is not reached");
        assert!(peak(&render_all(&mut m, 9_600, 192)) > 0.02, "layer 1 is back");
    }

    #[test]
    fn layer_fades_do_not_depend_on_the_block_size() {
        let e = FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 330.0, vel: 0.8, gate: 1.0, pan: 0.0, var: 0.0, layer: 1 };
        let run = |block| {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            m.load(Arc::from(vec![e]), 0);
            m.set_playing(true);
            m.controls().set_heat(1);
            let mut out = render_all(&mut m, 9_600, block);
            m.controls().set_heat(0);
            out.extend(render_all(&mut m, 9_600, block));
            out
        };
        let (a, b) = (run(64), run(480));
        assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 1e-4));
    }

    #[test]
    fn seek_skips_past_events_and_sfx_play_while_paused() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        m.load(Arc::from(vec![kick(10), kick(20_000)]), 15_000);
        m.set_playing(true);
        let out = render_all(&mut m, 8000, 256);
        assert_eq!(onset(&out), 5000);
        m.set_playing(false);
        q.push(SfxCmd { sfx: Sfx::Shot, pan: -1.0, gain: 1.0, variant: 3 });
        let frame_before = m.frame();
        let mut buf = vec![0.0; 512];
        m.render(&mut buf);
        assert_eq!(m.frame(), frame_before, "paused song does not advance");
        let left: f32 = buf.chunks(2).map(|f| f[0].abs()).sum();
        let right: f32 = buf.chunks(2).map(|f| f[1].abs()).sum();
        assert!(left > 1.0 && right < 1e-4, "hard-left pan: {left} {right}");
        assert_eq!(m.stream_frame(), 8000 + 256);
    }

    #[test]
    fn a_menu_edge_bump_sits_well_below_a_move() {
        // Sign changes in the first 10 ms of the left channel: two per cycle.
        let pitch = |variant| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            q.push(SfxCmd { sfx: Sfx::UiMove, pan: 0.0, gain: 1.0, variant });
            let out = render_all(&mut m, 480, 240);
            let left: Vec<f32> = out.chunks(2).map(|f| f[0]).filter(|x| x.abs() > 1e-6).collect();
            assert!(left.len() > 400, "variant {variant} sounds");
            left.windows(2).filter(|w| (w[0] > 0.0) != (w[1] > 0.0)).count() as f32 * 50.0
        };
        let (moved, bumped, retry) = (pitch(0), pitch(Sfx::UI_EDGE), pitch(3));
        assert!((moved - 1200.0).abs() < 150.0, "move at {moved} Hz");
        assert!((bumped - 500.0).abs() < 150.0, "bump at {bumped} Hz");
        // The tutorial's retry tick carries a key; it stays a plain move.
        assert_eq!(retry, moved);
    }

    #[test]
    fn cuts_decay_instead_of_clicking() {
        // A held pad, plain and through the preview low-pass: seek, stop.
        let pad = FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 220.0, vel: 0.8, gate: 4.0, pan: 0.0, var: 0.0, layer: 0 };
        for (lowpass, stop) in [(false, false), (false, true), (true, false), (true, true)] {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            if lowpass {
                m.controls().set_music_lowpass(900.0, 0.0);
            }
            m.load(Arc::from(vec![pad]), 0);
            m.set_playing(true);
            let mut before = render_all(&mut m, 24_000, 256);
            // Cut at a loud sample, where a hard stop would click most.
            let peak = before[before.len() - 2 * 2_400..].chunks(2).fold(0.0f32, |p, f| p.max(f[0].abs()));
            assert!(peak > 0.01, "the pad sounds: {peak}");
            for _ in 0..4_800 {
                if before[before.len() - 2].abs() > 0.7 * peak {
                    break;
                }
                before.extend(render_all(&mut m, 1, 1));
            }
            let last = before[before.len() - 2];
            m.seek(1_000_000);
            m.set_playing(!stop);
            let after = render_all(&mut m, 2_400, 64);
            let step = after.chunks(2).map(|f| f[0]).scan(last, |p, x| Some((x - std::mem::replace(p, x)).abs())).fold(0.0f32, f32::max);
            assert!(step < 0.02 * last.abs(), "lowpass {lowpass} stop {stop}: step {step} from {last}");
            assert!(after[2 * 1_920..].iter().all(|&s| s == 0.0), "silent within 40 ms");
        }
    }

    #[test]
    fn sfx_overflow_is_counted_not_blocking() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        for i in 0..40 {
            q.push(SfxCmd { sfx: Sfx::HitPerfect, pan: 0.0, gain: 1.0, variant: i });
        }
        let mut buf = vec![0.0; 256];
        m.render(&mut buf);
        assert_eq!(m.stats.sfx_dropped_voices, 40 - SFX_VOICES as u32);
        assert_eq!(q.voice_drops(), m.stats.sfx_dropped_voices);
        assert_eq!(q.dropped(), 40 - SFX_VOICES as u32);
        assert!(buf.iter().all(|s| s.abs() <= 1.0));
    }

    fn sfx(sfx: Sfx, variant: u32) -> SfxCmd {
        SfxCmd { sfx, pan: 0.0, gain: 1.0, variant }
    }

    #[test]
    fn a_large_id_cannot_change_the_surface_or_tune_an_untuned_hit() {
        use crate::synth::Impact;
        let seed = Sfx::hit_seed(u32::MAX);
        assert_eq!(Impact::from_variant(seed), Impact::Plain);
        assert_eq!(Sfx::tuned_hz(seed), 0.0);
        let note = Sfx::tuned_variant(81, u32::MAX);
        assert_eq!(Impact::from_variant(note), Impact::Plain);
        assert_eq!(Sfx::tuned_hz(Impact::Core.variant(note)), 880.0);
    }

    fn onset_power(x: &[f32], rate: u32, hz: f32) -> f32 {
        let mut z = [0.0; 2];
        for (i, f) in x.chunks_exact(2).take(rate as usize / 50).enumerate() {
            let (s, c) = (std::f32::consts::TAU * hz * i as f32 / rate as f32).sin_cos();
            z[0] += f[0] * s;
            z[1] += f[0] * c;
        }
        z[0] * z[0] + z[1] * z[1]
    }

    #[test]
    fn results_chimes_reach_the_final_strike_in_the_preview_key() {
        use crate::synth::Reward;
        for rate in [44_100, 48_000, 96_000] {
            for minor in [0, 1] {
                for reward in [Reward::Medal, Reward::Unlock] {
                    let q = Arc::new(SfxQueue::new());
                    let mut m = Mixer::new(rate, q.clone());
                    q.push(sfx(Sfx::Reward(reward), 5 | minor << 8));
                    let buf = render_all(&mut m, rate as usize / 2, 191);
                    let last = &buf[2 * (rate as usize / 4)..];
                    let note = if reward == Reward::Unlock { 81 - minor } else { 77 };
                    let f = midi_to_hz(note as f32);
                    assert!(onset_power(last, rate, f) > 100.0);
                    assert!(onset_power(last, rate, f) > 8.0 * onset_power(last, rate, f * 0.75));
                    assert!(buf.windows(3).all(|s| (s[2] - s[0]).abs() < 0.1));
                }
            }
        }
    }

    #[test]
    fn held_pulses_shift_energy_up_an_octave_at_similar_level() {
        for rate in [44_100, 48_000, 96_000] {
            for note in [70, 81, 86] {
                let tuned = Sfx::tuned_variant(note, u32::MAX);
                let f = Sfx::tuned_hz(tuned);
                let mut previous = 0.0;
                let mut first = 0.0;
                for k in 1..6 {
                    let q = Arc::new(SfxQueue::new());
                    let mut m = Mixer::new(rate, q.clone());
                    q.push(sfx(Sfx::HoldTick, Sfx::hold_tick(tuned, k, 6)));
                    let buf = render_all(&mut m, rate as usize / 12, 192);
                    let power = |hz| onset_power(&buf, rate, hz);
                    let ratio = power(2.0 * f) / power(f);
                    let energy = buf.iter().map(|x| x * x).sum::<f32>();
                    if k == 1 {
                        first = energy;
                        assert!(ratio < 0.1);
                    }
                    assert!(ratio > previous && (0.7..1.4).contains(&(energy / first)), "{rate} {note} {k} {ratio} {previous} {}", energy / first);
                    previous = ratio;
                }
                assert!(previous > 2.0);
            }
        }
    }

    #[test]
    fn twin_chord_survives_a_half_cycle_between_hands() {
        use crate::synth::Impact::{TwinFirst, TwinPair};
        for rate in [44_100, 48_000, 96_000] {
            for seed in [0, Sfx::tuned_variant(81, u32::MAX)] {
                let root = if seed == 0 { 660.0 } else { 880.0 };
                for grade in [Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood] {
                    let play = |gap| {
                        let q = Arc::new(SfxQueue::new());
                        let mut m = Mixer::new(rate, q.clone());
                        q.push(SfxCmd { gain: 0.4, ..sfx(Sfx::HitGreat, TwinFirst.variant(seed)) });
                        render_all(&mut m, gap, 127);
                        let gain = if grade == Sfx::HitGood { 0.7 * 0.631 } else { 0.7 };
                        q.push(SfxCmd { gain, ..sfx(grade, TwinPair.variant(seed)) });
                        let x = render_all(&mut m, rate as usize / 50, 127);
                        [1.0, 1.5, 2.0].map(|h| onset_power(&x, rate, root * h))
                    };
                    let together = play(0);
                    let offset = play((rate as f32 / (2.0 * root)).round() as usize);
                    for chord in [together, offset] {
                        assert!((0.05..10.0).contains(&(chord[1] / chord[0])));
                        if grade != Sfx::HitGood {
                            assert!(chord[2] > 0.1 * chord[0]);
                        }
                    }
                    assert!(offset[0] > 0.5 * together[0]);
                }
            }
        }
    }

    #[test]
    fn burst_pips_alternate_harmonics_and_clear_the_next_sixteenth() {
        use crate::synth::Impact::{PipEven, PipOdd};
        for rate in [44_100, 48_000, 96_000] {
            for grade in [Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood] {
                for (impact, harmonic, other) in [(PipOdd, 2.0, 3.0), (PipEven, 3.0, 2.0)] {
                    let q = Arc::new(SfxQueue::new());
                    let mut m = Mixer::new(rate, q.clone());
                    m.dry_hits = true;
                    let variant = impact.variant(Sfx::tuned_variant(81, u32::MAX));
                    q.push(SfxCmd { gain: 0.5, ..sfx(grade, variant) });
                    let x = render_all(&mut m, rate as usize / 12, 127);
                    let power = |h: f32| onset_power(&x, rate, 880.0 * h);
                    assert!(power(harmonic) > 4.0 * power(other), "{grade:?} {impact:?}");
                    let tail = &x[2 * (rate as usize * 65 / 1000)..];
                    assert!(tail.iter().all(|s| s.abs() < 0.0001));
                }
            }
        }
    }

    #[test]
    fn multi_hit_resonances_follow_the_note_and_leave_room_for_the_next_hit() {
        use crate::synth::Impact::*;
        for rate in [44_100, 48_000, 96_000] {
            let play = |impact: crate::synth::Impact, block| {
                let q = Arc::new(SfxQueue::new());
                let mut m = Mixer::new(rate, q.clone());
                m.dry_hits = true;
                let variant = impact.variant(Sfx::tuned_variant(81, 7));
                q.push(SfxCmd { gain: 0.7, ..sfx(Sfx::HitPerfect, variant) });
                render_all(&mut m, rate as usize / 7, block)
            };
            let [plain, plate, core, shard] = [Plain, Plate, Core, Shard].map(|i| play(i, 192));
            let energy = |x: &[f32], ms| x[2 * (rate as usize * ms / 1000)..].iter().map(|s| s * s).sum::<f32>();
            let power = |x: &[f32], hz| onset_power(x, rate, hz);
            for (i, x, ms) in [(Plate, &plate, 70), (Core, &core, 120), (Shard, &shard, 45)] {
                let alt = play(i, 127);
                let end = 2 * (rate as usize * ms / 1000);
                assert!(x[..end] == alt[..end]);
                // Only the high-pass drain after release can differ.
                assert!(x.iter().zip(alt).all(|(a, b)| (a - b).abs() < 1e-7));
                assert!(power(x, 880.0) > 0.4 * power(&plain, 880.0));
                assert!(x.iter().all(|s| s.abs() < 0.5));
            }
            assert!(power(&core, 440.0) > 10.0 * power(&plain, 440.0));
            assert!(power(&shard, 3520.0) > 10.0 * power(&plain, 3520.0));
            assert!(energy(&shard, 55) < 1e-6 && energy(&plate, 55) > 0.01);
            assert!(energy(&plate, 80) < 1e-6 && energy(&core, 80) > 0.01);
        }
    }

    #[test]
    fn broken_beam_falls_over_the_miss_and_fades_with_it() {
        for rate in [44_100, 48_000, 96_000] {
            let play = |variant, block| {
                let q = Arc::new(SfxQueue::new());
                let mut m = Mixer::new(rate, q.clone());
                q.push(SfxCmd { gain: 0.35, ..sfx(Sfx::Miss, variant) });
                render_all(&mut m, rate as usize / 6, block)
            };
            let miss = play(0, 192);
            let energy = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>();
            for note in [70, 81, 86] {
                let v = Sfx::tuned_variant(note, 1);
                let beam = play(v, 192);
                assert!(beam.iter().zip(play(v, 127)).all(|(a, b)| (a - b).abs() < 1e-7));
                assert!(beam[0] == 0.0 && energy(&beam[rate as usize / 4..]) < 1e-6);
                assert!(energy(&beam) < 2.0 * energy(&miss));
                // Remove the thud and count cycles in two 20 ms windows.
                let ring: Vec<_> = beam.iter().zip(&miss).step_by(2).map(|(a, b)| a - 0.85 * b).collect();
                let cycles = |i| ring[i..i + rate as usize / 50].windows(2).filter(|w| w[0] <= 0.0 && w[1] > 0.0).count() as f32;
                let expected = Sfx::tuned_hz(v) * 0.02;
                assert!((cycles(1) - 0.84 * expected).abs() < 1.2);
                assert!((cycles(rate as usize / 20) - 0.55 * expected).abs() < 1.2);
            }
        }
    }

    #[test]
    fn mine_crunch_cuts_through_without_drowning_the_grade() {
        for rate in [44_100, 48_000, 96_000] {
            let play = |effect, variant, block| {
                let q = Arc::new(SfxQueue::new());
                let mut m = Mixer::new(rate, q.clone());
                let gain = if effect == Sfx::Miss { 0.35 } else { 0.7 };
                q.push(SfxCmd { gain, ..sfx(effect, variant) });
                render_all(&mut m, rate as usize / 5, block)
            };
            let energy = |x: &[f32]| x.iter().map(|s| s * s).sum::<f32>();
            let perfect = energy(&play(Sfx::HitPerfect, 0, 192));
            let miss = energy(&play(Sfx::Miss, 0, 192));
            for seed in 0..8 {
                let mine = play(Sfx::MineHit, seed, 192);
                let alt = play(Sfx::MineHit, seed, 257);
                let n = rate as usize / 10; // 50 ms stereo
                // Only the high-pass drain after the voice ends may vary.
                assert!(mine[..3 * n] == alt[..3 * n]);
                assert!(mine.iter().zip(alt).all(|(a, b)| (a - b).abs() < 1e-7));
                assert_eq!(mine[0], 0.0);
                let e = energy(&mine);
                assert!(e > 3.0 * miss && e < 0.5 * perfect, "{rate} Hz, seed {seed}, energy {e}");
                assert!(energy(&mine[..n]) > 3.0 * energy(&mine[n..2 * n]));
                assert!(energy(&mine[2 * n..3 * n]) > 0.001 * e);
                assert!(energy(&mine[3 * n..]) < 1e-5 * e);
            }
        }
    }

    #[test]
    fn feedback_during_music_saves_one_block() {
        for n in [96, 192, 257, 480] {
            for cue in [Sfx::Shot, Sfx::HitPerfect] {
                let run = |arrival| {
                    let q = Arc::new(SfxQueue::new());
                    let mut m = Mixer::new(48_000, q.clone());
                    m.load(Arc::from(vec![kick(0)]), 0);
                    m.set_playing(true);
                    let mut out = vec![0.0; 4 * n];
                    let publish = |phase| {
                        if arrival == phase {
                            assert!(q.push(sfx(cue, 0)));
                        }
                    };
                    publish(1);
                    m.render_block(&mut out[..2 * n], |at| if at == 0 { publish(2) });
                    publish(3);
                    m.render(&mut out[2 * n..]);
                    out
                };
                let music = run(0);
                let delta = |arrival| run(arrival).iter().zip(&music).map(|(a, b)| a - b).collect::<Vec<_>>();
                let early = onset(&delta(1));
                assert!(early < n);
                assert_eq!(onset(&delta(2)), early);
                assert_eq!(onset(&delta(3)), early + n);
            }
        }
    }

    #[test]
    fn feedback_during_effects_uses_the_next_unwritten_chunk() {
        for n in [96, 192, 257, 480] {
            for cue in [Sfx::Shot, Sfx::HitPerfect] {
                let run = |arrival| {
                    let q = Arc::new(SfxQueue::new());
                    let mut m = Mixer::new(48_000, q.clone());
                    let mut out = vec![0.0; 4 * n];
                    m.render_block(&mut out[..2 * n], |at| {
                        if at == arrival {
                            assert!(q.push(sfx(cue, 0)));
                        }
                    });
                    if arrival == n {
                        assert!(q.push(sfx(cue, 0)));
                    }
                    m.render(&mut out[2 * n..]);
                    out
                };
                let immediate = run(0);
                let deferred = onset(&run(n));
                for at in (48..n).step_by(48) {
                    let actual = run(at);
                    assert_eq!(deferred - onset(&actual), n - at);
                    assert_eq!(actual[2 * at..], immediate[..4 * n - 2 * at]);
                }
            }
        }
    }

    #[test]
    fn late_hit_after_idle_and_split_warnings_matches_separate_callbacks() {
        let run = |split| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            m.load(Arc::from([FrameEvent::obstacle(103, ObstacleCue::Left), FrameEvent::obstacle(144, ObstacleCue::Duck)]), 0);
            m.set_playing(true);
            let mut out = [0.0; 512];
            let publish = |at| {
                if at == 96 || at == 144 {
                    assert!(q.push(sfx(Sfx::HitPerfect, at as u32)));
                }
            };
            if split {
                for (i, chunk) in out.chunks_mut(96).enumerate() {
                    publish(i * 48);
                    m.render(chunk);
                }
            } else {
                m.render_block(&mut out, publish);
            }
            out
        };
        let reference = run(true);
        assert!((96..103).contains(&onset(&reference)));
        assert_eq!(run(false), reference);
    }

    #[test]
    fn both_pickups_share_one_budget_even_on_voice_overflow() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        for _ in 1..crate::queue::CAPACITY {
            assert!(q.push(sfx(Sfx::Shot, 0)));
        }
        m.render_block(&mut [0.0; 384], |at| {
            if at != 0 { return; }
            assert!(q.push(sfx(Sfx::Shot, 1)));
            assert!(q.push(sfx(Sfx::Shot, 2)));
        });
        assert_eq!(q.pop(), Some(sfx(Sfx::Shot, 2)));
        assert_eq!(q.pop(), None);
    }

    #[test]
    fn full_voices_drop_cosmetic_sounds_before_hits() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        for i in 0..SFX_VOICES as u32 {
            q.push(sfx(Sfx::HoldTick, i));
        }
        let mut buf = vec![0.0; 64];
        m.render(&mut buf);
        assert_eq!(m.stats.sfx_dropped_voices, 0);
        // A hit takes the oldest cosmetic voice; another cosmetic sound is dropped.
        q.push(sfx(Sfx::HitPerfect, 0));
        q.push(sfx(Sfx::Stray, 0));
        m.render(&mut buf);
        let patches: Vec<_> = m.sfx.iter().map(|v| v.patch).collect();
        assert_eq!(patches.iter().filter(|p| **p == Patch::Sfx(Sfx::HitPerfect)).count(), 1);
        assert!(!patches.contains(&Patch::Sfx(Sfx::Stray)));
        assert_eq!(m.sfx[0].patch, Patch::Sfx(Sfx::HitPerfect), "the oldest voice was stolen");
        assert_eq!(m.stats.sfx_dropped_voices, 2);
        assert_eq!(q.voice_drops(), 2);
        // With only feedback voices playing, a new hit is dropped, not a playing one.
        let mut m = Mixer::new(48_000, q.clone());
        for i in 0..=SFX_VOICES as u32 {
            q.push(sfx(Sfx::Shot, i));
        }
        m.render(&mut buf);
        assert!(m.sfx.iter().all(|v| v.active && v.patch == Patch::Sfx(Sfx::Shot)));
        assert_eq!(m.stats.sfx_dropped_voices, 1);
    }

    #[test]
    fn staggered_steals_preserve_both_channels_across_pickups() {
        let play = |block, steals| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            for i in 0..SFX_VOICES {
                q.push(SfxCmd {
                    pan: if i == 0 { 1.0 } else { -1.0 },
                    gain: if i < 2 { 1.0 } else { 0.0 },
                    ..sfx(Sfx::HoldTick, i as u32)
                });
            }
            render_all(&mut m, 127, block);
            let mut out = Vec::new();
            for (i, frames) in [13, 1024].into_iter().enumerate() {
                if i < steals {
                    q.push(SfxCmd { gain: 0.0, ..sfx(Sfx::HitPerfect, 0) });
                }
                out.extend(render_all(&mut m, frames, block));
            }
            out
        };
        let reference = play(192, 0);
        let cut = play(192, 2);
        assert_eq!(cut, play(7, 2));
        // The second steal on the left must leave the right fade intact.
        assert!(cut[1..].iter().step_by(2).eq(play(192, 1)[1..].iter().step_by(2)));
        for i in [1, 26] {
            assert!(reference[i].abs() > 1e-5);
            assert!((cut[i] - reference[i]).abs() < 1e-6);
        }
        assert!(cut[2000..].iter().all(|x| x.abs() < 1e-6));
    }

    #[test]
    fn a_ninth_warning_cannot_cut_off_an_earlier_one() {
        // Deliberately denser than a chart. Every occupied voice is protected.
        let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
        let mut cues: Vec<_> = (0..SFX_VOICES as i64).map(|i| FrameEvent::obstacle(i, ObstacleCue::Right)).collect();
        cues.push(FrameEvent::obstacle(SFX_VOICES as i64, ObstacleCue::Left));
        m.load(Arc::from(cues), 0);
        m.set_playing(true);
        m.render(&mut [0.0; 128]);
        assert!(m.sfx.iter().all(|v| v.active && v.patch == Patch::Sfx(Sfx::Obstacle(ObstacleCue::Right))));
        assert_eq!(m.stats.sfx_dropped_voices, 1);
    }

    #[test]
    fn a_warning_survives_a_full_bank_of_shots_and_protects_other_warnings() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        m.load(Arc::from([FrameEvent::obstacle(96, ObstacleCue::Left)]), 0);
        m.set_playing(true);
        for i in 0..SFX_VOICES as u32 {
            assert!(q.push(sfx(Sfx::Shot, i)));
        }
        m.render(&mut [0.0; 192]);
        assert!(m.sfx.iter().all(|v| v.active && v.patch == Patch::Sfx(Sfx::Shot)));
        m.render(&mut [0.0; 192]);
        assert_eq!(m.sfx[0].patch, Patch::Sfx(Sfx::Obstacle(ObstacleCue::Left)));
        assert!(m.sfx[0].active && m.sfx[0].age() > 0.0);
        assert_eq!(q.voice_drops(), 1);

        // This time the oldest voice is itself a warning and the newest
        // is expendable. Only after that may a shot give way.
        let mut m = Mixer::new(48_000, q.clone());
        m.load(Arc::from([FrameEvent::obstacle(96, ObstacleCue::Right), FrameEvent::obstacle(192, ObstacleCue::Duck)]), 0);
        m.set_playing(true);
        assert!(q.push(sfx(Sfx::Obstacle(ObstacleCue::Left), 0)));
        for i in 1..SFX_VOICES as u32 - 1 {
            assert!(q.push(sfx(Sfx::Shot, i)));
        }
        assert!(q.push(sfx(Sfx::HoldTick, 0)));
        m.render(&mut [0.0; 576]);
        assert_eq!(m.sfx[0].patch, Patch::Sfx(Sfx::Obstacle(ObstacleCue::Left)));
        assert_eq!(m.sfx[SFX_VOICES - 1].patch, Patch::Sfx(Sfx::Obstacle(ObstacleCue::Right)));
        assert_eq!(m.sfx[1].patch, Patch::Sfx(Sfx::Obstacle(ObstacleCue::Duck)));
        assert_eq!(m.stats.sfx_dropped_voices, 2);
        assert_eq!(q.voice_drops(), 3);
    }

    /// Steady-state gain (dB) of the SFX bus high-pass for a sine at `hz`.
    fn highpass_gain_db(hz: f32) -> f32 {
        let rate = 48_000;
        let mut hp = Biquad2::highpass(SFX_HIGHPASS_HZ, rate);
        let mut buf: Vec<f32> = (0..2 * rate as usize).map(|i| (core::f32::consts::TAU * hz * (i / 2) as f32 / rate as f32).sin()).collect();
        hp.process(&mut buf);
        // Skip the first half second (settling); compare RMS with the input's.
        let tail = &buf[rate as usize..];
        let rms = (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt();
        20.0 * (rms / core::f32::consts::FRAC_1_SQRT_2).log10()
    }

    #[test]
    fn sfx_bus_is_high_passed_at_250_hz() {
        // GAME_DESIGN §8: the kick and bass own the low end.
        let (kick, corner, hit) = (highpass_gain_db(55.0), highpass_gain_db(250.0), highpass_gain_db(1000.0));
        assert!(kick < -24.0, "55 Hz {kick} dB");
        assert!((corner + 3.0).abs() < 0.3, "250 Hz {corner} dB");
        assert!(hit.abs() < 0.3, "1 kHz {hit} dB");
        // The Miss sweep still comes through, and low content does not.
        let render = |cmd: SfxCmd| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            q.push(cmd);
            render_all(&mut m, 9_600, 256)
        };
        let miss = render(sfx(Sfx::Miss, 3));
        let peak = miss.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.05, "miss through the high-pass peaks at {peak}");
        // Every SFX voice has ended by 0.2 s; the bus is silent after it.
        assert!(miss[2 * 9_600 - 200..].iter().all(|&s| s == 0.0));
    }

    #[test]
    fn isolated_feedback_tails_match_continuous_render() {
        for cue in [Sfx::Miss, Sfx::HitPerfect] {
            let render = |block| {
                let queue = Arc::new(SfxQueue::new());
                let mut mixer = Mixer::new(48_000, queue.clone());
                mixer.dry_hits = true;
                queue.push(sfx(cue, 3));
                render_all(&mut mixer, 9600, block)
            };
            // One call keeps the filter running through the entire tail.
            let reference = render(9600);
            for block in [1, 48, 192, 1024] {
                let actual = render(block);
                let error = actual.iter().zip(&reference).map(|(x, y)| (x - y).abs()).fold(0.0f32, f32::max);
                assert!(error < 1e-7, "{cue:?}, {block} frames: {error}");
                // Latest callback end for this 120 ms cue, plus the 20 ms drain budget.
                assert!(actual[2 * (6144 + 960)..].iter().all(|&x| x == 0.0));
                let last = actual.iter().rposition(|&x| x != 0.0).unwrap();
                println!("{cue:?} {block}: last frame {}, step {}, peak error {error}", last / 2, actual[last].abs());
            }
        }
    }

    #[test]
    fn idle_drain_checks_both_channels_and_stops_at_budget() {
        let mut mixer = Mixer::new(48_000, Arc::new(SfxQueue::new()));
        mixer.sfx_hp.z[1][1] = 0.1;
        mixer.drain_frames = 2;
        let mut out = [0.0; 8];
        mixer.render(&mut out);
        assert!(out[3] > 0.0);
        assert_eq!(out[4..], [0.0; 4]);
        assert_eq!(mixer.sfx_hp.z, [[0.0; 2]; 2]);
    }

    #[test]
    fn feedback_tails_end_within_one_16th_of_fast_songs() {
        // 160 BPM: a dotted-eighth echo of 281 ms, a 16th of 94 ms.
        let length = |delay: Option<f32>, s: Sfx| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            if let Some(d) = delay {
                m.set_delay(d);
            }
            q.push(sfx(s, 1));
            let mut buf = vec![0.0; 2 * 48];
            // Milliseconds rendered when the voice has ended (1 ms blocks).
            let mut ms = 0;
            loop {
                m.render(&mut buf);
                ms += 1;
                if !m.sfx.iter().any(|v| v.active) {
                    return ms;
                }
            }
        };
        let near = |got: i32, want: i32, what: &str| assert!((got - want).abs() <= 1, "{what}: {got} ms, want {want}");
        let fast = Some(0.75 * 60.0 / 160.0);
        near(length(None, Sfx::HitPerfect), 120, "perfect, no song");
        near(length(fast, Sfx::HitPerfect), 94, "perfect at 160 BPM");
        near(length(fast, Sfx::Miss), 94, "miss at 160 BPM");
        near(length(Some(0.75 * 60.0 / 100.0), Sfx::HitPerfect), 120, "120 ms cap at 100 BPM");
        near(length(fast, Sfx::MineHit), 150, "the mine crunch keeps 150 ms");
        near(length(fast, Sfx::Shot), 80, "shot");
    }

    #[test]
    fn hits_on_every_16th_at_150_bpm_never_run_out_of_voices() {
        // Both hands shoot and hit on every 16th (100 ms) for 4 s, with a hold
        // tick and a stray on every other one: 8 voices hold it all.
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        let mut buf = vec![0.0; 2 * 4_800];
        for i in 0..40 {
            for c in [sfx(Sfx::Shot, 0), sfx(Sfx::Shot, 1), sfx(Sfx::HitPerfect, i), sfx(Sfx::HitGreat, i)] {
                q.push(c);
            }
            if i % 2 == 0 {
                q.push(sfx(Sfx::HoldTick, i));
                q.push(sfx(Sfx::Stray, i));
            }
            m.render(&mut buf);
        }
        assert_eq!(m.stats.sfx_dropped_voices, 0);
    }

    #[test]
    fn ducking_a_live_accent_preserves_the_waveform_and_does_not_stack() {
        let play = |hits| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            q.push(sfx(Sfx::Milestone, 0));
            render_all(&mut m, 211, 64);
            for _ in 0..hits {
                q.push(SfxCmd { gain: 0.0, ..sfx(Sfx::HitGreat, 0) });
            }
            render_all(&mut m, 1024, 17)
        };
        let full = play(0);
        let ducked = play(1);
        assert_eq!(ducked, play(2));
        assert!(full[0].abs() > 1e-4);
        assert!((ducked[0] - full[0]).abs() < 1e-6);
        let peak = |x: &[f32]| x[1500..].iter().copied().fold(0.0f32, f32::max);
        assert!((peak(&ducked) / peak(&full) - DUCK_GAIN).abs() < 0.01);
    }

    #[test]
    fn combo_accent_ducks_under_a_hit_on_the_same_tick() {
        let peak = |cmds: &[SfxCmd], gap: usize| {
            let q = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, q.clone());
            let mut buf = vec![0.0; 2 * 48];
            q.push(cmds[0]);
            for _ in 0..gap {
                m.render(&mut buf);
            }
            for c in &cmds[1..] {
                q.push(*c);
            }
            m.render(&mut buf);
            let i = m.sfx.iter().position(|v| v.patch == Patch::Sfx(Sfx::Milestone)).unwrap();
            (m.sfx[i].gl, m.sfx[i].gr)
        };
        let alone = peak(&[sfx(Sfx::Milestone, 0)], 0);
        let after_hit = peak(&[sfx(Sfx::HitGreat, 0), sfx(Sfx::Milestone, 0)], 0);
        let before_hit = peak(&[sfx(Sfx::Milestone, 0), sfx(Sfx::HitPerfect, 0)], 2);
        let two_hits = peak(&[sfx(Sfx::Milestone, 0), sfx(Sfx::HitPerfect, 0), sfx(Sfx::HitGood, 1)], 1);
        let late = peak(&[sfx(Sfx::Milestone, 0), sfx(Sfx::HitPerfect, 0)], 40);
        let shot = peak(&[sfx(Sfx::Shot, 0), sfx(Sfx::Milestone, 0)], 0);
        for ducked in [after_hit, before_hit, two_hits] {
            assert!((ducked.0 - alone.0 * DUCK_GAIN).abs() < 1e-6 && (ducked.1 - alone.1 * DUCK_GAIN).abs() < 1e-6, "{ducked:?} vs {alone:?}");
        }
        assert_eq!(late, alone, "a hit 40 ms after the accent is another tick");
        assert_eq!(shot, alone, "a shot click does not duck the accent");
    }

    #[test]
    fn filter_bypass_is_smooth_and_independent_of_callback_size() {
        let render = |block: usize| {
            let mut f = Mixer::new(48_000, Arc::new(SfxQueue::new())).filter;
            let mut out = Vec::new();
            // Interrupt both fades, then let a full recovery finish.
            for (hz, ms, frames) in [(900.0, 0.0, 72), (20_000.0, 1.0, 96), (150.0, 10.0, 512), (20_000.0, 5.0, 600)] {
                f.retarget(hz, ms, 48_000);
                let start = out.len();
                for i in start / 2..start / 2 + frames {
                    out.extend([1.0, (i as f32 * 1.7).sin()]);
                }
                for chunk in out[start..].chunks_mut(2 * block) {
                    f.process(chunk, 1.0 / 48_000.0);
                }
            }
            assert_eq!(f.wet, 0.0);
            assert_eq!(f.st, [[0.0; 2]; 2]);
            assert!(out[0] > 0.99);
            assert!(out.windows(3).step_by(2).all(|w| (w[2] - w[0]).abs() < 0.05));
            out
        };
        assert_eq!(render(1), render(257));
    }

    #[test]
    fn small_cutoff_updates_land_on_time() {
        let mut f = Mixer::new(48_000, Arc::new(SfxQueue::new())).filter;
        f.retarget(1400.0, 0.0, 48_000);
        f.process(&mut [0.0; 2], 1.0 / 48_000.0);
        f.retarget(1400.1, 200.0, 48_000);
        f.process(&mut [0.0; 9599 * 2], 1.0 / 48_000.0);
        assert!(f.cur < f64::from(f.target));
        f.process(&mut [0.0; 2], 1.0 / 48_000.0);
        assert_eq!(f.cur, f64::from(f.target));
    }

    #[test]
    fn invalid_sweeps_preserve_both_parameters_and_levels_use_unit_bounds() {
        let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
        m.load(Arc::from([kick(0)]), 0);
        m.set_playing(true);
        let c = m.controls();
        c.set_music_volume(0.5);
        c.set_sfx_volume(0.75);
        c.set_ambience(1, 0.5);
        c.set_music_lowpass(1400.0, 200.0);
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            c.set_music_volume(bad);
            c.set_sfx_volume(bad);
            c.set_ambience(2, bad);
            c.set_music_lowpass(bad, 50.0);
            c.open(bad);
            assert_eq!(c.sweep(), (1400.0, 200.0));
            let level = if bad == f32::INFINITY { 1.0 } else { 0.0 };
            assert_eq!(c.ambience(), (2, level));
            assert_eq!(MixerControls::get(&c.music_gain), level);
            assert_eq!(MixerControls::get(&c.sfx_gain), level);
            assert!(render_all(&mut m, 512, 128).iter().all(|x| x.is_finite()));
        }
    }

    #[test]
    fn fail_sweep_darkens_music_but_not_feedback() {
        // White-ish music: a dense hat pattern. Compare high-frequency energy
        // (first difference) before and after a fast low-pass sweep.
        let hats: Vec<FrameEvent> = (0..400)
            .map(|i| FrameEvent { frame: i * 240, patch: Patch::Instr(Instr::Hat), freq: 0.0, vel: 1.0, gate: 0.05, pan: 0.0, var: 0.5, layer: 0 })
            .collect();
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        m.load(Arc::from(hats), 0);
        m.set_playing(true);
        let hf = |b: &[f32]| b.chunks(2).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).sum::<f32>();
        let before = render_all(&mut m, 9_600, 256);
        m.controls().set_music_lowpass(150.0, 100.0);
        let _sweep = render_all(&mut m, 9_600, 256);
        let after = render_all(&mut m, 9_600, 256);
        assert!(hf(&after) < 0.02 * hf(&before), "{} vs {}", hf(&after), hf(&before));
        // Feedback sounds stay bright while the music is filtered.
        q.push(SfxCmd { sfx: Sfx::Shot, pan: 0.0, gain: 1.0, variant: 1 });
        let shot = render_all(&mut m, 2_400, 256);
        assert!(hf(&shot) > 5.0 * hf(&after));
        // Re-opening restores the bright signal.
        m.controls().open(10.0);
        let _ = render_all(&mut m, 4_800, 256);
        let reopened = render_all(&mut m, 9_600, 256);
        assert!(hf(&reopened) > 0.5 * hf(&before));
    }

    #[test]
    fn volume_controls_ramp_without_steps() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        m.load(Arc::from(vec![kick(0)]), 0);
        m.set_playing(true);
        m.controls().set_music_volume(0.0);
        let out = render_all(&mut m, 9_600, 64);
        let early: f32 = out[..200].iter().map(|s| s.abs()).sum();
        let late: f32 = out[out.len() - 200..].iter().map(|s| s.abs()).sum();
        assert!(early > 0.0 && late < 1e-3 * early, "{early} {late}");
        // After the kick's click transient, no sample-to-sample steps (clicks).
        let max_step = out.chunks(2).skip(480).collect::<Vec<_>>().windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0f32, f32::max);
        assert!(max_step < 0.05, "{max_step}");
    }

    /// A hit shot on the drums of the fullest drop comes out as it does in
    /// silence. The master used to bend every sample, so each kick took some
    /// of the hit on it and left distortion in its place. Only the drop's
    /// loudest beats may still reach the ceiling.
    #[test]
    fn the_drums_leave_a_hit_on_them_alone() {
        const BEATS: usize = 16;
        let spec = crate::song::CATALOGUE.iter().find(|s| s.id == "parallax-engine").unwrap();
        let song = crate::song::Song::generate(*spec);
        let events: Arc<[FrameEvent]> = Arc::from(song.compile(48_000));
        let drop = song.last_drop_tick().unwrap();
        let at = |beat: usize| song.tempo.tick_to_frame(drop + beat as u64 * u64::from(pulsefire_core::tempo::PPQ), 48_000);
        // The drop's first beats with a Perfect on each. Either side is muted,
        // never left out: every voice started seeds the noise of the next.
        let play = |music: bool, hits: bool| {
            let queue = Arc::new(SfxQueue::new());
            let mut m = Mixer::new(48_000, queue.clone());
            m.load(events.clone(), at(0));
            m.set_trim(if music { spec.music_trim() } else { 0.0 });
            m.set_playing(true);
            (0..BEATS).map(|beat| {
                let gain = if hits { 0.7 } else { 0.0 };
                queue.push(SfxCmd { sfx: Sfx::HitPerfect, pan: 0.0, gain, variant: 7 });
                let mut out = vec![0.0f32; 2 * (at(beat + 1) - at(beat)) as usize];
                m.render(&mut out);
                out
            }).collect::<Vec<_>>()
        };
        let (alone, drums, both) = (play(false, true), play(true, false), play(true, true));
        let power = |x: f32| f64::from(x) * f64::from(x);
        let mut error: Vec<f64> = (0..BEATS).map(|b| {
            let hit: f64 = alone[b].iter().map(|x| power(*x)).sum();
            let lost: f64 = alone[b].iter().zip(&drums[b]).zip(&both[b]).map(|((a, d), b)| power(b - d - a)).sum();
            assert!(hit > 1.0, "{hit}");
            10.0 * (lost / hit).max(1e-12).log10()
        }).collect();
        error.sort_by(f64::total_cmp);
        assert!(error[BEATS / 2] < -35.0 && error[BEATS - 1] < -28.0, "what the drums change of a hit, dB under it: {error:.0?}");
    }

    #[test]
    fn soft_clip_silences_nan_and_bounds_infinity() {
        assert_eq!(soft_clip(f32::NAN), 0.0);
        assert!([f32::INFINITY, f32::NEG_INFINITY].map(soft_clip).iter().all(|x| x.abs() <= 1.0));
    }

    #[test]
    fn soft_clip_is_bounded_monotonic() {
        let mut prev = -2.0;
        for i in -400..=400 {
            let y = soft_clip(i as f32 / 50.0);
            assert!(y >= prev && y.abs() <= 1.0001);
            prev = y;
        }
        // Exact at normal levels, and no step where it starts to bend.
        assert_eq!(soft_clip(-0.7999), -0.7999);
        assert!((soft_clip(0.81) - 0.81).abs() < 1e-4);
        assert!(soft_clip(f32::INFINITY) <= 1.0001);
    }
}

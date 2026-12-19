//! Procedural instruments and feedback sounds. Every sound is synthesised;
//! nothing is sampled. Voices are plain `Copy` structs living in fixed pools.

use crate::rng::Noise;
use core::f32::consts::{FRAC_PI_4, TAU};

/// Music instruments driven by the sequencer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Instr {
    Kick,
    Snare,
    Hat,
    OpenHat,
    Bass,
    Lead,
    Pad,
    /// Karplus-Strong plucked string.
    Pluck,
    /// Two-operator FM bell lead.
    Bell,
    /// Pulse-width-modulated lead through a resonant filter.
    Pulse,
    /// Detuned-saw "reese" bass (mono, glides).
    Reese,
    /// Three-burst hand clap.
    Clap,
    /// Filtered noise riser over the gate length (section transitions).
    Riser,
    /// Sub-bass drop on section downbeats.
    SubDrop,
    /// Long noise cymbal on phrase starts.
    Crash,
}

impl Instr {
    /// Monophonic instruments retrigger their running voice and glide.
    pub fn mono(self) -> bool {
        matches!(self, Instr::Bass | Instr::Reese)
    }
    /// Dips under each kick (`mixer`'s ducking bus).
    pub fn ducks(self) -> bool {
        matches!(self, Instr::Bass | Instr::Reese | Instr::Pad)
    }
    /// Amount sent to the stereo delay.
    pub fn send(self) -> f32 {
        match self {
            Instr::Bell => 0.35,
            Instr::Pluck => 0.3,
            Instr::Lead | Instr::Pulse | Instr::Riser => 0.25,
            Instr::Clap => 0.2,
            Instr::Pad => 0.15,
            Instr::Snare | Instr::Crash => 0.1,
            _ => 0.0,
        }
    }
}

/// Karplus-Strong delay line length (supports >= 94 Hz at 48 kHz).
pub const KS_LEN: usize = 512;

/// Movement requested by an obstacle, in player space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ObstacleCue {
    Left,
    Right,
    Duck,
}

/// Gameplay / UI feedback one-shots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sfx {
    /// Dry click on every trigger edge (variant bit 0: 0 = left hand,
    /// pitched 10% lower, 1 = right; see [`Sfx::shot_variant`]).
    Shot,
    /// Bright inharmonic ring for Perfect.
    HitPerfect,
    /// One resonance plus a falling sine for Great (GAME_DESIGN §8).
    HitGreat,
    /// Falling sine plus filtered noise for Good (played 4 dB down).
    HitGood,
    /// Soft 300 -> 150 Hz down-sweep, no transient, for an expired note.
    Miss,
    /// Harsh buzz for shooting a decoy (150 ms).
    MineHit,
    /// Rising accent on combo milestones (variant = step).
    Milestone,
    UiMove,
    UiSelect,
    /// Calibration click; variant 1 = accented downbeat.
    Metronome,
    /// Dull clink for a shot that hit nothing (quieter and darker than a hit).
    Stray,
    /// Quiet filtered pulse on each held hold tick.
    HoldTick,
    /// The run has failed: a detuned buzz that sinks away (400 ms).
    Fail,
    /// Back out of danger: a rising fifth in the song's key (variant as
    /// [`Sfx::Milestone`]).
    Recover,
    /// A rounded whistle before the obstacle reaches the player.
    Obstacle(ObstacleCue),
    /// Air rushing by: a wall or beam passed cleanly.
    Whoosh,
}

/// Marks an [`Sfx`] variant that carries a note ([`Sfx::tuned_variant`]).
const TUNED: u32 = 1 << 31;

/// GAME_DESIGN §8 "feedback never masks the beat": SFX tails end within
/// 120 ms, so a hit never smears over the next 16th at play tempos (a 16th
/// is 100-125 ms at 120-150 BPM).
pub const SFX_TAIL_SECS: f32 = 0.12;
/// Every SFX fades out linearly over its last 30 ms (no click at the cut).
pub const SFX_FADE_SECS: f32 = 0.03;
const INSTR_FADE_SECS: f32 = 0.004;

impl Sfx {
    /// Total length in seconds, fade included. All sounds that can play
    /// during a song end by [`SFX_TAIL_SECS`] except those the GDD §8 table
    /// times itself: the mine crunch (150 ms), the combo accent, a 3-note
    /// arpeggio at 60 ms steps that is ducked under hits, the recovery chime
    /// (200 ms), and the fail, after which there is nothing left to mask.
    pub fn length_secs(self) -> f32 {
        match self {
            Sfx::Shot => 0.08,
            Sfx::HitPerfect | Sfx::HitGreat | Sfx::Stray | Sfx::Miss | Sfx::Whoosh => SFX_TAIL_SECS,
            Sfx::HitGood => 0.1,
            Sfx::MineHit => 0.15,
            Sfx::Milestone | Sfx::Recover => 0.2,
            Sfx::Fail => 0.4,
            Sfx::UiMove | Sfx::Metronome => 0.06,
            Sfx::UiSelect => SFX_TAIL_SECS,
            Sfx::HoldTick => 0.05,
            Sfx::Obstacle(_) => 0.09,
        }
    }

    /// [`Sfx::Shot`] variant for `hand` (0 left, 1 right) at song `frame`:
    /// the frame seeds the timbre, bit 0 carries the hand.
    pub fn shot_variant(hand: usize, frame: i64) -> u32 {
        ((frame as u32) << 1) | (hand as u32 & 1)
    }

    /// Variant of a hit sound tuned to MIDI `note` (GAME_DESIGN §8: hits ring
    /// in the song's key); `id` seeds the timbre as usual.
    pub fn tuned_variant(note: u8, id: u32) -> u32 {
        TUNED | u32::from(note & 0x7F) << 24 | (id & 0xFF_FFFF)
    }

    /// Pitch in Hz carried by a [`Sfx::tuned_variant`], else 0 (untuned).
    pub fn tuned_hz(variant: u32) -> f32 {
        if variant & TUNED == 0 { 0.0 } else { midi_to_hz((variant >> 24 & 0x7F) as f32) }
    }

    /// Pitch factor of a shot click (GAME_DESIGN §8: left hand 10% lower).
    pub fn shot_pitch(variant: u32) -> f32 {
        if variant & 1 == 0 { 0.9 } else { 1.0 }
    }

    /// Cosmetic one-shots (GAME_DESIGN §8): when every SFX voice is busy,
    /// these are dropped first. They also lose their voice to a feedback sound.
    /// Feedback sounds are the shot click, judgements, the calibration click and select.
    pub fn cosmetic(self) -> bool {
        matches!(self, Sfx::Milestone | Sfx::Recover | Sfx::HoldTick | Sfx::Stray | Sfx::UiMove | Sfx::Whoosh)
    }

    /// A judgement sound that a combo accent on the same tick ducks under.
    pub fn is_hit(self) -> bool {
        matches!(self, Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood | Sfx::MineHit)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Patch {
    Instr(Instr),
    Sfx(Sfx),
}

pub fn midi_to_hz(n: f32) -> f32 {
    440.0 * ((n - 69.0) / 12.0).exp2()
}

#[derive(Clone, Copy, Debug)]
pub struct Voice {
    pub patch: Patch,
    pub active: bool,
    /// Monotonic start order, for stealing the oldest voice.
    pub serial: u64,
    /// The song layer it belongs to (`heat`), 0 for the song itself.
    pub layer: u8,
    t: f32,
    /// Gate length (seconds) for sustained instruments.
    gate: f32,
    /// Total length after which the voice frees itself.
    len: f32,
    freq: f32,
    vel: f32,
    pub(crate) gl: f32,
    pub(crate) gr: f32,
    ph: [f32; 3],
    lp: f32,
    lp2: f32,
    svf: [f32; 2],
    noise: Noise,
    /// Stereo difference of the last sample: added left, taken off right.
    side: f32,
    side_lp: f32,
    var: f32,
    /// Already ducked under a hit (GAME_DESIGN §8); ducking never stacks.
    ducked: bool,
    /// Glide start frequency (mono instruments).
    glide_from: f32,
    send: f32,
    ks_len: usize,
    ks_pos: usize,
    ks: [f32; KS_LEN],
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            patch: Patch::Sfx(Sfx::Shot),
            active: false,
            serial: 0,
            layer: 0,
            t: 0.0,
            gate: 0.0,
            len: 0.0,
            freq: 0.0,
            vel: 0.0,
            gl: 0.0,
            gr: 0.0,
            ph: [0.0; 3],
            lp: 0.0,
            lp2: 0.0,
            svf: [0.0; 2],
            noise: Noise::new(1),
            side: 0.0,
            side_lp: 0.0,
            var: 0.5,
            ducked: false,
            glide_from: 0.0,
            send: 0.0,
            ks_len: 0,
            ks_pos: 0,
            ks: [0.0; KS_LEN],
        }
    }
}

#[inline]
fn sine(ph: f32) -> f32 {
    (ph * TAU).sin()
}
#[inline]
fn saw(ph: f32) -> f32 {
    2.0 * (ph - ph.floor()) - 1.0
}
#[inline]
fn tri(ph: f32) -> f32 {
    let p = ph - ph.floor();
    4.0 * (p - 0.5).abs() - 1.0
}
#[inline]
fn adv(ph: &mut f32, f: f32, dt: f32) -> f32 {
    *ph += f * dt;
    if *ph >= 1.0 {
        *ph -= ph.floor();
    }
    *ph
}
#[inline]
fn onepole(state: &mut f32, x: f32, fc: f32, dt: f32) -> f32 {
    let a = (TAU * fc * dt).min(1.0);
    *state += (x - *state) * a;
    *state
}
#[inline]
fn decay(t: f32, tau: f32) -> f32 {
    (-t / tau).exp()
}
/// Resonant 2-pole low-pass (trapezoidal state-variable filter).
#[inline]
pub(crate) fn svf_lp(st: &mut [f32; 2], x: f32, fc: f32, q: f32, dt: f32) -> f32 {
    let g = (core::f32::consts::PI * (fc * dt).min(0.45)).tan();
    let k = 1.0 / q;
    let a1 = 1.0 / (1.0 + g * (g + k));
    let a2 = g * a1;
    let a3 = g * a2;
    let v3 = x - st[1];
    let v1 = a1 * st[0] + a2 * v3;
    let v2 = st[1] + a2 * st[0] + a3 * v3;
    st[0] = 2.0 * v1 - st[0];
    st[1] = 2.0 * v2 - st[1];
    v2
}
#[inline]
fn pulse(ph: f32, width: f32) -> f32 {
    if ph - ph.floor() < width {
        1.0
    } else {
        -1.0
    }
}
/// Attack / gate / release envelope.
#[inline]
fn ar(t: f32, attack: f32, gate: f32, release: f32) -> f32 {
    if t < attack {
        t / attack
    } else if t < gate {
        1.0
    } else {
        (1.0 - (t - gate) / release).max(0.0)
    }
}

impl Voice {
    /// Start a voice. `freq` is ignored by unpitched patches. `var` in 0..1
    /// varies timbre only.
    pub fn start(&mut self, patch: Patch, freq: f32, vel: f32, gate: f32, pan: f32, var: f32, serial: u64) {
        let len = match patch {
            Patch::Instr(Instr::Kick) => 0.6,
            Patch::Instr(Instr::Snare) => 0.4,
            Patch::Instr(Instr::Hat) => 0.12,
            Patch::Instr(Instr::OpenHat) => 0.5,
            Patch::Instr(Instr::Bass) => gate + 0.06,
            Patch::Instr(Instr::Lead) => gate + 0.15,
            Patch::Instr(Instr::Pad) => gate + 0.6,
            Patch::Instr(Instr::Pluck) => gate + 0.3,
            Patch::Instr(Instr::Bell) => gate + 0.9,
            Patch::Instr(Instr::Pulse) => gate + 0.15,
            Patch::Instr(Instr::Reese) => gate + 0.08,
            Patch::Instr(Instr::Clap) => 0.35,
            Patch::Instr(Instr::Riser) => gate + 0.05,
            Patch::Instr(Instr::SubDrop) => 1.6,
            Patch::Instr(Instr::Crash) => 1.8,
            Patch::Sfx(s) => s.length_secs(),
        };
        let a = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        *self = Voice {
            patch,
            active: true,
            serial,
            layer: 0,
            t: 0.0,
            gate,
            len,
            freq,
            vel,
            gl: a.cos(),
            gr: a.sin(),
            ph: [0.0, 0.25 * var, 0.5 * var],
            lp: 0.0,
            lp2: 0.0,
            svf: [0.0; 2],
            noise: Noise::new((var * 1e6) as u32 ^ (serial as u32).wrapping_mul(2_654_435_761)),
            side: 0.0,
            side_lp: 0.0,
            var,
            ducked: false,
            glide_from: freq,
            send: match patch {
                Patch::Instr(i) => i.send(),
                Patch::Sfx(_) => 0.0,
            },
            ks_len: 0,
            ks_pos: 0,
            ks: self.ks, // contents are re-seeded on first sample
        };
    }

    /// Shorten the voice to at most `secs` (its tail fade moves with it).
    pub fn cap_len(&mut self, secs: f32) {
        self.len = self.len.min(secs);
    }

    /// Seconds since the voice started.
    pub fn age(&self) -> f32 {
        self.t
    }

    /// Scale the voice's output by `k` once (later calls do nothing).
    pub fn duck(&mut self, k: f32) {
        if !self.ducked {
            self.ducked = true;
            self.gl *= k;
            self.gr *= k;
        }
    }

    /// Retrigger a running mono voice: keeps phase and filter state and
    /// glides from the current pitch.
    pub fn retrigger(&mut self, freq: f32, vel: f32, gate: f32, serial: u64) {
        self.glide_from = self.current_freq();
        self.freq = freq;
        self.vel = vel;
        self.gate = gate;
        self.t = 0.0;
        self.serial = serial;
        self.len = gate + if matches!(self.patch, Patch::Instr(Instr::Reese)) { 0.08 } else { 0.06 };
        self.active = true;
    }

    fn current_freq(&self) -> f32 {
        self.freq + (self.glide_from - self.freq) * decay(self.t, 0.025)
    }

    /// Next mono sample; advances time.
    #[inline]
    fn sample(&mut self, dt: f32) -> f32 {
        let t = self.t;
        self.t += dt;
        let v = self.vel;
        let s = match self.patch {
            Patch::Instr(Instr::Kick) => {
                let f = 45.0 + 115.0 * decay(t, 0.035);
                let body = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.19);
                let click = self.noise.next() * decay(t, 0.002) * 0.35;
                (body + click) * v * 0.9
            }
            Patch::Instr(Instr::Snare) => {
                let tone = sine(adv(&mut self.ph[0], 185.0, dt)) * decay(t, 0.05) * 0.5;
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 1200.0, dt);
                let band = onepole(&mut self.lp2, n - low, 7000.0, dt);
                (tone + band * 1.3 * decay(t, 0.11)) * v * 0.6
            }
            Patch::Instr(Instr::Hat) | Patch::Instr(Instr::OpenHat) => {
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 6000.0, dt);
                let tau = if matches!(self.patch, Patch::Instr(Instr::Hat)) { 0.028 } else { 0.14 };
                (n - low) * decay(t, tau) * v * 0.35
            }
            Patch::Instr(Instr::Bass) => {
                let f = self.current_freq();
                let raw = saw(adv(&mut self.ph[0], f, dt)) * 0.55 + pulse(adv(&mut self.ph[1], f * 0.5, dt), 0.5) * 0.35;
                let fc = 110.0 + 1500.0 * decay(t, 0.07) * v;
                let y = svf_lp(&mut self.svf, raw, fc, 2.2, dt);
                y * ar(t, 0.003, self.gate, 0.06) * v * 0.52
            }
            Patch::Instr(Instr::Reese) => {
                let f = self.current_freq();
                let raw = saw(adv(&mut self.ph[0], f * 1.008, dt)) + saw(adv(&mut self.ph[1], f * 0.992, dt));
                let sub = sine(adv(&mut self.ph[2], f * 0.5, dt));
                let fc = 380.0 + 260.0 * sine(t * 0.35 + self.var);
                let y = svf_lp(&mut self.svf, raw * 0.45, fc, 1.4, dt);
                (y + sub * 0.4) * ar(t, 0.006, self.gate, 0.08) * v * 0.6
            }
            Patch::Instr(Instr::Pulse) => {
                let f = self.freq;
                let width = 0.5 + 0.32 * sine(t * 0.8 + self.var);
                let raw = pulse(adv(&mut self.ph[0], f, dt), width) * 0.7 + saw(adv(&mut self.ph[1], f * 1.004, dt)) * 0.3;
                let fc = 700.0 + 4200.0 * decay(t, 0.14);
                let y = svf_lp(&mut self.svf, raw, fc, 1.8, dt);
                y * ar(t, 0.004, self.gate, 0.15) * (0.65 + 0.35 * decay(t, 0.25)) * v * 0.24
            }
            Patch::Instr(Instr::Clap) => {
                // Three 8 ms bursts 10 ms apart, then a short diffuse tail.
                let burst = |o: f32| if t >= o && t < o + 0.008 { decay(t - o, 0.003) } else { 0.0 };
                let env = burst(0.0) + burst(0.010) + burst(0.020) + if t > 0.02 { 0.5 * decay(t - 0.02, 0.09) } else { 0.0 };
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 700.0, dt);
                let band = onepole(&mut self.lp2, n - low, 2600.0, dt);
                band * env * v * 1.1
            }
            Patch::Instr(Instr::Riser) => {
                let k = (t / self.gate.max(0.01)).min(1.0);
                let fc = 250.0 + 7500.0 * k * k;
                let y = svf_lp(&mut self.svf, self.noise.next(), fc, 3.0, dt);
                let tail = if t > self.gate { decay(t - self.gate, 0.012) } else { 1.0 };
                y * k * k * tail * v * 0.35
            }
            Patch::Instr(Instr::SubDrop) => {
                let f = 32.0 + 58.0 * decay(t, 0.22);
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.45) * ar(t, 0.004, 1.2, 0.4) * v * 0.7
            }
            Patch::Instr(Instr::Crash) => {
                // Two uncorrelated noises: a wide cymbal.
                let (a, b) = (self.noise.next(), self.noise.next());
                let (la, lb) = (onepole(&mut self.lp, a, 5000.0, dt), onepole(&mut self.side_lp, b, 5000.0, dt));
                let env = (0.6 * decay(t, 0.08) + 0.4 * decay(t, 0.5)) * ((self.len - t) / 0.2).clamp(0.0, 1.0) * v * 0.3;
                self.side = (b - lb) * env * 0.6;
                (a - la) * env
            }
            Patch::Instr(Instr::Lead) => {
                let vib = if t > 0.15 { 1.0 + 0.004 * sine(t * 5.5) } else { 1.0 };
                let f = self.freq * vib;
                // The two detuned saws lean to opposite sides.
                let (a, b) = (saw(adv(&mut self.ph[0], f * 1.006, dt)), saw(adv(&mut self.ph[1], f * 0.994, dt)));
                let fc = 900.0 + 3200.0 * decay(t, 0.18);
                let y = onepole(&mut self.lp, (a + b) * 0.5, fc, dt);
                let d = onepole(&mut self.side_lp, (a - b) * 0.5, fc, dt);
                let env = ar(t, 0.008, self.gate, 0.15) * (0.6 + 0.4 * decay(t, 0.2)) * v * 0.34;
                self.side = d * env * 0.35;
                y * env
            }
            Patch::Instr(Instr::Pad) => {
                let f = self.freq;
                let (a, b) = (tri(adv(&mut self.ph[0], f * 1.003, dt)), tri(adv(&mut self.ph[1], f * 0.997, dt)));
                let raw = a + b + 0.5 * tri(adv(&mut self.ph[2], f * 2.0, dt));
                let y = onepole(&mut self.lp, raw * 0.4, 1800.0, dt);
                let d = onepole(&mut self.side_lp, (a - b) * 0.4, 1800.0, dt);
                let env = ar(t, 0.35, self.gate, 0.6) * v * 0.2;
                self.side = d * env * 0.8;
                y * env
            }
            Patch::Instr(Instr::Pluck) => {
                if self.ks_len == 0 {
                    // Seed the string with a bright, slightly low-passed burst.
                    let len = ((1.0 / (self.freq * dt)).round() as usize).clamp(2, KS_LEN);
                    let mut lp = 0.0;
                    for i in 0..len {
                        let n = self.noise.next();
                        lp += (n - lp) * (0.5 + 0.4 * self.var);
                        self.ks[i] = lp;
                    }
                    self.ks_len = len;
                    self.ks_pos = 0;
                }
                let i = self.ks_pos;
                let j = if i + 1 == self.ks_len { 0 } else { i + 1 };
                let y = self.ks[i];
                self.ks[i] = (y + self.ks[j]) * 0.4985;
                self.ks_pos = j;
                y * ar(t, 0.0, self.gate, 0.3) * v * 0.55
            }
            Patch::Instr(Instr::Bell) => {
                let f = self.freq;
                let index = 0.6 + 3.5 * decay(t, 0.12);
                let m = sine(adv(&mut self.ph[1], f * 3.5, dt)) * index;
                let p = adv(&mut self.ph[0], f, dt);
                let c = ((p + m / TAU) * TAU).sin();
                c * decay(t, 0.55) * ar(t, 0.002, self.gate + 0.6, 0.3) * v * 0.28
            }
            Patch::Sfx(Sfx::Shot) => {
                // `freq` is a pitch factor here (0.9 left hand, 1.0 right).
                let pitch = if self.freq > 0.0 { self.freq } else { 1.0 };
                let n = self.noise.next();
                let low = onepole(&mut self.lp, n, 2500.0 * pitch, dt);
                let f = (1300.0 + 1200.0 * decay(t, 0.015)) * (0.95 + 0.1 * self.var) * pitch;
                let blip = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.02) * 0.35;
                ((n - low) * decay(t, 0.01) + blip) * v * 0.5
            }
            Patch::Sfx(Sfx::HitPerfect) => {
                // The target's note, its inharmonic partial and a bright tick.
                let f0 = if self.freq > 0.0 { self.freq } else { 660.0 };
                let a = sine(adv(&mut self.ph[0], f0, dt)) * decay(t, 0.16);
                let b = sine(adv(&mut self.ph[1], f0 * 2.76, dt)) * decay(t, 0.07) * 0.6;
                let n = self.noise.next() * decay(t, 0.004) * 0.5;
                (a + b + n) * v * 0.45
            }
            Patch::Sfx(Sfx::HitGreat) => {
                // A Perfect's lower partial alone, plus a quick falling sine.
                let f0 = if self.freq > 0.0 { self.freq } else { 560.0 };
                let a = sine(adv(&mut self.ph[0], f0, dt)) * decay(t, 0.1);
                let f1 = 500.0 + 700.0 * decay(t, 0.03);
                let b = sine(adv(&mut self.ph[1], f1, dt)) * decay(t, 0.05) * 0.5;
                (a + b) * v * 0.42
            }
            Patch::Sfx(Sfx::HitGood) => {
                let f = (300.0 + 600.0 * decay(t, 0.05)) * (0.95 + 0.1 * self.var);
                let s = sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.08);
                let n = onepole(&mut self.lp, self.noise.next(), 3000.0, dt) * decay(t, 0.04);
                (s + n) * v * 0.4
            }
            Patch::Sfx(Sfx::Miss) => {
                // Soft down-sweep 300 -> 150 Hz with no transient (5 ms
                // attack). A soft triangle: its 3rd and 5th harmonics carry
                // it over the SFX bus's 250 Hz high-pass, out of the kick and
                // bass's range (GAME_DESIGN §8).
                let f = 150.0 + 150.0 * decay(t, 0.05);
                let x = tri(adv(&mut self.ph[0], f, dt));
                let soft = onepole(&mut self.lp, x, 900.0, dt);
                soft * (t / 0.005).min(1.0) * decay(t, 0.06) * v * 0.6
            }
            Patch::Sfx(Sfx::MineHit) => {
                let sq = |p: f32| if p < 0.5 { 1.0 } else { -1.0 };
                let raw = sq(adv(&mut self.ph[0], 98.0, dt)) + sq(adv(&mut self.ph[1], 103.5, dt));
                onepole(&mut self.lp, raw * 0.5, 1800.0, dt) * decay(t, 0.16) * v * 0.4
            }
            Patch::Sfx(Sfx::Milestone) => {
                let f = milestone_pitch(self.freq, self.var, t);
                (sine(adv(&mut self.ph[0], f, dt)) * 0.7 + tri(adv(&mut self.ph[1], f * 2.0, dt)) * 0.15) * decay(t, 0.3) * v * 0.35
            }
            Patch::Sfx(Sfx::Fail) => {
                // Two octaves down from A4, a shade over a quarter tone apart.
                let f = 440.0 * (-2.0 * (t / self.len).min(1.0)).exp2();
                let sq = |p: f32| if p < 0.5 { 1.0 } else { -1.0 };
                let raw = sq(adv(&mut self.ph[0], f, dt)) + sq(adv(&mut self.ph[1], f * 1.03, dt));
                onepole(&mut self.lp, raw * 0.5, 1600.0, dt) * (t / 0.004).min(1.0) * decay(t, 0.25) * v * 0.4
            }
            Patch::Sfx(Sfx::Recover) => {
                let f = self.freq * if t < 0.07 { 1.0 } else { 1.4983071 };
                (sine(adv(&mut self.ph[0], f, dt)) * 0.7 + tri(adv(&mut self.ph[1], f * 2.0, dt)) * 0.15) * decay(t, 0.2) * v * 0.3
            }
            Patch::Sfx(Sfx::UiMove) => sine(adv(&mut self.ph[0], 1200.0, dt)) * decay(t, 0.015) * v * 0.25,
            Patch::Sfx(Sfx::UiSelect) => {
                let f = 800.0 + 800.0 * (1.0 - decay(t, 0.03));
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.06) * v * 0.3
            }
            Patch::Sfx(Sfx::Metronome) => {
                let f = if self.var > 0.5 { 1500.0 } else { 1000.0 };
                sine(adv(&mut self.ph[0], f, dt)) * decay(t, 0.012) * v * 0.6
            }
            Patch::Sfx(Sfx::Stray) => {
                // Two inharmonic partials through a low-pass: a muted "tink".
                let f = 420.0 * (0.95 + 0.1 * self.var);
                let a = sine(adv(&mut self.ph[0], f, dt)) + 0.5 * sine(adv(&mut self.ph[1], f * 2.31, dt));
                let n = self.noise.next() * decay(t, 0.003) * 0.4;
                onepole(&mut self.lp, a + n, 1400.0, dt) * decay(t, 0.03) * v * 0.2
            }
            Patch::Sfx(Sfx::HoldTick) => {
                let n = onepole(&mut self.lp, self.noise.next(), 1200.0, dt);
                let f = if self.freq > 0.0 { self.freq } else { 880.0 };
                let s = sine(adv(&mut self.ph[0], f, dt));
                (n * 0.6 + s * 0.4) * decay(t, 0.01) * v * 0.18
            }
            Patch::Sfx(Sfx::Whoosh) => {
                // Band of noise that swells within 25 ms and sinks in pitch,
                // as something does that has just gone by. No attack click.
                let x = (t / self.len).min(1.0);
                let n = self.noise.next();
                let top = onepole(&mut self.lp, n, 3200.0 - 2300.0 * x, dt);
                let low = onepole(&mut self.ph[0], top, 420.0, dt);
                (top - low) * (t / 0.025).min(1.0) * (1.0 - x) * v * 0.6
            }
            Patch::Sfx(Sfx::Obstacle(cue)) => {
                // Pitch and pulse count survive mono. Scale the whole gesture
                // to the tail cap so even the fastest song gets both pulses.
                let x = (t / self.len).min(1.0);
                let (hz, phase) = match cue {
                    ObstacleCue::Left => (520.0 + 180.0 * x, x),
                    ObstacleCue::Right => (1040.0 + 360.0 * x, (2.0 * x).fract()),
                    ObstacleCue::Duck => (1480.0 - 1040.0 * x, x),
                };
                let envelope = 4.0 * phase * (1.0 - phase);
                let p = adv(&mut self.ph[0], hz, dt);
                (sine(p) + 0.18 * sine(2.0 * p)) * envelope * v * 0.24
            }
        };
        match self.patch {
            // GAME_DESIGN §8 tail trim: fade to zero at the voice's end.
            Patch::Sfx(_) => s * ((self.len - t) / SFX_FADE_SECS).clamp(0.0, 1.0),
            // Fade both mid and side before panning and the delay send.
            Patch::Instr(_) if self.len - t < INSTR_FADE_SECS => {
                let gain = (self.len - t) / INSTR_FADE_SECS;
                self.side *= gain;
                s * gain
            }
            Patch::Instr(_) => s,
        }
    }

    /// Mix stereo frames into `out` (interleaved L,R).
    pub fn render_add(&mut self, out: &mut [f32], dt: f32) {
        if !self.active {
            return;
        }
        for fr in out.chunks_exact_mut(2) {
            let s = self.sample(dt);
            fr[0] += s * self.gl + self.side;
            fr[1] += s * self.gr - self.side;
            if self.t >= self.len {
                self.active = false;
                break;
            }
        }
    }

    /// As `render_add`, also adding `send * signal` into `send` (same layout).
    pub fn render_add_send(&mut self, out: &mut [f32], send: &mut [f32], dt: f32) {
        if !self.active {
            return;
        }
        if self.send == 0.0 {
            return self.render_add(out, dt);
        }
        let k = self.send;
        for (fr, sf) in out.chunks_exact_mut(2).zip(send.chunks_exact_mut(2)) {
            let s = self.sample(dt);
            let (l, r) = (s * self.gl + self.side, s * self.gr - self.side);
            fr[0] += l;
            fr[1] += r;
            sf[0] += l * k;
            sf[1] += r * k;
            if self.t >= self.len {
                self.active = false;
                break;
            }
        }
    }

    pub fn patch_is(&self, p: Patch) -> bool {
        self.patch == p
    }
}

/// Spacing shared with the controller accent.
pub const MILESTONE_STEP_MS: u32 = 60;

// Equal-tempered third and fifth. Sustain the fifth through the decay.
fn milestone_pitch(root: f32, minor: f32, t: f32) -> f32 {
    let third = if minor > 0.5 { 1.1892071 } else { 1.2599211 };
    let step = MILESTONE_STEP_MS as f32 / 1000.0;
    root * if t < step { 1.0 } else if t < 2.0 * step { third } else { 1.4983071 }
}

#[cfg(test)]
mod tests {
    #[test]
    fn instrument_tails_end_smoothly_inside_a_block() {
        for hz in [44100, 48000] {
            for instr in [Instr::Kick, Instr::Lead, Instr::Snare] {
                let render = |block| {
                    let mut v = Voice::default();
                    v.start(Patch::Instr(instr), 220.0, 1.0, 0.1, 0.0, 0.0, 1);
                    let mut dry = vec![0.0; hz * 2];
                    let mut wet = dry.clone();
                    for (a, b) in dry.chunks_mut(block).zip(wet.chunks_mut(block)) {
                        v.render_add_send(a, b, 1.0 / hz as f32);
                    }
                    assert!(!v.active);
                    (dry, wet)
                };
                let (dry, wet) = render(hz * 2);
                let (single, send) = render(2);
                assert!(dry == single && wet == send);
                if instr == Instr::Kick {
                    let end = hz * 6 / 10;
                    let tail = &dry[2 * (end - hz / 100)..];
                    assert!(tail.iter().any(|x| x.abs() > 0.01));
                    assert!(tail.windows(3).all(|w| (w[2] - w[0]).abs() < 0.001));
                }
            }
        }
    }

    #[test]
    fn milestone_follows_each_song_triad() {
        for s in crate::song::CATALOGUE.iter() {
            let key = crate::SfxCmd::milestone_key(s.id);
            let root = midi_to_hz(60.0 + (key & 15) as f32);
            for (t, degree) in [(0.0, 0), (0.06, 2), (0.12, 4), (0.3, 4)] {
                let expected = s.scale.note(60 + s.root % 12, degree);
                let pitch = milestone_pitch(root, (key >> 8) as f32, t);
                assert!((pitch - midi_to_hz(expected as f32)).abs() < 0.01, "{}", s.id);
            }
        }
    }

    use super::*;

    const ALL: &[Patch] = &[
        Patch::Instr(Instr::Bell),
        Patch::Instr(Instr::Pulse),
        Patch::Instr(Instr::Reese),
        Patch::Instr(Instr::Clap),
        Patch::Instr(Instr::Riser),
        Patch::Instr(Instr::SubDrop),
        Patch::Instr(Instr::Crash),
        Patch::Instr(Instr::Kick),
        Patch::Instr(Instr::Snare),
        Patch::Instr(Instr::Hat),
        Patch::Instr(Instr::OpenHat),
        Patch::Instr(Instr::Bass),
        Patch::Instr(Instr::Lead),
        Patch::Instr(Instr::Pad),
        Patch::Instr(Instr::Pluck),
        Patch::Sfx(Sfx::Shot),
        Patch::Sfx(Sfx::HitPerfect),
        Patch::Sfx(Sfx::HitGreat),
        Patch::Sfx(Sfx::HitGood),
        Patch::Sfx(Sfx::Miss),
        Patch::Sfx(Sfx::MineHit),
        Patch::Sfx(Sfx::Milestone),
        Patch::Sfx(Sfx::UiMove),
        Patch::Sfx(Sfx::UiSelect),
        Patch::Sfx(Sfx::Metronome),
        Patch::Sfx(Sfx::Stray),
        Patch::Sfx(Sfx::HoldTick),
        Patch::Sfx(Sfx::Fail),
        Patch::Sfx(Sfx::Recover),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Left)),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Right)),
        Patch::Sfx(Sfx::Obstacle(ObstacleCue::Duck)),
        Patch::Sfx(Sfx::Whoosh),
    ];

    #[test]
    fn every_patch_is_finite_audible_bounded_and_ends() {
        let rate = 48_000.0;
        for &p in ALL {
            let mut v = Voice::default();
            v.start(p, 220.0, 1.0, 0.3, 0.0, 0.7, 1);
            let mut buf = vec![0.0f32; 2 * 48_000 * 2];
            for chunk in buf.chunks_mut(2 * 192) {
                v.render_add(chunk, 1.0 / rate);
            }
            let peak = buf.iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(buf.iter().all(|s| s.is_finite()), "{p:?} not finite");
            assert!(peak > 0.01, "{p:?} silent ({peak})");
            assert!(peak < 1.5, "{p:?} too loud ({peak})");
            assert!(!v.active, "{p:?} never ended");
            // Tail is silent once the voice has ended.
            assert!(buf[buf.len() - 200..].iter().all(|&s| s == 0.0), "{p:?} rings past end");
        }
    }

    #[test]
    fn karplus_strong_pitch_tracks_frequency() {
        // Count rising zero crossings of a 220 Hz pluck over 0.2 s.
        let mut v = Voice::default();
        v.start(Patch::Instr(Instr::Pluck), 220.0, 1.0, 0.5, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 48_000];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        let mono: Vec<f32> = buf.chunks(2).map(|f| f[0]).skip(4_800).take(9_600).collect();
        // Low-pass the period: compare autocorrelation at the expected lag.
        let lag = (48_000.0f32 / 220.0).round() as usize;
        let corr = |l: usize| mono.iter().zip(&mono[l..]).map(|(a, b)| a * b).sum::<f32>();
        assert!(corr(lag) > 0.8 * corr(0), "{} vs {}", corr(lag), corr(0));
        assert!(corr(lag / 2) < corr(lag));
    }

    #[test]
    fn mono_retrigger_glides_without_restarting_phase() {
        let mut v = Voice::default();
        v.start(Patch::Instr(Instr::Bass), 55.0, 1.0, 0.2, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 4_800];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        v.retrigger(110.0, 1.0, 0.2, 2);
        assert!((v.current_freq() - 55.0).abs() < 0.5);
        v.render_add(&mut buf, 1.0 / 48_000.0);
        assert!((v.current_freq() - 110.0).abs() < 2.0);
        assert!(v.active);
    }

    /// Peak and energy of one SFX voice at full velocity.
    fn sfx_level(sfx: Sfx) -> (f32, f32) {
        let mut v = Voice::default();
        v.start(Patch::Sfx(sfx), 0.0, 1.0, 0.0, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 24_000];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        (buf.iter().fold(0.0f32, |m, s| m.max(s.abs())), buf.iter().map(|s| s * s).sum())
    }

    #[test]
    fn stray_and_hold_tick_sit_under_the_hit_sounds() {
        let (good_peak, good_e) = sfx_level(Sfx::HitGood);
        let (perfect_peak, _) = sfx_level(Sfx::HitPerfect);
        let (stray_peak, stray_e) = sfx_level(Sfx::Stray);
        let (tick_peak, tick_e) = sfx_level(Sfx::HoldTick);
        // GAME_DESIGN §8: a stray is a dull clink well below a hit; ticks are quiet.
        assert!(stray_peak < 0.6 * perfect_peak && stray_e < 0.5 * good_e, "stray {stray_peak} {stray_e} vs {good_peak} {good_e}");
        assert!(tick_peak < 0.5 * good_peak && tick_e < 0.1 * good_e, "tick {tick_peak} {tick_e}");
        assert!(stray_peak > 0.02 && tick_peak > 0.02, "audible");
    }

    #[test]
    fn great_sits_between_perfect_and_good_and_left_shots_are_lower() {
        let (perfect_peak, perfect_e) = sfx_level(Sfx::HitPerfect);
        let (great_peak, great_e) = sfx_level(Sfx::HitGreat);
        let (_, good_e) = sfx_level(Sfx::HitGood);
        assert!(great_peak > 0.1 && great_peak <= perfect_peak, "great {great_peak} perfect {perfect_peak}");
        assert!(great_e < perfect_e && great_e > 0.3 * good_e, "great {great_e} perfect {perfect_e} good {good_e}");
        // Shot pitch by hand: left 10% lower, and it changes the sound.
        assert_eq!(Sfx::shot_pitch(Sfx::shot_variant(0, 1234)), 0.9);
        assert_eq!(Sfx::shot_pitch(Sfx::shot_variant(1, 1234)), 1.0);
        let render = |pitch: f32| {
            let mut v = Voice::default();
            v.start(Patch::Sfx(Sfx::Shot), pitch, 1.0, 0.0, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * 960];
            v.render_add(&mut buf, 1.0 / 48_000.0);
            buf
        };
        assert_ne!(render(0.9), render(1.0));
        assert_eq!(render(0.0), render(1.0), "no pitch given = right-hand pitch");
    }

    #[test]
    fn sfx_tails_end_within_120_ms_and_fade_out() {
        // GAME_DESIGN §8: tails end by 120 ms; the mine crunch (150 ms) and the
        // combo accent's 3-note arpeggio, the recovery chime and the fail are the only longer feedback sounds.
        let rate = 48_000.0;
        for &p in ALL {
            let Patch::Sfx(sfx) = p else { continue };
            let limit = match sfx {
                Sfx::MineHit => 0.15,
                Sfx::Milestone | Sfx::Recover => 0.2,
                Sfx::Fail => 0.4,
                _ => SFX_TAIL_SECS,
            };
            assert!(sfx.length_secs() <= limit + 1e-6, "{sfx:?} {} s", sfx.length_secs());
            let mut v = Voice::default();
            v.start(p, if matches!(sfx, Sfx::Milestone | Sfx::Recover) { 261.6 } else { 0.0 }, 1.0, 0.0, 0.0, 0.5, 1);
            let mut buf = vec![0.0f32; 2 * (0.45 * rate) as usize];
            v.render_add(&mut buf, 1.0 / rate);
            assert!(!v.active, "{sfx:?} still playing");
            let end = (sfx.length_secs() * rate) as usize;
            // (1 ms of slack for f32 time accumulation.)
            assert!(buf[2 * (end + 48)..].iter().all(|&s| s == 0.0), "{sfx:?} rings past {end}");
            // The last 2 ms before the end are already near silent (faded, no click).
            let last = buf[2 * (end - 96)..2 * end].iter().fold(0.0f32, |m, s| m.max(s.abs()));
            assert!(last < 0.03, "{sfx:?} ends at {last}");
        }
    }

    #[test]
    fn miss_is_a_soft_sweep_with_no_transient() {
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Miss), 0.0, 1.0, 0.0, 0.0, 0.5, 1);
        let mut buf = vec![0.0f32; 2 * 4_800];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        let peak = |a: usize, b: usize| buf[2 * a..2 * b].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        // The first millisecond is much quieter than the body (5 ms attack).
        assert!(peak(0, 48) < 0.25 * peak(240, 1_440), "{} vs {}", peak(0, 48), peak(240, 1_440));
        // Pitch falls: fewer rising zero crossings late than early.
        let crossings = |a: usize, b: usize| buf[2 * a..2 * b].chunks(2).collect::<Vec<_>>().windows(2).filter(|w| w[0][0] < 0.0 && w[1][0] >= 0.0).count();
        assert!(crossings(240, 2_160) > crossings(2_640, 4_560), "{} vs {}", crossings(240, 2_160), crossings(2_640, 4_560));
    }

    #[test]
    fn onset_is_immediate() {
        // Feedback must start at the first sample, not after an attack: the
        // first 2 ms of a shot carry energy.
        let mut v = Voice::default();
        v.start(Patch::Sfx(Sfx::Shot), 0.0, 1.0, 0.0, 0.0, 0.3, 2);
        let mut buf = vec![0.0f32; 2 * 96];
        v.render_add(&mut buf, 1.0 / 48_000.0);
        assert!(buf.iter().map(|s| s.abs()).sum::<f32>() > 0.5);
    }
}

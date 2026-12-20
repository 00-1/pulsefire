//! The body of a hit and of a shot: a few cycles of a low, falling sine under
//! the note, the way a kick drum starts. The feedback bus is high-passed for
//! the kick and bass, so the mixer adds this after that filter.
//!
//! One thump of each kind at a time. The halves of a twin land together, and
//! two in step would be twice as loud as the limit the sim checks.

use super::{decay, midi_to_hz, sine, Sfx};
use core::f32::consts::FRAC_PI_4;
use pulsefire_core::knobs::{self, Knob};

/// Seconds a thump lasts: over well before the next 16th of the fastest song.
pub const THUMP_SECS: f32 = 0.025;
/// It ends on a straight fade this long, so that it stops without a click.
const FADE_SECS: f32 = 0.006;
/// It starts this many times over its note, and falls to it this fast.
const FALL: f32 = 2.5;
const FALL_SECS: f32 = 0.005;
/// Peak at knob 1 and gain 1.
const LEVEL: f32 = 0.3;
/// Lowest note of a hit's thump. The hit's own note is folded into the octave
/// above, so the thump is in key.
const LOW_MIDI: f32 = 40.0;
/// A shot has no note: its thump falls to this, times the hand's pitch.
const SHOT_HZ: f32 = 150.0;

#[derive(Clone, Copy, Default)]
struct Thump {
    hz: f32,
    /// Left and right.
    amp: [f32; 2],
    phase: f32,
    /// Seconds since the start.
    t: f32,
    active: bool,
}

/// One for hits, one for shots.
#[derive(Clone, Copy, Default)]
pub struct Thumps([Thump; 2]);

impl Thumps {
    /// Starts the body of `sfx`, if it has one, on the same side (`pan` -1 to
    /// 1). `freq` is the voice's.
    pub fn start(&mut self, sfx: Sfx, freq: f32, gain: f32, pan: f32) {
        // The better the hit, the more weight it has.
        let (kind, share, knob) = match sfx {
            Sfx::HitPerfect => (0, 1.0, Knob::HitThump),
            Sfx::HitGreat => (0, 0.75, Knob::HitThump),
            Sfx::HitGood => (0, 0.5, Knob::HitThump),
            Sfx::Shot => (1, 1.0, Knob::ShotThump),
            _ => return,
        };
        let amp = share * gain * LEVEL * knobs::get(knob);
        let thump = &mut self.0[kind];
        if thump.active || amp <= 0.0 {
            return;
        }
        let hz = if kind == 0 { fold(freq) } else { SHOT_HZ * freq };
        let side = (pan.clamp(-1.0, 1.0) + 1.0) * FRAC_PI_4;
        *thump = Thump { hz, amp: [amp * side.cos(), amp * side.sin()], phase: 0.0, t: 0.0, active: true };
    }

    pub fn active(&self) -> bool {
        self.0.iter().any(|t| t.active)
    }

    /// Adds them to interleaved stereo.
    pub fn mix(&mut self, out: &mut [f32], dt: f32) {
        for th in self.0.iter_mut().filter(|t| t.active) {
            for fr in out.chunks_exact_mut(2) {
                if th.t >= THUMP_SECS {
                    th.active = false;
                    break;
                }
                let fade = ((THUMP_SECS - th.t) / FADE_SECS).min(1.0);
                let y = sine(th.phase) * decay(th.t, 0.012) * fade;
                fr[0] += y * th.amp[0];
                fr[1] += y * th.amp[1];
                th.phase = (th.phase + th.hz * (1.0 + (FALL - 1.0) * decay(th.t, FALL_SECS)) * dt).fract();
                th.t += dt;
            }
        }
    }
}

/// `hz` moved by octaves into the one above [`LOW_MIDI`]. An untuned hit (0)
/// takes its lowest note.
fn fold(hz: f32) -> f32 {
    let low = midi_to_hz(LOW_MIDI);
    if hz <= 0.0 || !hz.is_finite() {
        return low;
    }
    low * (hz / low).log2().rem_euclid(1.0).exp2()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 48_000.0;

    fn render(sfx: &[Sfx], block: usize) -> Vec<f32> {
        let mut thumps = Thumps::default();
        for &s in sfx {
            thumps.start(s, if s == Sfx::Shot { 1.0 } else { 660.0 }, 1.0, 0.0);
        }
        let mut out = vec![0.0; 2 * 2400];
        out.chunks_mut(2 * block).for_each(|b| thumps.mix(b, DT));
        assert!(!thumps.active());
        out
    }

    fn peak(buf: &[f32]) -> f32 {
        buf.iter().fold(0.0, |a, s| a.max(s.abs()))
    }

    #[test]
    fn a_thump_starts_and_ends_without_a_click_and_sounds_the_same_in_any_block() {
        for sfx in [Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood, Sfx::Shot] {
            let out = render(&[sfx], 2400);
            assert!(peak(&out) > 0.02, "{sfx:?} {}", peak(&out));
            let step = out.chunks(2).zip(out.chunks(2).skip(1)).map(|(a, b)| (a[0] - b[0]).abs()).fold(0.0, f32::max);
            assert!(step < 0.07 * peak(&out), "{sfx:?} jumps by {step}");
            assert!(out[2 * (THUMP_SECS / DT) as usize + 4..].iter().all(|&x| x == 0.0));
            for block in [1, 7, 64] {
                assert_eq!(render(&[sfx], block), out, "{sfx:?} in blocks of {block}");
            }
        }
    }

    #[test]
    fn a_better_hit_is_heavier_and_a_twin_no_louder_than_one() {
        let [p, g, ok] = [Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood].map(|s| peak(&render(&[s], 64)));
        assert!(p > g && g > ok && ok > 0.0, "{p} {g} {ok}");
        assert_eq!(render(&[Sfx::HitPerfect, Sfx::HitPerfect], 64), render(&[Sfx::HitPerfect], 64));
        assert_eq!(peak(&render(&[Sfx::Miss, Sfx::Bullseye, Sfx::UiMove], 64)), 0.0);
    }

    #[test]
    fn a_hits_thump_keeps_the_name_of_its_note() {
        let (low, high) = (midi_to_hz(LOW_MIDI), midi_to_hz(LOW_MIDI + 12.0));
        for midi in 60..100 {
            let hz = midi_to_hz(midi as f32);
            let f = fold(hz);
            assert!(f > 0.999 * low && f < 1.001 * high, "{midi}: {f}");
            let octaves = (hz / f).log2();
            assert!((octaves - octaves.round()).abs() < 1e-3, "{midi}: {f}");
        }
        assert_eq!(fold(0.0), low);
        assert_eq!(fold(f32::NAN), low);
    }
}

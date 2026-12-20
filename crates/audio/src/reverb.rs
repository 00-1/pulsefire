//! The room every song plays in: one shared reverb behind the music, an
//! eight-line feedback delay network (after Jot, and Signalsmith's ADC21
//! talk). Of the feedback only the hits are heard in it, faintly and through one
//! of their own (knob HIT_ROOM): they are mixed after the music.

use pulsefire_core::knobs::{self, Knob};

/// Delay lines, samples at 48 kHz: mutually prime, 23 to 48 ms.
const LINES: [usize; 8] = [1123, 1289, 1447, 1597, 1777, 1949, 2129, 2311];
/// Allpasses that smear a drum before it reaches the lines.
const DIFFUSERS: [usize; 2] = [241, 383];
const DIFFUSION: f32 = 0.6;
const PREDELAY_SECS: f32 = 0.015;
/// Time to fall by 60 dB.
const RT60_SECS: f32 = 1.6;
/// The kick and bass own the low end.
const LOW_CUT_HZ: f32 = 250.0;
/// Each trip through a line also loses treble above this.
const DAMP_HZ: f32 = 6_000.0;
/// A tail below this is silence (and never reaches slow denormals).
const FLOOR: f32 = 1e-9;
/// A new level is reached within about 30 ms.
const GLIDE: f32 = 0.002;

struct Line {
    buf: Box<[f32]>,
    pos: usize,
    /// Written since the last clear; the rest counts as silence.
    filled: usize,
}

impl Line {
    fn new(len: usize) -> Self {
        Line { buf: crate::mixer::touched(len.max(1)), pos: 0, filled: 0 }
    }
    #[inline]
    fn read(&self) -> f32 {
        if self.pos < self.filled { self.buf[self.pos] } else { 0.0 }
    }
    #[inline]
    fn write(&mut self, x: f32) {
        self.buf[self.pos] = x;
        self.filled = self.filled.max(self.pos + 1);
        self.pos = if self.pos + 1 == self.buf.len() { 0 } else { self.pos + 1 };
    }
}

pub(crate) struct Reverb {
    predelay: Line,
    diffusers: [Line; 2],
    lines: [Line; 8],
    /// Loss per trip through each line.
    gain: [f32; 8],
    damp: [f32; 8],
    damp_k: f32,
    low: f32,
    low_k: f32,
    /// The room's level as heard now.
    wet: f32,
}

impl Reverb {
    pub fn new(rate: u32) -> Self {
        let rate = rate as f32;
        let at = |len: usize| (len as f32 * rate / 48_000.0).round() as usize;
        let k = |hz: f32| 1.0 - (-core::f32::consts::TAU * hz / rate).exp();
        Reverb {
            predelay: Line::new((PREDELAY_SECS * rate) as usize),
            diffusers: DIFFUSERS.map(|l| Line::new(at(l))),
            lines: LINES.map(|l| Line::new(at(l))),
            gain: LINES.map(|l| 10f32.powf(-3.0 * l as f32 / 48_000.0 / RT60_SECS)),
            damp: [0.0; 8],
            damp_k: k(DAMP_HZ),
            low: 0.0,
            low_k: k(LOW_CUT_HZ),
            wet: knobs::get(Knob::Room),
        }
    }

    pub fn clear(&mut self) {
        for l in self.lines.iter_mut().chain(&mut self.diffusers).chain([&mut self.predelay]) {
            (l.pos, l.filled) = (0, 0);
        }
        self.damp = [0.0; 8];
        self.low = 0.0;
    }

    /// Adds the room's answer to `send` into `out` (interleaved stereo).
    pub fn process(&mut self, send: &[f32], out: &mut [f32]) {
        let room = knobs::get(Knob::Room);
        for (s, o) in send.chunks_exact(2).zip(out.chunks_exact_mut(2)) {
            // Turned in the LAB mid-song, it glides instead of clicking.
            self.wet += (room - self.wet) * GLIDE;
            let wet = self.wet;
            let dry = (s[0] + s[1]) * 0.5;
            self.low += (dry - self.low) * self.low_k;
            let mut x = self.predelay.read();
            self.predelay.write(dry - self.low);
            for d in &mut self.diffusers {
                let late = d.read();
                let v = x + DIFFUSION * late;
                d.write(v);
                x = late - DIFFUSION * v;
            }
            let mut y = [0.0f32; 8];
            for ((y, line), damp) in y.iter_mut().zip(&self.lines).zip(&mut self.damp) {
                *damp += (line.read() - *damp) * self.damp_k;
                if damp.abs() < FLOOR {
                    *damp = 0.0;
                }
                *y = *damp;
            }
            // Householder mixing: every line feeds all, losing nothing.
            let mix = y.iter().sum::<f32>() * 0.25;
            for (i, (line, y)) in self.lines.iter_mut().zip(&y).enumerate() {
                let x = if i % 2 == 0 { x } else { -x };
                line.write((y - mix) * self.gain[i] + x);
            }
            // Alternate lines to each ear, with signs that keep mono level.
            o[0] += (y[0] - y[2] + y[4] - y[6]) * wet;
            o[1] += (y[1] - y[3] + y[5] - y[7]) * wet;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The room's answer to a 1 ms burst: energy per 100 ms, left and right.
    fn answer(rate: u32) -> Vec<[f32; 2]> {
        let mut r = Reverb::new(rate);
        let n = rate as usize;
        let mut send = vec![0.0f32; 2 * 3 * n];
        for (i, f) in send.chunks_mut(2).take(n / 1000).enumerate() {
            let s = if i % 8 < 4 { 1.0 } else { -1.0 };
            f.fill(s);
        }
        let mut out = vec![0.0f32; send.len()];
        for (s, o) in send.chunks(2 * 192).zip(out.chunks_mut(2 * 192)) {
            r.process(s, o);
        }
        assert!(out.iter().all(|x| x.is_finite()));
        // Nothing before the pre-delay.
        assert!(out[..2 * (n * 14 / 1000)].iter().all(|x| x.abs() < 1e-6));
        out.chunks(2 * n / 10).map(|c| [0, 1].map(|ch| c.iter().skip(ch).step_by(2).map(|x| x * x).sum())).collect()
    }

    #[test]
    fn the_room_rings_in_both_ears_and_dies_away_on_time() {
        for rate in [44_100, 48_000] {
            let e = answer(rate);
            let db = |i: usize| 10.0 * ((e[i][0] + e[i][1]) / (e[0][0] + e[0][1])).log10();
            assert!(e[0].iter().all(|&x| x > 0.01), "{:?}", e[0]);
            assert!((e[0][0] / e[0][1]).log10().abs() < 0.3, "one-sided: {:?}", e[0]);
            // Still there after half a second, gone by RT60 and a half.
            assert!(db(5) > -45.0, "{} dB", db(5));
            assert!(db(21) < -60.0, "{} dB", db(21));
        }
    }

    #[test]
    fn a_cleared_room_answers_like_a_new_one() {
        let send: Vec<f32> = (0..48_000).map(|i| ((i * 7919) % 200) as f32 / 100.0 - 1.0).collect();
        let (mut used, mut new) = (Reverb::new(48_000), Reverb::new(48_000));
        used.process(&send[..40_002], &mut [0.0; 40_002]);
        used.clear();
        let (mut a, mut b) = (vec![0.0; send.len()], vec![0.0; send.len()]);
        used.process(&send, &mut a);
        new.process(&send, &mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn a_cleared_room_is_silent() {
        let mut r = Reverb::new(48_000);
        r.process(&[1.0; 9_600], &mut [0.0; 9_600]);
        r.clear();
        let mut out = [0.0f32; 9_600];
        r.process(&[0.0; 9_600], &mut out);
        assert!(out.iter().all(|x| x.abs() < 1e-12));
    }
}

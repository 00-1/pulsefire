//! Audio-clock beat tracking for the Quest host (device-free, unit tested).
//!
//! Visuals and judgement both read the *audio* presentation clock: a
//! monotonic timestamp is mapped to a song frame through the latest AAudio
//! anchor, then to a beat through the song's tempo map. The XR runtime's
//! clock is converted to CLOCK_MONOTONIC with an offset measured via
//! XR_KHR_convert_timespec_time.

use pulsefire_core::clock::Anchor;
use pulsefire_core::TempoMap;

/// Song position (in beats) presented at monotonic time `mono_ns`.
pub fn beat_at(anchor: &Anchor, tempo: &TempoMap, mono_ns: i64) -> f64 {
    let f = anchor.song_frame(mono_ns);
    tempo.beat_at_seconds(f as f64 / anchor.rate as f64)
}

/// Signed error in milliseconds from `beat` to the nearest whole beat at the
/// given tempo (negative = early).
pub fn nearest_beat_error_ms(beat: f64, bpm: f64) -> f64 {
    let err_beats = beat - beat.round();
    err_beats * 60_000.0 / bpm
}

/// Rolling tap-along statistics (the basis of input-offset calibration).
/// Fixed capacity ring; median and MAD computed on demand off the hot path.
#[derive(Debug, Clone)]
pub struct TapStats {
    buf: [f64; 64],
    len: usize,
    next: usize,
}

impl Default for TapStats {
    fn default() -> Self {
        TapStats { buf: [0.0; 64], len: 0, next: 0 }
    }
}

impl TapStats {
    pub fn push(&mut self, err_ms: f64) {
        self.buf[self.next] = err_ms;
        self.next = (self.next + 1) % self.buf.len();
        self.len = (self.len + 1).min(self.buf.len());
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// (median, median absolute deviation) in ms, or None if empty.
    pub fn median_mad(&self) -> Option<(f64, f64)> {
        if self.len == 0 {
            return None;
        }
        let mut v = [0.0f64; 64];
        v[..self.len].copy_from_slice(&self.buf[..self.len]);
        let med = median(&mut v[..self.len]);
        for x in &mut v[..self.len] {
            *x = (*x - med).abs();
        }
        Some((med, median(&mut v[..self.len])))
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { 0.5 * (v[n / 2 - 1] + v[n / 2]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn anchor() -> Anchor {
        // Stream frame 48_000 presented at t = 10 s; song started at stream frame 24_000.
        Anchor { epoch: 0, frame: 48_000, ns: 10_000_000_000, origin: 24_000, rate: RATE }
    }

    #[test]
    fn beat_follows_audio_clock_not_display_clock() {
        let tempo = TempoMap::constant(120_000); // 2 beats per second
        let a = anchor();
        // At the anchor instant the song is 0.5 s in = beat 1.0.
        assert!((beat_at(&a, &tempo, a.ns) - 1.0).abs() < 1e-9);
        // 250 ms later: beat 1.5.
        assert!((beat_at(&a, &tempo, a.ns + 250_000_000) - 1.5).abs() < 1e-4);
        // Before the song origin the beat is negative (count-in).
        assert!(beat_at(&a, &tempo, a.ns - 1_000_000_000) < 0.0);
    }

    #[test]
    fn nearest_beat_error_sign_and_scale() {
        assert!((nearest_beat_error_ms(4.02, 120.0) - 10.0).abs() < 1e-9);
        assert!((nearest_beat_error_ms(3.98, 120.0) + 10.0).abs() < 1e-9);
        assert!((nearest_beat_error_ms(7.0, 100.0)).abs() < 1e-12);
    }

    #[test]
    fn tap_stats_median_mad_and_ring() {
        let mut s = TapStats::default();
        assert!(s.median_mad().is_none());
        for e in [10.0, 12.0, 8.0, 11.0, 200.0] {
            s.push(e);
        }
        let (med, mad) = s.median_mad().unwrap();
        assert_eq!(med, 11.0);
        assert_eq!(mad, 1.0);
        for _ in 0..100 {
            s.push(-5.0);
        }
        assert_eq!(s.len(), 64);
        assert_eq!(s.median_mad().unwrap(), (-5.0, 0.0));
    }
}

//! Beat-locked colour for the bring-up scene: a dark arena that pulses on
//! every beat and flashes when a trigger edge lands. Times are nanoseconds on
//! the XR display clock (predictedDisplayTime), so what is drawn matches the
//! moment photons leave the panel rather than when the frame was started.

/// Beat phase in [0, 1) for `t_ns` relative to `origin_ns` at `bpm`.
pub fn beat_phase(t_ns: i64, origin_ns: i64, bpm: f64) -> f64 {
    let beat_ns = 60e9 / bpm;
    let dt = (t_ns - origin_ns) as f64;
    let p = (dt / beat_ns).fract();
    if p < 0.0 { p + 1.0 } else { p }
}

/// Exponential decay envelope used for the pulse and the hit flash.
pub fn decay(elapsed_s: f64, rate: f64) -> f64 {
    if elapsed_s < 0.0 { 0.0 } else { (-elapsed_s * rate).exp() }
}

/// Linear RGBA clear colour for a frame.
/// `flash_age_s` is the time since the most recent trigger edge (None = never).
pub fn clear_colour(phase: f64, beat_ns: f64, flash_age_s: Option<f64>) -> [f32; 4] {
    let beat = decay(phase * beat_ns / 1e9, 9.0);
    let flash = flash_age_s.map(|a| decay(a, 14.0)).unwrap_or(0.0);
    let base = [0.004, 0.006, 0.02];
    let pulse = [0.02, 0.06, 0.16];
    let hot = [0.9, 0.35, 0.05];
    let mut c = [0.0f32; 4];
    for i in 0..3 {
        c[i] = (base[i] + pulse[i] * beat + hot[i] * flash).min(1.0) as f32;
    }
    c[3] = 1.0;
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase_wraps_each_beat_and_before_origin() {
        let beat = 500_000_000; // 120 BPM
        assert!(beat_phase(0, 0, 120.0).abs() < 1e-12);
        assert!((beat_phase(beat / 4, 0, 120.0) - 0.25).abs() < 1e-9);
        assert!(beat_phase(beat * 7, 0, 120.0).abs() < 1e-9);
        assert!((beat_phase(-beat / 4, 0, 120.0) - 0.75).abs() < 1e-9);
    }

    #[test]
    fn pulse_peaks_on_beat_and_flash_dominates() {
        let on = clear_colour(0.0, 5e8, None);
        let off = clear_colour(0.9, 5e8, None);
        assert!(on[2] > off[2] * 2.0);
        let flash = clear_colour(0.9, 5e8, Some(0.0));
        assert!(flash[0] > 0.8);
        assert!(flash.iter().all(|v| (0.0..=1.0).contains(v)));
        assert_eq!(decay(-1.0, 5.0), 0.0);
    }
}

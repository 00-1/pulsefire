// ITU-R BS.1770-5 Annex 2, coefficients scaled by 8192 (exact).
const PHASES: [[i16; 12]; 4] = [
    [14, 90, -161, 272, -487, 1125, 7964, -838, 390, -218, 122, -68],
    [-239, 240, -424, 730, -1364, 3810, 6388, -1641, 832, -477, 271, -155],
    [-155, 271, -477, 832, -1641, 6388, 3810, -1364, 730, -424, 240, -239],
    [-68, 122, -218, 390, -838, 7964, 1125, -487, 272, -161, 90, 14],
];

#[derive(Default)]
pub(super) struct Peak {
    history: [[f32; 12]; 2],
    sample: f32,
    interpolated: f32,
}

impl Peak {
    pub(super) fn add(&mut self, stereo: &[f32]) {
        for frame in stereo.chunks_exact(2) {
            for (h, &x) in self.history.iter_mut().zip(frame) {
                self.sample = self.sample.max(x.abs());
                h.rotate_right(1);
                h[0] = x;
                for phase in &PHASES {
                    let y: f32 = h.iter().zip(phase).map(|(v, &c)| v * f32::from(c)).sum();
                    self.interpolated = self.interpolated.max(y.abs() / 8192.0);
                }
            }
        }
    }

    pub(super) fn finish(mut self) -> (f32, f32) {
        self.add(&[0.0; 22]);
        (20.0 * self.sample.log10(), 20.0 * self.interpolated.log10())
    }
}

#[test]
fn right_channel_overshoot_across_blocks() {
    let mut peak = Peak::default();
    for _ in 0..24 {
        peak.add(&[0.0, 0.8, 0.0, 0.8]);
        peak.add(&[0.0, -0.8, 0.0, -0.8]);
    }
    let (sample, estimate) = peak.finish();
    assert!((sample + 1.9382).abs() < 0.001);
    assert!(estimate > 0.5 && estimate < 2.0, "{estimate}");
}

#[test]
fn final_left_impulse_flushes_filter() {
    let mut peak = Peak::default();
    peak.add(&[-1.0, 0.0]);
    let (sample, estimate) = peak.finish();
    assert_eq!(sample, 0.0);
    assert!((estimate - 20.0 * 0.97216797_f32.log10()).abs() < 0.0001);
}

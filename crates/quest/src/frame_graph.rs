//! Frame-time graph on the performance HUD: the newest [`BARS`] frames as
//! bars, oldest on the left, so a hitch shows the moment it happens and
//! not only in the next 1 Hz text line.
//!
//! A bar's height is the display interval (what the player feels), in
//! [`STEPS`] tone steps up to two display periods; a line marks one period.
//! Its colour says whether the frame was on time, late by one period or
//! lost more. A pale mark on the bar is that frame's GPU time. Older bars
//! fade in three tone steps, chosen per column by an ordered (Bayer)
//! threshold, so the fade is dithered like the rest of the picture.
//!
//! Device-free and allocation-free: bars come out of an iterator over the
//! perf rings (`Perf::graph`).

/// Bars drawn: about half a second at 90 Hz.
pub const BARS: usize = 40;
/// The graph's top is this many display periods.
pub const SPAN_PERIODS: f32 = 2.0;
/// Height tone steps from the floor to the top.
pub const STEPS: f32 = 12.0;
/// Fade tone steps by age (brightness of each).
pub const SHADES: [f32; 3] = [1.0, 0.7, 0.45];
/// 1D ordered-dither thresholds by column.
const BAYER: [f32; 4] = [0.125, 0.625, 0.375, 0.875];
/// The period assumed before the runtime gave one (90 Hz).
const DEFAULT_PERIOD_MS: f32 = 1000.0 / 90.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Shown within 1.5 periods of the frame before: on time.
    Kept,
    /// One period dropped (as `perf`'s `missed`).
    Late,
    /// Two or more periods dropped.
    Lost,
}

impl Tone {
    pub fn of(ms: f32, period_ms: f32) -> Tone {
        let periods = ms / period_ms;
        if periods <= 1.5 {
            Tone::Kept
        } else if periods <= 2.5 {
            Tone::Late
        } else {
            Tone::Lost
        }
    }

    pub fn rgb(self) -> [f32; 3] {
        match self {
            Tone::Kept => [0.3, 0.8, 1.0],
            Tone::Late => [1.0, 0.55, 0.25],
            Tone::Lost => [1.0, 0.2, 0.2],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// Column, 0 at the left; the newest frame is at `BARS - 1`.
    pub col: usize,
    /// Display interval as a share of the graph's height, in tone steps.
    pub height: f32,
    /// GPU time as a share of the height, when timestamps came back.
    pub gpu: Option<f32>,
    pub tone: Tone,
    /// Brightness, one of [`SHADES`].
    pub shade: f32,
}

/// `ms` as a share of the graph's height, rounded up to a tone step so any
/// sample shows at least one step; at most the top.
pub fn height(ms: f32, period_ms: f32) -> f32 {
    let h = (ms / (period_ms * SPAN_PERIODS)).clamp(0.0, 1.0);
    ((h * STEPS).ceil().max(1.0) / STEPS).min(1.0)
}

/// Where the one-period line sits, as a share of the height.
pub fn budget_height() -> f32 {
    1.0 / SPAN_PERIODS
}

/// Bars for the newest frames. `frames` and `gpu` give samples in ms,
/// newest first; GPU times may be fewer (read back late, or none).
/// `period_ns` 0 means not known yet.
pub fn bars(
    frames: impl Iterator<Item = f32>,
    gpu: impl Iterator<Item = f32>,
    period_ns: i64,
) -> impl Iterator<Item = Bar> {
    let period_ms = if period_ns > 0 { period_ns as f32 / 1e6 } else { DEFAULT_PERIOD_MS };
    let gpu = gpu.map(Some).chain(std::iter::repeat(None));
    frames.zip(gpu).take(BARS).enumerate().map(move |(age, (ms, g))| {
        let col = BARS - 1 - age;
        let fade = (age as f32 / BARS as f32 * (SHADES.len() - 1) as f32 + BAYER[col % BAYER.len()]) as usize;
        Bar {
            col,
            height: height(ms, period_ms),
            gpu: g.map(|g| height(g, period_ms)),
            tone: Tone::of(ms, period_ms),
            shade: SHADES[fade.min(SHADES.len() - 1)],
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: i64 = 11_111_111;

    #[test]
    fn newest_frame_is_on_the_right_and_only_bars_fit() {
        let frames = (0..100).map(|i| 11.0 + i as f32 * 0.01);
        let b: Vec<Bar> = bars(frames, std::iter::empty(), P).collect();
        assert_eq!(b.len(), BARS);
        assert_eq!(b[0].col, BARS - 1);
        assert_eq!(b[BARS - 1].col, 0);
        assert!(b.iter().all(|b| b.gpu.is_none()), "no GPU marks without timestamps");
        assert_eq!(bars([11.0; 3].into_iter(), std::iter::empty(), P).map(|b| b.col).collect::<Vec<_>>(), [39, 38, 37]);
    }

    #[test]
    fn tones_follow_dropped_periods() {
        let ms = [11.1, 16.0, 22.2, 27.0, 33.3, 80.0];
        let tones: Vec<Tone> = bars(ms.into_iter(), std::iter::empty(), P).map(|b| b.tone).collect();
        assert_eq!(tones, [Tone::Kept, Tone::Kept, Tone::Late, Tone::Late, Tone::Lost, Tone::Lost]);
        // 120 Hz: a 90 Hz frame is late there.
        assert_eq!(Tone::of(11.1, 8.33), Tone::Kept);
        assert_eq!(Tone::of(16.7, 8.33), Tone::Late);
    }

    #[test]
    fn heights_are_tone_steps_clipped_at_two_periods() {
        let period = P as f32 / 1e6;
        assert_eq!(height(period, period), 0.5, "one period sits on the budget line");
        assert_eq!(budget_height(), 0.5);
        assert_eq!(height(0.0, period), 1.0 / STEPS, "an empty sample still shows a step");
        assert_eq!(height(period * 5.0, period), 1.0, "clipped at the top");
        for ms in [0.3, 4.0, 9.9, 13.0, 21.0] {
            let h = height(ms, period);
            assert_eq!((h * STEPS).fract(), 0.0, "{ms} ms -> {h}");
            assert!(h * period * SPAN_PERIODS >= ms - 1e-4, "never shorter than the sample");
        }
    }

    #[test]
    fn gpu_marks_pair_with_their_frames() {
        let b: Vec<Bar> = bars([11.1; 5].into_iter(), [3.0, 6.0].into_iter(), P).collect();
        let period = P as f32 / 1e6;
        assert_eq!(b.iter().map(|b| b.gpu).collect::<Vec<_>>(), [Some(height(3.0, period)), Some(height(6.0, period)), None, None, None]);
    }

    #[test]
    fn older_bars_fade_in_dithered_steps() {
        let b: Vec<Bar> = bars([11.1; BARS].into_iter(), std::iter::empty(), P).collect();
        let shade_at = |range: std::ops::Range<usize>| b[range].iter().map(|b| b.shade).collect::<Vec<_>>();
        assert!(shade_at(0..4).iter().all(|&s| s >= SHADES[1]), "newest bright: {:?}", shade_at(0..4));
        assert!(shade_at(36..40).iter().all(|&s| s <= SHADES[1]), "oldest dim: {:?}", shade_at(36..40));
        // In between, neighbours mix two steps instead of one hard edge.
        let mid = shade_at(8..32);
        assert!(mid.contains(&SHADES[0]) && mid.contains(&SHADES[1]) && mid.contains(&SHADES[2]), "{mid:?}");
        let changes = mid.windows(2).filter(|w| w[0] != w[1]).count();
        assert!(changes > 4, "dithered, not banded: {mid:?}");
        assert!(b.iter().all(|b| SHADES.contains(&b.shade)));
    }

    #[test]
    fn unknown_period_assumes_90_hz() {
        let b: Vec<Bar> = bars([22.2].into_iter(), std::iter::empty(), 0).collect();
        assert_eq!(b[0].tone, Tone::Late);
    }
}

//! Maps monotonic nanosecond timestamps (e.g. a converted OpenXR
//! `lastChangeTime`) to song frames using an audio presentation anchor:
//! stream frame `anchor_frame` was presented at monotonic `anchor_ns`.
//! See docs/ARCHITECTURE.md "Two times for one shot".

/// A coherent presentation anchor published by the audio control thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    /// Clock epoch; bumps whenever the audio stream is recreated.
    pub epoch: u32,
    /// Stream frame position that was presented at `ns`.
    pub frame: i64,
    /// CLOCK_MONOTONIC nanoseconds.
    pub ns: i64,
    /// Stream frame that corresponds to song frame zero.
    pub origin: i64,
    pub rate: u32,
}

impl Anchor {
    /// Song frame presented at monotonic time `event_ns` (rounded down).
    /// Past either end of `i64` it saturates: a garbage stamp maps to the
    /// far past or future, never wraps round to the other side.
    pub fn song_frame(&self, event_ns: i64) -> i64 {
        saturate(song_frame(self.frame, self.ns, event_ns, self.rate, self.origin))
    }

    /// First integer monotonic ns in frame `f`. Ceiling inverts the forward
    /// floor. Saturates like [`Self::song_frame`].
    pub fn ns_for_song_frame(&self, f: i64) -> i64 {
        let stream = i128::from(f) + i128::from(self.origin) - i128::from(self.frame);
        saturate(i128::from(self.ns) - (-stream * 1_000_000_000).div_euclid(i128::from(self.rate)))
    }
}

fn saturate(v: i128) -> i64 {
    v.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64
}

pub fn song_frame(anchor_frame: i64, anchor_ns: i64, event_ns: i64, rate: u32, origin: i64) -> i128 {
    assert!(rate > 0);
    let elapsed = i128::from(event_ns) - i128::from(anchor_ns);
    i128::from(anchor_frame) - i128::from(origin) + (elapsed * i128::from(rate)).div_euclid(1_000_000_000)
}

/// Tracks anchor residuals so the game can detect drift or discontinuities
/// (route change, stream restart) and suspend scoring.
#[derive(Clone, Debug, Default)]
pub struct AnchorMonitor {
    current: Option<Anchor>,
    /// Largest |residual| seen in the current epoch, in frames.
    pub max_residual: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnchorUpdate {
    First,
    Ok { residual: i64 },
    /// Residual exceeded tolerance or the epoch changed: resync required.
    Discontinuity { residual: i64 },
}

impl AnchorMonitor {
    pub fn current(&self) -> Option<Anchor> {
        self.current
    }

    /// Feed a fresh anchor; `tolerance` in frames.
    pub fn update(&mut self, a: Anchor, tolerance: i64) -> AnchorUpdate {
        let r = match self.current {
            None => AnchorUpdate::First,
            Some(prev) if prev.epoch != a.epoch || prev.rate != a.rate || prev.origin != a.origin => {
                self.max_residual = 0;
                AnchorUpdate::Discontinuity { residual: 0 }
            }
            Some(prev) => {
                // A garbage frame or time can be any distance away.
                let predicted = song_frame(prev.frame, prev.ns, a.ns, prev.rate, 0);
                let residual = saturate(i128::from(a.frame) - predicted);
                self.max_residual = self.max_residual.max(residual.saturating_abs());
                if residual.saturating_abs() > tolerance {
                    AnchorUpdate::Discontinuity { residual }
                } else {
                    AnchorUpdate::Ok { residual }
                }
            }
        };
        self.current = Some(a);
        r
    }
}

/// What [`ClockFilter::update`] did with a raw timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockUpdate {
    /// First sample, epoch or rate change, frames went backwards, or a
    /// sustained jump: the model was re-seeded from this sample.
    Reset,
    /// Accepted; `residual_ns` = sample time minus the model's prediction.
    Ok { residual_ns: i64 },
    /// Repeated accepted frame or non-advancing outlier.
    Stale,
    /// Isolated outlier, ignored (a run of them causes a `Reset`).
    Outlier { residual_ns: i64 },
}

/// Smooths raw audio presentation timestamps ("stream frame F was presented
/// at monotonic T") into a stable stream-frame <-> monotonic mapping.
///
/// Raw AAudio timestamps jitter by up to a burst (and by much more on the
/// shared, non-MMAP path). Both shot judgement and target placement read
/// song frames through the anchor, so that jitter would turn into timing
/// noise and visible stutter. The model keeps the nominal sample rate as
/// its slope and tracks a time correction with a small gain and a per-update
/// slew limit, so drift (ppm-level clock mismatch) is followed while output
/// never jumps by more than `max_slew_ns` per update. Samples whose frame
/// has not advanced are ignored; isolated samples far from the model are
/// rejected. A reset requires either `reset_after` coherent outliers or
/// six tightly clustered presentation samples showing a smaller step. Copy and allocation-free.
#[derive(Clone, Copy, Debug)]
pub struct ClockFilter {
    epoch: u32,
    rate: u32,
    seeded: bool,
    base_frame: i64,
    base_ns: i64,
    /// Correction added to the nominal-slope prediction, ns.
    corr_ns: f64,
    last_frame: i64,
    last_ns: i64,
    outliers: u32,
    last_outlier_frame: i64,
    /// First residual in the current sequence of outliers.
    step_ns: i64,
    // Residuals relative to the first, so even a large jump cancels exactly.
    step_sum: f64,
    step_min: f64,
    step_max: f64,
    /// Disable for callback arrival times, which can move with scheduling.
    pub track_small_steps: bool,
    run: StepRun,
    pub gain: f64,
    pub max_slew_ns: f64,
    /// |residual| above this is an outlier.
    pub outlier_ns: i64,
    /// Consecutive outliers within `outlier_ns` of the first that force a reset.
    pub reset_after: u32,
    /// Statistics since construction.
    pub resets: u32,
    pub rejected: u32,
    pub stale: u32,
    /// Largest |residual| of an accepted sample since the last reset, ns.
    pub max_residual_ns: i64,
}

/// Samples a run needs once one of them is within 2 ms.
const NEAR_RUN: u8 = 10;
const CLUSTER_NS: i64 = 300_000;

#[derive(Clone, Copy, Debug, Default)]
struct StepRun {
    count: u8,
    /// Samples that make this run a step.
    needed: u8,
    first: f64,
    mean: f64,
}

impl StepRun {
    fn observe(&mut self, residual: f64, correction: f64) -> Option<f64> {
        // A run starts 2 ms out. The filter's own slew brings a step just
        // over that back inside while the run is being collected, so later
        // samples may be nearer; such a run then needs more of them, because
        // six alike are not rare in a shared stream's burst jitter.
        let near = residual.abs() <= 2_000_000.0;
        if near && (self.count == 0 || residual.abs() <= 1_200_000.0) {
            self.count = 0;
            return None;
        }
        // Compare against the fixed nominal timeline. The filter itself
        // can move 750 us during these six samples. Same sign alone would
        // also admit runs of burst jitter on shared streams.
        let phase = residual + correction;
        if self.count == 0 || (phase - self.first).abs() > CLUSTER_NS as f64 {
            self.first = phase;
            self.mean = phase;
            self.count = u8::from(!near);
            self.needed = 6;
            return None;
        }
        self.count += 1;
        if near {
            self.needed = NEAR_RUN;
        }
        self.mean += (phase - self.mean) / f64::from(self.count);
        (self.count >= self.needed).then_some(self.mean - phase)
    }
}

impl Default for ClockFilter {
    fn default() -> Self {
        ClockFilter {
            epoch: 0,
            rate: 0,
            seeded: false,
            base_frame: 0,
            base_ns: 0,
            corr_ns: 0.0,
            last_frame: 0,
            last_ns: 0,
            outliers: 0,
            last_outlier_frame: 0,
            step_ns: 0,
            step_sum: 0.0,
            step_min: 0.0,
            step_max: 0.0,
            track_small_steps: true,
            run: StepRun::default(),
            gain: 0.04,
            max_slew_ns: 150_000.0,
            // Above the 0..4 ms burst jitter in the shared-mode simulation,
            // below a single display interval at 120 Hz.
            outlier_ns: 6_000_000,
            reset_after: 4,
            resets: 0,
            rejected: 0,
            stale: 0,
            max_residual_ns: 0,
        }
    }
}

impl ClockFilter {
    fn predict_ns(&self, frame: i64) -> f64 {
        let df = (i128::from(frame) - i128::from(self.base_frame)) as f64;
        self.base_ns as f64 + self.corr_ns + df * 1e9 / f64::from(self.rate)
    }

    fn seed(&mut self, epoch: u32, rate: u32, frame: i64, ns: i64) {
        *self = ClockFilter {
            epoch,
            rate,
            seeded: true,
            base_frame: frame,
            base_ns: ns,
            corr_ns: 0.0,
            last_frame: frame,
            last_ns: ns,
            outliers: 0,
            last_outlier_frame: 0,
            run: StepRun::default(),
            resets: self.resets + 1,
            max_residual_ns: 0,
            ..*self
        };
    }

    /// Feed one raw timestamp of stream `epoch` at `rate` Hz.
    pub fn update(&mut self, epoch: u32, rate: u32, frame: i64, ns: i64) -> ClockUpdate {
        assert!(rate > 0);
        if !self.seeded || epoch != self.epoch || rate != self.rate || frame < self.last_frame {
            self.seed(epoch, rate, frame, ns);
            return ClockUpdate::Reset;
        }
        if frame == self.last_frame {
            self.stale += 1;
            return ClockUpdate::Stale;
        }
        let residual = ns as f64 - self.predict_ns(frame);
        let residual_ns = residual.round() as i64;
        // Once a presentation jump is suspect, a tightly clustered
        // continuation just inside the cutoff must not release held shots.
        // Count only advancing frames. A revision of the same frame within
        // the cluster is a repeat; one well inside the cutoff clears suspicion.
        let continuation = self.track_small_steps
            && self.outliers != 0
            && residual_ns.abs_diff(self.step_ns) <= CLUSTER_NS as u64;
        if residual_ns.unsigned_abs() > self.outlier_ns as u64 || continuation {
            // Polls can outpace presentation. Count each advancing position
            // once, but still accept a corrected timestamp for the same frame.
            if self.outliers > 0 && frame <= self.last_outlier_frame {
                self.stale += 1;
                return ClockUpdate::Stale;
            }
            self.run = StepRun::default();
            self.last_outlier_frame = frame;
            // Opposite spikes, or steps of very different sizes, are not
            // evidence for one jump. Compare with the first to bound drift.
            if self.outliers == 0 || residual_ns.abs_diff(self.step_ns) > self.outlier_ns as u64 {
                self.step_ns = residual_ns;
                self.outliers = 0;
                self.step_sum = 0.0;
                self.step_min = 0.0;
                self.step_max = 0.0;
            }
            let offset = residual_ns.saturating_sub(self.step_ns) as f64;
            self.step_sum += offset;
            self.step_min = self.step_min.min(offset);
            self.step_max = self.step_max.max(offset);
            self.outliers += 1;
            if self.outliers >= self.reset_after {
                // The old mapping was frozen throughout confirmation. Trim
                // both extremes (median for four) so one late burst cannot
                // retime all pending shots. Keep raw ns for sample age.
                let correction = if self.outliers >= 3 {
                    (self.step_sum - self.step_min - self.step_max) / f64::from(self.outliers - 2) - offset
                } else {
                    0.0
                };
                self.seed(epoch, rate, frame, ns);
                self.corr_ns = correction;
                return ClockUpdate::Reset;
            }
            self.rejected += 1;
            return ClockUpdate::Outlier { residual_ns };
        }
        if self.track_small_steps {
            if let Some(delta) = self.run.observe(residual, self.corr_ns) {
                self.seed(epoch, rate, frame, ns);
                // Keep the actual sample for freshness, centre the anchor on the run.
                self.corr_ns = delta;
                return ClockUpdate::Reset;
            }
        }
        self.outliers = 0;
        self.last_frame = frame;
        self.last_ns = ns;
        self.max_residual_ns = self.max_residual_ns.max(residual_ns.abs());
        self.corr_ns += (residual * self.gain).clamp(-self.max_slew_ns, self.max_slew_ns);
        ClockUpdate::Ok { residual_ns }
    }

    /// The old mapping may be wrong. Wait for a correction or a confirmed
    /// step before using it for judgement, including across repeat polls.
    pub fn suspect(&self) -> bool {
        self.outliers != 0
    }

    /// Position of the newest accepted sample, independent of the anchor base.
    pub fn sample_frame(&self) -> Option<i64> {
        self.seeded.then_some(self.last_frame)
    }

    /// Age of the last accepted presentation sample. The anchor itself
    /// stays based at the seed frame to preserve exact rounding.
    pub fn sample_age_ns(&self, now_ns: i64) -> Option<i64> {
        self.seeded.then(|| now_ns.saturating_sub(self.last_ns))
    }

    /// The smoothed mapping as an [`Anchor`] with song origin `origin`, or
    /// None before the first sample.
    pub fn anchor(&self, origin: i64) -> Option<Anchor> {
        self.seeded.then(|| Anchor {
            epoch: self.epoch,
            frame: self.base_frame,
            ns: self.base_ns.saturating_add(self.corr_ns.round() as i64),
            origin,
            rate: self.rate,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pre_roll_and_boundary_round_down() {
        let at = |ns| song_frame(960, 20_000_000, ns, 48_000, 960);
        assert_eq!(at(19_999_999), -1);
        assert_eq!(at(20_000_000), 0);
        assert_eq!(at(30_000_000), 480);
    }

    #[test]
    fn later_poll_with_new_anchor_preserves_input_time() {
        let event = 1_010_000_000;
        for (frame, ns) in [(0, 1_000_000_000), (882, 1_020_000_000)] {
            assert_eq!(song_frame(frame, ns, event, 44_100, 0), 441);
        }
    }

    #[test]
    fn ns_round_trip() {
        let a = Anchor { epoch: 0, frame: 4800, ns: 5_000_000_000, origin: 960, rate: 48_000 };
        for f in [-500i64, 0, 1, 47_999, 1_000_000] {
            assert_eq!(a.song_frame(a.ns_for_song_frame(f)), f);
            assert_eq!(a.song_frame(a.ns_for_song_frame(f) - 1), f - 1);
        }
    }

    #[test]
    fn monitor_flags_jumps_and_epochs() {
        let mut m = AnchorMonitor::default();
        let a = Anchor { epoch: 0, frame: 0, ns: 0, origin: 0, rate: 48_000 };
        assert_eq!(m.update(a, 48), AnchorUpdate::First);
        let b = Anchor { frame: 48_000 + 10, ns: 1_000_000_000, ..a };
        assert_eq!(m.update(b, 48), AnchorUpdate::Ok { residual: 10 });
        let c = Anchor { frame: 96_000 + 10 + 480, ns: 2_000_000_000, ..a };
        assert_eq!(m.update(c, 48), AnchorUpdate::Discontinuity { residual: 480 });
        let d = Anchor { epoch: 1, ..c };
        assert!(matches!(m.update(d, 48), AnchorUpdate::Discontinuity { .. }));
    }
    /// Deterministic noise in [-1, 1).
    fn noise(i: u64) -> f64 {
        let mut x = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x1234_5678;
        x ^= x >> 29;
        x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x ^= x >> 32;
        (x >> 11) as f64 / (1u64 << 52) as f64 - 1.0
    }

    const RATE: u32 = 48_000;
    const T0: i64 = 5_000_000_000;

    /// True presentation time of stream frame `f` with clock skew `ppm`.
    fn true_ns(f: i64, ppm: f64) -> i64 {
        T0 + (f as f64 * 1e9 / f64::from(RATE) * (1.0 + ppm * 1e-6)).round() as i64
    }

    /// Error, in ns, of the filtered mapping at stream frame `f`.
    fn err_ns(fl: &ClockFilter, f: i64, ppm: f64) -> i64 {
        let a = fl.anchor(0).unwrap();
        a.ns_for_song_frame(f) - true_ns(f, ppm)
    }

    #[test]
    fn only_accepted_frames_refresh_sample_age() {
        let mut fl = ClockFilter::default();
        assert_eq!(fl.sample_age_ns(T0), None);
        fl.update(1, RATE, 0, T0);
        let t = T0 + 1_000_000_000;
        fl.update(1, RATE, i64::from(RATE), t);
        assert_eq!(fl.sample_age_ns(t + 123), Some(123));
        assert_eq!(fl.update(1, RATE, i64::from(RATE), t + 200_000_000), ClockUpdate::Stale);
        assert!(matches!(fl.update(1, RATE, i64::from(RATE) + 1, t + 200_000_000), ClockUpdate::Outlier { .. }));
        assert_eq!(fl.sample_age_ns(t + 200_000_000), Some(200_000_000));
        fl.update(2, RATE, 0, t + 200_000_000);
        assert_eq!(fl.sample_age_ns(t + 200_000_000), Some(0));
    }

    #[test]
    fn filter_smooths_jitter_and_limits_slew() {
        // 90 Hz polling, a new timestamp per poll, +-1.5 ms jitter.
        let mut fl = ClockFilter::default();
        let mut prev: Option<i64> = None;
        let mut worst = 0i64;
        for i in 0..90 * 60u64 {
            let f = 192 + i as i64 * 533;
            let ns = true_ns(f, 0.0) + (noise(i) * 1.5e6) as i64;
            fl.update(1, RATE, f, ns);
            let a = fl.anchor(0).unwrap();
            if let Some(p) = prev {
                assert!((a.ns - p).abs() <= 150_001, "output moved {} ns in one update", a.ns - p);
            }
            prev = Some(a.ns);
            if i > 90 * 5 {
                worst = worst.max(err_ns(&fl, f, 0.0).abs());
            }
        }
        // Raw error is up to 1.5 ms; filtered stays well under half of it.
        assert!(worst < 600_000, "worst filtered error {worst} ns");
        assert_eq!(fl.resets, 1);
        assert_eq!(fl.rejected, 0);
    }

    #[test]
    fn filter_tracks_drift_and_bursty_shared_mode_timestamps() {
        // Shared-mode style, 120 Hz polls: the timestamp only moves every 10 ms burst, the
        // time is reported late by 0..4 ms, and clocks disagree by 120 ppm.
        let ppm = 120.0;
        let mut fl = ClockFilter::default();
        let mut worst = 0i64;
        for i in 0..120 * 150u64 {
            let poll_f = 96 + i as i64 * 400;
            let f = poll_f - poll_f % 480; // last completed burst
            let ns = true_ns(f, ppm) + ((noise(i / 2) + 1.0) * 2.0e6) as i64;
            fl.update(3, RATE, f, ns);
            if i > 120 * 10 {
                worst = worst.max((err_ns(&fl, poll_f, ppm) - 2_000_000).abs());
            }
        }
        // 120 ppm alone would be 18 ms over 150 s; the mean 2 ms lateness
        // bias is a constant the calibrated offset absorbs.
        assert!(worst < 1_000_000, "worst error vs biased truth {worst} ns");
        assert!(fl.stale > 0);
        assert_eq!(fl.resets, 1);
    }

    #[test]
    fn filter_ignores_stale_rejects_spikes_and_resets_on_jumps() {
        let mut fl = ClockFilter::default();
        assert_eq!(fl.update(1, RATE, 4800, true_ns(4800, 0.0)), ClockUpdate::Reset);
        let a0 = fl.anchor(7).unwrap();
        assert_eq!(a0.origin, 7);
        // Same frame again (no new presentation): ignored.
        assert_eq!(fl.update(1, RATE, 4800, true_ns(4800, 0.0) + 3_000_000), ClockUpdate::Stale);
        assert_eq!(fl.anchor(7), Some(a0));
        // One 40 ms spike: rejected, mapping unchanged.
        assert!(matches!(fl.update(1, RATE, 9600, true_ns(9600, 0.0) + 40_000_000), ClockUpdate::Outlier { .. }));
        assert_eq!(fl.anchor(7), Some(a0));
        assert!(matches!(fl.update(1, RATE, 9600, true_ns(9600, 0.0)), ClockUpdate::Ok { residual_ns: 0 }));
        // A sustained 80 ms jump (route change): re-seeded after 4 samples.
        let mut last = ClockUpdate::Stale;
        for k in 0..4 {
            let f = 14_400 + k * 480;
            last = fl.update(1, RATE, f, true_ns(f, 0.0) + 80_000_000);
        }
        assert_eq!(last, ClockUpdate::Reset);
        assert_eq!(err_ns(&fl, 20_000, 0.0), 80_000_000);
        // Frames going backwards or a new epoch also re-seed.
        assert_eq!(fl.update(1, RATE, 100, true_ns(100, 0.0)), ClockUpdate::Reset);
        assert_eq!(fl.update(2, RATE, 200, true_ns(200, 0.0)), ClockUpdate::Reset);
        assert_eq!(fl.anchor(0).unwrap().epoch, 2);
        assert_eq!(fl.resets, 4);
        assert_eq!(fl.rejected, 4);
    }

    #[test]
    fn a_small_step_recovers_in_four_advancing_stamps() {
        for (seed, step) in [(0, 10_000_000), (0, -10_000_000), (8_000_000, 0)] {
            let mut fl = ClockFilter::default();
            fl.update(1, RATE, 0, T0 + seed);
            for i in 1..=4 {
                let f = i * 480;
                let update = fl.update(1, RATE, f, true_ns(f, 0.0) + step);
                if i < 4 {
                    assert!(matches!(update, ClockUpdate::Outlier { .. }), "{update:?}");
                    assert_eq!(fl.update(1, RATE, f, true_ns(f, 0.0) + step), ClockUpdate::Stale);
                    assert!(fl.suspect());
                } else {
                    assert_eq!(update, ClockUpdate::Reset);
                    assert!(!fl.suspect());
                    assert_eq!(err_ns(&fl, f, 0.0), step);
                }
            }
        }
    }

    #[test]
    fn coherent_steps_beat_slew_without_following_the_last_sample() {
        for step in [-5_000_000, 3_000_000, 5_000_000] {
            let mut fl = ClockFilter::default();
            let mut slow = ClockFilter { track_small_steps: false, ..fl };
            for clock in [&mut fl, &mut slow] {
                clock.update(1, RATE, 0, T0);
                for i in 1..=6 {
                    let f = i * 480;
                    let ns = true_ns(f, 0.0) + step + (2 * (i % 2) - 1) * 100_000;
                    clock.update(1, RATE, f, ns);
                    assert_eq!(clock.sample_age_ns(ns), Some(0));
                    assert_eq!(clock.update(1, RATE, f, ns), ClockUpdate::Stale);
                    if i < 6 {
                        assert_eq!(clock.resets, 1);
                    }
                }
            }
            assert_eq!(fl.resets, 2);
            assert_eq!(err_ns(&fl, 2880, 0.0), step);
            assert!((err_ns(&slow, 2880, 0.0) - step).abs() > 2_000_000);
        }
    }

    #[test]
    fn steps_just_over_two_ms_settle_within_a_run() {
        for step in [2_100_000, -2_300_000, 2_450_000] {
            let mut fl = ClockFilter::default();
            fl.update(1, RATE, 0, T0);
            let n = i64::from(NEAR_RUN);
            for i in 1..=n {
                fl.update(1, RATE, i * 480, true_ns(i * 480, 0.0) + step);
            }
            assert_eq!(fl.resets, 2, "{step}");
            assert!((err_ns(&fl, n * 480, 0.0) - step).abs() < 100_000, "{step}");
        }
        // One odd sample, then a steady clock: nothing to follow.
        let mut fl = ClockFilter::default();
        fl.update(1, RATE, 0, T0);
        for i in 1..=40 {
            fl.update(1, RATE, i * 480, true_ns(i * 480, 0.0) + if i == 3 { 2_400_000 } else { 0 });
        }
        assert_eq!(fl.resets, 1);
    }

    #[test]
    fn burst_jitter_is_not_taken_for_a_step() {
        // 400 other noise sequences of the shared-mode simulation, 25 s each.
        // Runs wholly outside 2 ms cause two; nearer ones must add none.
        let mut resets = 0;
        for seed in 1..=400u64 {
            let mut fl = ClockFilter::default();
            for i in 0..3_000u64 {
                let poll_f = 96 + i as i64 * 400;
                let f = poll_f - poll_f % 480;
                fl.update(3, RATE, f, true_ns(f, 120.0) + ((noise(i / 2 + seed * 1_000_003) + 1.0) * 2.0e6) as i64);
            }
            resets += fl.resets - 1;
        }
        assert!(resets <= 2, "{resets} false steps in 10,000 s");
    }

    #[test]
    fn same_sign_jitter_and_interrupted_runs_do_not_reset() {
        let mut fl = ClockFilter::default();
        fl.update(1, RATE, 0, T0);
        for (i, ms) in [4, 5, 4, 5, 4, 5, 5, 5, 5, 5, 12, 5, 5, 5, 5, 5].into_iter().enumerate() {
            let f = (i as i64 + 1) * 480;
            fl.update(1, RATE, f, true_ns(f, 0.0) + ms * 1_000_000);
        }
        assert_eq!(fl.resets, 1);
        assert_eq!(fl.rejected, 1);
    }

    #[test]
    fn confirmed_jump_discards_one_noisy_burst_in_any_position() {
        for step in [-30_000_000, 30_000_000] {
            for noisy in 1..=4 {
                for jitter in [-5_000_000, 5_000_000] {
                    let mut fl = ClockFilter::default();
                    fl.update(1, RATE, 0, T0);
                    // An abandoned run must contribute nothing.
                    fl.update(1, RATE, 480, T0 + 10_000_000 - step);
                    for i in 1..=4 {
                        let f = (i + 1) * 480;
                        let ns = true_ns(f, 0.0) + step + if noisy == i { jitter } else { 0 };
                        let u = fl.update(1, RATE, f, ns);
                        if i == 4 {
                            assert_eq!(u, ClockUpdate::Reset);
                            assert_eq!(fl.sample_age_ns(ns), Some(0));
                            assert_eq!(err_ns(&fl, 960, 0.0), step);
                        } else {
                            assert_eq!(fl.update(1, RATE, f, ns), ClockUpdate::Stale);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn presentation_jump_can_straddle_the_rejection_boundary() {
        for sign in [-1, 1] {
            let mut fl = ClockFilter::default();
            fl.update(1, RATE, 0, T0);
            for i in 1..=4 {
                let f = 480 * i;
                let ns = true_ns(f, 0.0) + sign * if i % 2 == 1 { 6_100_000 } else { 5_900_000 };
                let u = fl.update(1, RATE, f, ns);
                if i < 4 {
                    assert!(matches!(u, ClockUpdate::Outlier { .. }), "{i}: {u:?}");
                    assert_eq!(fl.update(1, RATE, f, ns), ClockUpdate::Stale);
                    assert!(fl.suspect());
                } else {
                    assert_eq!(u, ClockUpdate::Reset);
                    assert_eq!(err_ns(&fl, 480, 0.0), sign * 6_000_000);
                    assert_eq!(fl.sample_age_ns(ns), Some(0));
                }
            }
        }
    }

    #[test]
    fn a_nearby_stamp_must_advance_and_belong_to_the_same_presentation_step() {
        for (track, frame, offset) in [(false, 960, 5_900_000), (true, 480, 5_700_000), (true, 960, 5_700_000), (true, 960, -5_900_000)] {
            let mut fl = ClockFilter { track_small_steps: track, ..ClockFilter::default() };
            fl.update(1, RATE, 0, T0);
            fl.update(1, RATE, 480, true_ns(480, 0.0) + 6_100_000);
            let u = fl.update(1, RATE, frame, true_ns(frame, 0.0) + offset);
            assert!(matches!(u, ClockUpdate::Ok { .. }));
            assert!(!fl.suspect());
        }
    }

    #[test]
    fn a_revised_stamp_cannot_release_shots_during_a_step() {
        let mut fl = ClockFilter::default();
        fl.update(1, RATE, 0, T0);
        assert!(matches!(fl.update(1, RATE, 480, true_ns(480, 0.0) + 6_100_000), ClockUpdate::Outlier { .. }));
        // The same frame, reported again just inside the cutoff.
        assert_eq!(fl.update(1, RATE, 480, true_ns(480, 0.0) + 5_900_000), ClockUpdate::Stale);
        assert!(fl.suspect());
        for f in [960, 1440] {
            assert!(matches!(fl.update(1, RATE, f, true_ns(f, 0.0) + 6_000_000), ClockUpdate::Outlier { .. }));
        }
        assert_eq!(fl.update(1, RATE, 1920, true_ns(1920, 0.0) + 6_000_000), ClockUpdate::Reset);
        assert!((err_ns(&fl, 1920, 0.0) - 6_000_000).abs() <= 50_000);
    }

    #[test]
    fn inconsistent_spikes_do_not_confirm_each_other() {
        for other in [-40_000_000, 80_000_000] {
            let mut fl = ClockFilter::default();
            fl.update(1, RATE, 0, T0);
            for i in 1..=8 {
                let f = i * 4800;
                let spike = if i % 2 == 0 { other } else { 40_000_000 };
                fl.update(1, RATE, f, true_ns(f, 0.0) + spike);
            }
            assert_eq!(fl.resets, 1);
            assert_eq!(err_ns(&fl, 48_000, 0.0), 0);
        }
    }

    #[test]
    fn repeated_spike_cannot_reseed_the_clock() {
        let mut fl = ClockFilter::default();
        fl.update(1, RATE, 4800, true_ns(4800, 0.0));
        for _ in 0..8 {
            fl.update(1, RATE, 9600, true_ns(9600, 0.0) + 40_000_000);
        }
        assert_eq!(err_ns(&fl, 9600, 0.0), 0);
        assert_eq!((fl.resets, fl.rejected, fl.stale), (1, 1, 7));

        // Three further positions confirm a real step, even with repeats.
        for f in [10080, 10080, 10560, 10560] {
            fl.update(1, RATE, f, true_ns(f, 0.0) + 40_000_000);
        }
        assert_eq!(fl.resets, 1);
        assert_eq!(fl.update(1, RATE, 11040, true_ns(11040, 0.0) + 40_000_000), ClockUpdate::Reset);
    }

    #[test]
    fn filter_anchor_maps_like_a_raw_anchor() {
        let mut fl = ClockFilter::default();
        assert_eq!(fl.anchor(0), None);
        fl.update(1, RATE, 960, 20_000_000);
        let a = fl.anchor(960).unwrap();
        assert_eq!(a.song_frame(20_000_000), 0);
        assert_eq!(a.song_frame(30_000_000), 480);
    }
}

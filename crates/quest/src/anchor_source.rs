//! Audio clock recovery: which source the presentation anchor comes from.
//!
//! The anchor normally comes from AAudio presentation timestamps ("stream
//! frame F reached the speaker at CLOCK_MONOTONIC T") smoothed by
//! [`ClockFilter`]. Some routes and stream states never deliver them, or
//! freeze them (same positive frame/time forever): the run would wait in
//! its count-in, or pause on the anchor gap, for good. The data callback
//! still runs, so it stamps "frame F rendered at T" into a [`StampCell`];
//! frame F reaches the speaker about one callback-to-presentation latency
//! later. That latency is learned while timestamps are good, with switch error
//! dependent on route latency and callback jitter. Before any good
//! timestamp it defaults to the stream buffer size (the per-route
//! calibration offsets absorb the rest).
//!
//! [`AnchorSource`] picks the source each frame: timestamps while their
//! newest accepted sample is younger than [`AnchorSource::max_age_ns`]
//! and no jump is pending,
//! the callback clock once they have been bad for [`SWITCH_NS`] while
//! callbacks keep arriving, and timestamps again after [`RETURN_GOOD`]
//! consecutive fresh samples. Device-free; the AAudio side is in
//! `audio_out`.

use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};

use pulsefire_core::clock::{Anchor, ClockFilter, ClockUpdate};

/// Timestamps bad this long (callbacks running) switch to the callback clock.
/// Shorter than the app's mid-song `GAP_PAUSE_SECS` (0.3 s).
pub const SWITCH_NS: i64 = 150_000_000;
/// Consecutive fresh timestamp samples before switching back.
pub const RETURN_GOOD: u32 = 3;
/// Floor of the sample age cutoff.
pub const MIN_AGE_NS: i64 = 100_000_000;
/// Maximum disagreement for a missed poll or rapid recalibration.
const AGREEMENT_NS: i64 = 2_000_000;
/// Learned latency smoothing per good sample.
const LAT_GAIN: f64 = 0.05;
/// Learned latency is clamped to this range (ns).
const LAT_MAX_NS: f64 = 500_000_000.0;

/// One (stream frame, CLOCK_MONOTONIC ns) pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub frame: i64,
    pub ns: i64,
}

/// Single-writer seqlocked stamp: the audio callback writes the stream
/// frame it is about to render and the time it started; the game thread
/// reads it. Atomics only (real-time safe).
pub struct StampCell {
    seq: AtomicU32,
    frame: AtomicI64,
    ns: AtomicI64,
}

impl Default for StampCell {
    fn default() -> Self {
        StampCell { seq: AtomicU32::new(0), frame: AtomicI64::new(-1), ns: AtomicI64::new(0) }
    }
}

impl StampCell {
    /// Writer side (one thread).
    pub fn write(&self, s: Stamp) {
        let q = self.seq.load(Ordering::Relaxed);
        self.seq.store(q.wrapping_add(1), Ordering::Relaxed); // odd: writing
        std::sync::atomic::fence(Ordering::Release);
        self.frame.store(s.frame, Ordering::Relaxed);
        self.ns.store(s.ns, Ordering::Relaxed);
        self.seq.store(q.wrapping_add(2), Ordering::Release);
    }

    /// None before the first write (or if a write kept racing).
    pub fn read(&self) -> Option<Stamp> {
        for _ in 0..4 {
            let q0 = self.seq.load(Ordering::Acquire);
            if q0 & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let frame = self.frame.load(Ordering::Relaxed);
            let ns = self.ns.load(Ordering::Relaxed);
            std::sync::atomic::fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == q0 {
                return (frame >= 0).then_some(Stamp { frame, ns });
            }
        }
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Timestamp,
    Callback,
}

/// This frame's mapping: `anchor` (origin 0; the caller sets the song
/// origin) and the stream frame being presented, for the transport's
/// origin log.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pick {
    pub anchor: Anchor,
    pub presented: i64,
    pub source: Source,
}

/// Per-stream clock source picker (game thread only). Copy-free of heap.
#[derive(Clone, Copy, Debug)]
pub struct AnchorSource {
    epoch: u32,
    rate: u32,
    pub ts: ClockFilter,
    cb: ClockFilter,
    max_age_ns: i64,
    /// Callback-to-presentation latency, ns.
    lat_ns: f64,
    learned: bool,
    using_cb: bool,
    bad_since: Option<i64>,
    good_run: u32,
    // One paired delay per fresh timestamp after a jump or during a return streak.
    recovery: [Option<i64>; RETURN_GOOD as usize],
    /// Statistics since the stream opened.
    pub switches: u32,
    /// Oldest timestamp sample age seen while timestamps were in use, ns.
    pub max_ts_age_ns: i64,
    /// The source and anchor of the latest pick (switch jumps).
    last: Option<(Source, Anchor)>,
    /// Song-clock step at the latest source switch: the new anchor's frame
    /// minus the old one's at the same `now_ns`, in ns (positive = the
    /// clock jumped ahead). None until a switch with both anchors.
    pub last_jump_ns: Option<i64>,
    /// Largest |jump| over all switches since the stream opened, ns.
    pub max_jump_ns: i64,
    /// Largest |callback clock - timestamp clock| at the same `now_ns`
    /// while both are good, ns: the jump a switch would cause right now,
    /// measured without one happening (includes an unlearned latency).
    pub max_split_ns: i64,
}

impl AnchorSource {
    /// `burst` and `buffer` in frames (AAudio frames per burst, buffer size).
    pub fn new(epoch: u32, rate: u32, burst: i32, buffer: i32) -> AnchorSource {
        let per_frame = 1e9 / f64::from(rate);
        // Callback start times also include scheduling jitter. Keep their
        // wider tolerance independent of presentation timestamps.
        let mut cb = ClockFilter::default();
        cb.track_small_steps = false;
        cb.outlier_ns = 12_000_000;
        AnchorSource {
            epoch,
            rate,
            ts: ClockFilter::default(),
            cb,
            // Timestamps update about once a burst; shared/Bluetooth bursts
            // can be long, so allow four of them.
            max_age_ns: MIN_AGE_NS.max((4.0 * f64::from(burst.max(0)) * per_frame) as i64),
            lat_ns: f64::from(buffer.max(0)) * per_frame,
            learned: false,
            using_cb: false,
            bad_since: None,
            good_run: 0,
            recovery: [None; RETURN_GOOD as usize],
            switches: 0,
            max_ts_age_ns: 0,
            last: None,
            last_jump_ns: None,
            max_jump_ns: 0,
            max_split_ns: 0,
        }
    }

    /// Timestamp samples older than this count as missing.
    pub fn max_age_ns(&self) -> i64 {
        self.max_age_ns
    }

    /// Check the raw device position before it can seed the clock. A new
    /// stream starts at zero even when the headset has been up for days.
    /// Read the written count *after* querying the timestamp.
    pub fn device_stamp(&self, now_ns: i64, stamp: Stamp, written: i64) -> Option<Stamp> {
        // The stale cutoff is for old samples. A queued frame can have a
        // future presentation time up to the supported output latency.
        let age = now_ns.saturating_sub(stamp.ns);
        ((1..=written).contains(&stamp.frame) && (-(LAT_MAX_NS as i64)..=self.max_age_ns).contains(&age)).then_some(stamp)
    }

    pub fn source(&self) -> Source {
        if self.using_cb { Source::Callback } else { Source::Timestamp }
    }

    /// Learned (or default) callback-to-presentation latency, ns.
    pub fn latency_ns(&self) -> f64 {
        self.lat_ns
    }

    /// Feed this frame's raw timestamp (None if the query failed or the
    /// position is not positive yet) and the newest callback stamp.
    pub fn update(&mut self, now_ns: i64, ts: Option<Stamp>, cb: Option<Stamp>) -> Option<Pick> {
        let pick = self.pick(now_ns, ts, cb);
        if let Some(p) = pick {
            if let Some((_, old)) = self.last.filter(|(src, _)| *src != p.source) {
                let jump = self.frames_ns(p.anchor.song_frame(now_ns) - old.song_frame(now_ns));
                self.last_jump_ns = Some(jump);
                self.max_jump_ns = self.max_jump_ns.max(jump.abs());
            }
            self.last = Some((p.source, p.anchor));
        }
        pick
    }

    fn frames_ns(&self, frames: i64) -> i64 {
        (i128::from(frames) * 1_000_000_000 / i128::from(self.rate.max(1))) as i64
    }

    /// The callback clock (shifted by the learned latency) minus the
    /// timestamp clock at `now_ns`, ns; None unless both have anchors.
    pub fn split_ns(&self, now_ns: i64) -> Option<i64> {
        let t = self.ts.anchor(0)?;
        let mut c = self.cb.anchor(0)?;
        c.ns += self.lat_ns.round() as i64;
        Some(self.frames_ns(c.song_frame(now_ns) - t.song_frame(now_ns)))
    }

    fn pick(&mut self, now_ns: i64, ts: Option<Stamp>, cb: Option<Stamp>) -> Option<Pick> {
        // One stream per picker. Seeking changes the song origin, never
        // the stream position. Don't let an old position reseed ClockFilter
        // or count towards a return from callbacks. A reopen gets a new picker.
        let ts = ts.filter(|s| self.ts.sample_frame().is_none_or(|f| s.frame >= f));
        let mut fresh_sample = false;
        let mut shifted = false;
        if let Some(s) = ts.filter(|s| s.frame > 0) {
            let u = self.ts.update(self.epoch, self.rate, s.frame, s.ns);
            shifted = u == ClockUpdate::Reset && self.learned;
            fresh_sample = matches!(u, ClockUpdate::Ok { .. } | ClockUpdate::Reset);
        }
        let ts_age = self.ts.sample_age_ns(now_ns);
        // A rejected sample invalidates even a young anchor until corrected
        // or confirmed. Count this as a gap so App holds stamped inputs,
        // callback fallback stays available and the return streak restarts.
        let ts_ok = !self.ts.suspect() && ts.is_some_and(|s| s.frame > 0) && ts_age.is_some_and(|a| a <= self.max_age_ns);
        let mut advanced = false;
        let mut fresh_callback = false;
        let cb_ok = match cb {
            Some(c) if now_ns.saturating_sub(c.ns) <= self.max_age_ns => {
                let update = self.cb.update(self.epoch, self.rate, c.frame, c.ns);
                advanced = matches!(update, ClockUpdate::Ok { .. });
                fresh_callback = advanced || update == ClockUpdate::Reset;
                // A recent anchor can predate a callback discontinuity.
                // Hold shots until correction or confirmation, including
                // when the fallback deadline expires during the jump.
                !self.cb.suspect() && self.cb.sample_age_ns(now_ns).is_some_and(|a| a <= self.max_age_ns)
            }
            _ => false,
        };
        // Learn only while timestamps drive the clock: a latency change
        // while the callback clock is in use would step the song clock with
        // no source switch (unmeasured). Frozen, the error shows up once, as
        // the jump on the switch back.
        // A repeated callback may still anchor playback, but pairing
        // it again can undo a buffer increase before the next render.
        if ts_ok && cb_ok && fresh_sample && fresh_callback && !self.using_cb {
            self.learn();
        }
        if ts_ok && cb_ok {
            if let Some(d) = self.split_ns(now_ns) {
                self.max_split_ns = self.max_split_ns.max(d.abs());
            }
        }

        // A confirmed presentation shift can also change the render lead.
        // At 5% gain a 6 ms change still leaves >5 ms after three pairs.
        // Reuse the return check while timestamps drive playback. Start
        // over on another shift, but never postpone a callback exit.
        if shifted && !self.using_cb {
            self.good_run = 0;
        }
        if self.using_cb || shifted || self.good_run != 0 {
            if !ts_ok {
                // One failed poll says nothing about the render lead. Only a
                // bad stamp, or a return from callbacks, starts over.
                if self.using_cb || ts.is_some() || self.ts.suspect() {
                    self.good_run = 0;
                }
            } else if fresh_sample {
                self.recovery[self.good_run as usize] = if cb_ok && advanced {
                    ts.zip(cb).and_then(|(t, c)| self.recovery_delay(t, c))
                } else {
                    None
                };
                self.good_run += 1;
            }
            if self.good_run >= RETURN_GOOD {
                if self.using_cb {
                    self.using_cb = false;
                    self.switches += 1;
                }
                // A second outage can start on the very next poll. Commit
                // only after leaving callbacks so the old anchor still
                // measures the full switch jump. Never delay the return.
                if let [Some(a), Some(b), Some(c)] = self.recovery {
                    let mut delays = [a, b, c];
                    delays.sort_unstable();
                    // Keep a trained estimate through ordinary jitter.
                    let changed = (delays[1] as f64 - self.lat_ns).abs() > AGREEMENT_NS as f64;
                    if (!self.learned || changed) && delays[2] - delays[0] <= AGREEMENT_NS {
                        self.lat_ns = delays[1] as f64;
                        self.learned = true;
                    }
                }
                self.good_run = 0;
            }
        }

        if ts_ok {
            self.bad_since = None;
        } else if !self.using_cb {
            let since = *self.bad_since.get_or_insert(now_ns);
            if cb_ok && now_ns - since >= SWITCH_NS {
                self.using_cb = true;
                self.good_run = 0;
                self.switches += 1;
            }
        }

        if self.using_cb {
            if !cb_ok {
                return None;
            }
            let mut anchor = self.cb.anchor(0)?;
            anchor.ns += self.lat_ns.round() as i64;
            let presented = anchor.song_frame(now_ns);
            return Some(Pick { anchor, presented, source: Source::Callback });
        }
        // A missed poll needn't defer shots if the running callback
        // independently corroborates the last presentation mapping.
        // Keep counting the outage above: never train, extend freshness
        // or postpone fallback on this evidence. A spike still holds input.
        if !ts_ok {
            let corroborated = ts.is_none()
                && !self.ts.suspect()
                && self.learned
                && cb_ok
                && advanced
                && ts_age.is_some_and(|age| (0..=crate::app::COAST_NS).contains(&age))
                && self.split_ns(now_ns).is_some_and(|d| d.unsigned_abs() <= AGREEMENT_NS as u64);
            if !corroborated {
                return None;
            }
        }
        if let Some(a) = ts_age {
            self.max_ts_age_ns = self.max_ts_age_ns.max(a);
        }
        let anchor = self.ts.anchor(0)?;
        Some(Pick { anchor, presented: anchor.song_frame(now_ns), source: Source::Timestamp })
    }

    /// The stream buffer grew by `frames` (xrun tuning; negative = shrank):
    /// rendered frames now wait about that much longer before presentation. Moves the
    /// callback clock's latency at once; learning refines it while
    /// timestamps are good.
    pub fn buffer_changed(&mut self, frames: i32) {
        if frames != 0 {
            self.recovery.fill(None);
            self.lat_ns = (self.lat_ns + f64::from(frames) * 1e9 / f64::from(self.rate)).clamp(0.0, LAT_MAX_NS);
        }
    }

    // The filters slew slowly. Their agreement alone could hide a
    // scheduling spike or a step still in flight. Require raw support.
    fn recovery_delay(&self, t: Stamp, c: Stamp) -> Option<i64> {
        let delay = self.delay_ns()?;
        let raw = t.ns.checked_sub(c.ns)?.checked_add(self.frames_ns(c.frame.checked_sub(t.frame)?))?;
        (delay.abs_diff(raw) <= AGREEMENT_NS as u64).then_some(delay)
    }

    /// Track presentation time minus render time for the same frame.
    fn delay_ns(&self) -> Option<i64> {
        let t = self.ts.anchor(0)?;
        let c = self.cb.anchor(0)?;
        let f = t.frame.max(c.frame);
        let lat = t.ns_for_song_frame(f).checked_sub(c.ns_for_song_frame(f))?;
        (0..=LAT_MAX_NS as i64).contains(&lat).then_some(lat)
    }

    fn learn(&mut self) {
        let Some(lat) = self.delay_ns() else { return };
        let lat = lat as f64;
        if self.learned {
            self.lat_ns += (lat - self.lat_ns) * LAT_GAIN;
        } else {
            self.lat_ns = lat;
            self.learned = true;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn buffer_changes_move_the_callback_latency() {
        let mut a = AnchorSource::new(1, 48_000, 96, 192);
        assert!((a.latency_ns() - 4_000_000.0).abs() < 1.0);
        a.buffer_changed(96);
        assert!((a.latency_ns() - 6_000_000.0).abs() < 1.0);
        // Given back after a clean stretch (`BufferTuner::relax`).
        a.buffer_changed(-96);
        assert!((a.latency_ns() - 4_000_000.0).abs() < 1.0);
    }

    use super::*;

    const RATE: u32 = 48_000;
    const BURST: i64 = 96; // 2 ms
    const LAT_NS: i64 = 23_000_000; // render -> speaker on the test device

    #[test]
    fn an_impossible_first_stamp_does_not_advance_or_poison_the_song_clock() {
        let good = Stamp { frame: 4800, ns: 86_400_000_000_000 };
        for bad in [
            Stamp { frame: i64::MAX, ..good },
            Stamp { frame: 48_000, ..good },
            Stamp { ns: i64::MAX, ..good },
            Stamp { ns: i64::MIN, ..good },
            Stamp { ns: good.ns - MIN_AGE_NS - 1, ..good },
        ] {
            let mut src = AnchorSource::new(1, RATE, 96, 192);
            let ts = src.device_stamp(good.ns, bad, good.frame);
            assert_eq!(src.update(good.ns, ts, None), None);
            assert_eq!(src.ts.sample_frame(), None);
            let ts = src.device_stamp(good.ns, good, good.frame);
            let pick = src.update(good.ns, ts, None).unwrap();
            assert_eq!(pick.presented, good.frame);
            assert_eq!(src.device_stamp(good.ns - 150_000_000, good, good.frame), Some(good));
        }
    }

    #[test]
    fn a_repeat_keeps_time_but_a_spike_waits_for_correction() {
        let mut src = AnchorSource::new(1, RATE, 96, 192);
        let first = Stamp { frame: 4800, ns: 1_000_000_000 };
        src.update(first.ns, Some(first), None).unwrap();
        let repeat = src.update(first.ns + 20_000_000, Some(first), None).unwrap();
        assert_eq!(repeat.presented, 5760);
        let bad = Stamp { frame: 5280, ns: first.ns + 50_000_000 };
        assert_eq!(src.update(bad.ns, Some(bad), None), None);
        assert_eq!(src.update(bad.ns + 10_000_000, Some(bad), None), None);
        let corrected = Stamp { ns: first.ns + 10_000_000, ..bad };
        let pick = src.update(bad.ns + 20_000_000, Some(corrected), None).unwrap();
        assert_eq!(pick.presented, 8160);
        assert_eq!(pick.anchor.song_frame(bad.ns), 7200);
        assert_eq!(src.switches, 0);
    }

    #[test]
    fn small_presentation_shift_corrects_shots_without_stalling_play() {
        let mut src = AnchorSource::new(1, RATE, 96, 192);
        for i in 0..=6 {
            let now = 1_000_000_000 + i * 10_000_000;
            let ts = Stamp { frame: 4800 + i * 480, ns: now - if i == 0 { 5_000_000 } else { 0 } };
            let pick = src.update(now, Some(ts), Some(ts)).unwrap();
            assert_eq!(pick.source, Source::Timestamp);
            if i == 6 {
                assert_eq!(pick.presented, ts.frame);
                assert_eq!(pick.anchor.song_frame(now - 5_000_000), ts.frame - 240);
            }
        }
        assert_eq!(src.cb.resets, 1);
    }

    #[test]
    fn a_confirmed_step_remaps_the_first_held_shot() {
        for step in [10_000_000, -10_000_000, 40_000_000] {
            let mut src = AnchorSource::new(1, RATE, 96, 192);
            let first = Stamp { frame: 4800, ns: 1_000_000_000 };
            src.update(first.ns, Some(first), None).unwrap();
            let shot = first.ns + 20_000_000 + step;
            for i in 1..=4 {
                let ts = Stamp { frame: first.frame + i * 960, ns: first.ns + i * 20_000_000 + step };
                let pick = src.update(ts.ns, Some(ts), None);
                if i < 4 {
                    assert_eq!(pick, None, "step {step} poll {i}");
                } else {
                    let p = pick.unwrap();
                    assert_eq!(p.anchor.song_frame(shot), first.frame + 960);
                    assert_eq!(p.presented, ts.frame);
                }
            }
        }
    }

    /// A stream whose callback renders `BURST` frames every 2 ms from t0
    /// and whose frame F reaches the speaker at t0 + F/RATE + `LAT_NS`.
    struct Sim {
        t0: i64,
        t: i64,
        src: AnchorSource,
    }

    impl Sim {
        fn new(burst: i32) -> Sim {
            Sim { t0: 1_000_000_000, t: 1_100_000_000, src: AnchorSource::new(7, RATE, burst, 2 * burst) }
        }
        fn ns_per(frames: i64) -> i64 {
            frames * 1_000_000_000 / i64::from(RATE)
        }
        fn frames_in(ns: i64) -> i64 {
            (ns as i128 * i128::from(RATE) / 1_000_000_000) as i64
        }
        /// Advance one 90 Hz frame; returns the newest callback stamp.
        fn run(&mut self) -> Stamp {
            self.t += 11_111_111;
            let k = Sim::frames_in(self.t - self.t0) / BURST;
            Stamp { frame: k * BURST, ns: self.t0 + Sim::ns_per(k * BURST) }
        }
        /// The true timestamp now: newest burst boundary already presented.
        fn true_ts(&self) -> Stamp {
            let p = Sim::frames_in(self.t - self.t0 - LAT_NS) / BURST * BURST;
            Stamp { frame: p, ns: self.t0 + Sim::ns_per(p) + LAT_NS }
        }
        /// Exact song frame (origin 0) presented at `ns`.
        fn truth_at(&self, ns: i64) -> i64 {
            Sim::frames_in(ns - self.t0 - LAT_NS)
        }
    }

    fn song_frame(p: &Pick, ns: i64) -> i64 {
        p.anchor.song_frame(ns)
    }

    #[test]
    fn a_regression_cannot_rebase_a_shot_or_count_towards_recovery() {
        let mut sim = Sim::new(96);
        for i in 0..40 {
            let cb = sim.run();
            let mut ts = sim.true_ts();
            if i == 8 || i == 35 {
                // A current time paired with a position 40 ms behind.
                ts.frame -= 1920;
            }
            let pick = sim.src.update(sim.t, (!(10..33).contains(&i)).then_some(ts), Some(cb));
            if i == 9 {
                let shot = sim.t - 11_111_111;
                assert_eq!(pick.unwrap().anchor.song_frame(shot), sim.truth_at(shot));
            }
            if i >= 33 {
                assert_eq!(pick.unwrap().source, if i < 38 { Source::Callback } else { Source::Timestamp });
            }
        }
        assert_eq!(sim.src.ts.resets, 1);
    }

    #[test]
    fn missing_polls_keep_shots_on_time_only_while_clocks_agree() {
        let mut sim = Sim::new(96);
        for _ in 0..10 {
            let cb = sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
        }
        let mut split = sim.src;
        split.buffer_changed(192);
        let mut spike = sim.src;
        let mut stopped = sim.src;
        let latency = sim.src.latency_ns();
        for i in 1..=15 {
            let cb = sim.run();
            let pick = sim.src.update(sim.t, None, Some(cb));
            match i {
                1..=4 => {
                    let p = pick.unwrap();
                    let shot = sim.t - 5_000_000;
                    assert_eq!(p.source, Source::Timestamp);
                    assert_eq!(song_frame(&p, shot), sim.truth_at(shot));
                }
                5..=14 => assert_eq!(pick, None),
                _ => assert_eq!(pick.unwrap().source, Source::Callback),
            }
            if i <= 4 {
                assert_eq!(split.update(sim.t, None, Some(cb)), None);
                let bad = (i == 1).then(|| Stamp { ns: sim.t - 40_000_000, ..sim.true_ts() });
                assert_eq!(spike.update(sim.t, bad, Some(cb)), None);
                let old = Stamp { frame: stopped.cb.sample_frame().unwrap(), ns: sim.t };
                assert_eq!(stopped.update(sim.t, None, Some(old)), None);
            }
        }
        assert_eq!(sim.src.latency_ns(), latency);
    }

    #[test]
    fn a_stuck_outlier_still_allows_callback_fallback_and_recovery() {
        let mut sim = Sim::new(BURST as i32);
        let cb = sim.run();
        sim.src.update(sim.t, Some(sim.true_ts()), Some(cb)).unwrap();
        let bad = Stamp { frame: cb.frame + 4800, ns: cb.ns };
        let start = sim.t;
        for _ in 0..20 {
            let cb = sim.run();
            let p = sim.src.update(sim.t, Some(bad), Some(cb));
            if sim.t - start < SWITCH_NS {
                assert_eq!(p, None);
            } else if let Some(p) = p {
                assert_eq!(p.source, Source::Callback);
                assert!((p.presented - sim.truth_at(sim.t)).abs() <= 1);
            }
        }
        assert_eq!(sim.src.ts.resets, 1);
        assert_eq!(sim.src.source(), Source::Callback);
        for k in 1..=RETURN_GOOD {
            let cb = sim.run();
            let p = sim.src.update(sim.t, Some(sim.true_ts()), Some(cb)).unwrap();
            assert_eq!(p.source, if k < RETURN_GOOD { Source::Callback } else { Source::Timestamp });
        }
    }

    /// Timestamps up to 10 ms late lose the anchor on some frames. Every
    /// such gap must be short enough for the app to draw through it.
    #[test]
    fn late_timestamps_leave_only_gaps_the_picture_coasts_over() {
        let mut sim = Sim::new(BURST as i32);
        let (mut seed, mut gap, mut longest, mut missing) = (1u32, 0, 0, 0);
        for _ in 0..4000 {
            let cb = sim.run();
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let late = i64::from(seed >> 8) % 10_000_000;
            let ts = sim.true_ts();
            let got = sim.src.update(sim.t, Some(Stamp { ns: ts.ns + late, ..ts }), Some(cb));
            gap = if got.is_none() { gap + 1 } else { 0 };
            missing += u32::from(got.is_none());
            longest = longest.max(gap);
        }
        eprintln!("{missing} of 4000 frames without an anchor, at most {longest} in a row");
        assert!(missing > 0, "the case this is about");
        assert!(longest * 11_111_111 <= crate::app::COAST_NS, "{longest} frames in a row");
    }

    #[test]
    fn stamp_cell_round_trips() {
        let c = StampCell::default();
        assert_eq!(c.read(), None);
        c.write(Stamp { frame: 480, ns: 99 });
        assert_eq!(c.read(), Some(Stamp { frame: 480, ns: 99 }));
    }

    #[test]
    fn cutoff_is_100ms_or_four_bursts() {
        assert_eq!(AnchorSource::new(1, RATE, 96, 192).max_age_ns(), 100_000_000); // exclusive MMAP
        assert_eq!(AnchorSource::new(1, RATE, 960, 1920).max_age_ns(), 100_000_000); // shared 20 ms
        assert_eq!(AnchorSource::new(1, RATE, 1920, 3840).max_age_ns(), 160_000_000); // Bluetooth 40 ms
    }

    /// Good timestamps for 1 s, then they freeze (same positive frame and
    /// time forever): the callback clock takes over within SWITCH_NS plus
    /// the age cutoff, and the song clock moves by under 1 ms.
    #[test]
    fn frozen_timestamps_switch_to_the_callback_clock_without_a_jump() {
        let mut sim = Sim::new(BURST as i32);
        let mut last_good = None;
        for _ in 0..90 {
            let cb = sim.run();
            let ts = sim.true_ts();
            let p = sim.src.update(sim.t, Some(ts), Some(cb)).expect("good timestamps anchor");
            assert_eq!(p.source, Source::Timestamp);
            last_good = Some(p);
        }
        let learned = sim.src.latency_ns();
        assert!((learned - LAT_NS as f64).abs() < 1_000_000.0, "latency learned: {learned}");
        // Both clocks good: the split (the jump a switch would cause now) is measured.
        assert!(sim.src.max_split_ns < 1_000_000, "split {} ns", sim.src.max_split_ns);
        assert_eq!(sim.src.split_ns(sim.t).map(|d| d.abs() < 1_000_000), Some(true));
        assert_eq!(sim.src.last_jump_ns, None, "no switch yet");
        let frozen = sim.true_ts();
        let mut missing_ms = 0.0;
        let mut first_cb = None;
        for _ in 0..90 {
            let cb = sim.run();
            match sim.src.update(sim.t, Some(frozen), Some(cb)) {
                Some(p) if p.source == Source::Callback => {
                    first_cb.get_or_insert(p);
                }
                Some(_) => {}
                None => missing_ms += 1000.0 / 90.0,
            }
        }
        let p = first_cb.expect("callback clock took over");
        assert!(missing_ms <= (SWITCH_NS + MIN_AGE_NS) as f64 / 1e6 + 12.0, "gap {missing_ms} ms");
        assert!(missing_ms < 300.0, "shorter than the app's gap pause");
        let ns = sim.t;
        let jump = song_frame(&p, ns) - song_frame(&last_good.unwrap(), ns);
        assert!(jump.abs() < 48, "song clock moved {jump} frames on the switch");
        assert!((song_frame(&p, ns) - sim.truth_at(ns)).abs() < 96);
        assert!(p.presented > frozen.frame);
        assert_eq!(sim.src.switches, 1);
        // The switch's own jump (old anchor vs new at the same instant) is recorded.
        let j = sim.src.last_jump_ns.expect("switch jump recorded");
        assert!(j.abs() < 1_000_000, "jump {j} ns");
        assert_eq!(sim.src.max_jump_ns, j.abs());
    }

    /// An unlearned callback latency (the buffer-size default, 4 ms here,
    /// against 23 ms on the device) while timestamps are missing at start:
    /// the latency stays frozen while the callback clock runs (no silent
    /// step), the split shows the 19 ms error once timestamps arrive, and
    /// the switch back reports it as the jump.
    #[test]
    fn split_and_jump_report_a_latency_error() {
        let mut sim = Sim::new(BURST as i32);
        for _ in 0..30 {
            let cb = sim.run();
            sim.src.update(sim.t, None, Some(cb));
        }
        assert_eq!(sim.src.source(), Source::Callback);
        let default = sim.src.latency_ns();
        let err = LAT_NS - Sim::ns_per(2 * BURST);
        let mut prev: Option<Pick> = None;
        for k in 0..5 {
            let cb = sim.run();
            let p = sim.src.update(sim.t, Some(sim.true_ts()), Some(cb)).unwrap();
            if p.source == Source::Callback {
                assert_eq!(sim.src.latency_ns(), default, "frozen while on callbacks (frame {k})");
                let d = sim.src.split_ns(sim.t).unwrap();
                assert!((d - err).abs() < 2_500_000, "split {d} ns, latency error {err} ns");
                if let Some(q) = prev {
                    // No step inside the callback source: the clock advances one frame's time.
                    let step = song_frame(&p, sim.t) - song_frame(&q, sim.t);
                    assert!(step.abs() < 2, "callback clock stepped {step} frames");
                }
            }
            prev = Some(p);
        }
        assert_eq!(sim.src.source(), Source::Timestamp);
        let j = sim.src.last_jump_ns.expect("return switch");
        assert!((j + err).abs() < 2_500_000, "jump {j} ns, expected about -{err}");
        assert_eq!(sim.src.max_jump_ns, j.abs());
        // Learning resumes on timestamps.
        for _ in 0..3 {
            let cb = sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
        }
        assert!((sim.src.latency_ns() - LAT_NS as f64).abs() < 2_500_000.0);
    }

    /// Timestamps that never arrive (position stays 0 or the query fails)
    /// on start: the callback clock anchors within SWITCH_NS, using the
    /// buffer size as the latency.
    #[test]
    fn missing_timestamps_on_start_fall_back_to_callbacks() {
        for ts in [None, Some(Stamp { frame: 0, ns: 5 })] {
            let mut sim = Sim::new(BURST as i32);
            let mut frames = 0;
            let p = loop {
                frames += 1;
                assert!(frames < 30, "no anchor");
                let cb = sim.run();
                if let Some(p) = sim.src.update(sim.t, ts, Some(cb)) {
                    break p;
                }
            };
            assert_eq!(p.source, Source::Callback);
            assert!((frames - 1) as f64 * 1000.0 / 90.0 <= SWITCH_NS as f64 / 1e6 + 12.0, "{frames} frames");
            assert_eq!(sim.src.latency_ns().round() as i64, Sim::ns_per(2 * BURST));
        }
    }

    #[test]
    fn repeated_callback_cannot_erode_buffer_growth() {
        let mut sim = Sim::new(BURST as i32);
        let cb = sim.run();
        sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
        sim.src.buffer_changed(192);
        let grown = sim.src.latency_ns();
        // Two more presentation samples from the already queued 23 ms.
        // Neither contains information about the newly enlarged buffer.
        for _ in 0..2 {
            sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
        }
        assert_eq!(sim.src.latency_ns(), grown);
        let next = sim.run();
        sim.src.update(sim.t, Some(sim.true_ts()), Some(next));
        assert!(sim.src.latency_ns() < grown, "resume smoothing on fresh pairs");
    }

    #[test]
    fn a_confirmed_shift_calibrates_the_next_dropout() {
        for step in [-6_000_000, 6_000_000] {
            let mut sim = Sim::new(96);
            for _ in 0..10 {
                let cb = sim.run();
                sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
            }
            let mut shot = 0;
            let mut interrupted = sim.src;
            for i in 1..=6 {
                let cb = sim.run();
                let mut ts = sim.true_ts();
                // Move the presented position by 288 frames. Timestamp noise
                // alternates across the cutoff for the four confirming polls.
                ts.frame -= step * i64::from(RATE) / 1_000_000_000;
                if i <= 4 {
                    ts.ns += step.signum() * if i % 2 == 1 { 100_000 } else { -100_000 };
                }
                if i == 1 {
                    shot = sim.t;
                }
                let pick = sim.src.update(sim.t, Some(ts), Some(cb));
                // An unpaired middle stamp must leave ordinary smoothing in charge.
                interrupted.update(sim.t, Some(ts), (i != 5).then_some(cb));
                if i < 4 {
                    assert_eq!(pick, None);
                } else {
                    assert_eq!(song_frame(&pick.unwrap(), shot), sim.truth_at(shot - step));
                }
            }
            assert_eq!(sim.src.switches, 0);
            assert!((interrupted.latency_ns() - LAT_NS as f64).abs() < 1_000_000.0);
            for i in 1..=15 {
                let cb = sim.run();
                let pick = sim.src.update(sim.t, None, Some(cb));
                if i == 1 || i == 15 {
                    let p = pick.expect("coast immediately and switch on deadline");
                    assert_eq!(p.source, if i == 1 { Source::Timestamp } else { Source::Callback });
                    assert_eq!(song_frame(&p, shot), sim.truth_at(shot - step));
                }
            }
            assert_eq!(sim.src.last_jump_ns, Some(0));
        }
    }

    #[test]
    fn one_failed_poll_keeps_the_pairs_learned_after_a_shift() {
        let mut sim = Sim::new(96);
        for _ in 0..10 {
            let cb = sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
        }
        // Four polls confirm a 6 ms shift and pair the first; the fifth
        // fails; the next two complete the three pairs.
        for i in 1..=7 {
            let cb = sim.run();
            let mut ts = sim.true_ts();
            ts.frame -= 288;
            ts.ns += if i % 2 == 1 { 100_000 } else { -100_000 } * i64::from(i <= 4);
            sim.src.update(sim.t, (i != 5).then_some(ts), Some(cb));
        }
        assert!((sim.src.latency_ns() - (LAT_NS + 6_000_000) as f64).abs() < 300_000.0, "{}", sim.src.latency_ns());
        assert_eq!(sim.src.switches, 0);
    }

    #[test]
    fn brief_recovery_calibrates_the_next_dropout() {
        let mut sim = Sim::new(BURST as i32);
        for _ in 0..30 {
            let cb = sim.run();
            sim.src.update(sim.t, None, Some(cb));
        }
        // Exactly enough good stamps to return, no steady learning.
        for _ in 0..RETURN_GOOD {
            let cb = sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
        }
        assert_eq!(sim.src.source(), Source::Timestamp);
        let shot = sim.t + 5_000_000;
        let cb = sim.run();
        let first = sim.src.update(sim.t, None, Some(cb));
        for _ in 0..20 {
            let cb = sim.run();
            if let Some(p) = sim.src.update(sim.t, None, Some(cb)) {
                if p.source == Source::Callback {
                    let error = song_frame(&p, shot) - sim.truth_at(shot);
                    assert!(error.abs() <= 1, "held shot off by {error} frames");
                    assert_eq!(first.unwrap().source, Source::Timestamp);
                    return;
                }
            }
        }
        panic!("no fallback");
    }

    #[test]
    fn unreliable_pairs_do_not_recalibrate_or_delay_return() {
        for fault in ["repeat", "growth", "jitter"] {
            let mut sim = Sim::new(BURST as i32);
            for _ in 0..30 {
                let cb = sim.run();
                sim.src.update(sim.t, None, Some(cb));
            }
            let first = sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(first));
            let mut cb = sim.run();
            match fault {
                "repeat" => cb = first,
                "growth" => sim.src.buffer_changed(BURST as i32),
                _ => cb.ns -= 5_000_000,
            }
            let old = sim.src.latency_ns();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
            let cb = sim.run();
            sim.src.update(sim.t, Some(sim.true_ts()), Some(cb));
            assert_eq!(sim.src.source(), Source::Timestamp);
            assert_eq!(sim.src.latency_ns(), old, "{fault}");
        }
    }

    #[test]
    fn timestamps_return_after_three_fresh_samples() {
        let mut sim = Sim::new(BURST as i32);
        for _ in 0..30 {
            let cb = sim.run();
            sim.src.update(sim.t, None, Some(cb));
        }
        assert_eq!(sim.src.source(), Source::Callback);
        let mut sources = Vec::new();
        for _ in 0..5 {
            let cb = sim.run();
            let ts = sim.true_ts();
            sources.push(sim.src.update(sim.t, Some(ts), Some(cb)).unwrap().source);
        }
        assert_eq!(sources[..2], [Source::Callback, Source::Callback]);
        assert_eq!(sources[2..], [Source::Timestamp; 3]);
    }

    #[test]
    fn a_rejected_timestamp_breaks_the_return_streak() {
        let mut sim = Sim::new(BURST as i32);
        for _ in 0..30 {
            let cb = sim.run();
            sim.src.update(sim.t, None, Some(cb));
        }
        for i in 0..6 {
            let cb = sim.run();
            let mut ts = sim.true_ts();
            if i == 2 {
                ts.ns -= 40_000_000;
            }
            let pick = sim.src.update(sim.t, Some(ts), Some(cb)).unwrap();
            assert_eq!(pick.source, if i < 5 { Source::Callback } else { Source::Timestamp }, "poll {i}");
        }
    }

    #[test]
    fn callback_jump_holds_and_remaps_shots_even_at_handoff() {
        for warmup in [14, 30] {
            let mut sim = Sim::new(96);
            for _ in 0..warmup {
                let cb = sim.run();
                sim.src.update(sim.t, None, Some(cb));
            }
            let before = sim.src.source();
            let shot = sim.t + 20_000_000;
            // Render timeline stalls 30 ms. The confirming callback
            // itself runs another 8 ms late (384 frames at 48 kHz).
            sim.t += 30_000_000;
            sim.t0 += 30_000_000;
            for i in 1..=4 {
                let cb = sim.run();
                let stamp = if i == 4 { Stamp { frame: cb.frame - 384, ..cb } } else { cb };
                let pick = sim.src.update(sim.t, None, Some(stamp));
                if i < 4 {
                    assert_eq!(pick, None);
                    assert_eq!(sim.src.source(), before);
                    assert_eq!(sim.src.update(sim.t, None, Some(stamp)), None);
                } else {
                    let p = pick.unwrap();
                    assert_eq!(p.source, Source::Callback);
                    let expected = Sim::frames_in(shot - sim.t0) - 2 * BURST;
                    assert_eq!(p.anchor.song_frame(shot), expected);
                    assert_eq!(sim.src.switches, 1);
                }
            }
        }
    }

    /// Callbacks stopped too (dead stream): no anchor, so the app's
    /// start timeout / gap pause handles it.
    #[test]
    fn no_anchor_when_callbacks_stop() {
        let mut sim = Sim::new(BURST as i32);
        let mut cb = None;
        for _ in 0..10 {
            cb = Some(sim.run());
            sim.src.update(sim.t, Some(sim.true_ts()), cb);
        }
        let frozen = sim.true_ts();
        for _ in 0..60 {
            sim.t += 11_111_111;
            let p = sim.src.update(sim.t, Some(frozen), cb);
            if sim.t - cb.unwrap().ns > sim.src.max_age_ns() {
                assert_eq!(p, None);
            }
        }
    }

    /// The age cutoff: a Bluetooth-sized burst keeps 120 ms-old samples, an
    /// MMAP stream drops them.
    #[test]
    fn age_cutoff_per_route() {
        for (burst, kept) in [(96, false), (1920, true)] {
            let mut src = AnchorSource::new(1, RATE, burst, 2 * burst);
            let ts = Stamp { frame: 48_000, ns: 1_000_000_000 };
            assert!(src.update(1_000_000_000, Some(ts), None).is_some());
            let later = src.update(1_120_000_000, Some(ts), None);
            assert_eq!(later.is_some(), kept, "burst {burst}");
        }
    }
}

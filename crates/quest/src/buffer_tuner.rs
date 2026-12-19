//! AAudio buffer tuning after underruns (Oboe `LatencyTuner` style).
//!
//! The stream opens with a buffer of two bursts: the lowest latency AAudio
//! recommends. If the device cannot keep up at that size the xrun count rises
//! and, without tuning, every later underrun clicks for the whole session.
//! [`BufferTuner`] grows the buffer by one burst when new xruns appear, at
//! most once per [`COOLDOWN_NS`] (one stall usually produces a cluster of
//! xruns, which should cost one burst, not several) and never past
//! [`MAX_BURSTS`] bursts or the stream's capacity. Xruns in the first
//! [`SETTLE_NS`] after the stream opens (start-up) are ignored.
//!
//! A bigger buffer adds about one burst of output latency (1-4 ms on an
//! exclusive stream). Judgement and drawing follow the AAudio presentation
//! timestamps, so they stay aligned; only the callback-clock fallback needs
//! its latency estimate moved (`AnchorSource::buffer_changed`).
//!
//! One stall must not cost the whole session, so [`BufferTuner::relax`] gives
//! a burst back where new music starts, once the stream has run clean for
//! [`CLEAN_NS`]. If the smaller buffer underruns, the device needs the bigger
//! one, and it stays.
//!
//! Device-free and copyable, so it is unit tested on Linux; the AAudio side
//! is in `audio_out`.

/// Ignore xruns this long after the first check (stream start-up).
pub const SETTLE_NS: i64 = 500_000_000;
/// Minimum time between two grows.
pub const COOLDOWN_NS: i64 = 500_000_000;
/// Largest buffer the tuner asks for, in bursts.
pub const MAX_BURSTS: i32 = 4;
/// Smallest buffer, as the stream opens.
pub const MIN_BURSTS: i32 = 2;
/// Running time without an xrun before a burst is given back.
pub const CLEAN_NS: i64 = 180_000_000_000;
/// Longest step between two checks that counts as running: the stream stops
/// while the headset is off, and a stopped stream cannot underrun.
pub const MAX_STEP_NS: i64 = 100_000_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct BufferTuner {
    /// First check (stream running), ns.
    start_ns: Option<i64>,
    /// Xrun count already accounted for.
    seen: i32,
    last_grow_ns: Option<i64>,
    last_check_ns: Option<i64>,
    /// Running time since the latest xrun or the last burst given back.
    clean_ns: i64,
    /// A burst was given back.
    relaxed: bool,
    /// It was needed after all: give none back again.
    keep: bool,
    /// Grows since the stream opened.
    pub grows: u32,
}

impl BufferTuner {
    /// Called once per frame with the stream's xrun count, buffer size,
    /// burst and capacity (frames). Returns the new buffer size to request,
    /// if the buffer should grow now.
    pub fn check(&mut self, now_ns: i64, xruns: i32, buffer: i32, burst: i32, capacity: i32) -> Option<i32> {
        let start = *self.start_ns.get_or_insert(now_ns);
        let step = self.last_check_ns.replace(now_ns).map_or(0, |t| now_ns - t);
        if (0..=MAX_STEP_NS).contains(&step) {
            self.clean_ns += step;
        }
        if now_ns - start < SETTLE_NS {
            self.seen = xruns;
            return None;
        }
        if xruns <= self.seen {
            // Counters only rise, and each stream gets its own tuner.
            self.seen = xruns;
            return None;
        }
        self.clean_ns = 0;
        self.keep |= self.relaxed;
        if self.last_grow_ns.is_some_and(|t| now_ns - t < COOLDOWN_NS) {
            // The same cluster: absorb it without another burst.
            self.seen = xruns;
            return None;
        }
        self.seen = xruns;
        if burst <= 0 {
            return None;
        }
        let limit = (MAX_BURSTS * burst).min(if capacity > 0 { capacity } else { i32::MAX });
        let want = (buffer + burst).min(limit);
        if want <= buffer {
            return None;
        }
        self.last_grow_ns = Some(now_ns);
        self.grows += 1;
        Some(want)
    }

    /// New music starts: the buffer size to go back to, if the stream has
    /// earned it. An xrun [`BufferTuner::check`] has not met yet refuses it.
    pub fn relax(&mut self, xruns: i32, buffer: i32, burst: i32) -> Option<i32> {
        let want = (buffer - burst).max(MIN_BURSTS * burst);
        let clean = self.last_grow_ns.is_some() && xruns <= self.seen && self.clean_ns >= CLEAN_NS;
        if self.keep || !clean || burst <= 0 || want >= buffer {
            return None;
        }
        // The next burst has to be earned again.
        self.clean_ns = 0;
        self.relaxed = true;
        Some(want)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = 1_000_000;

    #[test]
    fn startup_xruns_are_ignored() {
        let mut t = BufferTuner::default();
        assert_eq!(t.check(0, 0, 192, 96, 3072), None);
        assert_eq!(t.check(100 * MS, 3, 192, 96, 3072), None);
        assert_eq!(t.check(499 * MS, 5, 192, 96, 3072), None);
        // No new xruns after settling: nothing to do.
        assert_eq!(t.check(600 * MS, 5, 192, 96, 3072), None);
        assert_eq!(t.grows, 0);
    }

    #[test]
    fn grows_one_burst_per_cluster_up_to_four_bursts() {
        let mut t = BufferTuner::default();
        t.check(0, 0, 192, 96, 3072);
        // A cluster of three xruns over 3 frames costs one burst.
        assert_eq!(t.check(1_000 * MS, 1, 192, 96, 3072), Some(288));
        assert_eq!(t.check(1_011 * MS, 2, 288, 96, 3072), None);
        assert_eq!(t.check(1_022 * MS, 3, 288, 96, 3072), None);
        // A later stall grows again.
        assert_eq!(t.check(2_000 * MS, 4, 288, 96, 3072), Some(384));
        // At four bursts it stops.
        assert_eq!(t.check(3_000 * MS, 5, 384, 96, 3072), None);
        assert_eq!(t.grows, 2);
    }

    #[test]
    fn respects_capacity_and_bad_bursts() {
        let mut t = BufferTuner::default();
        t.check(0, 0, 192, 96, 240);
        assert_eq!(t.check(1_000 * MS, 1, 192, 96, 240), Some(240));
        assert_eq!(t.check(2_000 * MS, 2, 240, 96, 240), None);
        let mut t = BufferTuner::default();
        t.check(0, 0, 0, 0, 0);
        assert_eq!(t.check(1_000 * MS, 1, 0, 0, 0), None);
        // Unknown capacity (0) does not cap below the burst limit.
        let mut t = BufferTuner::default();
        t.check(0, 0, 192, 96, 0);
        assert_eq!(t.check(1_000 * MS, 1, 192, 96, 0), Some(288));
    }

    /// Runs the stream for `ns` without an xrun, checked every 10 ms.
    fn run(t: &mut BufferTuner, now: &mut i64, ns: i64, xruns: i32, buffer: i32) {
        let end = *now + ns;
        while *now < end {
            *now += 10 * MS;
            assert_eq!(t.check(*now, xruns, buffer, 96, 3072), None);
        }
    }

    #[test]
    fn a_clean_stretch_earns_a_burst_back_until_it_is_missed() {
        let (mut t, mut now) = (BufferTuner::default(), 0);
        run(&mut t, &mut now, CLEAN_NS + 1_000 * MS, 0, 192);
        assert_eq!(t.relax(0, 192, 96), None, "never grew");
        assert_eq!(t.check(now + 10 * MS, 1, 192, 96, 3072), Some(288));
        assert_eq!(t.check(now + 1_000 * MS, 2, 288, 96, 3072), Some(384));
        now += 1_000 * MS;
        run(&mut t, &mut now, CLEAN_NS - 20 * MS, 2, 384);
        assert_eq!(t.relax(2, 384, 96), None, "too soon");
        run(&mut t, &mut now, 20 * MS, 2, 384);
        assert_eq!(t.relax(2, 384, 96), Some(288));
        assert_eq!(t.relax(2, 288, 96), None, "one at a time");
        run(&mut t, &mut now, CLEAN_NS, 2, 288);
        assert_eq!(t.relax(2, 288, 96), Some(192));
        run(&mut t, &mut now, CLEAN_NS, 2, 192);
        assert_eq!(t.relax(2, 192, 96), None, "as small as it opened");
        // The smaller buffer underruns: grow, and stay there.
        assert_eq!(t.check(now + 10 * MS, 3, 192, 96, 3072), Some(288));
        now += 10 * MS;
        run(&mut t, &mut now, 2 * CLEAN_NS, 3, 288);
        assert_eq!(t.relax(3, 288, 96), None);
    }

    #[test]
    fn only_running_time_counts_and_a_new_xrun_is_seen_first() {
        let (mut t, mut now) = (BufferTuner::default(), 0);
        run(&mut t, &mut now, 1_000 * MS, 0, 192);
        assert_eq!(t.check(now + 10 * MS, 1, 192, 96, 3072), Some(288));
        // The headset lies on a table for far longer than it takes.
        now += 10 * CLEAN_NS;
        run(&mut t, &mut now, 1_000 * MS, 1, 288);
        assert_eq!(t.relax(1, 288, 96), None, "a stopped stream proves nothing");
        run(&mut t, &mut now, CLEAN_NS, 1, 288);
        assert_eq!(t.relax(2, 288, 96), None, "it has just underrun");
        assert_eq!(t.check(now + 10 * MS, 2, 288, 96, 3072), Some(384));
    }

    #[test]
    fn a_counter_reset_is_not_an_xrun() {
        let mut t = BufferTuner::default();
        t.check(0, 7, 192, 96, 3072);
        t.check(SETTLE_NS, 7, 192, 96, 3072);
        assert_eq!(t.check(SETTLE_NS + 10 * MS, 0, 192, 96, 3072), None);
        assert_eq!(t.check(SETTLE_NS + 20 * MS, 1, 192, 96, 3072), Some(288));
    }
}

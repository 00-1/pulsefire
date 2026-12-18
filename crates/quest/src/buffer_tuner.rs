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
//! its latency estimate moved (`AnchorSource::buffer_grew`). The buffer is
//! never shrunk: a session that underran once is likely to again.
//!
//! Device-free and copyable, so it is unit tested on Linux; the AAudio side
//! is in `audio_out`.

/// Ignore xruns this long after the first check (stream start-up).
pub const SETTLE_NS: i64 = 500_000_000;
/// Minimum time between two grows.
pub const COOLDOWN_NS: i64 = 500_000_000;
/// Largest buffer the tuner asks for, in bursts.
pub const MAX_BURSTS: i32 = 4;

#[derive(Clone, Copy, Debug, Default)]
pub struct BufferTuner {
    /// First check (stream running), ns.
    start_ns: Option<i64>,
    /// Xrun count already accounted for.
    seen: i32,
    last_grow_ns: Option<i64>,
    /// Grows since the stream opened.
    pub grows: u32,
}

impl BufferTuner {
    /// Called once per frame with the stream's xrun count, buffer size,
    /// burst and capacity (frames). Returns the new buffer size to request,
    /// if the buffer should grow now.
    pub fn check(&mut self, now_ns: i64, xruns: i32, buffer: i32, burst: i32, capacity: i32) -> Option<i32> {
        let start = *self.start_ns.get_or_insert(now_ns);
        if now_ns - start < SETTLE_NS {
            self.seen = xruns;
            return None;
        }
        if xruns <= self.seen {
            // Counters only rise; a lower value means a new stream.
            self.seen = xruns;
            return None;
        }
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

    #[test]
    fn a_counter_reset_is_not_an_xrun() {
        let mut t = BufferTuner::default();
        t.check(0, 7, 192, 96, 3072);
        t.check(SETTLE_NS, 7, 192, 96, 3072);
        assert_eq!(t.check(SETTLE_NS + 10 * MS, 0, 192, 96, 3072), None);
        assert_eq!(t.check(SETTLE_NS + 20 * MS, 1, 192, 96, 3072), Some(288));
    }
}

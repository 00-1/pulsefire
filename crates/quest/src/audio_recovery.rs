//! One budget across open errors, disconnects and unanchored starts.
//! Poll on the XR thread so backoff never holds up shutdown.
use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Recovery {
    attempts: u8,
    next: Option<Instant>,
    healthy: Option<Instant>,
}

impl Recovery {
    const LIMIT: u8 = 2;

    pub fn waiting(&self) -> bool {
        self.next.is_some()
    }

    pub fn due(&self, now: Instant) -> bool {
        self.next.is_some_and(|t| now >= t)
    }

    /// A deliberate RETRY or waking a closed stream gets a fresh open.
    /// On exhaustion still run the worker to close the broken stream.
    pub fn begin(&mut self, fresh: bool) -> bool {
        self.next = None;
        self.healthy = None;
        if fresh {
            self.attempts = 0;
        } else if self.attempts == Self::LIMIT {
            return false;
        } else {
            self.attempts += 1;
        }
        true
    }

    /// Give Android time to finish switching devices before trying again.
    pub fn failed(&mut self, now: Instant) -> bool {
        if self.attempts == Self::LIMIT {
            return false;
        }
        let ms = if self.attempts == 0 { 100 } else { 300 };
        self.next = Some(now + Duration::from_millis(ms));
        true
    }

    /// A single good timestamp from a flapping device proves little.
    pub fn observe(&mut self, now: Instant, anchored: bool) {
        if !anchored {
            self.healthy = None;
        } else if self.attempts > 0
            && now.duration_since(*self.healthy.get_or_insert(now)) >= Duration::from_secs(1)
        {
            self.attempts = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_wake_backs_off_and_stops_until_manual_retry() {
        let mut r = Recovery::default();
        let mut t = Instant::now();
        assert!(r.begin(true));
        for ms in [100, 300] {
            assert!(r.failed(t));
            assert!(r.waiting());
            t += Duration::from_millis(ms);
            assert!(!r.due(t - Duration::from_nanos(1)));
            assert!(r.due(t));
            assert!(r.begin(false));
            assert!(!r.waiting());
        }
        assert!(!r.failed(t));
        assert!(!r.waiting());
        assert!(r.begin(true));
        assert!(r.failed(t));
    }

    #[test]
    fn disconnect_and_open_failure_share_budget_until_stable() {
        let t = Instant::now();
        for stable in [false, true] {
            let mut r = Recovery::default();
            assert!(r.begin(false));
            assert!(r.failed(t));
            assert!(r.begin(false));
            r.observe(t, true);
            r.observe(t + Duration::from_millis(500), stable);
            r.observe(t + Duration::from_secs(1), true);
            assert_eq!(r.begin(false), stable);
        }
    }
}

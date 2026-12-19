//! One budget across open errors, disconnects and unanchored starts.
//! Poll on the XR thread so backoff never holds up shutdown.
pub(crate) mod worker;

use crate::anchor_source::Pick;
use crate::transport::Transport;
use pulsefire_core::clock::Anchor;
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

    /// Output health depends on the device clock. Judgement additionally
    /// needs the request actually reaching the speaker. Its origin can be
    /// absent before the first request or displaced by rapid preview changes.
    pub fn song_clock(&mut self, now: Instant, pick: Option<Pick>, transport: &Transport) -> Option<(Anchor, u32)> {
        self.observe(now, pick.is_some());
        let pick = pick?;
        let o = transport.origin_at(pick.presented)?;
        Some((Anchor { origin: o.origin, ..pick.anchor }, o.gen))
    }

    /// A single good timestamp from a flapping device proves little.
    fn observe(&mut self, now: Instant, anchored: bool) {
        if !anchored {
            self.healthy = None;
        } else if self.attempts > 0
            && now.duration_since(*self.healthy.get_or_insert(now)) >= Duration::from_secs(1)
        {
            self.attempts = 0;
        }
    }
}

/// How long one reopen may keep the buttons waiting. AAudio can block while a
/// route changes: after `LIMIT` the game goes on without sound, and a stream
/// that still turns up is taken then.
#[derive(Default)]
pub(crate) struct Patience {
    since: Option<Instant>,
    over: bool,
}

impl Patience {
    const LIMIT: Duration = Duration::from_secs(3);

    pub fn started(&mut self, now: Instant) {
        *self = Patience { since: Some(now), over: false };
    }

    pub fn finished(&mut self) {
        *self = Patience::default();
    }

    /// True once, when the wait is over.
    pub fn ran_out(&mut self, now: Instant) -> bool {
        let over = self.since.is_some_and(|t| now.duration_since(t) >= Self::LIMIT);
        over && !std::mem::replace(&mut self.over, true)
    }

    pub fn holds_input(&self) -> bool {
        self.since.is_some() && !self.over
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hung_reopen_gives_the_buttons_back_once() {
        let t = Instant::now();
        let mut p = Patience::default();
        assert!(!p.ran_out(t + Duration::from_secs(60)) && !p.holds_input(), "idle");
        p.started(t);
        assert!(p.holds_input() && !p.ran_out(t + Duration::from_millis(2_900)));
        let late = t + Duration::from_secs(3);
        assert!(p.ran_out(late) && !p.ran_out(late), "said once");
        assert!(!p.holds_input());
        p.started(late);
        assert!(p.holds_input(), "a retry starts afresh");
        p.finished();
        assert!(!p.holds_input());
    }

    #[test]
    fn a_silent_stream_regains_its_budget_without_inventing_song_time() {
        use crate::anchor_source::{AnchorSource, Stamp};
        use crate::transport::{Deck, Request};
        use pulsefire_audio::{Mixer, SfxQueue};
        use std::sync::Arc;

        let mut r = Recovery::default();
        assert!(r.begin(false) && r.begin(false));
        let mut source = AnchorSource::new(3, 48_000, 96, 192);
        let transport = Arc::new(Transport::default());
        let mut deck = Deck::new(Mixer::new(48_000, Arc::new(SfxQueue::new())), transport.clone());
        let t = Instant::now();
        for i in 1..=101 {
            deck.render(&mut [0.0; 960]);
            let stamp = Stamp { frame: deck.mixer.stream_frame(), ns: i * 10_000_000 };
            let pick = source.update(stamp.ns, Some(stamp), None);
            assert_eq!(r.song_clock(t + Duration::from_nanos(stamp.ns as u64), pick, &transport), None);
        }
        assert_eq!(r.attempts, 0);
        let begin = deck.mixer.stream_frame();
        let gen = transport.post(Request { start: -1_200, ..Default::default() });
        deck.render(&mut [0.0; 960]);
        let ns = 1_020_000_000;
        let pick = source.update(ns, Some(Stamp { frame: deck.mixer.stream_frame(), ns }), None);
        let (a, seen) = r.song_clock(t + Duration::from_millis(1020), pick, &transport).unwrap();
        assert_eq!((a.epoch, a.origin, seen), (3, begin + 1_200, gen));
        assert!(r.begin(false) && r.begin(false) && !r.begin(false));
    }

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

    #[test]
    fn rapid_preview_changes_still_restore_the_retry_budget() {
        use crate::anchor_source::{AnchorSource, Stamp};
        use crate::transport::{Deck, Request};
        use pulsefire_audio::{Mixer, SfxQueue};
        use std::sync::Arc;

        let mut r = Recovery::default();
        assert!(r.begin(false) && r.begin(false));
        let mut source = AnchorSource::new(3, 48_000, 96, 192);
        let transport = Arc::new(Transport::default());
        let mut deck = Deck::new(Mixer::new(48_000, Arc::new(SfxQueue::new())), transport.clone());
        let t = Instant::now();
        let mut previews = Vec::new();
        let mut last_heard = None;
        // A selection every 80 ms for 1.2 s with 200 ms queued. The
        // audible preview can fall out of the origin log until we stop.
        for tick in 0..140 {
            if tick < 120 && tick % 8 == 0 {
                let gen = transport.post(Request { playing: true, loop_end: Some(48_000), ..Default::default() });
                previews.push((deck.mixer.stream_frame(), gen));
            }
            deck.render(&mut [0.0; 960]);
            if tick < 20 {
                continue;
            }
            let stamp = Stamp { frame: deck.mixer.stream_frame() - 9_600, ns: (tick + 1) * 10_000_000 };
            let pick = source.update(stamp.ns, Some(stamp), None).unwrap();
            let clock = r.song_clock(t + Duration::from_nanos(stamp.ns as u64), Some(pick), &transport);
            last_heard = clock.map(|(_, gen)| gen);
            if let Some(heard) = last_heard {
                let (_, expected) = previews.iter().rev().find(|(start, _)| *start <= pick.presented).unwrap();
                assert_eq!(heard, *expected);
            }
            if tick == 120 {
                assert_eq!(r.attempts, 0);
            }
        }
        assert_eq!(last_heard, Some(previews.last().unwrap().1));
    }
}

//! Map AAudio presentation frames to the loop actually reaching the speakers.

use std::sync::atomic::{AtomicI64, Ordering};

pub(crate) struct LoopClock {
    // The count-in is identical on every pass. Each slot therefore needs only
    // one atomic value: the stream frame of the first count-in sample.
    count_in_frames: i64,
    starts: [AtomicI64; 2],
}

impl LoopClock {
    pub(crate) fn new(count_in_frames: i64) -> Self {
        Self {
            count_in_frames,
            starts: [AtomicI64::new(0), AtomicI64::new(-1)],
        }
    }

    // Single writer (audio callback). The device queue is much shorter than
    // one song, so at most one loop transition can be queued ahead.
    pub(crate) fn begin_loop(&self, frame: i64) {
        let [a, b] = &self.starts;
        let older = if a.load(Ordering::Relaxed) < b.load(Ordering::Relaxed) { a } else { b };
        older.store(frame, Ordering::Release);
    }

    // An obsolete timestamp older than both retained starts has no mapping.
    pub(crate) fn origin_at(&self, presented: i64) -> Option<i64> {
        self.starts
            .iter()
            .map(|slot| slot.load(Ordering::Acquire))
            .filter(|&start| start >= 0 && start <= presented)
            .max()
            .map(|start| start + self.count_in_frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_timestamp_keeps_origin_across_callback_seek() {
        let clock = LoopClock::new(96_000);
        let presented = 999_800;
        let before = clock.origin_at(presented);
        assert_eq!(before, Some(96_000));
        clock.begin_loop(1_000_000);
        assert_eq!(clock.origin_at(presented), before);
        assert_eq!(clock.origin_at(999_999), before);
    }

    #[test]
    fn count_in_starts_at_seek_and_ends_at_song_zero() {
        let clock = LoopClock::new(100);
        for start in [0, 500, 1012, 1512] {
            if start != 0 {
                clock.begin_loop(start);
            }
            for offset in [0, 1, 99, 100, 101] {
                let frame = start + offset;
                assert_eq!(frame - clock.origin_at(frame).unwrap(), offset - 100);
            }
        }
        assert_eq!(clock.origin_at(1511), Some(1112));
        assert_eq!(clock.origin_at(1011), None);
    }
}

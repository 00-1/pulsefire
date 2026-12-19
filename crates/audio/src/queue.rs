//! Bounded multi-producer single-consumer queue for feedback sounds.
//! Producer: gameplay thread (and the optional input poll thread, which waits
//! its turn briefly). Consumer: audio callback. Wait-free for the consumer, no
//! allocation after construction.

use crate::synth::Sfx;
use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SfxCmd {
    pub sfx: Sfx,
    /// -1 (left) .. 1 (right).
    pub pan: f32,
    pub gain: f32,
    /// Seeds timbre variation (e.g. note id) — onset is never randomised.
    pub variant: u32,
}

impl SfxCmd {
    /// Independent of the low pitch class and bit 8 (minor third).
    pub const HIGH_OCTAVE: u32 = 1 << 9;

    /// Milestone encodes the root pitch class and whether the third is minor.
    pub fn milestone_key(song: &str) -> u32 {
        crate::song::find(song).map_or(0, |s| {
            u32::from(s.root % 12) | (u32::from(s.scale.note(s.root, 2) == s.root + 3) << 8)
        })
    }
}

pub const CAPACITY: usize = 64;

/// Tries for the producer side before a push gives up (tens of
/// microseconds; the other producer holds it for one slot write).
const PUSH_SPINS: u32 = 2_000;

pub struct SfxQueue {
    buf: [UnsafeCell<MaybeUninit<SfxCmd>>; CAPACITY],
    head: AtomicUsize, // next read (consumer)
    tail: AtomicUsize, // next write (producer)
    // The safe Arc API cannot assume callers obey the SPSC topology.
    writing: AtomicBool,
    reading: AtomicBool,
    dropped: AtomicU32,
    voice_drops: AtomicU32,
    waits: AtomicU32,
    wait_timeouts: AtomicU32,
    max_wait_ns: AtomicU32,
}

// SAFETY: each side takes an exclusive claim before accessing its cursor.
// Release/acquire transfers cursor ownership even if a thread changes.
// Slots are handed over through acquire/release on head/tail; each
// slot is written only by the single producer while not visible to the
// consumer, and read only by the single consumer after publication.
unsafe impl Sync for SfxQueue {}
unsafe impl Send for SfxQueue {}

impl Default for SfxQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl SfxQueue {
    pub fn new() -> Self {
        SfxQueue {
            buf: std::array::from_fn(|_| UnsafeCell::new(MaybeUninit::uninit())),
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            writing: AtomicBool::new(false),
            reading: AtomicBool::new(false),
            dropped: AtomicU32::new(0),
            voice_drops: AtomicU32::new(0),
            waits: AtomicU32::new(0),
            wait_timeouts: AtomicU32::new(0),
            max_wait_ns: AtomicU32::new(0),
        }
    }

    /// Returns false and counts a drop on overflow, or if another producer
    /// holds the queue for longer than a push can take.
    pub fn push(&self, cmd: SfxCmd) -> bool {
        let claim = Claim::try_take(&self.writing).or_else(|| self.retry_writer());
        let Some(_claim) = claim else {
            self.count_drop();
            return false;
        };
        let tail = self.tail.load(Ordering::Relaxed);
        let head = self.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) >= CAPACITY {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        // SAFETY: slot not visible to consumer until tail is published.
        unsafe { (*self.buf[tail % CAPACITY].get()).write(cmd) };
        self.tail.store(tail.wrapping_add(1), Ordering::Release);
        true
    }

    // Only contended producers read the clock. Keep the original attempt budget.
    fn retry_writer(&self) -> Option<Claim<'_>> {
        let start = std::time::Instant::now();
        let claim = (1..PUSH_SPINS).find_map(|_| {
            std::hint::spin_loop();
            Claim::try_take(&self.writing)
        });
        let ns = start.elapsed().as_nanos().min(u32::MAX as u128) as u32;
        self.max_wait_ns.fetch_max(ns, Ordering::Relaxed);
        self.waits.fetch_add(1, Ordering::Relaxed);
        if claim.is_none() {
            self.wait_timeouts.fetch_add(1, Ordering::Relaxed);
        }
        claim
    }

    /// Cumulative contended pushes, timed-out pushes and peak retry time
    /// (nanoseconds, including timeouts). Independent diagnostic samples.
    pub fn producer_waits(&self) -> (u32, u32, u32) {
        (
            self.waits.load(Ordering::Relaxed),
            self.wait_timeouts.load(Ordering::Relaxed),
            self.max_wait_ns.load(Ordering::Relaxed),
        )
    }

    /// Returns None if empty or another consumer is already reading.
    pub fn pop(&self) -> Option<SfxCmd> {
        // Most blocks poll twice and find nothing. Avoid taking write
        // ownership of the producer's cache line just to report empty.
        // This is only a hint: another reader can advance head before
        // the claim, so always reload both cursors under it below.
        if self.head.load(Ordering::Relaxed) == self.tail.load(Ordering::Acquire) {
            return None;
        }
        let _claim = Claim::try_take(&self.reading)?;
        let head = self.head.load(Ordering::Relaxed);
        let tail = self.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        // SAFETY: slot was published by the producer's release store.
        let v = unsafe { (*self.buf[head % CAPACITY].get()).assume_init_read() };
        self.head.store(head.wrapping_add(1), Ordering::Release);
        Some(v)
    }

    pub fn count_drop(&self) {
        self.dropped.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn count_voice_drop(&self) {
        self.voice_drops.fetch_add(1, Ordering::Relaxed);
    }

    pub fn voice_drops(&self) -> u32 {
        self.voice_drops.load(Ordering::Relaxed)
    }

    /// Commands dropped including contention timeouts, queue overflow and voice drops.
    pub fn dropped(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed).wrapping_add(self.voice_drops())
    }
}

// One attempt; only `push` retries. The audio thread must never wait for another caller.
struct Claim<'a>(&'a AtomicBool);

impl<'a> Claim<'a> {
    fn try_take(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .ok()
            .map(|_| Self(flag))
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn cmd(v: u32) -> SfxCmd {
        SfxCmd { sfx: Sfx::Shot, pan: 0.0, gain: 1.0, variant: v }
    }

    #[test]
    fn overlapping_callers_cannot_access_the_same_slot() {
        let q = SfxQueue::new();
        let writer = Claim::try_take(&q.writing).unwrap();
        assert!(!q.push(cmd(0)));
        assert_eq!(q.dropped(), 1);
        assert_eq!(q.voice_drops(), 0);
        let (waits, timeouts, peak) = q.producer_waits();
        assert_eq!((waits, timeouts), (1, 1));
        drop(writer);
        // Simulate the other writer releasing just before the first retry.
        drop(q.retry_writer().unwrap());
        let (waits, timeouts, new_peak) = q.producer_waits();
        assert_eq!((waits, timeouts), (2, 1));
        assert!(new_peak >= peak);
        assert_eq!(q.dropped(), 1);
        assert!(q.push(cmd(1)));
        let reader = Claim::try_take(&q.reading).unwrap();
        assert!(q.pop().is_none());
        drop(reader);
        assert_eq!(q.pop(), Some(cmd(1)));
    }

    #[test]
    fn fifo_and_overflow_counts() {
        let q = SfxQueue::new();
        for i in 0..CAPACITY as u32 {
            assert!(q.push(cmd(i)));
        }
        assert!(!q.push(cmd(999)));
        assert_eq!(q.producer_waits(), (0, 0, 0));
        assert_eq!(q.dropped(), 1);
        for i in 0..CAPACITY as u32 {
            assert_eq!(q.pop().unwrap().variant, i);
        }
        assert!(q.pop().is_none());
    }

    #[test]
    fn two_producers_lose_nothing() {
        let q = Arc::new(SfxQueue::new());
        let threads: Vec<_> = (0..2u32)
            .map(|p| {
                let q = q.clone();
                std::thread::spawn(move || {
                    for i in 0..5_000 {
                        while !q.push(cmd(p << 16 | i)) {
                            std::thread::yield_now();
                        }
                    }
                })
            })
            .collect();
        let mut next = [0u32; 2];
        while next != [5_000; 2] {
            if let Some(c) = q.pop() {
                let p = (c.variant >> 16) as usize;
                assert_eq!(c.variant & 0xFFFF, next[p], "in order per producer");
                next[p] += 1;
            }
        }
        threads.into_iter().for_each(|t| t.join().unwrap());
        assert!(q.pop().is_none());
    }

    #[test]
    fn threaded_order_preserved() {
        let q = Arc::new(SfxQueue::new());
        let p = q.clone();
        let t = std::thread::spawn(move || {
            let mut i = 0;
            while i < 10_000 {
                if p.push(cmd(i)) {
                    i += 1;
                }
            }
        });
        let mut expect = 0;
        while expect < 10_000 {
            if let Some(c) = q.pop() {
                assert_eq!(c.variant, expect);
                expect += 1;
            }
        }
        t.join().unwrap();
    }
}

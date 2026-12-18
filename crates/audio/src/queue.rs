//! Bounded single-producer single-consumer queue for feedback sounds.
//! Producer: gameplay thread. Consumer: audio callback. Wait-free, no
//! allocation after construction.

use crate::synth::Sfx;
use std::cell::UnsafeCell;
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SfxCmd {
    pub sfx: Sfx,
    /// -1 (left) .. 1 (right).
    pub pan: f32,
    pub gain: f32,
    /// Seeds timbre variation (e.g. note id) — onset is never randomised.
    pub variant: u32,
}

pub const CAPACITY: usize = 64;

pub struct SfxQueue {
    buf: [UnsafeCell<MaybeUninit<SfxCmd>>; CAPACITY],
    head: AtomicUsize, // next read (consumer)
    tail: AtomicUsize, // next write (producer)
    dropped: AtomicU32,
}

// SAFETY: slots are handed over through acquire/release on head/tail; each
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
            dropped: AtomicU32::new(0),
        }
    }

    /// Producer side. Returns false (and counts a drop) when full.
    pub fn push(&self, cmd: SfxCmd) -> bool {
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

    /// Consumer side.
    pub fn pop(&self) -> Option<SfxCmd> {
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

    /// Commands dropped because the queue or the voice pool was full.
    pub fn dropped(&self) -> u32 {
        self.dropped.load(Ordering::Relaxed)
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
    fn fifo_and_overflow_counts() {
        let q = SfxQueue::new();
        for i in 0..CAPACITY as u32 {
            assert!(q.push(cmd(i)));
        }
        assert!(!q.push(cmd(999)));
        assert_eq!(q.dropped(), 1);
        for i in 0..CAPACITY as u32 {
            assert_eq!(q.pop().unwrap().variant, i);
        }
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

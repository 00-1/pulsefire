//! Steady play must not touch the allocator on the frame thread: its lock
//! can stall a frame. `tests/soak.rs` proves it over whole sessions, but only
//! in the desktop build. This is the quick check `cargo test --lib` runs.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

struct Counting;

thread_local! {
    static CALLS: Cell<u64> = const { Cell::new(0) };
}

fn count() {
    let _ = CALLS.try_with(|c| c.set(c.get() + 1));
}

// SAFETY: forwards to the system allocator; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        count();
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        count();
        System.alloc_zeroed(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        count();
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        System.dealloc(p, l)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

#[test]
fn steady_play_never_allocates_on_the_frame_thread() {
    use crate::harness::Driver;
    use pulsefire_game::{Act, Profile};

    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.alloc_probe = Some(|| CALLS.with(Cell::get));
    d.idle(30);
    d.press(Act::Play);
    d.press(Act::Start);
    // Count-in and first notes, then 30 s at 90 Hz: a build and a drop.
    for _ in 0..90 * 8 {
        d.bot_step();
    }
    let mut bad = Vec::new();
    for i in 0..90 * 30 {
        d.bot_step();
        assert!(d.app.running().is_some(), "still in the song at frame {i}");
        if d.frame_allocs > 0 {
            bad.push((i, d.frame_allocs));
        }
    }
    assert!(bad.is_empty(), "{} of 2700 steady frames allocated: {:?}", bad.len(), &bad[..bad.len().min(8)]);
    // The counter works.
    let before = CALLS.with(Cell::get);
    std::hint::black_box(Vec::<u8>::with_capacity(64));
    assert!(CALLS.with(Cell::get) > before);
}

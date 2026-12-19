//! The audio callback (`Deck::render`) must never allocate or free memory:
//! either can take a lock inside the allocator and stall the stream for
//! longer than a burst. A counting global allocator watches only the
//! callback thread while a game thread does the worst things it can:
//! loads songs, starts looping previews, posts short-lived schedules and
//! drops its own handles straight away, supersedes requests before they are
//! applied, and floods the SFX queue. Also reports the slowest block per size
//! (a debug build on a CI runner: an upper bound, not a Quest figure).

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pulsefire::songbank::Prepared;
use pulsefire::transport::{Deck, Request, Transport};
use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::song::{click_track, CATALOGUE};
use pulsefire_audio::synth::Sfx;
use pulsefire_core::knobs::{self, Knob};
use pulsefire_audio::{Mixer, SfxCmd, SfxQueue};

struct Counting;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);
static FREES: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static IN_CALLBACK: Cell<bool> = const { Cell::new(false) };
}

fn in_callback() -> bool {
    IN_CALLBACK.try_with(Cell::get).unwrap_or(false)
}

// SAFETY: forwards to the system allocator; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if in_callback() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc(l)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        if in_callback() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.alloc_zeroed(l)
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if in_callback() {
            ALLOCS.fetch_add(1, Ordering::Relaxed);
        }
        System.realloc(p, l, n)
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if in_callback() {
            FREES.fetch_add(1, Ordering::Relaxed);
        }
        System.dealloc(p, l)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const RATE: u32 = 48_000;
const SIZES: [usize; 5] = [96, 192, 241, 480, 1024];

struct CallbackReport {
    blocks: u64,
    worst_ns: [u64; SIZES.len()],
    peak: f32,
}

fn wait_applied(t: &Transport, gen: u32) {
    let t0 = Instant::now();
    while t.applied() != gen {
        assert!(t0.elapsed() < Duration::from_secs(10), "callback never applied gen {gen}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn play(events: &Arc<[FrameEvent]>, start: i64, loop_end: Option<i64>) -> Request {
    Request { events: Some(events.clone()), start, playing: true, loop_end, loop_fade: 0, delay_secs: Some(0.3), music_trim: None }
}

fn sfx_flood(q: &SfxQueue, n: u32) {
    const KINDS: [Sfx; 9] = [Sfx::Whoosh, Sfx::Shot, Sfx::HitPerfect, Sfx::HitGreat, Sfx::HitGood, Sfx::Milestone, Sfx::Stray, Sfx::Whoosh, Sfx::HoldTick];
    for i in 0..n {
        let k = i as usize % KINDS.len();
        // One whoosh for a wall, one for a beam overhead.
        let variant = if KINDS[k] == Sfx::Whoosh { Sfx::whoosh_variant(k == 0, i) } else { i };
        q.push(SfxCmd { sfx: KINDS[k], pan: (i % 9) as f32 / 4.0 - 1.0, gain: 0.8, variant });
    }
}

#[test]
fn callback_never_allocates_or_frees() {
    let a = Arc::new(Prepared::build(CATALOGUE[1], RATE));
    let b = Arc::new(Prepared::build(CATALOGUE[2], RATE));
    let own = ["night-courier", "tin-carousel"].map(|id| Prepared::build(CATALOGUE.iter().find(|s| s.id == id).unwrap(), RATE));
    let queue = Arc::new(SfxQueue::new());
    let transport = Arc::new(Transport::default());
    let mixer = Mixer::new(RATE, queue.clone());
    let controls = mixer.controls();
    controls.set_placed(true);
    let deck = Deck::new(mixer, transport.clone());
    // Start with a full results phrase before the burst can fill the bank.
    assert!(queue.push(SfxCmd { sfx: Sfx::Reward(pulsefire_audio::synth::Reward::Unlock), pan: 0.0, gain: 0.75, variant: 0 }));
    let stop = Arc::new(AtomicBool::new(false));

    let cb = std::thread::spawn({
        let stop = stop.clone();
        let mut deck = deck;
        move || {
            let mut buf = vec![0.0f32; 2 * 1024];
            let mut r = CallbackReport { blocks: 0, worst_ns: [0; SIZES.len()], peak: 0.0 };
            // Run the full stress script and a minimum number of renders.
            // Debug throughput and scheduler jitter vary across CI runners.
            while !stop.load(Ordering::Acquire) || r.blocks <= 500 {
                let k = r.blocks as usize % SIZES.len();
                let out = &mut buf[..2 * SIZES[k]];
                // Effects around a head that never rests.
                controls.set_facing(r.blocks as f32 * 0.05);
                let t0 = Instant::now();
                IN_CALLBACK.with(|c| c.set(true));
                deck.render(out);
                IN_CALLBACK.with(|c| c.set(false));
                let ns = t0.elapsed().as_nanos() as u64;
                r.worst_ns[k] = r.worst_ns[k].max(ns);
                r.peak = out.iter().fold(r.peak, |m, s| m.max(s.abs()));
                r.blocks += 1;
                // Roughly ten times real time: long enough for loads, loop
                // points and SFX tails to land inside many blocks.
                std::thread::sleep(Duration::from_micros(400));
            }
            r
        }
    });

    // A song from its count-in, with a flood of feedback sounds on top.
    let g = transport.post(play(&a.events, -4800, None));
    wait_applied(&transport, g);
    for _ in 0..5 {
        sfx_flood(&queue, 100);
        // New warnings on the playing schedule; the old one must stay ours.
        transport.revise_warnings(g, a.events.iter().copied().collect());
        std::thread::sleep(Duration::from_millis(20));
    }
    // A preview with a 0.1 s loop (many loop points), then the game drops
    // its only handle to song A while the mixer may still be holding it.
    let g = transport.post(play(&b.events, b.preview_frame, Some(b.preview_frame + 4800)));
    wait_applied(&transport, g);
    drop(a);
    std::thread::sleep(Duration::from_millis(100));
    // A one-off schedule (like a calibration click track) whose handle is
    // dropped as soon as it is posted, then a stop that leaves it loaded,
    // then a new load that replaces it in the mixer.
    let click: Arc<[FrameEvent]> = click_track(0, 4800, 64, 4).into();
    let g = transport.post(play(&click, 0, None));
    drop(click);
    wait_applied(&transport, g);
    sfx_flood(&queue, 64);
    std::thread::sleep(Duration::from_millis(50));
    let g = transport.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
    wait_applied(&transport, g);
    let g = transport.post(play(&b.events, 0, None));
    wait_applied(&transport, g);
    // Bursts of superseded requests with fresh schedules, some applied and
    // some never seen by the callback.
    for i in 0..60 {
        let fresh: Arc<[FrameEvent]> = click_track(0, 2400 + i, 32, 4).into();
        transport.post(play(&fresh, 0, (i % 3 == 0).then_some(2400)));
        drop(fresh);
        if i % 4 == 0 {
            sfx_flood(&queue, 20);
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    let g = transport.post(play(&b.events, b.preview_frame, Some(b.preview_end)));
    wait_applied(&transport, g);
    sfx_flood(&queue, 64);
    // The songs with instruments of their own, and the LAB's sound knobs
    // turned through their whole range meanwhile.
    for song in &own {
        let g = transport.post(play(&song.events, song.preview_frame, None));
        wait_applied(&transport, g);
        for i in 0..=20 {
            for k in [Knob::Room, Knob::Pads, Knob::RiseCut] {
                let s = k.spec();
                knobs::set(k, s.lo + (s.hi - s.lo) * i as f32 / 20.0);
            }
            sfx_flood(&queue, 9);
            std::thread::sleep(Duration::from_millis(15));
        }
        for k in [Knob::Room, Knob::Pads, Knob::RiseCut] {
            knobs::set(k, k.spec().default);
        }
    }
    std::thread::sleep(Duration::from_millis(400));

    stop.store(true, Ordering::Release);
    let r = cb.join().unwrap();
    for (n, ns) in SIZES.iter().zip(r.worst_ns) {
        let budget = *n as f64 / f64::from(RATE) * 1e3;
        println!("block {n:>4} frames ({budget:.2} ms): worst render {:.3} ms", ns as f64 / 1e6);
    }
    println!("{} blocks, peak {:.2}", r.blocks, r.peak);
    assert!(r.blocks > 300, "callback ran: {} blocks", r.blocks);
    assert!(r.peak > 0.01, "music and SFX were audible");
    assert_eq!(ALLOCS.load(Ordering::Relaxed), 0, "allocations on the callback thread");
    assert_eq!(FREES.load(Ordering::Relaxed), 0, "frees on the callback thread");
    // Everything the mixer let go of was freed on this thread.
    transport.post(Request::default());
    assert!(transport.kept() <= 2, "kept schedules: {}", transport.kept());
}

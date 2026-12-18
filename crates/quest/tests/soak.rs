//! Soak (GAME_DESIGN §11, M8): about 20 minutes of a play session through
//! the real Quest `App` on the lock-step deck, repeating the same cycle five
//! times on the densest song: a full song with a pause and resume, a Hard
//! start that restarts and quits, a looping section practice, watching the
//! saved best, and a trip through the title and settings.
//!
//! The heap must not grow from cycle to cycle (the first cycle warms caches
//! and saves the best replay): a leak in a long session would end in a
//! stutter or an out-of-memory kill on the headset. It also reports the
//! allocations per `App::frame` call during play (each one can take an
//! allocator lock on the frame thread) and the frame cost per cycle (a CI
//! runner, release build: an upper bound for drift, not a Quest figure).
//!
//! Release build only: `cargo test --release --features desktop --test soak`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicI64, Ordering};

use pulsefire::harness::Driver;
use pulsefire_core::chart::Difficulty;
use pulsefire_core::score::Grade;
use pulsefire_game::profile::Record;
use pulsefire_game::{Act, Profile, Screen};

struct Counting;

/// Live heap bytes, all threads.
static LIVE: AtomicI64 = AtomicI64::new(0);

thread_local! {
    /// Allocations made by this thread (the frame probe reads the test thread's).
    static ALLOCS: Cell<u64> = const { Cell::new(0) };
}

fn count_alloc() {
    let _ = ALLOCS.try_with(|c| c.set(c.get() + 1));
    sites::on_alloc();
}

/// Allocation-site profiler (`PULSEFIRE_ALLOC_SITES=1`): captures a
/// backtrace for every `SAMPLE`th allocation made inside `App::frame` on the
/// test thread and prints the most frequent call sites in steady play and in
/// spike frames. Diagnostic only: it allocates itself, so the heap check is
/// skipped while it runs.
mod sites {
    use std::backtrace::Backtrace;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    const SAMPLE: u64 = 2;
    /// Frames with more allocations than this count as spikes.
    pub const SPIKE: u64 = 20;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
        static BUSY: Cell<bool> = const { Cell::new(false) };
        static N: Cell<u64> = const { Cell::new(0) };
        static FRAME: RefCell<Vec<Backtrace>> = const { RefCell::new(Vec::new()) };
        static STEADY: RefCell<Vec<Backtrace>> = const { RefCell::new(Vec::new()) };
        static SPIKES: RefCell<Vec<Backtrace>> = const { RefCell::new(Vec::new()) };
        static FRAMES: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    }

    pub fn enabled() -> bool {
        std::env::var_os("PULSEFIRE_ALLOC_SITES").is_some()
    }

    pub fn hook(on: bool) {
        if on {
            // Drop samples of frames nobody filed (menu presses).
            FRAME.with(|f| f.borrow_mut().clear());
        }
        ON.with(|c| c.set(on));
    }

    pub fn on_alloc() {
        let Ok(true) = ON.try_with(Cell::get) else { return };
        if BUSY.with(|b| b.replace(true)) {
            return;
        }
        let n = N.with(|c| {
            c.set(c.get() + 1);
            c.get()
        });
        if n % SAMPLE == 0 {
            let bt = Backtrace::force_capture();
            FRAME.with(|f| f.borrow_mut().push(bt));
        }
        BUSY.with(|b| b.set(false));
    }

    /// File the latest frame's samples (`keep`: the frame was in play).
    pub fn file(keep: bool, allocs: u64) {
        let v = FRAME.with(|f| std::mem::take(&mut *f.borrow_mut()));
        if !keep {
            return;
        }
        FRAMES.with(|c| {
            let (s, k) = c.get();
            c.set(if allocs > SPIKE { (s, k + 1) } else { (s + 1, k) });
        });
        let dst = if allocs > SPIKE { &SPIKES } else { &STEADY };
        dst.with(|d| d.borrow_mut().extend(v));
    }

    fn key(bt: &Backtrace) -> String {
        let text = format!("{bt}");
        let mut out = Vec::new();
        let mut lines = text.lines().peekable();
        while let Some(l) = lines.next() {
            let sym = l.trim_start().splitn(2, ": ").nth(1).unwrap_or("").to_string();
            let at = match lines.peek() {
                Some(n) if n.trim_start().starts_with("at ") => lines.next().unwrap().trim().to_string(),
                _ => String::new(),
            };
            let ours = sym.contains("pulsefire") && !sym.contains("soak::") && !sym.contains("harness::Driver");
            if ours {
                let at = at.rsplit("/src/").next().unwrap_or(&at).to_string();
                out.push(format!("{sym} [{at}]"));
                if out.len() == 4 {
                    break;
                }
            }
        }
        if out.is_empty() {
            "(no pulsefire frame)".into()
        } else {
            out.join("\n      <- ")
        }
    }

    fn report(name: &str, v: &[Backtrace], frames: u64) {
        let mut m: HashMap<String, u64> = HashMap::new();
        for bt in v {
            *m.entry(key(bt)).or_default() += SAMPLE;
        }
        let mut m: Vec<_> = m.into_iter().collect();
        m.sort_by(|a, b| b.1.cmp(&a.1));
        println!("alloc sites, {name}: {frames} frames, ~{} allocations", v.len() as u64 * SAMPLE);
        for (k, n) in m.iter().take(25) {
            println!("  {:>8.3}/frame  {k}", *n as f64 / frames.max(1) as f64);
        }
    }

    pub fn print() {
        let (s, k) = FRAMES.with(Cell::get);
        STEADY.with(|v| report("steady play", &v.borrow(), s));
        SPIKES.with(|v| report(&format!("spike frames (> {SPIKE} allocations)"), &v.borrow(), k));
    }
}

fn thread_allocs() -> u64 {
    ALLOCS.with(Cell::get)
}

// SAFETY: forwards to the system allocator; only counts.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            count_alloc();
            LIVE.fetch_add(l.size() as i64, Ordering::Relaxed);
        }
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        if !p.is_null() {
            count_alloc();
            LIVE.fetch_add(l.size() as i64, Ordering::Relaxed);
        }
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, n) };
        if !q.is_null() {
            count_alloc();
            LIVE.fetch_add(n as i64 - l.size() as i64, Ordering::Relaxed);
        }
        q
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        LIVE.fetch_sub(l.size() as i64, Ordering::Relaxed);
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// 90 Hz display frames per second.
const S: usize = 90;
const CYCLES: usize = 5;
/// Allocations allowed in the worst play frame: a `Play` build on start,
/// restart or section wrap (judge, replay and effect buffers). The chart hash
/// used to format the whole chart into heap strings there (~700).
const SPIKE_LIMIT: u64 = 120;
/// Allowed heap growth between the end of the second cycle and the end of the last.
const GROWTH_LIMIT: i64 = 256 * 1024;

/// Every song open (placeholder records carry the stars), tutorial and
/// calibration done.
fn open_profile() -> Profile {
    let mut p = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    for i in 0..4 {
        p.records.push((
            format!("zz-soak-{i}"),
            Record {
                difficulty: Difficulty::Normal,
                chart_hash: 0,
                score: 0,
                acc_bp: 0,
                grade: Grade::F,
                full_combo: false,
                no_fail: false,
                plays: 1,
                stars: 250,
            },
        ));
    }
    p
}

/// Per-frame figures while a run is on screen.
#[derive(Default)]
struct Frames {
    allocs: Vec<u64>,
    ns: Vec<u64>,
}

impl Frames {
    fn record(&mut self, d: &Driver) {
        let keep = matches!(d.screen(), Screen::Playing | Screen::Replay) && d.app.running().is_some();
        if keep {
            self.allocs.push(d.frame_allocs);
            self.ns.push(d.frame_ns);
        }
        sites::file(keep, d.frame_allocs);
    }

    fn pct(v: &[u64], p: f64) -> u64 {
        let mut v = v.to_vec();
        v.sort_unstable();
        v.get(((v.len() as f64 - 1.0) * p).round() as usize).copied().unwrap_or(0)
    }
}

/// Bot frames for `secs` seconds (stops early on results).
fn play(d: &mut Driver, f: &mut Frames, secs: usize) {
    for _ in 0..secs * S {
        if d.screen() == Screen::Results {
            return;
        }
        d.bot_step();
        f.record(d);
    }
}

fn idle(d: &mut Driver, f: &mut Frames, frames: usize) {
    for _ in 0..frames {
        d.step(&[], None);
        f.record(d);
    }
}

/// Keep only the newest replay per name, as a file system would.
fn keep_latest_replays(d: &mut Driver) {
    let mut seen = HashSet::new();
    let mut kept: Vec<(String, Vec<u8>)> = d.host.replays.drain(..).rev().filter(|(n, _)| seen.insert(n.clone())).collect();
    kept.reverse();
    kept.shrink_to_fit();
    d.host.replays = kept;
}

fn cycle(d: &mut Driver, f: &mut Frames, song: usize, secs: usize) {
    // 1. A full Normal run with a pause and resume 30 s in.
    d.press(Act::Diff(Difficulty::Normal));
    d.press(Act::Start);
    assert_eq!(d.screen(), Screen::Playing);
    play(d, f, 30);
    d.app.pause(&mut d.host);
    assert_eq!(d.screen(), Screen::Paused);
    idle(d, f, 2 * S);
    d.press(Act::Resume);
    play(d, f, secs + 30);
    assert_eq!(d.screen(), Screen::Results, "the song ends");
    let (r, _) = d.app.fe.result().expect("results");
    assert_eq!(r.counts[3] + r.counts[5], 0, "perfect bot: no misses or strays across the pause: {:?}", r.counts);
    d.press(Act::ToSongSelect);

    // 2. Hard: restart from the pause menu, then quit.
    d.press(Act::Diff(Difficulty::Hard));
    d.press(Act::Start);
    play(d, f, 20);
    d.app.pause(&mut d.host);
    d.press(Act::Restart);
    assert_eq!(d.screen(), Screen::Playing);
    play(d, f, 10);
    d.app.pause(&mut d.host);
    d.press(Act::QuitSong);
    assert_eq!(d.screen(), Screen::SongSelect);

    // 3. Section practice: loop the first section for a minute, then quit.
    d.press(Act::Diff(Difficulty::Normal));
    let n = d.app.fe.sections(song).len();
    assert!(n > 0, "the song has sections");
    d.press(Act::Section);
    d.press(Act::Start);
    assert!(d.app.running().is_some(), "section practice runs");
    play(d, f, 60);
    assert_eq!(d.screen(), Screen::Playing, "a section loop never reaches results");
    d.app.pause(&mut d.host);
    d.press(Act::QuitSong);
    for _ in 0..n {
        d.press(Act::Section);
    }
    assert!(d.app.fe.selected_section().is_none(), "back to the whole song");

    // 4. Watch the saved Normal best for 20 s, then leave.
    d.press(Act::WatchBest);
    assert_eq!(d.screen(), Screen::Replay);
    idle(d, f, 20 * S);
    d.app.pause(&mut d.host);
    idle(d, f, 5);
    assert_eq!(d.screen(), Screen::SongSelect);

    // 5. Title, settings, back to song select.
    d.press(Act::Back);
    assert_eq!(d.screen(), Screen::Title);
    d.press(Act::Settings);
    assert_eq!(d.screen(), Screen::Settings);
    d.press(Act::Back);
    d.press(Act::Play);
    assert_eq!(d.screen(), Screen::SongSelect);
    assert_eq!(d.app.fe.selected_song(), song, "song select keeps the song");
}

#[test]
fn twenty_minute_session_keeps_the_heap_flat() {
    let mut d = Driver::new(open_profile());
    d.alloc_probe = Some(thread_allocs);
    let profile = sites::enabled();
    if profile {
        d.frame_hook = Some(sites::hook);
    }
    let cycles = if profile { 1 } else { CYCLES };
    d.idle(5);
    d.press(Act::Play);
    assert_eq!(d.screen(), Screen::SongSelect);
    // The densest song: the last of the setlist.
    let song = (0..d.app.fe.songs.len()).rev().find(|&i| !d.app.fe.songs[i].tutorial).expect("a song");
    let mut guard = 0;
    while d.app.fe.selected_song() != song {
        d.press(Act::NextSong);
        guard += 1;
        assert!(guard < 32, "could not select song {song}");
    }
    let secs = d.app.fe.songs[song].secs as usize;
    println!("soak: {} ({secs} s), {CYCLES} cycles", d.app.fe.songs[song].id);

    let mut live = Vec::new();
    let mut p99s = Vec::new();
    let mut worst = 0;
    let mut sim_frames = 0u64;
    for c in 0..cycles {
        let t0 = d.t_ns;
        let mut f = Frames::default();
        cycle(&mut d, &mut f, song, secs);
        keep_latest_replays(&mut d);
        idle(&mut d, &mut Frames::default(), 30);
        let bytes = LIVE.load(Ordering::Relaxed);
        live.push(bytes);
        sim_frames += f.ns.len() as u64;
        let total: u64 = f.allocs.iter().sum();
        p99s.push(Frames::pct(&f.allocs, 0.99));
        worst = worst.max(f.allocs.iter().max().copied().unwrap_or(0));
        println!(
            "soak cycle {c}: {:.1} min simulated, heap {:.1} KiB, replays {}; {} play frames: allocs/frame mean {:.1} p50 {} p99 {} max {}, frame us p50 {} p99 {} max {}",
            (d.t_ns - t0) as f64 / 60e9,
            bytes as f64 / 1024.0,
            d.host.replays.len(),
            f.allocs.len(),
            total as f64 / f.allocs.len().max(1) as f64,
            Frames::pct(&f.allocs, 0.5),
            Frames::pct(&f.allocs, 0.99),
            f.allocs.iter().max().copied().unwrap_or(0),
            Frames::pct(&f.ns, 0.5) / 1000,
            Frames::pct(&f.ns, 0.99) / 1000,
            f.ns.iter().max().copied().unwrap_or(0) / 1000,
        );
    }
    if profile {
        sites::print();
        return;
    }
    println!("soak: {sim_frames} play frames, {:.1} min simulated in total", (d.t_ns - 1_000_000_000) as f64 / 60e9);
    // Steady play allocates nothing on the frame thread (an allocator lock
    // can stall the frame); only the rare Play builds do.
    assert!(p99s.iter().all(|&p| p == 0), "allocations in steady play: p99 per cycle {p99s:?} (run with PULSEFIRE_ALLOC_SITES=1 for the call sites)");
    assert!(worst <= SPIKE_LIMIT, "worst play frame made {worst} allocations (limit {SPIKE_LIMIT}; PULSEFIRE_ALLOC_SITES=1 shows the sites)");
    let growth = live[CYCLES - 1] - live[1];
    println!("soak: heap growth after the warm-up cycles {:.1} KiB (limit {} KiB)", growth as f64 / 1024.0, GROWTH_LIMIT / 1024);
    assert!(growth <= GROWTH_LIMIT, "heap grows by {growth} bytes over {} cycles: {live:?}", CYCLES - 2);
}

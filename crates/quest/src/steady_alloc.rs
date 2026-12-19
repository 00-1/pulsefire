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
        count();
        System.dealloc(p, l)
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Bot frames of one whole song, with a pause in the middle: no frame of
/// play may allocate or free but those that start, stop or resume it.
fn plays_without_allocating(mut d: crate::harness::Driver, song: &str, act: &[pulsefire_game::Act], check: impl Fn(&crate::game::Play)) {
    use pulsefire_game::{Act, Screen};

    d.alloc_probe = Some(|| CALLS.with(Cell::get));
    d.idle(30);
    d.press(Act::Play);
    while d.app.fe.songs[d.app.fe.selected_song()].id != song {
        d.press(Act::NextSong);
    }
    for &a in act {
        d.press(a);
    }
    d.press(Act::Start);
    let half = d.app.fe.songs[d.app.fe.selected_song()].secs as usize * 45;
    let (mut bad, mut frames) = (Vec::new(), 0);
    let mut play = |d: &mut crate::harness::Driver, most: usize| {
        d.bot_step();
        for i in 0..most {
            d.bot_step();
            if d.screen() != Screen::Playing || d.app.running().is_none() {
                break;
            }
            frames += 1;
            if d.frame_allocs > 0 {
                bad.push((i, d.frame_allocs));
            }
        }
    };
    play(&mut d, half);
    assert_eq!(d.screen(), Screen::Playing);
    check(d.app.running().expect("a run").0);
    d.app.pause(&mut d.host);
    d.idle(20);
    d.press(Act::Resume);
    play(&mut d, 2 * half + 90 * 30);
    assert_eq!(d.screen(), Screen::Results, "{song} to the end");
    assert!(frames > 2 * half * 9 / 10, "{frames} frames of {}", 2 * half);
    assert!(bad.is_empty(), "{song}: {} of {frames} frames allocated: {:?}", bad.len(), &bad[..bad.len().min(8)]);
}

#[test]
fn steady_play_never_allocates_on_the_frame_thread() {
    let d = crate::harness::Driver::new(pulsefire_game::Profile { tutorial_done: true, calibrated: true, ..Default::default() });
    plays_without_allocating(d, "glasswork", &[], |_| ());
    // The counter works.
    let before = CALLS.with(Cell::get);
    drop(std::hint::black_box(Vec::<u8>::with_capacity(64)));
    assert_eq!(CALLS.with(Cell::get), before + 2);
}

/// The fullest chart, played by someone who misses, with the words that
/// REDUCE MOTION keeps.
#[test]
fn a_busy_expert_song_never_allocates_on_the_frame_thread() {
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::modifier::Modifier;
    use pulsefire_game::profile::Record;
    use pulsefire_game::{Act, Key};

    // Stars enough to open every song.
    let mut p = pulsefire_game::Profile { tutorial_done: true, calibrated: true, ..Default::default() };
    let star = Record {
        difficulty: Difficulty::Normal,
        chart_hash: 0,
        score: 0,
        acc_bp: 0,
        grade: pulsefire_core::score::Grade::F,
        full_combo: false,
        no_fail: false,
        plays: 1,
        stars: 250,
        assist: false,
    };
    p.records.extend((0..4).map(|i| (format!("zz-{i}"), star.clone())));
    // Expert opens with a clear on Hard.
    p.records.push(("parallax-engine".into(), Record { difficulty: Difficulty::Hard, grade: pulsefire_core::score::Grade::C, stars: 0, ..star }));
    p.settings.set(Key::ReduceMotion, 1);
    let mut d = crate::harness::Driver::new(p);
    d.style = crate::harness::BotStyle::human(0x5eed);
    let mods = Modifier::ALL.iter().position(|&m| m == Modifier::OneHand).unwrap();
    let mut acts = vec![Act::Diff(Difficulty::Expert)];
    acts.resize(1 + mods, Act::Mods);
    plays_without_allocating(d, "parallax-engine", &acts, |p| {
        // The presses above reached the chart this test is about.
        assert_eq!((p.score.difficulty, p.modifier()), (Difficulty::Expert, Modifier::OneHand));
        assert!(p.boss_entrance().is_some(), "its last drop has one");
    });
}

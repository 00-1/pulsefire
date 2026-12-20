//! Dodge markers asked for at song frames at the ends of `i64`. The clock
//! turns a garbage presentation stamp into `i64::MIN` or `i64::MAX`
//! (`clock_jumps.rs`), and live play asks `Judge::dodge_sync(now, …)` after
//! every head pose. It subtracted `late_grace` from `now`: at `i64::MIN`
//! that panicked in dev and test builds and, on the headset, wrapped to a
//! frame past every wall. A garbage poll then emitted a `DodgeWait` early
//! and recorded it in the replay. `wild_frames.rs` cannot see this: its
//! arena has obstacles off.

use pulsefire_core::chart::{Chart, Difficulty, Hand, Note, NoteKind};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::{Arena, Input, InputKind, Judge, Outcome};
use pulsefire_core::obstacle::Level;
use pulsefire_core::TempoMap;

const RATE: u32 = 48_000;

const WILD: [i64; 11] = [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40), -1, 0, 1, 1 << 40, i64::MAX / 2, i64::MAX - 1, i64::MAX];

/// A display frame at 90 Hz.
const STEP: i64 = RATE as i64 / 90;

/// A tap every second beat for 40 bars, low in the middle: room for walls
/// and beams (as in `obstacle_wild_frames.rs`).
fn judge(difficulty: Difficulty, seated: bool) -> Judge {
    let chart = Chart {
        song: "t".into(),
        title: "t".into(),
        difficulty,
        seed: 7,
        tempo: TempoMap::constant(120_000),
        lead: None,
        windows_ms: None,
        radius: None,
        notes: (0..80).map(|k| Note::tap(k, u64::from(k) * 960, NoteKind::Any, 3, 1.0)).collect(),
        obstacles: Vec::new(),
    };
    Judge::new(&chart, RATE, Arena { obstacles: Level::Full, seated, ..Arena::default() })
}

/// Every difficulty and posture whose plan has an obstacle, as a name and
/// a way to build a fresh judge for it.
fn every_plan() -> Vec<(String, impl Fn() -> Judge)> {
    let mut v = Vec::new();
    for d in Difficulty::ALL {
        for seated in [false, true] {
            if judge(d, seated).obstacles().closes().is_some() {
                v.push((format!("{d:?} seated={seated}"), move || judge(d, seated)));
            }
        }
    }
    v
}

#[test]
fn the_plans_hold_obstacles_to_dodge() {
    assert!(every_plan().len() >= 4, "too few difficulties with obstacles to test");
}

#[test]
fn before_time_began_no_dodge_marker_is_due() {
    for (name, new) in every_plan() {
        let j = new();
        for &now in &WILD[..5] {
            for done in [false, true] {
                assert_eq!(j.dodge_sync(now, done), None, "{name}: poll at {now}, display done {done}");
            }
        }
        // After its end, the first wall's deadline has passed: the judge
        // asks the display to wait, as on any late poll.
        let wait = j.dodge_sync(i64::MAX, false).expect(&name);
        assert_eq!(wait.kind, InputKind::DodgeWait, "{name}");
        assert_eq!(Some(wait.frame), j.obstacles().closes(), "{name}");
        assert_eq!(j.dodge_sync(i64::MAX, true), None, "{name}");
    }
}

#[test]
fn the_marker_is_due_exactly_late_grace_after_the_wall_closes() {
    for (name, new) in every_plan() {
        let j = new();
        let close = j.obstacles().closes().unwrap();
        let due = close + j.windows.late_grace;
        assert_eq!(j.dodge_sync(due - 1, false), None, "{name}");
        assert!(j.dodge_sync(due, false).is_some(), "{name}");
        // Every frame later, through the far end of time, it stays due.
        for &now in WILD.iter().filter(|&&n| n >= due) {
            assert!(j.dodge_sync(now, false).is_some(), "{name}: poll at {now}");
        }
    }
}

/// Live play at 90 Hz with the head at rest, in the order
/// `quest/src/game/dodge.rs` follows each display frame: a head sample,
/// then the dodge marker if one is due, both judged in that frame's batch.
/// The display lags, so it shows each wall gone a few frames after the
/// judge's deadline and live play sends both a wait and a ready. With
/// `garbage`, polls at those frames (each asking for a marker, as the game
/// would) come between the real ones. Returns the outcomes and the markers.
fn live(mut j: Judge, garbage: &[i64]) -> (Vec<Outcome>, Vec<Input>) {
    let (mut out, mut markers, mut batch) = (Vec::new(), Vec::new(), Vec::new());
    let rest = j.arena.head;
    let lag = j.windows.late_grace + 3 * STEP;
    let end = j.last_frame() + i64::from(RATE);
    let mut now = 0;
    while now <= end {
        batch.clear();
        for &g in garbage {
            j.update(&[], g, &mut out);
            for done in [false, true] {
                if let Some(m) = j.dodge_sync(g, done) {
                    markers.push(m);
                    batch.push(m);
                }
            }
        }
        batch.push(Input::head(now, rest));
        let done = j.obstacles().closes().is_some_and(|c| now > c + lag);
        if let Some(m) = j.dodge_sync(now, done) {
            markers.push(m);
            batch.push(m);
        }
        j.update_inputs(&batch, now, &mut out);
        now += STEP;
    }
    j.update(&[], end + i64::from(RATE), &mut out);
    (out, markers)
}

#[test]
fn garbage_polls_before_time_began_change_neither_markers_nor_outcomes() {
    for (name, new) in every_plan() {
        let walls = new().obstacles().list().len();
        let (clean, markers) = live(new(), &[]);
        for kind in [InputKind::DodgeWait, InputKind::DodgeReady] {
            assert!(markers.iter().any(|m| m.kind == kind), "{name}: no {kind:?} to compare");
        }
        assert!(clean.len() >= walls, "{name}: every obstacle is judged");
        for garbage in [&[i64::MIN][..], &[i64::MIN + 1], &[i64::MIN / 2, -(1 << 40)], &WILD[..4]] {
            assert_eq!(live(new(), garbage), (clean.clone(), markers.clone()), "{name}: garbage {garbage:?}");
        }
    }
}

#[test]
fn every_input_kind_at_any_frame_with_obstacles_on_does_not_panic() {
    let kinds = [
        InputKind::Release,
        InputKind::Aim,
        InputKind::Press,
        InputKind::Sync,
        InputKind::Head,
        InputKind::DodgeWait,
        InputKind::DodgeReady,
        InputKind::Overdrive,
    ];
    let ray = Ray { origin: Vec3 { x: 0.0, y: 1.5, z: 0.0 }, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } };
    let (_, new) = every_plan().swap_remove(0);
    let close = new().obstacles().closes().unwrap();
    for kind in kinds {
        for hand in [Hand::Left, Hand::Right] {
            for &f in WILD.iter().chain(&[close]) {
                for &now in &WILD {
                    let mut j = new();
                    let mut out = Vec::new();
                    let e = Input { frame: f, hand, kind, ray };
                    let _ = j.catch_up(&[e]);
                    j.update_inputs(&[e], now, &mut out);
                    for done in [false, true] {
                        if let Some(m) = j.dodge_sync(now, done) {
                            j.update_inputs(&[m], now, &mut out);
                        }
                    }
                    j.update(&[], now, &mut out);
                }
            }
        }
    }
}

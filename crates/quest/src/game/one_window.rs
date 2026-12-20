//! N14 of the 00:15 review: the judged head sample is chosen against the
//! live tracker's obstacle (`dodge.current()`), the red edge against
//! `first_pending()`, and the judge samples into its own tracker. They can
//! only disagree if one obstacle's window opens before the one before it is
//! decided on every timeline. These tests show it never does: in every song
//! and setting, at every frame a head sample is taken, all three name the
//! same obstacle.

use super::*;
use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::Difficulty;
use pulsefire_core::judge::Arena;
use pulsefire_core::obstacle::{Level, AFTER_MS, BEFORE_MS};

const RATE: u32 = 48_000;
const HZ: i64 = 90;

/// One run with the head still at the start, drawn `lead_ms` behind the
/// audio clock. Returns how many frames took a head sample.
fn sampled_frames(chart: &Chart, arena: Arena, lead_ms: i64, what: &str) -> usize {
    let mut p = Play::with_arena(chart, RATE, arena);
    p.set_no_fail(true);
    let Some(end) = p.judge.obstacles().list().last().map(|o| o.frame + i64::from(RATE)) else { return 0 };
    let (mut cues, mut sampled) = (Vec::new(), 0);
    for i in 0.. {
        let f = i * i64::from(RATE) / HZ;
        if f > end {
            break;
        }
        let now = f + lead_ms * i64::from(RATE) / 1000;
        let t = now as f64 / f64::from(RATE);
        if p.dodge.wants(f) {
            sampled += 1;
            let live = p.dodge.next_index();
            assert_eq!(p.first_pending(), live, "{what} lead {lead_ms}: the edge draws another obstacle at {f}");
            assert_eq!(p.judge.obstacles().next_index(), live, "{what} lead {lead_ms}: the judge is on another obstacle at {f}");
        }
        p.head_pose_input(now, f, Some((a(p.judge.arena.head), QUAT_ID)), t, &mut cues);
        p.update(now, t, &mut cues);
        cues.clear();
    }
    assert_eq!(p.judge.obstacles().next_index(), p.judge.obstacles().list().len(), "{what}: all decided");
    sampled
}

#[test]
fn the_edge_the_live_cue_and_the_judge_follow_one_obstacle_in_every_song() {
    let mut total = 0;
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        // The densest spacing, and the only difficulties with slugs between walls.
        for d in [Difficulty::Hard, Difficulty::Expert] {
            let chart = song.chart(d);
            for seated in [false, true] {
                let arena = Arena { obstacles: Level::Full, seated, ..Arena::default() };
                for lead_ms in [0, 140] {
                    total += sampled_frames(&chart, arena, lead_ms, &format!("{} {d:?} seated {seated}", spec.id));
                }
            }
        }
    }
    assert!(total > 1000, "only {total} sampled frames");
}

/// What the test above relies on, in judge frames: each window opens more
/// than `late_grace` after the one before it closed, so the judge has
/// decided an obstacle before the next one's first head sample reaches it.
#[test]
fn each_window_opens_after_the_last_is_decided() {
    let ms = |m: u32| i64::from(m) * i64::from(RATE) / 1000;
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        for d in Difficulty::ALL {
            let chart = song.chart(d);
            for seated in [false, true] {
                let p = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, seated, ..Arena::default() });
                let grace = p.judge.windows.late_grace;
                for w in p.judge.obstacles().list().windows(2) {
                    let gap = (w[1].frame - ms(BEFORE_MS)) - (w[0].frame + ms(AFTER_MS));
                    assert!(gap > grace, "{} {d:?} seated {seated}: {gap} frames between {:?} and {:?}", spec.id, w[0], w[1]);
                }
            }
        }
    }
}

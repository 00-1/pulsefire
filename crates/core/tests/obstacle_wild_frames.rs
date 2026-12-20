//! Walls, beams and slugs read at song frames at the ends of `i64`. The
//! clock turns a garbage presentation stamp into `i64::MIN` or `i64::MAX`
//! (`clock_jumps.rs`), and the game asks how far the next obstacle is at
//! that frame: to decide whether it is in view, to hold the rest pose, to
//! start the demo's dodge and to place a slug. `distance` subtracted the
//! frame: at `i64::MIN` that panicked in dev and test builds and, on the
//! headset, wrapped to a wall far behind, which reads as "in view" and
//! "close enough to dodge". `Tracker::dodge` did the same.

use pulsefire_core::chart::{Chart, Difficulty, Note, NoteKind};
use pulsefire_core::geom::Vec3;
use pulsefire_core::judge::{Arena, Judge};
use pulsefire_core::obstacle::{Level, Obstacle, VIEW_M};
use pulsefire_core::TempoMap;

const RATE: u32 = 48_000;

const WILD: [i64; 11] = [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40), -1, 0, 1, 1 << 40, i64::MAX / 2, i64::MAX - 1, i64::MAX];

/// A tap every second beat for 40 bars, low in the middle: room for walls,
/// beams and slugs on every difficulty that has them.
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

fn every_plan() -> Vec<(String, Judge)> {
    let mut v = Vec::new();
    for d in Difficulty::ALL {
        for seated in [false, true] {
            v.push((format!("{d:?} seated={seated}"), judge(d, seated)));
        }
    }
    v
}

fn all_obstacles() -> Vec<(String, Obstacle)> {
    every_plan().into_iter().flat_map(|(name, j)| j.obstacles().list().iter().map(move |&o| (name.clone(), o)).collect::<Vec<_>>()).collect()
}

#[test]
fn the_plans_hold_walls_beams_and_slugs() {
    let all = all_obstacles();
    assert!(all.iter().any(|(_, o)| o.is_slug()), "no slug to test");
    assert!(all.iter().filter(|(_, o)| !o.is_slug()).count() > 10, "too few walls and beams");
}

#[test]
fn before_time_began_every_obstacle_is_far_ahead_and_after_its_end_far_behind() {
    for (name, o) in all_obstacles() {
        for f in [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40)] {
            let d = o.distance(f, RATE);
            assert!(d > VIEW_M && d.is_finite(), "{name} {:?} at {f}: {d} m", o.kind);
            assert!(o.slug_at(f, RATE).is_none(), "{name}: a slug in the air before it is fired");
        }
        for f in [1 << 40, i64::MAX / 2, i64::MAX - 1, i64::MAX] {
            let d = o.distance(f, RATE);
            assert!(d < 0.0 && d.is_finite(), "{name} {:?} at {f}: {d} m", o.kind);
            assert!(o.slug_at(f, RATE).is_none(), "{name}: a slug in the air after it arrived");
        }
    }
}

#[test]
fn distance_only_shrinks_as_time_goes_on_and_ordinary_frames_read_as_before() {
    for (name, o) in all_obstacles() {
        let mut frames: Vec<i64> = WILD.to_vec();
        frames.extend([o.frame - RATE as i64 * 10, o.frame - 1, o.frame, o.frame + 1, o.frame + RATE as i64]);
        frames.sort_unstable();
        let d: Vec<f32> = frames.iter().map(|&f| o.distance(f, RATE)).collect();
        assert!(d.windows(2).all(|w| w[0] >= w[1]), "{name} {:?}: {d:?}", o.kind);
        // Frames near the obstacle are unchanged by the saturation.
        for f in [o.frame - RATE as i64 * 10, o.frame - 1, o.frame, o.frame + 1, o.frame + RATE as i64] {
            assert_eq!(o.distance(f, RATE), (o.frame - f) as f32 / RATE as f32 * o.speed, "{name} at {f}");
        }
        assert_eq!(o.distance(o.frame, RATE), 0.0);
    }
}

#[test]
fn a_simulated_head_stands_still_at_the_ends_of_time() {
    for (name, j) in every_plan() {
        let t = j.obstacles();
        assert!(t.current().is_some(), "{name}: nothing to dodge");
        for &f in &WILD {
            let at = t.dodge(f, RATE);
            assert!(at.x.is_finite() && at.y.is_finite() && at.z.is_finite(), "{name} at {f}");
            assert!(!t.wants(f) || (0..=1 << 40).contains(&f), "{name}: a head sample at {f} counts");
        }
        for f in [i64::MIN, i64::MIN + 1, i64::MIN / 2, -(1 << 40), i64::MAX / 2, i64::MAX - 1, i64::MAX] {
            assert_eq!(t.dodge(f, RATE), Vec3::ZERO, "{name} at {f}");
        }
        // The same head as at the start of the song, a few seconds before the first one.
        let first = t.current().unwrap().frame;
        assert_eq!(t.dodge(first - 10 * RATE as i64, RATE), Vec3::ZERO, "{name}");
        assert_ne!(t.dodge(first - RATE as i64 / 4, RATE), Vec3::ZERO, "{name}");
    }
}

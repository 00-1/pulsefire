//! Replays of runs that met a wild song frame. The clock caps a garbage
//! presentation stamp at `i64::MIN` or `i64::MAX` (`clock_jumps.rs`), the
//! judge takes such an input (`wild_frames.rs`), and the run records it.
//! `Replay::from_bytes` refuses frames beyond `i64::MAX / 4`, so the saved
//! file of such a run must still load and play back to the score the
//! player saw, or the record's replay is lost.

use pulsefire_core::autoplay;
use pulsefire_core::chart::{Chart, Hand};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::judge::{Arena, Input, InputKind, Judge, Outcome};
use pulsefire_core::replay::{pose_at, HandSample, Replay};
use pulsefire_core::score::ScoreState;

const RATE: u32 = 48_000;

const WILD: [i64; 6] = [i64::MIN, i64::MIN + 1, -(i64::MAX / 4) - 1, i64::MAX / 4 + 1, i64::MAX - 1, i64::MAX];

/// Every shape, a hold, a mine and an obstacle (as in `wild_frames.rs`).
const RICH: &str = "pulsefire-chart 1\nsong s\ntitle T\nseed 0x1\ndifficulty hard\nppq 480\n\
tempo 0 120.0\ntempo 1920 116.5\nmeter 0 4/4\nlead 1.5\nwindows 30 60 100\nradius 0.4\n\
tap 960 1 L b1\ntap 960 2 R f1\nmine 1440 3 - d3\ntwin 1920 4 - b2,f2\n\
hold 2400 5 R e3 dur=960 path=e3>f3>f2\nburst 3840 6 any c2 n=4 step=120 dir=+1,-0.25\n\
armour 4800 7 any c2 n=3 step=240\nsplit 6000 8 any c2 step=240 dir=+1,+0\n\
guard 7200 9 any d2 shield=L\nobstacle 9600 beam\n";

fn hand(x: f32) -> HandSample {
    HandSample { pos: Vec3 { x, y: 1.2, z: -0.3 }, rot: [0.0, 0.0, 0.0, 1.0] }
}

/// Plays `inputs` as the game does: each edge to the judge and the replay,
/// a pose sample beside it. Returns the replay and the live score.
fn live(c: &Chart, inputs: &[Input]) -> (Replay, u64) {
    let arena = Arena::default();
    let mut judge = Judge::new(c, RATE, arena);
    let mut replay = Replay::new(c, RATE, &arena, true);
    let mut out: Vec<Outcome> = Vec::new();
    for e in inputs {
        replay.record(core::slice::from_ref(e));
        replay.record_pose(e.frame, [Some(hand(-0.2)), Some(hand(0.2))], Some(hand(0.0)), 960);
        judge.update_inputs(core::slice::from_ref(e), e.frame, &mut out);
    }
    judge.update_inputs(&[], judge.last_frame() + 2 * i64::from(RATE), &mut out);
    let mut score = ScoreState::new(c.difficulty, true);
    for o in &out {
        score.apply(o);
    }
    (replay, score.score)
}

#[test]
fn a_run_with_a_wild_input_saves_a_replay_that_loads_and_plays_back_its_score() {
    let c = Chart::parse(RICH).unwrap();
    let bot = autoplay::inputs(&Judge::new(&c, RATE, Arena::default()));
    let ray = Ray { origin: Vec3 { x: 0.0, y: 1.5, z: 0.0 }, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } };
    for kind in [InputKind::Release, InputKind::Aim, InputKind::Press, InputKind::Sync, InputKind::Head] {
        for &f in &WILD {
            // Before the song, mid hold (the bot's 8th input is an aim in the hold) and after it.
            for at in [0, 8, bot.len()] {
                let mut inputs = bot.clone();
                inputs.insert(at, Input { frame: f, hand: Hand::Right, kind, ray });
                let (mut replay, score) = live(&c, &inputs);
                let what = format!("{kind:?} at {f}, input {at}");
                let bytes = Replay::encode(&replay.header, &replay.inputs, &replay.poses);
                let mut saved = Replay::from_bytes(&bytes).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert_eq!(saved.inputs.len(), inputs.len(), "{what}: every input kept");
                assert!(saved.poses.windows(2).all(|w| w[0].frame < w[1].frame), "{what}");
                saved.verify_best(&c, score).unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert_eq!(saved.play_back(&c).unwrap().0.score, score, "{what}");
                assert_eq!(replay.verify_best(&c, score).map(|_| ()), Ok(()), "{what}: in memory");
                for &g in &WILD {
                    let _ = pose_at(&saved.poses, g, RATE);
                    let _ = pose_at(&replay.poses, g, RATE);
                }
            }
        }
    }
}

#[test]
fn a_wild_pose_frame_neither_panics_nor_breaks_the_track_order() {
    let c = Chart::parse(RICH).unwrap();
    for &f in &WILD {
        let mut r = Replay::new(&c, RATE, &Arena::default(), false);
        for k in [-2_i64, 0, 1, 2, 3] {
            r.record_pose(k * 960, [Some(hand(0.0)), None], None, 960);
            r.record_pose(f, [Some(hand(0.1)), None], None, 960);
        }
        assert_eq!(r.poses.iter().map(|p| p.frame).collect::<Vec<_>>(), [-1920, 0, 960, 1920, 2880], "pose at {f}");
        let bytes = Replay::encode(&r.header, &r.inputs, &r.poses);
        assert_eq!(Replay::from_bytes(&bytes).unwrap().poses, r.poses);
    }
}

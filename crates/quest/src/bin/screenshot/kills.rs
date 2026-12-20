//! Each kind of creature at the moment it breaks, as `kill-<kind>-<ms>.png`
//! 30 and 120 ms after its last shot: a tap's shell and torn limbs, a
//! twin's chain snapping, a burst's swarm, a hold unravelling down its path,
//! a mine's blast. Tin Carousel's creatures, the last song. Until now only a
//! plain tap's hit was pictured (`debris-hit-*`), so a burst that looked
//! wrong in the headset could not be seen in CI first.
use super::*;
use pulsefire_core::Chart;

const SONG: &str = "tin-carousel";
const HEADER: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\n";
/// Each alone, two seconds in, so it is close and nothing else breaks.
const KINDS: [(&str, &str); 7] = [
    ("pulse", "tap 1920 1 any d2"),
    ("right", "tap 1920 2 R e2"),
    ("left", "tap 1920 3 L b2.5"),
    ("twin", "twin 1920 1 - c2,e2"),
    ("burst", "burst 1920 1 L b2 n=4 step=120 dir=+1,+0"),
    ("hold", "hold 1920 1 R c2 dur=960 path=c2>e3"),
    ("mine", "mine 1920 1 - d2"),
];
const AFTER_MS: [i64; 2] = [30, 120];
/// Trigger and aim polls, as the headset sends them.
const POLL: i64 = RATE as i64 / 100;

pub(super) fn breaking(cam: &mut Camera, out: &Path) {
    for (kind, note) in KINDS {
        let chart = Chart::parse(&format!("{HEADER}{note}\n")).expect("kill chart");
        for ms in AFTER_MS {
            let mut play = Play::new(&chart, RATE, HEAD);
            play.view = pulsefire::app::view_of(&Profile::default(), SONG);
            let broke = break_it(&mut play);
            let frame = broke + ms * i64::from(RATE) / 1000;
            step_to(&mut play, broke, frame);
            let s = &play.score;
            if kind == "mine" {
                assert_eq!(s.mine_hit, 1, "{kind}: the mine was shot");
            } else {
                assert_eq!((s.miss, s.good), (0, 0), "{kind}: every part broke on its beat");
                assert!(s.perfect > 0, "{kind}: judged a hit");
            }
            let n = cam.capture(&scene_at(&play, frame), &out.join(format!("kill-{kind}-{ms}.png")));
            // The same moment had nobody fired: the creature is still there,
            // or already fleeing. What breaks must draw more than that.
            let mut idle = Play::new(&chart, RATE, HEAD);
            idle.view = pulsefire::app::view_of(&Profile::default(), SONG);
            let start = idle.judge.targets()[0].frame - i64::from(RATE);
            step_to(&mut idle, start, frame);
            let left = scene_at(&idle, frame).len();
            println!("kill-{kind}-{ms}: {n} instances, {left} unshot");
            if ms == AFTER_MS[0] {
                assert!(n > left + 8, "{kind}: breaking draws {n} instances, unshot {left}");
            }
        }
    }
}

/// Shoot every part of the creature on its beat, the hold followed to its
/// end. Gives the frame of the last shot or the hold's end.
fn break_it(play: &mut Play) -> i64 {
    let mut cues = Vec::new();
    let targets = play.judge.targets().to_vec();
    let mut last = 0;
    let mut i = 0;
    while i < targets.len() {
        let frame = targets[i].frame;
        let t = frame as f64 / f64::from(RATE);
        play.update(frame - 1, t, &mut cues);
        // Both halves of a twin at once, each by the hand on its side.
        while i < targets.len() && targets[i].frame == frame {
            let hand = match targets[i].kind {
                NoteKind::Left => Hand::Left,
                NoteKind::Right | NoteKind::Mine => Hand::Right,
                NoteKind::Any if play.judge.position(&targets[i], frame).x < 0.0 => Hand::Left,
                NoteKind::Any => Hand::Right,
            };
            play.shoot(frame, hand, aim(play, i, frame, hand), t, &mut cues);
            i += 1;
        }
        play.update(frame, t, &mut cues);
        last = frame;
    }
    if let Some(h) = play.judge.holds().first().cloned() {
        // Held until the judge lets it go, a little past its end.
        let mut f = h.start;
        while play.judge.active_hold(Hand::Right).is_some() || f < h.end {
            assert!(f < h.end + i64::from(RATE) / 5, "the hold ran to its end");
            f += POLL;
            let c = play.judge.hold_cursor(&h, f);
            let pose = HandPose { pos: HEAD, rot: math::quat_look([c.x - HEAD[0], c.y - HEAD[1], c.z - HEAD[2]]), valid: true };
            play.hold_input(f, f, [false, true], &[HandPose::default(), pose], [None; 2]);
            play.update(f, f as f64 / f64::from(RATE), &mut cues);
        }
        last = f;
    }
    last
}

/// From `f` on to `frame` a poll at a time, nothing pressed.
fn step_to(play: &mut Play, mut f: i64, frame: i64) {
    let mut cues = Vec::new();
    while f < frame {
        f = (f + POLL).min(frame);
        play.update(f, f as f64 / f64::from(RATE), &mut cues);
    }
}

fn scene_at(play: &Play, frame: i64) -> Scene {
    let t = frame as f64 / f64::from(RATE);
    let beat = t * 2.0;
    let mut scene = Scene::default();
    play.build_scene_with(frame, t, beat, None, true, &hands_for(play, frame), &mut scene);
    scene
}

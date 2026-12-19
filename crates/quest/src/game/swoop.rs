//! In a drop the targets wheel in (GAME_DESIGN §2): one bar's from the left,
//! the next bar's from the right, and the halves of a twin open outwards.
//! Each is on its own line after [`SHARE`] of its approach, long before it can
//! be hit. Drawing only: the judge knows nothing of it.

use super::Play;
use pulsefire_core::chart::cell_angles;
use pulsefire_core::judge::{Role, Target};
use pulsefire_core::modifier::Modifier;

/// How far to the side a target starts, about the player's head.
const ARC_DEG: f32 = 10.0;
/// The share of the approach it takes, as for targets a boss throws.
const SHARE: f32 = 0.4;

/// One drop of the song.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Drop {
    /// Song frames, `to` exclusive.
    pub from: i64,
    pub to: i64,
    pub bars: u32,
}

impl Drop {
    /// Bar of the drop in which `frame` falls; None outside it.
    fn bar(&self, frame: i64) -> Option<i64> {
        let len = (self.to - self.from).max(1);
        (self.from..self.to).contains(&frame).then(|| (frame - self.from) * i64::from(self.bars) / len)
    }
}

/// Degrees to the right of its line at which a target on azimuth `az` starts,
/// with `edge` the outermost lane. `twin` halves start inwards and never
/// cross; the others change sides every bar unless that leaves the field.
fn side(az: f32, edge: f32, twin: bool, bar: i64) -> f32 {
    if twin {
        return -az.signum() * az.abs().min(ARC_DEG);
    }
    let d = if bar % 2 == 0 { -ARC_DEG } else { ARC_DEG };
    if (az + d).abs() > edge { -d } else { d }
}

/// What is left of the arc at `near` (0..=1) of the approach. It leaves and
/// joins the line without a jerk.
fn ease(near: f32) -> f32 {
    let k = 1.0 - (near / SHARE).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

impl Play {
    /// Where the song drops, so that its targets swoop there.
    pub(crate) fn set_drops(&mut self, drops: impl Iterator<Item = Drop>) {
        self.drops = drops.collect();
    }

    #[cfg(test)]
    pub(crate) fn drops(&self) -> &[Drop] {
        &self.drops
    }

    /// Where a target is drawn at `near` of its approach when the judge has
    /// it at `p`. FADE is played from memory, so its targets come straight.
    /// A hold's head comes down its own tube, which does not swoop.
    pub(super) fn swooped(&self, tg: &Target, near: f32, p: [f32; 3]) -> [f32; 3] {
        let k = ease(near);
        if k <= 0.0 || self.modifier == Modifier::Fade || matches!(tg.role, Role::HoldHead { .. }) || tg.kind == pulsefire_core::chart::NoteKind::Mine {
            return p;
        }
        let Some(bar) = self.drops.iter().find_map(|d| d.bar(tg.arrive)) else { return p };
        let arena = &self.judge.arena;
        let [x, z] = [p[0] - arena.head.x, p[2] - arena.head.z];
        let edge = cell_angles(6.0, 1.0, arena.seated).0;
        let twin = matches!(tg.role, Role::TwinHalf { .. });
        let (s, c) = (k * side(x.atan2(-z).to_degrees(), edge, twin, bar)).to_radians().sin_cos();
        [arena.head.x + x * c - z * s, p[1], arena.head.z + x * s + z * c]
    }
}

#[cfg(test)]
mod tests {
    use super::super::{a, v};
    use super::*;
    use crate::math::QUAT_ID;
    use crate::game::{HandPose, Scene};
    use pulsefire_audio::song::{Song, CATALOGUE};
    use pulsefire_core::chart::{Chart, Difficulty, Hand, NoteKind};
    use pulsefire_core::geom::Ray;
    use pulsefire_core::judge::InputKind;

    const RATE: u32 = 48_000;
    const CHART: &str = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 1920 1 any d2\ntap 3840 2 any d2\nmine 4800 3 - d3\ntwin 5760 4 - c2,e2\ntap 7680 5 any d2\n";

    fn play() -> Play {
        let mut p = Play::new(&Chart::parse(CHART).unwrap(), RATE, [0.3, 1.6, -0.2]);
        // Bars 1 to 3; the last tap is past the end.
        p.set_drops([Drop { from: 96_000, to: 384_000, bars: 3 }].into_iter());
        p
    }

    /// Degrees to the right of the judge's line at `near` of the approach.
    fn off(p: &Play, i: usize, near: f32) -> f32 {
        let tg = p.judge.targets()[i];
        let f = tg.arrive - ((1.0 - near) * p.judge.lead_frames(&tg) as f32) as i64;
        let az = |q: [f32; 3]| {
            let h = p.judge.arena.head;
            (q[0] - h.x).atan2(h.z - q[2]).to_degrees()
        };
        az(p.seen_at(&tg, f)) - az(a(p.judge.position(&tg, f)))
    }

    #[test]
    fn bars_take_turns_and_twins_open_and_all_are_on_their_line_in_time() {
        let p = play();
        let start: Vec<f32> = (0..p.judge.targets().len()).map(|i| off(&p, i, 0.0)).collect();
        for (got, want) in start.iter().zip([-ARC_DEG, ARC_DEG, 0.0, ARC_DEG, -ARC_DEG, 0.0]) {
            assert!((got - want).abs() < 0.01, "{start:?}");
        }
        for i in 0..start.len() {
            for near in [SHARE, 0.7, 1.0] {
                assert!(off(&p, i, near).abs() < 1e-3, "{i} at {near}");
            }
        }
        // The shortest approach still leaves time to aim.
        assert!((1.0 - SHARE) * 1.05 / 1.3 > 0.4);
    }

    #[test]
    fn a_hold_head_comes_down_its_own_tube() {
        let src = CHART.replace("tap 1920 1 any d2", "hold 1920 1 R d2 dur=960 path=d2>f2");
        let mut p = Play::new(&Chart::parse(&src).unwrap(), RATE, [0.3, 1.6, -0.2]);
        p.set_drops([Drop { from: 96_000, to: 384_000, bars: 3 }].into_iter());
        let i = p.judge.targets().iter().position(|t| matches!(t.role, Role::HoldHead { .. })).unwrap();
        for near in [0.0, 0.2, SHARE, 1.0] {
            assert_eq!(off(&p, i, near), 0.0, "at {near}");
        }
    }

    #[test]
    fn no_arc_with_reduced_motion_or_fade() {
        for calm in [true, false] {
            let mut p = play();
            p.view.reduce_motion = calm;
            p.set_modifier(if calm { Modifier::None } else { Modifier::Fade });
            assert_eq!(off(&p, 0, 0.0), 0.0);
        }
    }

    #[test]
    fn every_song_stays_in_the_field_and_moves_smoothly() {
        for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
            let chart = Song::generate(*spec).chart(Difficulty::Expert);
            for seated in [false, true] {
                let mut p = Play::with_arena(&chart, RATE, pulsefire_core::judge::Arena { seated, ..Default::default() });
                let last = p.judge.last_frame() + 1;
                p.set_drops([Drop { from: 0, to: last, bars: spec.bars() }].into_iter());
                let edge = cell_angles(6.0, 1.0, seated).0 + 0.01;
                for tg in p.judge.targets().iter().filter(|t| t.kind != NoteKind::Mine) {
                    let lead = p.judge.lead_frames(tg);
                    let at = |f: i64| p.seen_at(tg, f);
                    let q = at(tg.arrive - lead);
                    let h = p.judge.arena.head;
                    let az = (q[0] - h.x).atan2(h.z - q[2]).to_degrees().abs();
                    assert!(az <= edge.max(tg.az.abs()), "{} {}: {az}", spec.id, tg.id);
                    // Never a leap between two frames at 72 Hz.
                    let step = i64::from(RATE) / 72;
                    for k in 0..lead / step {
                        let f = tg.arrive - lead + k * step;
                        let d = (v(at(f + step)) - v(at(f))).len();
                        assert!(d < 0.5, "{} {}: {d} m in a frame", spec.id, tg.id);
                    }
                }
            }
        }
    }

    #[test]
    fn the_scene_draws_the_arc() {
        let p = play();
        let tg = p.judge.targets()[0];
        let f = tg.arrive - p.judge.lead_frames(&tg) * 9 / 10;
        let mut sc = Scene::default();
        p.build_scene(f, 1.0, 0.0, &[HandPose { pos: [0.0, 1.3, 0.0], rot: QUAT_ID, valid: true }; 2], &mut sc);
        let near = |q: [f32; 3]| crate::enemies::bodies(&sc).filter(|b| (0..3).all(|k| (b.pos[k] - q[k]).abs() < 0.3)).count();
        assert!(near(p.seen_at(&tg, f)) > 0);
        assert_eq!(near(a(p.judge.position(&tg, f))), 0);
    }

    #[test]
    fn an_early_shot_knocks_the_target_where_it_is_seen() {
        let shoot = |seen: bool| {
            let mut p = play();
            let tg = p.judge.targets()[0];
            let f = tg.arrive - p.judge.lead_frames(&tg) * 9 / 10;
            let at = if seen { v(p.seen_at(&tg, f)) } else { p.judge.position(&tg, f) };
            let origin = p.judge.arena.head;
            p.trace_shot(f, Hand::Right, Ray { origin, dir: (at - origin).norm() }, 1.0);
            p.shell_offset(0, 1.0).iter().any(|x| *x != 0.0)
        };
        assert!(shoot(true));
        assert!(!shoot(false));
    }

    #[test]
    fn a_run_is_judged_the_same_with_swoops_and_effects_on_or_off() {
        let chart = Song::generate(*CATALOGUE.iter().find(|s| s.id == "glasswork").unwrap()).chart(Difficulty::Hard);
        let run = |show: bool| {
            let mut replay = pulsefire_core::autoplay::replay(&chart, RATE, pulsefire_core::judge::Arena::default());
            // Not a flawless run: some shots go 3 m wide and some come late.
            for (k, i) in replay.inputs.iter_mut().enumerate().filter(|(_, i)| i.kind == InputKind::Press) {
                match k % 7 {
                    0 => i.ray.dir.x += 3.0,
                    3 => i.frame += 2_000,
                    _ => {}
                }
            }
            replay.inputs.sort_by_key(|i| i.frame);
            let mut p = Play::for_watch(&chart, replay.header, false);
            p.view.reduce_motion = !show;
            let end = p.judge.last_frame() + i64::from(RATE);
            if show {
                p.set_drops([Drop { from: 0, to: end, bars: 64 }].into_iter());
            }
            let (mut next, mut cues, mut scene) = (0, Vec::new(), Scene::default());
            let mut f = -i64::from(RATE);
            while f < end {
                let t = f as f64 / f64::from(RATE);
                p.watch(&replay.inputs, &mut next, f, t, &mut cues);
                p.update(f, t, &mut cues);
                if f % 9 == 0 {
                    scene.clear();
                    p.build_scene(f, t, t * 2.0, &[HandPose::default(); 2], &mut scene);
                }
                cues.clear();
                f += i64::from(RATE) / 90;
            }
            let s = &p.score;
            let states: Vec<_> = (0..p.judge.targets().len()).map(|i| format!("{:?}", p.judge.state(i))).collect();
            ((s.score, s.max_combo, s.health.to_bits()), [s.perfect, s.great + s.good, s.miss], s.stray, states)
        };
        let (shown, plain) = (run(true), run(false));
        assert!(shown.1.iter().all(|n| *n > 0), "Perfects, other hits and misses: {:?}", shown.1);
        assert_eq!(shown, plain);
    }
}

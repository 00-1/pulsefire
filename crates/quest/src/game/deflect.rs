//! A shot at a shielded enemy's shield (GAME_DESIGN §2) is still a stray,
//! but it rings off the steel: a pale spark ring on the shield and a firmer
//! buzz than a clean miss. The player learns why it did not count and where
//! the open side is. Feedback only: the judge and the score do not change.

use super::*;

/// Where the shield stands beside the judged point, as a share of the
/// target's size: to the side and a little nearer the player. The drawing
/// and the test for a struck shield share these.
pub(super) const SHIELD_X: f32 = 1.15;
pub(super) const SHIELD_Z: f32 = 0.35;
/// The spark ring, over the target's size, and how long it lasts.
const SPARK_SCALE: f32 = 1.3;
const SPARK_SECS: f32 = 0.16;
/// Bright steel, so it never reads as a hit's white flash or a hand colour.
pub(super) const SPARK: [f32; 3] = [0.55, 0.6, 0.72];
/// A struck shield is felt between a stray (0.20) and a hit.
pub(super) const CLANG_HAPTIC: (f32, u32) = (0.38, 14);

/// Centre of the shield on `side` of a target drawn at `p`, facing `face`.
pub(super) fn centre(p: [f32; 3], face: Quat, size: f32, side: Hand) -> [f32; 3] {
    let x = if side == Hand::Left { -SHIELD_X } else { SHIELD_X };
    let o = math::quat_rotate(face, [x * size, 0.0, SHIELD_Z * size]);
    [p[0] + o[0], p[1] + o[1], p[2] + o[2]]
}

/// First contact along the controller ray. In the shield's local frame
/// each block is axis aligned. Intersect the three intervals along the ray
/// so a graze on the steel's thickness or the wider rim counts too.
fn struck(ray: Ray, c: [f32; 3], face: Quat, size: f32) -> Option<f32> {
    let inverse = math::quat_conj(face);
    let start = math::quat_rotate(inverse, a(ray.origin - v(c)));
    let dir = math::quat_rotate(inverse, a(ray.dir));
    enemies::SHIELD_BLOCKS
        .into_iter()
        .filter_map(|(offset, extent)| {
            let mut enter = 0.0f32;
            let mut exit = f32::INFINITY;
            for k in 0..3 {
                let delta = offset[k] * size - start[k];
                let half = extent[k] * size * 0.5;
                if dir[k].abs() < 1e-7 {
                    if delta.abs() > half {
                        return None;
                    }
                    continue;
                }
                let a = (delta - half) / dir[k];
                let b = (delta + half) / dir[k];
                enter = enter.max(a.min(b));
                exit = exit.min(a.max(b));
            }
            (enter > 0.0 && enter <= exit).then_some(enter)
        })
        .min_by(f32::total_cmp)
}

impl Play {
    /// Frontmost shield crossed by this press, at its corrected song frame.
    fn shield_struck(&self, press: &Input, later: &[Outcome], t: f64) -> Option<([f32; 3], f32)> {
        // A graze queues a kick before judgement. Test the steel where it
        // was before this display frame's shots pushed the shell away.
        let prior = &self.kicks[..self.kicks.partition_point(|k| k.t0 < t)];
        let live = self.live_scale(t);
        let ray = press.ray;
        // The whole poll has already been judged. The other hand may
        // have cleared a guard after this stray, advancing the judge's
        // first pending index. Look back only as far as an open window.
        let mut visible = self.judge.visible_range(press.frame);
        if !later.is_empty() {
            let earliest = press.frame - self.judge.windows.good;
            visible.start = self.judge.targets()[..visible.start].partition_point(|tg| tg.frame < earliest);
        }
        let (depth, size) = visible
            .filter_map(|i| {
                let tg = self.judge.targets()[i];
                let Form::Guard { side } = tg.form else { return None };
                if self.judge.state(i) != TargetState::Pending
                    && (press.frame < tg.frame - self.judge.lead_frames(&tg) || !later.iter().any(|o| o.note_id == Some(tg.id)))
                {
                    return None;
                }
                let TargetView { pos, size, .. } = self.target_view(&tg, press.frame, live, || Self::kick_offset(prior, i, t))?;
                let face = self.face_head(pos);
                let c = centre(pos, face, size, side);
                struck(ray, c, face, size).map(|depth| (depth, size))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        // Lift the ring slightly above the surface to avoid depth fighting.
        Some((a(ray.origin + ray.dir * depth - ray.dir.norm() * (0.01 * size)), size))
    }

    /// The clink still plays on every stray, including a shield strike.
    pub(super) fn stray_feedback(&mut self, press: &Input, outcome: usize, t: f64, cues: &mut Vec<Cue>) {
        let pan = if press.hand == Hand::Left { -0.5 } else { 0.5 };
        cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Stray, pan, gain: 0.5, variant: 0 }));
        let (amplitude, ms) = if let Some((pos, size)) = self.shield_struck(press, &self.outcomes[outcome + 1..], t) {
            self.push_fx(Fx { kind: FxKind::Shock { radius: size * SPARK_SCALE, secs: SPARK_SECS }, pos, t0: t, colour: SPARK });
            CLANG_HAPTIC
        } else {
            (0.20, 8)
        };
        cues.push(Cue::Haptic { hand: press.hand as usize, amplitude, ms });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn guard(shield: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nguard 960 1 any d2 shield={shield}\n");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    // Read the steel plate from the actual draw list. Boss armour uses
    // horizontal plates, so only the guard has these proportions.
    fn plate(p: &Play, frame: i64) -> Instance {
        let mut scene = Scene::default();
        p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut scene);
        let mut plates = scene.lists[MeshId::Cube as usize]
            .iter()
            .filter(|g| g.color[3] == 0.55 && (g.scale[0] - 0.45 * g.scale[1]).abs() < 1e-5 && (g.scale[2] - 0.11 * g.scale[1]).abs() < 1e-5);
        let steel = *plates.next().expect("drawn guard");
        assert!(plates.next().is_none());
        steel
    }

    fn position(g: &Instance) -> Vec3 {
        v([g.pos[0], g.pos[1], g.pos[2]])
    }

    fn aim(pos: [f32; 3], at: Vec3) -> HandPose {
        HandPose { pos, rot: math::quat_look(a(at - v(pos))), valid: true }
    }

    #[test]
    fn each_stray_uses_its_own_controller_ray_in_play_and_watch() {
        let mut p = guard("R");
        let frame = p.judge.targets()[0].frame - p.judge.approach_frames() * 3 / 4;
        let c = position(&plate(&p, frame));
        // Far outside the timing window. From the left the true ray hits
        // steel but its strike-distance point appears left of the guard.
        // From the right the reverse happens. Queue in reverse hand order.
        let mut cues = Vec::new();
        p.queue_shot(frame, Hand::Right, aim([0.45, 1.6, -0.3], c - v([0.8, 0.0, 0.0])), 10.0);
        p.queue_shot(frame, Hand::Left, aim([-0.45, 1.3, -0.3], c), 10.0);
        p.update(frame, 10.0, &mut cues);
        assert_eq!((p.score.score, p.score.stray), (0, 2));
        assert!(cues.contains(&Cue::Haptic { hand: 0, amplitude: CLANG_HAPTIC.0, ms: CLANG_HAPTIC.1 }));
        assert!(cues.contains(&Cue::Haptic { hand: 1, amplitude: 0.20, ms: 8 }));
        let mut watch = guard("R");
        let mut next = 0;
        watch.watch(&p.replay.inputs, &mut next, frame, 10.0, &mut Vec::new());
        assert_eq!(watch.outcomes(), p.outcomes());
        for play in [&p, &watch] {
            assert_eq!(play.fx.len(), 1);
            let spark = play.fx[0];
            assert_eq!(spark.colour, SPARK);
            assert!((v(spark.pos) - c).len() < 0.08);
        }
    }

    #[test]
    fn a_second_hand_can_clear_the_guard_in_the_same_poll() {
        for shield_first in [true, false] {
            let mut p = guard("R");
            let tg = p.judge.targets()[0];
            let steel = position(&plate(&p, tg.frame));
            let spot = p.judge.position(&tg, tg.frame);
            // The judge resolves a tied pair left first. Once the diamond
            // is gone, a second shot passes through empty space.
            for hand in [Hand::Left, Hand::Right] {
                let at = if (hand == Hand::Left) == shield_first { steel } else { spot };
                p.queue_shot(tg.frame, hand, aim(HEAD, at), 10.0);
            }
            p.update(tg.frame, 10.0, &mut Vec::new());
            let mut watch = guard("R");
            let mut next = 0;
            watch.watch(&p.replay.inputs, &mut next, tg.frame, 10.0, &mut Vec::new());
            assert_eq!(p.outcomes(), watch.outcomes());
            for play in [&p, &watch] {
                assert_eq!((play.score.stray, play.score.perfect), (1, 1));
                assert_eq!(play.fx.iter().any(|f| f.colour == SPARK), shield_first);
            }
        }
    }

    #[test]
    fn boss_throw_and_fade_move_the_shield_and_scale_its_spark() {
        for fade in [false, true] {
            let mut p = guard("L");
            let tg = p.judge.targets()[0];
            let lead = p.judge.approach_frames();
            // Halfway out of the boss, or halfway through the FADE ramp.
            let frame = tg.frame - lead * if fade { 44 } else { 80 } / 100;
            let ordinary = plate(&p, frame);
            if fade {
                p.set_modifier(Modifier::Fade);
            } else {
                p.boss = Boss::new(tg.frame, tg.frame + 1, 6);
            }
            let actual = plate(&p, frame);
            let size = actual.scale[1] * 0.5;
            let scale = if fade { 0.5 } else { 1.0 };
            assert!((size - p.judge.radius * tg.radius_scale * scale).abs() < 1e-5);
            let hand = [-0.3, 1.3, -0.4];
            // Same hand and frame. The old location must give a plain miss.
            p.queue_shot(frame, Hand::Left, aim(hand, position(&ordinary)), 10.0);
            p.queue_shot(frame, Hand::Left, aim(hand, position(&actual)), 10.0);
            let mut cues = Vec::new();
            p.update(frame, 10.0, &mut cues);
            let pulses: Vec<_> = cues
                .iter()
                .filter_map(|c| match c {
                    Cue::Haptic { amplitude, ms, .. } => Some((*amplitude, *ms)),
                    _ => None,
                })
                .collect();
            assert_eq!(pulses, [(0.20, 8), CLANG_HAPTIC], "FADE {fade}");
            assert_eq!((p.score.stray, p.fx.len()), (2, 1));
            let spark = p.fx[0];
            let FxKind::Shock { radius, .. } = spark.kind else { panic!("expected a spark") };
            assert!((radius - size * SPARK_SCALE).abs() < 1e-5);
            assert!((v(spark.pos) - position(&actual)).len() < 0.25 * size);
        }
    }

    #[test]
    fn a_graze_sees_the_previous_kick_and_never_its_own() {
        for calm in [false, true] {
            let mut p = guard("R");
            p.view.reduce_motion = calm;
            p.set_modifier(Modifier::Fade);
            let frame = p.judge.targets()[0].frame - p.judge.approach_frames() * 44 / 100;
            let home = plate(&p, frame);
            p.kicks.push(Kick { target: 0, dir: [-1.0, 0.0, 0.0], t0: 9.995 });
            let steel = plate(&p, frame);
            assert_eq!(steel.pos == home.pos, calm);
            // Aim 2 cm inside each edge. Ignoring the previous kick misses
            // the inner one. Applying the new kicks misses the outer one.
            let x = steel.scale[0] * 0.5 - 0.02;
            for side in [-x, x] {
                let at = position(&steel) + v(math::quat_rotate(steel.rot, [side, 0.0, 0.0]));
                p.queue_shot(frame, Hand::Left, aim(HEAD, at), 10.0);
            }
            assert_eq!(p.kicks.len(), 3);
            let mut cues = Vec::new();
            p.update(frame, 10.0, &mut cues);
            assert_eq!(cues.iter().filter(|c| **c == Cue::Haptic { hand: 0, amplitude: CLANG_HAPTIC.0, ms: CLANG_HAPTIC.1 }).count(), 2);
            let mut scene = Scene::default();
            p.build_scene(frame, 10.0, 0.0, &[HandPose::default(); 2], &mut scene);
            let sparks = &scene.lists[MeshId::Shock as usize];
            assert_eq!(sparks.iter().any(|s| s.color[..3] == SPARK), !calm);
        }
    }

    /// Shoot from the head at `x` target sizes to the side of the weak
    /// spot, on its beat. Returns the judgement, the cues and the sparks.
    fn shoot_at(p: &mut Play, x: f32) -> (Judgement, Vec<Cue>, usize) {
        let tg = p.judge.targets()[0];
        let frame = tg.frame;
        let at = a(p.judge.position(&tg, frame));
        let size = p.judge.radius * tg.radius_scale;
        let o = math::quat_rotate(p.face_head(at), [x * size, 0.0, 0.0]);
        let aim = [at[0] + o[0] - HEAD[0], at[1] + o[1] - HEAD[1], at[2] + o[2] - HEAD[2]];
        let mut cues = Vec::new();
        p.shoot(frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, 10.0, &mut cues);
        p.update(frame, 10.0, &mut cues);
        let sparks = p.fx.iter().filter(|f| matches!(f.kind, FxKind::Shock { .. }) && f.colour == SPARK).count();
        (p.outcomes()[0].judgement, cues, sparks)
    }

    /// The last buzz: the stray's, after the trigger's own.
    fn buzz(cues: &[Cue]) -> Option<f32> {
        cues.iter().rev().find_map(|c| match c {
            Cue::Haptic { amplitude, .. } => Some(*amplitude),
            _ => None,
        })
    }

    #[test]
    fn a_shot_at_the_shield_is_a_stray_that_rings_off_it() {
        for (shield, sign) in [("L", -1.0), ("R", 1.0)] {
            let (j, cues, sparks) = shoot_at(&mut guard(shield), sign * SHIELD_X);
            assert_eq!((j, sparks), (Judgement::Stray, 1), "shield {shield}");
            assert_eq!(buzz(&cues), Some(CLANG_HAPTIC.0));
            assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)), "still the stray clink");
        }
    }

    #[test]
    fn hidden_guards_give_only_the_plain_stray_cues() {
        for fade in [true, false] {
            let mut p = guard("R");
            if fade {
                p.set_modifier(Modifier::Fade);
            } else {
                p.fail_t = Some(10.0 - DISSOLVE_SECS - 0.1);
            }
            let (j, cues, sparks) = shoot_at(&mut p, SHIELD_X);
            assert_eq!((j, sparks, buzz(&cues)), (Judgement::Stray, 0, Some(0.20)));
        }
    }

    #[test]
    fn the_open_side_and_the_weak_spot_never_spark() {
        for (shield, sign) in [("L", -1.0), ("R", 1.0)] {
            // Wide on the open side: a plain stray.
            let (j, cues, sparks) = shoot_at(&mut guard(shield), -sign * SHIELD_X);
            assert_eq!((j, sparks, buzz(&cues)), (Judgement::Stray, 0, Some(0.20)), "shield {shield}");
            // The weak spot: a hit, no sparks.
            let (j, _, sparks) = shoot_at(&mut guard(shield), 0.0);
            assert_eq!((j, sparks), (Judgement::Perfect, 0));
        }
    }

    #[test]
    fn the_spark_sits_on_the_drawn_shield() {
        let p = guard("R");
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let size = p.judge.radius * tg.radius_scale;
        let face = p.face_head(at);
        let c = centre(at, face, size, Hand::Right);
        // Nearer the player than the weak spot, and to its right as seen.
        assert!(dot3([c[0] - at[0], c[1] - at[1], c[2] - at[2]], [HEAD[0] - at[0], 0.0, HEAD[2] - at[2]]) > 0.0);
        assert!(c[0] > at[0]);
        // Just past the slab's edge it is missed.
        let edge = |k: f32| math::quat_rotate(face, [(SHIELD_X + k * 0.45) * size, 0.0, SHIELD_Z * size]);
        let past = |k: f32| {
            let e = edge(k);
            struck(Ray { origin: v(HEAD), dir: v(at) + v(e) - v(HEAD) }, c, face, size)
        };
        assert!(past(0.9).is_some() && past(1.1).is_none());
    }
}

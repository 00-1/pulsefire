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
/// Half the steel slab's width and height (`enemies::shield`: 0.9 by 2.0),
/// as a share of the target's size.
const HALF_W: f32 = 0.45;
const HALF_H: f32 = 1.0;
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

/// The shield's centre if the line from `head` through `at` crosses its
/// front within the slab.
fn struck(head: [f32; 3], at: [f32; 3], p: [f32; 3], face: Quat, size: f32, side: Hand) -> Option<[f32; 3]> {
    let c = centre(p, face, size, side);
    let n = math::quat_rotate(face, [0.0, 0.0, 1.0]);
    let d = [at[0] - head[0], at[1] - head[1], at[2] - head[2]];
    let along = dot3(d, n);
    if along.abs() < 1e-6 {
        return None;
    }
    let s = dot3([c[0] - head[0], c[1] - head[1], c[2] - head[2]], n) / along;
    if s <= 0.0 {
        return None;
    }
    let off = [head[0] + d[0] * s - c[0], head[1] + d[1] * s - c[1], head[2] + d[2] * s - c[2]];
    let x = dot3(off, math::quat_rotate(face, [1.0, 0.0, 0.0]));
    let y = dot3(off, math::quat_rotate(face, [0.0, 1.0, 0.0]));
    (x.abs() <= HALF_W * size && y.abs() <= HALF_H * size).then_some(c)
}

impl Play {
    /// The shield a stray `o` struck, if any: of a waiting shielded target
    /// in view at the shot's frame. Returns its centre and the target's size.
    fn shield_struck(&self, o: &Outcome, t: f64) -> Option<([f32; 3], f32)> {
        let head = a(self.judge.arena.head);
        let at = a(o.pos);
        // A graze queues a kick before judgement. Test the steel where it
        // was before this display frame's shots pushed the shell away.
        let prior = &self.kicks[..self.kicks.partition_point(|k| k.t0 < t)];
        let live = self.live_scale(t);
        self.judge.visible_range(o.frame).find_map(|i| {
            let tg = self.judge.targets()[i];
            let Form::Guard { side } = tg.form else { return None };
            if self.judge.state(i) != TargetState::Pending {
                return None;
            }
            let TargetView { pos: p, size, .. } = self.target_view(&tg, o.frame, live, || Self::kick_offset(prior, i, t))?;
            struck(head, at, p, self.face_head(p), size, side).map(|c| (c, size))
        })
    }

    /// Spark ring on a struck shield. Returns the haptic for the shot.
    pub(super) fn clang(&mut self, o: &Outcome, t: f64) -> (f32, u32) {
        let Some((c, size)) = self.shield_struck(o, t) else { return (0.20, 8) };
        self.push_fx(Fx { kind: FxKind::Shock { radius: size * SPARK_SCALE, secs: SPARK_SECS }, pos: c, t0: t, colour: SPARK });
        CLANG_HAPTIC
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
        let edge = |k: f32| math::quat_rotate(face, [(SHIELD_X + k * HALF_W) * size, 0.0, SHIELD_Z * size]);
        let past = |k: f32| {
            let e = edge(k);
            struck(HEAD, [at[0] + e[0], at[1] + e[1], at[2] + e[2]], at, face, size, Hand::Right)
        };
        assert!(past(0.9).is_some() && past(1.1).is_none());
    }
}

//! An armoured enemy's plate comes off when its beat is decided
//! (GAME_DESIGN §2). Before, the plate just vanished. Now a hit flings it
//! out to the side of the field, tumbling, and a missed beat lets it slip
//! and drop. The player sees the steel go and how much is left. Feedback
//! only: the judge and the score do not change.

use super::*;

/// How long a shed plate stays in sight.
pub(super) const SHED_SECS: f32 = 0.45;
/// Plates in the air at once: two hands at the busiest armoured run.
pub(super) const MAX_SHEDS: usize = 8;
/// A hit throws the plate outwards, up and a little away from the player
/// (m/s, in the enemy's own frame), and spins it end over end (rad/s).
const FLING: [f32; 3] = [2.2, 2.0, -1.0];
const FLING_SPIN: f32 = 14.0;
/// A missed beat lets it slip off and drop.
const SLIP: [f32; 3] = [0.35, 0.0, 0.0];
const SLIP_SPIN: f32 = 4.0;
const GRAVITY: f32 = 9.8;
/// Steel and rivet glow of a worn plate, which a shed one fades from.
const STEEL_GLOW: f32 = 0.55;
const RIVET_GLOW: f32 = 0.5;

/// A plate that left its enemy at song frame `f0`. It runs on the song
/// clock ([`Play::fight_clock`]), so a pause holds it in the air and a
/// resume's count-in does not throw it again.
#[derive(Clone, Copy, Debug)]
pub(super) struct Shed {
    pos: [f32; 3],
    face: Quat,
    size: f32,
    rivets: [f32; 3],
    vel: [f32; 3],
    /// Signed end-over-end turn rate: it tips over the outer edge.
    spin: f32,
    f0: i64,
}

impl Shed {
    /// Centre, orientation and remaining scale at song frame `clock`, or
    /// `None` once it has gone.
    pub(super) fn at(&self, clock: i64, rate: u32) -> Option<([f32; 3], Quat, f32)> {
        let age = (clock - self.f0) as f32 / rate as f32;
        if !(0.0..SHED_SECS).contains(&age) {
            return None;
        }
        let pos = [
            self.pos[0] + self.vel[0] * age,
            self.pos[1] + self.vel[1] * age - 0.5 * GRAVITY * age * age,
            self.pos[2] + self.vel[2] * age,
        ];
        let face = math::quat_mul(self.face, math::quat_axis_angle([0.0, 0.0, 1.0], self.spin * age));
        // Full size for the first 60%, then it shrinks away.
        let k = ((age / SHED_SECS - 0.6) / 0.4).max(0.0);
        Some((pos, face, 1.0 - k * k))
    }
}

/// Steel and rivet glow of a plate that has shrunk to `k` of its size. The
/// glow goes out in the flat shares of `torn_tone` (docs/LOOK.md) instead of
/// following the shrink smoothly: the steel steps early and the rivets late,
/// so for half of every step the plate shows two neighbouring tones.
fn shed_glow(k: f32) -> (f32, f32) {
    let gone = 1.0 - k;
    (STEEL_GLOW * crate::torn_tone::glow(1, gone), RIVET_GLOW * crate::torn_tone::glow(0, gone))
}

pub(super) fn shed_scene(sheds: &[Shed], clock: i64, rate: u32, scene: &mut Scene) {
    for s in sheds {
        if let Some((pos, face, k)) = s.at(clock, rate) {
            let (steel, rivet) = shed_glow(k);
            enemies::plate(scene, pos, face, s.size * k, s.rivets, rivet, steel);
        }
    }
}

impl Play {
    /// The beat of an armoured part with plates still on it was decided:
    /// the plate that is no longer drawn comes off, flung by a hit or
    /// slipping on a miss. Hidden targets (FADE) and Reduce Motion shed none.
    pub(super) fn shed_plate(&mut self, o: &Outcome, t: f64) {
        if self.view.reduce_motion || !matches!(o.part, Part::Note | Part::Pip(_)) {
            return;
        }
        let hit = match o.judgement {
            Judgement::Perfect | Judgement::Great | Judgement::Good => true,
            Judgement::Miss => false,
            _ => return,
        };
        let targets = self.judge.targets();
        let Some(i) = targets.iter().position(|g| Some(g.id) == o.note_id && g.frame == o.target_frame) else { return };
        let tg = targets[i];
        let Form::Armour { left } = tg.form else { return };
        if left == 0 {
            return;
        }
        let Some(TargetView { pos, size, .. }) = self.target_view(&tg, o.frame, self.live_scale(t), || Self::kick_offset(&self.kicks, i, self.fight_clock(o.frame), self.rate)) else { return };
        let face = self.face_head(pos);
        // Plate `left - 1` is the one the next part no longer draws.
        let o_local = enemies::plate_offset(left - 1).map(|v| v * size);
        let off = math::quat_rotate(face, o_local);
        // Outwards from the middle of the field, so it never crosses the
        // targets still to come. Dead centre goes by the note id.
        let head = self.judge.arena.head;
        let out = match pos[0] - head.x {
            x if x > 1e-3 => 1.0,
            x if x < -1e-3 => -1.0,
            _ if tg.id % 2 == 0 => 1.0,
            _ => -1.0,
        };
        let (push, spin) = if hit { (FLING, FLING_SPIN) } else { (SLIP, SLIP_SPIN) };
        let vel = math::quat_rotate(face, [out * push[0], push[1], push[2]]);
        let rivets = scale3(kind_colour(tg.kind, &self.view.hands), self.view.brightness);
        if self.sheds.len() >= MAX_SHEDS {
            self.sheds.remove(0);
        }
        self.sheds.push(Shed { pos: [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]], face, size, rivets, vel, spin: -out * spin, f0: self.fight_clock(o.frame) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    /// An armoured target taking `n` more hits, a beat apart, at `cell`.
    fn armoured(n: u8, cell: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\narmour 960 1 any {cell} n={n} step=480\n");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    /// Steel plates in the draw list: wide, flat and at the steel's glow
    /// or fading from it.
    fn steel(p: &Play, frame: i64, t: f64) -> Vec<Instance> {
        let mut scene = Scene::default();
        p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut scene);
        scene.lists[MeshId::Cube as usize]
            .iter()
            .filter(|g| g.color[..3] == enemies::STEEL && g.color[3] <= STEEL_GLOW && (g.scale[1] - 0.34 / 1.75 * g.scale[0]).abs() < 1e-5)
            .copied()
            .collect()
    }

    /// Song frames in `s` seconds.
    fn secs(s: f32) -> i64 {
        (s * RATE as f32) as i64
    }

    /// Where shed plate `s` is `age` seconds after it came off.
    fn after(s: &Shed, age: f32) -> Option<([f32; 3], Quat, f32)> {
        s.at(s.f0 + secs(age), RATE)
    }

    /// Shoot part `k` dead on its beat from the head, or let it pass.
    fn decide(p: &mut Play, k: usize, shoot: bool, t: f64) {
        let tg = p.judge.targets()[k];
        let at = a(p.judge.position(&tg, tg.frame));
        let mut cues = Vec::new();
        if shoot {
            let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
            p.shoot(tg.frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
            p.update(tg.frame, t, &mut cues);
        } else {
            p.update(tg.frame + p.judge.windows.good + p.judge.windows.late_grace + 1, t, &mut cues);
        }
    }

    #[test]
    fn each_hit_sheds_the_plate_that_is_no_longer_worn() {
        let mut p = armoured(2, "f2");
        let first = p.judge.targets()[0].frame;
        let worn = steel(&p, first, 10.0);
        assert_eq!(worn.len(), 2);
        decide(&mut p, 0, true, 10.0);
        assert_eq!(p.score.perfect, 1);
        assert_eq!(p.sheds.len(), 1);
        // One still worn, one in the air where the lower one was.
        let now = steel(&p, first, 10.0);
        assert_eq!(now.len(), 2);
        let lower = worn.iter().min_by(|a, b| a.pos[1].total_cmp(&b.pos[1])).unwrap();
        // The hit's kick carries body and plate back together.
        let near = |g: &Instance| (v([g.pos[0], g.pos[1], g.pos[2]]) - v([lower.pos[0], lower.pos[1], lower.pos[2]])).len() <= KICK_M + 1e-3;
        assert_eq!(now.iter().filter(|g| near(g)).count(), 1, "it starts where it was worn");
        // A beat later the first has gone and the second comes off.
        decide(&mut p, 1, true, 10.5);
        let second = p.judge.targets()[1].frame;
        assert_eq!((p.sheds.len(), p.sheds[0].f0), (1, second));
        // The core has no plate to lose.
        decide(&mut p, 2, true, 11.0);
        assert_eq!((p.score.perfect, p.sheds.len()), (3, 0));
    }

    #[test]
    fn a_hit_flings_it_outwards_and_a_miss_lets_it_drop() {
        for (cell, out) in [("f2", 1.0), ("b2", -1.0)] {
            let mut hit = armoured(1, cell);
            decide(&mut hit, 0, true, 10.0);
            let mut miss = armoured(1, cell);
            decide(&mut miss, 0, false, 10.0);
            assert_eq!(miss.score.miss, 1);
            for (p, far) in [(&hit, true), (&miss, false)] {
                let s = p.sheds[0];
                let (start, face0, _) = after(&s, 0.0).unwrap();
                let (mid, face, k) = after(&s, 0.6 * SHED_SECS).unwrap();
                let side = (mid[0] - start[0]) * out;
                assert!(side > 0.0, "{cell}: away from the middle");
                assert_eq!(side > 0.5, far, "{cell}: only a hit throws it far");
                assert!(face != face0 && k > 0.99, "it tumbles at full size");
                assert!(after(&s, SHED_SECS).is_none());
            }
            let rise = |p: &Play| after(&p.sheds[0], 0.1).unwrap().0[1] - after(&p.sheds[0], 0.0).unwrap().0[1];
            assert!(rise(&hit) > 0.0 && rise(&miss) < 0.0, "{cell}: a hit lifts it, a miss drops it");
        }
    }

    #[test]
    fn it_shrinks_away_and_is_cleared_with_the_kicks() {
        let mut p = armoured(1, "f2");
        decide(&mut p, 0, true, 10.0);
        let first = p.judge.targets()[0].frame;
        let size = |age: f32| steel(&p, first + secs(age), 10.0).iter().map(|g| g.scale[0]).fold(0.0, f32::max);
        let worn = steel(&p, first, 10.0).len();
        assert!(size(0.4) < size(0.2));
        let gone = first + secs(SHED_SECS);
        assert_eq!(steel(&p, gone, 10.0).len(), worn - 1, "gone after {SHED_SECS} s");
        p.update(gone, 10.5, &mut Vec::new());
        assert!(p.sheds.is_empty());
    }

    /// A shed plate's steel and rivets lose their glow in the flat shares
    /// of `torn_tone` while it shrinks smoothly: full while it tumbles, then
    /// each share in order, the steel a dither ahead of the rivets, and never
    /// more than 0.19 of a share off the old fade.
    #[test]
    fn its_glow_goes_out_in_dithered_tone_steps() {
        let mut p = armoured(1, "f2");
        decide(&mut p, 0, true, 10.0);
        let s = p.sheds[0];
        let (mut steels, mut rivets, mut split) = (Vec::new(), Vec::new(), 0);
        for ms in 0..450 {
            let clock = s.f0 + i64::from(ms) * i64::from(RATE) / 1000;
            let Some((_, _, k)) = s.at(clock, RATE) else { continue };
            let mut scene = Scene::default();
            shed_scene(&p.sheds, clock, RATE, &mut scene);
            let cubes = &scene.lists[MeshId::Cube as usize];
            assert_eq!(cubes.len(), 3, "one plate and its two rivets");
            let steel = cubes[0].color[3] / STEEL_GLOW;
            let (r0, r1) = (cubes[1].color[3] / RIVET_GLOW, cubes[2].color[3] / RIVET_GLOW);
            assert_eq!(r0, r1, "both rivets alike");
            for share in [steel, r0] {
                let tones = share * crate::torn_tone::STEPS;
                assert!((tones - tones.round()).abs() < 1e-4, "{share} is a flat share");
                assert!((share - k).abs() <= 0.19 + 1e-4, "{share} near the old fade {k}");
            }
            assert!(steel <= r0, "the steel steps first");
            if steel != r0 {
                split += 1;
            }
            if k == 1.0 {
                assert_eq!((steel, r0), (1.0, 1.0), "full while it tumbles");
            }
            for (v, x) in [(&mut steels, steel), (&mut rivets, r0)] {
                assert!(v.last().is_none_or(|&l| x <= l), "it never brightens");
                if v.last() != Some(&x) {
                    v.push(x);
                }
            }
        }
        assert_eq!(steels[..4], [1.0, 0.75, 0.5, 0.25], "steel: each share once, in order");
        assert_eq!(rivets[..4], [1.0, 0.75, 0.5, 0.25], "rivets: each share once, in order");
        assert!(split > 20, "two tones side by side in {split} ms");
    }

    #[test]
    fn reduce_motion_fade_and_plain_targets_shed_nothing() {
        let mut calm = armoured(2, "f2");
        calm.view.reduce_motion = true;
        decide(&mut calm, 0, true, 10.0);
        let mut fade = armoured(2, "f2");
        fade.set_modifier(Modifier::Fade);
        decide(&mut fade, 0, true, 10.0);
        let src = "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty hard\nppq 480\ntempo 0 120.0\ntap 960 1 any f2\n";
        let mut plain = Play::new(&Chart::parse(src).unwrap(), RATE, HEAD);
        decide(&mut plain, 0, true, 10.0);
        for p in [&calm, &fade, &plain] {
            assert_eq!(p.score.perfect, 1);
            assert!(p.sheds.is_empty());
        }
    }

    #[test]
    fn the_oldest_plate_gives_way_at_the_cap() {
        let mut p = armoured(1, "f2");
        for k in 0..=MAX_SHEDS {
            let o = Outcome { note_id: Some(1), judgement: Judgement::Perfect, error: 0, hand: Some(Hand::Left), frame: p.judge.targets()[0].frame + k as i64, target_frame: p.judge.targets()[0].frame, pos: p.judge.position(&p.judge.targets()[0], 0), part: Part::Note, bullseye: false };
            p.shed_plate(&o, k as f64);
        }
        assert_eq!(p.sheds.len(), MAX_SHEDS);
        assert_eq!(p.sheds[0].f0, p.judge.targets()[0].frame + 1);
    }

    /// A pause stops the drawn frame and play while the display clock runs
    /// on: the plate hangs in the air with the targets. The resume's
    /// count-in goes back over the judged beat, and there it waits as the
    /// pause left it instead of being thrown again.
    #[test]
    fn a_pause_holds_it_in_the_air_and_the_count_in_does_not_throw_it_again() {
        let mut p = armoured(1, "f2");
        let first = p.judge.targets()[0].frame;
        decide(&mut p, 0, true, 10.0);
        let plate = |p: &Play, frame: i64, t: f64| {
            let s = steel(p, frame, t);
            assert!(s.len() <= 1, "only the shed plate is steel: {}", s.len());
            s.first().map(|g| v([g.pos[0], g.pos[1], g.pos[2]]))
        };
        // It leaves on the frame of the hit, without waiting a late grace.
        let start = plate(&p, first, 10.0).expect("in the air");
        assert!((plate(&p, first + secs(0.02), 10.02).unwrap() - start).len() > 0.02, "it moves straight away");
        // Paused part way.
        let paused = first + secs(0.2);
        p.update(paused, 10.2, &mut Vec::new());
        let held = plate(&p, paused, 10.2).unwrap();
        assert!((held - start).len() > 0.3);
        assert_eq!(plate(&p, paused, 40.2), Some(held), "thirty seconds paused hold it");
        assert_eq!(p.sheds.len(), 1);
        // The count-in starts beats back and plays up to the pause.
        for back in [secs(2.0), secs(1.0), secs(0.1)] {
            p.update(paused - back, 41.0, &mut Vec::new());
            assert_eq!(plate(&p, paused - back, 41.0), Some(held), "{back} frames back it waits");
        }
        // Past the pause it flies on and is gone in time.
        let on = plate(&p, paused + secs(0.1), 42.0).unwrap();
        assert!((on - held).len() > 0.05);
        let gone = first + secs(SHED_SECS);
        assert_eq!(plate(&p, gone, 42.3), None);
        p.update(gone, 42.3, &mut Vec::new());
        assert!(p.sheds.is_empty());
    }
}

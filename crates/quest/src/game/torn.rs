//! A shot creature's moving parts come off whole (GAME_DESIGN §8). Before,
//! wings, rotors, tails and sails broke into the same voxels as the body.
//! Now they fly off as they were drawn at the hit, each out over its own
//! side, twirling over its outer edge, and fall and shrink away while the
//! body's voxels fly. A Perfect's hit-stop holds them a moment first. Same
//! meshes and colours as the living creature; nothing flies at the player.
//! Drawing only: the judge and the score do not change.

use super::*;

/// How long a torn limb stays in sight: within a hit's debris life.
pub(super) const TORN_SECS: f32 = 0.45;
/// Limbs in the air at once: a pair each from eight shots in [`TORN_SECS`].
pub(super) const MAX_TORN: usize = 16;
/// Thrown out over its own side, up, and away from the player (m/s).
const OUT: f32 = 2.4;
const UP: f32 = 1.5;
/// Least speed away from the player. The fall adds this per unit of the
/// line of sight's rise, so a limb above the eye never drops back nearer.
const AWAY: f32 = 1.0;
const FALL_AWAY: f32 = 9.8 * TORN_SECS;
/// Twirl about the line of sight, over the outer edge (rad/s).
const SPIN: f32 = 11.0;
const GRAVITY: f32 = 9.8;

/// One limb that left its creature at display time `t0`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Torn {
    mesh: usize,
    inst: Instance,
    vel: [f32; 3],
    /// Unit line of sight through the creature: the twirl's axis.
    along: [f32; 3],
    /// Signed twirl rate.
    spin: f32,
    /// Hangs still this long first (a Perfect's hit-stop).
    hold: f32,
    t0: f64,
}

impl Torn {
    /// The limb as drawn at display time `t`, `None` once it has gone.
    pub(super) fn at(&self, t: f64) -> Option<Instance> {
        let age = (t - self.t0) as f32;
        if !(0.0..TORN_SECS).contains(&age) {
            return None;
        }
        let fly = (age - self.hold).max(0.0);
        let p = self.inst.pos;
        let pos = [p[0] + self.vel[0] * fly, p[1] + self.vel[1] * fly - 0.5 * GRAVITY * fly * fly, p[2] + self.vel[2] * fly, p[3]];
        let rot = math::quat_mul(math::quat_axis_angle(self.along, self.spin * fly), self.inst.rot);
        // Full size for the first 60%, then it shrinks away; its glow goes
        // in tone steps as it flies, the two sides of a pair dithered.
        let k = ((age / TORN_SECS - 0.6) / 0.4).max(0.0);
        let size = 1.0 - k * k;
        let s = self.inst.scale;
        let c = self.inst.color;
        let glow = crate::torn_tone::glow(usize::from(self.spin > 0.0), age / TORN_SECS);
        Some(Instance { pos, scale: [s[0] * size, s[1] * size, s[2] * size, s[3]], rot, color: [c[0], c[1], c[2], c[3] * glow] })
    }
}

pub(super) fn torn_scene(torn: &[Torn], t: f64, scene: &mut Scene) {
    for l in torn {
        if let Some(i) = l.at(t) {
            scene.add(l.mesh, i);
        }
    }
}

/// Where a guard's owner is drawn: leaning out from behind its shield, as
/// `build_scene` places it. Any other creature stands on its point `p`.
fn guard_body(form: Form, p: [f32; 3], face: Quat, size: f32) -> [f32; 3] {
    let Form::Guard { side } = form else { return p };
    let sign = if side == Hand::Left { -1.0 } else { 1.0 };
    let o = math::quat_rotate(face, [sign * GUARD_BODY * size, 0.0, -0.5 * size]);
    [p[0] + o[0], p[1] + o[1], p[2] + o[2]]
}

/// Velocity of a limb on `side` of a creature facing `face`, seen along `along`.
fn throw(face: Quat, side: f32, along: [f32; 3]) -> [f32; 3] {
    let out = math::quat_rotate(face, [side * OUT, 0.0, 0.0]);
    let vel = [out[0], out[1] + UP, out[2]];
    let least = AWAY + FALL_AWAY * along[1].max(0.0);
    let add = (least - dot3(vel, along)).max(0.0);
    [0, 1, 2].map(|i| vel[i] + add * along[i])
}

impl Play {
    /// The first half of a twin broke: its own limbs come off, not the
    /// other half's, which the next hand has yet to shoot.
    pub(super) fn tear_half(&mut self, o: &Outcome, t: f64) {
        let targets = self.judge.targets();
        let from = targets.partition_point(|g| g.frame < o.target_frame);
        let half = targets[from..].iter().take_while(|g| g.frame == o.target_frame).find(|g| Some(g.id) == o.note_id && o.hand.is_some_and(|h| g.kind.accepts(h))).copied();
        if let Some(tg) = half {
            self.tear_limbs(o, &tg, 0.0, t);
        }
    }

    /// The last hit on `tg` broke it: the limbs it was drawn with come off.
    /// A beaten guard's owner sheds them from where it leaned out from
    /// behind its shield, as the shield topples. Plates still to shed, mites and
    /// Reduce Motion keep theirs (they have none, or the body stays).
    pub(super) fn tear_limbs(&mut self, o: &Outcome, tg: &Target, hold: f32, t: f64) {
        if self.view.reduce_motion || matches!(tg.role, Role::Pip(_)) || !matches!(tg.form, Form::Plain | Form::Splitter | Form::Armour { left: 0 } | Form::Guard { .. }) {
            return;
        }
        let targets = self.judge.targets();
        // In order of time, and few share a frame.
        let from = targets.partition_point(|g| g.frame < tg.frame);
        let Some(i) = targets[from..].iter().position(|g| g.id == tg.id && g.frame == tg.frame && g.sub == tg.sub).map(|k| from + k) else { return };
        let live = self.live_scale(t);
        let Some(TargetView { pos, size, to_hit, vis, .. }) = self.target_view(tg, o.frame, live, || Self::kick_offset(&self.kicks, i, self.fight_clock(o.frame), self.rate)) else { return };
        let s = self.species(tg);
        let body = kind_colour(tg.kind, &self.view.hands);
        let face = self.face_head(pos);
        let st = Stance {
            pos: guard_body(tg.form, pos, face, size),
            face,
            size,
            body: scale3(body, self.view.brightness),
            trim: scale3(enemies::trim(self.view.theme, s, body, &self.view.hands), self.view.brightness),
            glow: core_glow(to_hit) * live * vis,
            beat: Some(self.tempo.beat_at_seconds(o.frame as f64 / f64::from(self.rate))),
            id: tg.id,
        };
        let along = self.away(st.pos);
        for l in enemies::limbs(s, &st, Some(to_hit)).into_iter().flatten() {
            if self.torn.len() >= MAX_TORN {
                self.torn.remove(0);
            }
            let vel = throw(st.face, l.side, along);
            self.torn.push(Torn { mesh: l.mesh, inst: l.inst, vel, along, spin: -l.side * SPIN, hold, t0: t });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BASE_MESHES;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    /// A plain tap on its beat in song `theme`, at `cell`.
    fn tap(theme: u8, cell: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any {cell}\n");
        let mut p = Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD);
        p.view.theme = theme;
        p
    }

    /// Instances of limb meshes (not bodies) in the draw list.
    fn limb_instances(scene: &Scene) -> Vec<Instance> {
        scene.lists[BASE_MESHES + enemies::SPECIES..BASE_MESHES + enemies::ENEMY_MESHES].iter().flatten().copied().collect()
    }

    /// Shoot the tap dead on its beat from the head.
    fn shoot(p: &mut Play, t: f64) {
        let tg = p.judge.targets()[0];
        let at = a(p.judge.position(&tg, tg.frame));
        let mut cues = Vec::new();
        let aim = [at[0] - HEAD[0], at[1] - HEAD[1], at[2] - HEAD[2]];
        p.shoot(tg.frame, Hand::Left, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
        p.update(tg.frame, t, &mut cues);
    }

    /// The first song whose species for note 1 has a pair of limbs, and how many.
    fn limbed() -> (u8, usize) {
        let theme = (0..13u8).find(|&th| enemies::limbs(enemies::common(th, 1), &stance(), None).iter().all(Option::is_some)).expect("a biome with a winged common creature");
        (theme, 2)
    }

    fn stance() -> Stance {
        Stance { pos: [0.0, 1.6, -6.0], face: math::QUAT_ID, size: 0.3, body: [1.0; 3], trim: [0.5; 3], glow: 0.5, beat: Some(0.0), id: 1 }
    }

    #[test]
    fn a_shot_creatures_limbs_come_off_where_they_were_and_fly_out_over_their_own_sides() {
        let (theme, n) = limbed();
        let mut p = tap(theme, "f2");
        let tg = p.judge.targets()[0];
        let frame = tg.frame;
        let t = 2.0;
        // As drawn just before the shot.
        let mut before = Scene::default();
        p.build_scene(frame, t, p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE)), &[HandPose::default(); 2], &mut before);
        let drawn = limb_instances(&before);
        assert_eq!(drawn.len(), n);
        shoot(&mut p, t);
        assert_eq!(p.torn.len(), n, "every limb comes off");
        let first: Vec<Instance> = p.torn.iter().map(|l| l.at(t).expect("there at the hit")).collect();
        for (l, d) in first.iter().zip(&drawn) {
            assert!((0..3).all(|k| (l.pos[k] - d.pos[k]).abs() < KICK_M + 0.02), "starts where it was drawn: {:?} {:?}", l.pos, d.pos);
            assert_eq!(l.pos[3], d.pos[3], "same trim");
        }
        // Each flies out over its own side of the creature.
        let centre = a(p.judge.position(&tg, frame));
        let right = math::quat_rotate(p.face_head(centre), [1.0, 0.0, 0.0]);
        let later = t + 0.2;
        for l in &p.torn {
            let (from, to) = (l.at(t).unwrap().pos, l.at(later).unwrap().pos);
            let side = dot3([0, 1, 2].map(|k| from[k] - centre[k]), right);
            let moved = dot3([0, 1, 2].map(|k| to[k] - from[k]), right);
            assert!(side * moved > 0.0 && moved.abs() > 0.2, "out over its side: {side} {moved}");
        }
        // The two of a pair twirl opposite ways.
        assert!(p.torn[0].spin * p.torn[1].spin < 0.0);
    }

    #[test]
    fn a_beaten_guards_owner_sheds_its_limbs_from_behind_its_shield() {
        let guard = |theme: u8, cell: &str, shield: &str| {
            let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nguard 960 1 any {cell} shield={shield}\n");
            let mut p = Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD);
            p.view.theme = theme;
            p
        };
        let drawn = |p: &Play| {
            let frame = p.judge.targets()[0].frame;
            let mut s = Scene::default();
            p.build_scene(frame, 2.0, p.tempo.beat_at_seconds(frame as f64 / f64::from(RATE)), &[HandPose::default(); 2], &mut s);
            limb_instances(&s)
        };
        let theme = (0..13u8).find(|&th| !drawn(&guard(th, "f2", "R")).is_empty()).expect("a biome whose guard has limbs");
        for (cell, shield) in [("f2", "R"), ("f2", "L"), ("b2", "L"), ("c3", "R")] {
            let mut p = guard(theme, cell, shield);
            let before = drawn(&p);
            let tg = p.judge.targets()[0];
            let spot = a(p.judge.position(&tg, tg.frame));
            shoot(&mut p, 2.0);
            assert_eq!((p.score.perfect, p.topples.len()), (1, 1), "{cell} {shield}: beaten, its shield falls");
            assert_eq!(p.torn.len(), before.len(), "{cell} {shield}: every limb comes off");
            // Each starts where it was drawn, on the owner leaning out from
            // behind its shield: to the shield's side of the weak spot, and
            // further from the player.
            let right = math::quat_rotate(p.face_head(spot), [1.0, 0.0, 0.0]);
            let side = if shield == "R" { 1.0 } else { -1.0 };
            let along = p.away(spot);
            let mut mid = [0.0f32; 3];
            for (l, d) in p.torn.iter().zip(&before) {
                let now = l.at(2.0).expect("there at the hit");
                assert!((0..3).all(|k| (now.pos[k] - d.pos[k]).abs() < KICK_M + 0.02), "{cell} {shield}: {:?} {:?}", now.pos, d.pos);
                (0..3).for_each(|k| mid[k] += (now.pos[k] - spot[k]) / p.torn.len() as f32);
                // And never comes at the player.
                let far = |t: f64| dot3([0, 1, 2].map(|k| l.at(t).unwrap().pos[k] - HEAD[k]), l.along);
                assert!(far(2.3) >= far(2.0) - 1e-4, "{cell} {shield}");
            }
            assert!(dot3(mid, right) * side > 0.0, "{cell} {shield}: on the shield's side, {mid:?}");
            assert!(dot3(mid, along) > 0.0, "{cell} {shield}: behind the weak spot, {mid:?}");
        }
        // A miss leaves the owner to flee whole; Reduce Motion tears nothing.
        let mut miss = guard(theme, "f2", "R");
        let tg = miss.judge.targets()[0];
        miss.update(tg.frame + miss.judge.windows.good + miss.judge.windows.late_grace + 1, 2.0, &mut Vec::new());
        assert_eq!((miss.score.miss, miss.torn.len()), (1, 0));
        let mut calm = guard(theme, "f2", "R");
        calm.view.reduce_motion = true;
        shoot(&mut calm, 2.0);
        assert!(calm.torn.is_empty());
    }

    #[test]
    fn limbs_are_as_faint_as_the_creature_they_left() {
        let (theme, n) = limbed();
        let glow = |fade: bool| {
            let mut p = tap(theme, "f2");
            if fade {
                p.set_modifier(Modifier::Fade);
            }
            // Early, while FADE still shows some of it.
            let tg = p.judge.targets()[0];
            let early = Outcome { note_id: Some(tg.id), judgement: Judgement::Good, error: 0, hand: Some(Hand::Left), frame: tg.frame - p.judge.approach_frames() * 2 / 5, target_frame: tg.frame, pos: p.judge.position(&tg, tg.frame), part: Part::Note, bullseye: false };
            p.tear_limbs(&early, &tg, 0.0, 1.0);
            assert_eq!(p.torn.len(), n);
            let mut s = Scene::default();
            p.torn.iter().for_each(|l| s.add(l.mesh, l.at(1.0).unwrap()));
            limb_instances(&s)[0].color[3]
        };
        assert!(glow(true) < glow(false) * 0.9, "{} {}", glow(true), glow(false));
        // Gone with everything else once a failed run has dissolved.
        let mut p = tap(theme, "f2");
        shoot(&mut p, 1.0);
        p.fail_t = Some(1.05 - DISSOLVE_SECS);
        let mut s = Scene::default();
        p.build_scene(p.judge.targets()[0].frame, 1.1, 0.0, &[HandPose::default(); 2], &mut s);
        assert!(!p.torn.is_empty() && limb_instances(&s).is_empty());
    }

    /// A pair's glow goes in the flat tones of `torn_tone`, its two sides
    /// stepping at different moments, and is dark by the end.
    #[test]
    fn a_pairs_glow_goes_in_dithered_tone_steps() {
        let (theme, n) = limbed();
        let mut p = tap(theme, "c2");
        shoot(&mut p, 1.0);
        assert_eq!(p.torn.len(), n);
        let full: Vec<f32> = p.torn.iter().map(|l| l.at(1.0).unwrap().color[3]).collect();
        assert!(full.iter().all(|g| *g > 0.0), "glowing as they come off: {full:?}");
        let (mut tones, mut mixed) = (Vec::new(), 0);
        for i in 0..45 {
            let t = 1.0 + f64::from(i) * 0.01;
            let shares: Vec<f32> = p.torn.iter().zip(&full).map(|(l, g)| l.at(t).unwrap().color[3] / g).collect();
            for s in &shares {
                let tone = (s * crate::torn_tone::STEPS).round() / crate::torn_tone::STEPS;
                assert!((s - tone).abs() < 1e-4, "a flat tone, not {s}");
                if !tones.contains(&tone) {
                    tones.push(tone);
                }
            }
            if shares[0] != shares[1] {
                mixed += 1;
            }
        }
        assert!(tones.len() >= 4, "steps down through the tones: {tones:?}");
        assert!(mixed > 10, "the two sides step apart in {mixed} frames");
    }

    #[test]
    fn torn_limbs_never_come_at_the_player_shrink_away_and_reduce_motion_keeps_them() {
        let (theme, n) = limbed();
        // High and low in the field, left and right.
        for cell in ["a1", "f1", "a3", "f3", "c2"] {
            let mut p = tap(theme, cell);
            shoot(&mut p, 1.0);
            assert_eq!(p.torn.len(), n, "{cell}");
            let head = HEAD;
            for l in &p.torn {
                let start = l.at(1.0).unwrap();
                let mut last = f32::MIN;
                for i in 0..45 {
                    let now = l.at(1.0 + f64::from(i) * 0.01).expect("still there");
                    let far = dot3([0, 1, 2].map(|k| now.pos[k] - head[k]), l.along);
                    assert!(far >= last - 1e-4, "{cell}: comes nearer at {i}");
                    last = far;
                    if i > 30 {
                        assert!(now.scale[0] < start.scale[0], "shrinks");
                    }
                }
                assert!(l.at(1.0 + f64::from(TORN_SECS)).is_none());
                assert!(TORN_SECS <= crate::debris::MAX_SECS);
            }
            // Drawn into the scene, then gone.
            let mut s = Scene::default();
            torn_scene(&p.torn, 1.1, &mut s);
            assert_eq!(limb_instances(&s).len(), n);
            let mut s = Scene::default();
            torn_scene(&p.torn, 1.0 + f64::from(TORN_SECS), &mut s);
            assert!(limb_instances(&s).is_empty());
        }
        let mut calm = tap(theme, "c2");
        calm.view.reduce_motion = true;
        shoot(&mut calm, 1.0);
        assert!(calm.torn.is_empty());
    }

    #[test]
    fn a_limbless_creature_tears_nothing_and_the_air_holds_at_most_max_torn() {
        let bare = (0..13u8).find(|&th| enemies::limbs(enemies::common(th, 1), &stance(), None).iter().all(Option::is_none)).expect("a biome with a limbless common creature");
        let mut p = tap(bare, "c2");
        shoot(&mut p, 1.0);
        assert!(p.torn.is_empty());
        // The oldest go first when the air is full.
        let (theme, _) = limbed();
        let mut p = tap(theme, "c2");
        let mut q = tap(theme, "c2");
        shoot(&mut q, 0.0);
        // Still in the air when the next creature breaks.
        p.torn = vec![Torn { t0: 0.9, ..q.torn[0] }; MAX_TORN];
        shoot(&mut p, 1.0);
        assert_eq!(p.torn.len(), MAX_TORN);
        assert_eq!(p.torn.iter().filter(|l| l.t0 == 1.0).count(), 2, "the newest pair in, the oldest out");
    }

    /// Faster than any chart: a shot every 60 ms. No limb may go while it is
    /// still at its full size, and the list made with the run never grows.
    #[test]
    fn a_dense_stream_cuts_no_limb_short() {
        let (theme, n) = limbed();
        let mut notes = String::new();
        // Every one the winged species of note 1.
        let ids = (1..).filter(|&id| enemies::common(theme, id) == enemies::common(theme, 1));
        for (k, id) in ids.take(16).enumerate() {
            notes += &format!("tap {} {id} any {}\n", 960 + k * 240, ["c2", "d2"][k % 2]);
        }
        let mut p = Play::new(&Chart::parse(&format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty expert\nppq 480\ntempo 0 120.0\n{notes}")).unwrap(), RATE, HEAD);
        p.view.theme = theme;
        let made = p.torn.capacity();
        let shots: Vec<Target> = p.judge.targets().to_vec();
        assert_eq!(shots.len(), 16);
        let mut most = 0;
        for (k, tg) in shots.iter().enumerate() {
            let t = 1.0 + 0.06 * k as f64;
            p.torn.retain(|l| l.at(t).is_some());
            let before: Vec<f64> = p.torn.iter().map(|l| l.t0).collect();
            let hit = Outcome { note_id: Some(tg.id), judgement: Judgement::Great, error: 0, hand: Some(Hand::Left), frame: tg.frame, target_frame: tg.frame, pos: p.judge.position(tg, tg.frame), part: Part::Note, bullseye: false };
            p.tear_limbs(&hit, tg, 0.0, t);
            for t0 in before.iter().filter(|&&t0| t - t0 < 0.6 * f64::from(TORN_SECS)) {
                let count = |list: &mut dyn Iterator<Item = f64>| list.filter(|x| x == t0).count();
                assert_eq!(count(&mut p.torn.iter().map(|l| l.t0)), count(&mut before.iter().copied()), "cut short at shot {k}");
            }
            most = most.max(p.torn.len());
        }
        assert!(most > 4 * n, "only {most} in the air: the stream tests nothing");
        assert!(made >= MAX_TORN && p.torn.capacity() == made, "grew from {made}");
    }

    #[test]
    fn each_half_of_a_twin_loses_its_own_limbs_as_it_is_shot() {
        let (theme, n) = limbed();
        let mut p = Play::new(&Chart::parse("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntwin 960 1 - b2,e2\n").unwrap(), RATE, HEAD);
        p.view.theme = theme;
        let halves: Vec<Target> = p.judge.targets().to_vec();
        assert_eq!(halves.len(), 2);
        let mut cues = Vec::new();
        let frame = halves[0].frame;
        for (k, (tg, hand)) in halves.iter().zip([Hand::Left, Hand::Right]).enumerate() {
            let t = 1.0 + 0.02 * k as f64;
            let now = frame + 960 * k as i64;
            let at = a(p.judge.position(tg, now));
            let aim = [0, 1, 2].map(|i| at[i] - HEAD[i]);
            p.shoot(now, hand, HandPose { pos: HEAD, rot: math::quat_look(aim), valid: true }, t, &mut cues);
            p.update(now, t, &mut cues);
            let new: Vec<_> = p.torn.iter().filter(|l| l.t0 == t).collect();
            assert_eq!(new.len(), n, "half {k}");
            let other = a(p.judge.position(&halves[1 - k], now));
            let far = |from: [f32; 3], to: [f32; 4]| (0..3).map(|i| (from[i] - to[i]).powi(2)).sum::<f32>();
            assert!(new.iter().all(|l| far(at, l.inst.pos) < far(other, l.inst.pos)), "off its own half");
        }
    }
}

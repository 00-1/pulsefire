//! A creature nobody shot gets away (GAME_DESIGN §8). Before, a missed
//! target only crumbled into grey blocks where it had been. Now the creature
//! itself, greyed, turns tail and flees: up, out over its own side of the
//! field and away from the player, wings or rotor going fast,
//! shrinking away within [`FLEE_SECS`]. The grey blocks and the red MISS stay
//! where it was. Burst mites, splitter shards, an armoured one with plates still to come
//! and mines do not flee; nothing comes at the player. Drawing only: the judge
//! and the score do not change, and Reduce Motion leaves it out. It runs on
//! the song clock ([`Play::fight_clock`]), so a pause holds it in flight and
//! a resume's count-in does not send it off again.
//!
//! Its glow goes out in the flat shares of `torn_tone` (docs/LOOK.md), not
//! smoothly: one fleeing to its right steps a dither ahead of one fleeing to
//! its left, so a twin's two halves show two neighbouring tones while it
//! still shrinks smoothly.

use super::*;

/// How long a fleeing creature stays in sight.
pub(super) const FLEE_SECS: f32 = 0.4;
/// Fleeing at once: both halves of a twin, twice over.
pub(super) const MAX_FLEEING: usize = 4;
/// It has turned its back after this long.
const TURN_SECS: f32 = 0.12;
/// Starting speed (m/s): out over its side, up, and away from the player.
const OUT: f32 = 1.1;
const UP: f32 = 1.3;
const AWAY: f32 = 1.6;
/// It speeds up as it goes: the way gone after `age` is `age + DASH * age²`.
const DASH: f32 = 2.0;
/// Its wings beat this many of the song's beats a second while it flees.
const FLAP: f64 = 5.0;
/// How much of its colour turns to the grey of a missed target.
const GREYED: f32 = 0.7;
const GREY: [f32; 3] = [0.35, 0.35, 0.4];

/// One creature that got away at song frame `f0`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fleeing {
    species: Species,
    /// As it stood when it got away, already greyed.
    from: Stance,
    vel: [f32; 3],
    /// 1 when it flees to its right (seen from the player), -1 to its left.
    side: f32,
    /// The song's beat when it got away.
    beat: f64,
    f0: i64,
}

impl Fleeing {
    /// How it stands at song frame `clock`, `None` once it has gone.
    pub(super) fn at(&self, clock: i64, rate: u32) -> Option<Stance> {
        let age = (clock - self.f0) as f32 / rate as f32;
        if !(0.0..FLEE_SECS).contains(&age) {
            return None;
        }
        let gone = age + DASH * age * age;
        let p = self.from.pos;
        let pos = [0, 1, 2].map(|k| p[k] + self.vel[k] * gone);
        // Turns its back towards the side it flees to.
        let u = (age / TURN_SECS).min(1.0);
        let turn = self.side * std::f32::consts::PI * u * u * (3.0 - 2.0 * u);
        let face = math::quat_mul(self.from.face, math::quat_axis_angle([0.0, 1.0, 0.0], turn));
        // Shrinks from the start: it must not hide the next target.
        let k = age / FLEE_SECS;
        let size = self.from.size * (1.0 - k) * (1.0 - 0.4 * k);
        Some(Stance { pos, face, size, glow: self.from.glow * self.glow_share(k), beat: Some(self.beat + f64::from(age) * FLAP), ..self.from })
    }
}

impl Fleeing {
    /// Share of its glow left at `k` of its flight: a flat share of
    /// `torn_tone`, the right-fleeing side stepping early.
    fn glow_share(&self, k: f32) -> f32 {
        crate::torn_tone::glow(usize::from(self.side > 0.0), k)
    }
}

pub(super) fn fleeing_scene(fleeing: &[Fleeing], clock: i64, rate: u32, scene: &mut Scene) {
    for f in fleeing {
        if let Some(st) = f.at(clock, rate) {
            enemies::draw(scene, f.species, &st);
        }
    }
}

/// Starting velocity of a creature fleeing to `side` of `right`, seen along `along`.
fn dash(right: [f32; 3], side: f32, along: [f32; 3]) -> [f32; 3] {
    let vel = [side * OUT * right[0] + AWAY * along[0], side * OUT * right[1] + UP + AWAY * along[1], side * OUT * right[2] + AWAY * along[2]];
    // Below the eye, climbing would bring it nearer: add speed away.
    let add = (AWAY - dot3(vel, along)).max(0.0);
    [0, 1, 2].map(|k| vel[k] + add * along[k])
}

pub(super) fn grey(c: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|k| c[k] + (GREY[k] - c[k]) * GREYED)
}

impl Play {
    /// A whole note `o` expired unshot: each creature of it still there
    /// flees: not pips, plates still to come, mines or under Reduce Motion.
    /// The miss that ends a run is the last to flee (`judged` stops there).
    pub(super) fn flee(&mut self, o: &Outcome, t: f64) {
        let Some(id) = o.note_id else { return };
        if self.view.reduce_motion {
            return;
        }
        let beat = self.tempo.beat_at_seconds(o.frame as f64 / f64::from(self.rate));
        let head = a(self.judge.arena.head);
        // In order of their frames, so this is the chord alone.
        let first = self.judge.targets().partition_point(|tg| tg.frame < o.target_frame);
        for i in first..self.judge.targets().len() {
            let tg = self.judge.targets()[i];
            if tg.frame > o.target_frame {
                break;
            }
            // An armoured one's later beats are pips too: it flees on its last.
            let creature = tg.kind != NoteKind::Mine
                && match tg.form {
                    Form::Armour { left } => left == 0,
                    _ => !matches!(tg.role, Role::Pip(_)),
                };
            if tg.id != id || !creature || self.judge.state(i) != TargetState::Done(Judgement::Miss) {
                continue;
            }
            let Some(TargetView { pos, size, .. }) = self.target_view(&tg, o.frame, self.live_scale(t), || Self::kick_offset(&self.kicks, i, self.fight_clock(o.frame), self.rate)) else { continue };
            let face = self.face_head(pos);
            // A guard's owner stands beside its weak spot.
            let pos = match tg.form {
                Form::Guard { side } => {
                    let sign = if side == Hand::Left { -1.0 } else { 1.0 };
                    let o = math::quat_rotate(face, [sign * GUARD_BODY * size, 0.0, -0.5 * size]);
                    [pos[0] + o[0], pos[1] + o[1], pos[2] + o[2]]
                }
                _ => pos,
            };
            let s = self.species(&tg);
            let body = kind_colour(tg.kind, &self.view.hands);
            let trim = enemies::trim(self.view.theme, s, body, &self.view.hands);
            let from = Stance {
                pos,
                face,
                size,
                body: scale3(grey(body), self.view.brightness),
                trim: scale3(grey(trim), self.view.brightness),
                glow: 0.2,
                beat: Some(beat),
                id: tg.id,
            };
            // Out to the side of the field it stood on (the field lies along -Z).
            let right = math::quat_rotate(face, [1.0, 0.0, 0.0]);
            let off = pos[0] - head[0];
            let side = if off.abs() > 0.05 { off.signum() } else if tg.id % 2 == 0 { 1.0 } else { -1.0 };
            if self.fleeing.len() >= MAX_FLEEING {
                self.fleeing.remove(0);
            }
            let f0 = self.fight_clock(o.frame);
            self.fleeing.push(Fleeing { species: s, from, vel: dash(right, side, self.away(pos)), side, beat, f0 });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::BASE_MESHES;

    const RATE: u32 = 48_000;
    const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

    fn chart(notes: &str) -> Play {
        let src = format!("pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\n{notes}");
        Play::new(&Chart::parse(&src).unwrap(), RATE, HEAD)
    }

    /// Let every target expire, from display time `t`, stopping on the
    /// frame the last is called: what fled is still in flight.
    fn expire(p: &mut Play, t: f64) {
        let mut cues = Vec::new();
        let mut f = p.judge.targets()[0].frame;
        while (0..p.judge.targets().len()).any(|i| !matches!(p.judge.state(i), TargetState::Done(_))) {
            f += 48;
            p.update(f, t, &mut cues);
        }
    }

    fn secs(s: f64) -> i64 {
        (s * f64::from(RATE)).round() as i64
    }

    /// How `f` stands `s` seconds of song after it got away.
    fn at(f: &Fleeing, s: f64) -> Option<Stance> {
        f.at(f.f0 + secs(s), RATE)
    }

    fn bodies(scene: &Scene) -> Vec<Instance> {
        scene.lists[BASE_MESHES..BASE_MESHES + enemies::SPECIES].iter().flatten().copied().collect()
    }

    #[test]
    fn a_missed_creature_turns_tail_and_flees_out_over_its_side_greyed() {
        for (cell, out) in [("a2", -1.0), ("f2", 1.0)] {
            let mut p = chart(&format!("tap 960 1 any {cell}\n"));
            let tg = p.judge.targets()[0];
            expire(&mut p, 2.0);
            assert_eq!(p.fleeing.len(), 1, "{cell}");
            let f = p.fleeing[0];
            assert_eq!(f.species, p.species(&tg));
            assert_eq!(f.side, out, "{cell}: flees over the side it stood on");
            // It stands where it was drawn, its back turned once it has turned.
            let start = at(&f, 0.0).unwrap();
            assert!((0..3).all(|k| (start.pos[k] - f.from.pos[k]).abs() < 1e-6));
            let along = math::normalize([0, 1, 2].map(|k| f.from.pos[k] - HEAD[k]));
            let turned = at(&f, f64::from(TURN_SECS)).unwrap();
            let fwd = math::quat_rotate(turned.face, [0.0, 0.0, 1.0]);
            assert!(dot3(fwd, along) > 0.99, "{cell}: its back to the player");
            // Up, out and away.
            let later = at(&f, 0.3).unwrap();
            let moved = [0, 1, 2].map(|k| later.pos[k] - start.pos[k]);
            let right = math::quat_rotate(f.from.face, [1.0, 0.0, 0.0]);
            assert!(moved[1] > 0.3 && out * dot3(moved, right) > 0.3 && dot3(moved, along) > 0.4, "{cell}: {moved:?}");
            // Greyed: no channel far from the grey of a miss.
            let body = kind_colour(tg.kind, &p.view.hands);
            for k in 0..3 {
                assert!((f.from.body[k] - GREY[k]).abs() <= (body[k] - GREY[k]).abs() * (1.0 - GREYED) + 1e-5);
            }
            // The grey blocks and the MISS word stay.
            assert!(p.fx.iter().any(|x| matches!(x.kind, FxKind::Ghost { .. })));
            assert!(p.fx.iter().any(|x| x.kind == FxKind::Mark(Judgement::Miss)));
            // Drawn, then gone and cleared.
            let mut s = Scene::default();
            fleeing_scene(&p.fleeing, p.fleeing[0].f0 + secs(0.2), RATE, &mut s);
            assert_eq!(bodies(&s).len(), 1);
            let mut s = Scene::default();
            fleeing_scene(&p.fleeing, p.fleeing[0].f0 + secs(f64::from(FLEE_SECS)), RATE, &mut s);
            assert!(bodies(&s).is_empty());
            p.update(tg.frame + i64::from(RATE) * 2, 2.0 + f64::from(FLEE_SECS), &mut Vec::new());
            assert!(p.fleeing.is_empty());
        }
    }

    #[test]
    fn a_fleeing_creature_never_comes_at_the_player_and_shrinks_away() {
        for cell in ["a1", "f1", "a3", "f3", "c2", "d3"] {
            let mut p = chart(&format!("tap 960 1 any {cell}\n"));
            expire(&mut p, 1.0);
            let f = p.fleeing[0];
            let mut last = f32::MIN;
            let mut size = f32::MAX;
            for i in 0..40 {
                let st = at(&f, f64::from(i) * 0.01).expect("still there");
                let far = (0..3).map(|k| (st.pos[k] - HEAD[k]).powi(2)).sum::<f32>().sqrt();
                assert!(far >= last - 1e-5, "{cell}: nearer at {i}");
                assert!(st.size <= size, "{cell}: grows at {i}");
                (last, size) = (far, st.size);
            }
            assert!(size < 0.1 * f.from.size, "{cell}: all but gone");
            assert!(at(&f, f64::from(FLEE_SECS)).is_none());
            assert!(FLEE_SECS <= crate::debris::MAX_SECS);
        }
    }

    /// The one above it is due 125 ms later, as the first gets away.
    #[test]
    fn a_fleeing_creature_leaves_the_next_target_in_sight() {
        let mut p = chart("tap 960 1 any c2\ntap 1080 2 any c3\n");
        let (first, next) = (p.judge.targets()[0], p.judge.targets()[1]);
        let (mut cues, mut fled, mut f) = (Vec::new(), None, first.frame);
        let secs = |f: i64| f as f64 / f64::from(RATE);
        let seen = |q: [f32; 3]| math::normalize([0, 1, 2].map(|k| q[k] - HEAD[k]));
        while f <= next.frame + i64::from(RATE) / 10 {
            p.update(f, secs(f), &mut cues);
            if let Some(st) = p.fleeing.first().and_then(|x| x.at(f, RATE)) {
                let fled = *fled.get_or_insert(f);
                let live = p.judge.position(&next, f);
                let far = (0..3).map(|k| (st.pos[k] - HEAD[k]).powi(2)).sum::<f32>().sqrt();
                let apart = dot3(seen(st.pos), seen([live.x, live.y, live.z])).min(1.0).acos();
                assert!(apart > (0.5 * st.size / far).atan(), "over its middle {:.3} s after the miss", secs(f - fled));
            }
            f += 480;
        }
        assert!(fled.is_some_and(|f| f < next.frame + i64::from(RATE) / 20), "both were in sight together");
    }

    /// The glow of a fleeing creature goes out in the flat shares of
    /// `torn_tone`, as drawn, while its size still shrinks smoothly: each
    /// share once and in order, never brighter, never more than 0.19 of a
    /// share off the old fade, and a twin's halves a dither apart.
    #[test]
    fn its_glow_goes_out_in_dithered_tone_steps_while_it_shrinks_smoothly() {
        let mut twin = chart("twin 960 1 - b2,e2\n");
        expire(&mut twin, 3.0);
        assert_eq!(twin.fleeing.len(), 2);
        let f0 = twin.fleeing[0].f0;
        assert_eq!(twin.fleeing[1].f0, f0, "a twin's halves get away together");
        let (mut split, mut sizes) = (0, 0);
        let mut seen = [Vec::new(), Vec::new()];
        let mut last_size = [f32::MAX; 2];
        for ms in 0..400 {
            let clock = f0 + secs(f64::from(ms) / 1000.0);
            let mut s = Scene::default();
            fleeing_scene(&twin.fleeing, clock, RATE, &mut s);
            let drawn = bodies(&s);
            assert_eq!(drawn.len(), 2, "both halves at {ms} ms");
            let k = ms as f32 / 1000.0 / FLEE_SECS;
            let mut shares = [0.0; 2];
            for f in &twin.fleeing {
                let st = f.at(clock, RATE).unwrap();
                let share = st.glow / f.from.glow;
                let tones = share * crate::torn_tone::STEPS;
                assert!((tones - tones.round()).abs() < 1e-4, "{share} is a flat share");
                assert!((share - (1.0 - k)).abs() <= 0.19 + 1e-4, "{share} near the old fade at {k}");
                assert!(drawn.iter().any(|b| b.color[3] == st.glow), "drawn at its stepped glow");
                let side = usize::from(f.side > 0.0);
                shares[side] = share;
                if st.size < last_size[side] {
                    sizes += 1;
                }
                last_size[side] = st.size;
                let v = &mut seen[side];
                assert!(v.last().is_none_or(|&l| share <= l), "it never brightens");
                if v.last() != Some(&share) {
                    v.push(share);
                }
            }
            assert!(shares[1] <= shares[0], "the right-fleeing half steps first");
            assert!((shares[0] - shares[1]).abs() <= 0.25 + 1e-6, "never more than one tone apart");
            if shares[0] != shares[1] {
                split += 1;
            }
        }
        for v in &seen {
            assert_eq!(v[..4], [1.0, 0.75, 0.5, 0.25], "each share once, in order");
        }
        assert!(split > 100, "two tones side by side for {split} ms");
        assert!(sizes > 700, "the size still shrinks every frame ({sizes})");
    }

    #[test]
    fn both_twin_halves_flee_but_mites_mines_plates_to_come_and_reduce_motion_do_not() {
        let mut twin = chart("twin 960 1 - b2,e2\n");
        expire(&mut twin, 1.0);
        assert_eq!(twin.fleeing.len(), 2, "both halves");
        assert!(twin.fleeing[0].side * twin.fleeing[1].side < 0.0, "each over its own side");

        let mut burst = chart("burst 960 1 any c2 n=3 step=120 dir=+1,0\n");
        expire(&mut burst, 1.0);
        assert_eq!(burst.fleeing.len(), 1, "its head flees, its mites stay grey blocks");
        assert_eq!(burst.fleeing[0].species, burst.species(&burst.judge.targets()[0]));

        let mut mine = chart("mine 960 1 - c2\n");
        expire(&mut mine, 1.0);
        assert!(mine.fleeing.is_empty());

        let mut calm = chart("tap 960 1 any c2\n");
        calm.view.reduce_motion = true;
        expire(&mut calm, 1.0);
        assert!(calm.fleeing.is_empty());

        // An armoured one missed on a plate stays for the next.
        let mut tough = chart("armour 960 1 any c2 n=3 step=480\n");
        assert!(tough.judge.targets().len() >= 2);
        expire(&mut tough, 1.0);
        assert_eq!(tough.fleeing.len(), 1, "only once its last beat is missed");

        // At most MAX_FLEEING in the air: three twins well inside one
        // flight, the oldest go first.
        let mut many = chart("twin 960 1 - b2,e2\ntwin 1080 2 - b1,e1\ntwin 1200 3 - b3,e3\n");
        expire(&mut many, 1.0);
        assert_eq!(many.fleeing.len(), MAX_FLEEING);
        assert_eq!(many.fleeing.iter().filter(|x| x.from.id == 1).count(), 0, "the first twin gave way");
        assert_eq!(many.fleeing.iter().filter(|x| x.from.id == 3).count(), 2);
    }

    /// A pause holds it in flight, the count-in (beats back) leaves it
    /// where the pause did, and past the pause it flies on and is gone.
    #[test]
    fn a_pause_holds_it_in_flight_and_the_count_in_does_not_send_it_off_again() {
        let mut p = chart("tap 960 1 any f2\n");
        let tg = p.judge.targets()[0];
        let drawn = |p: &Play, frame: i64, t: f64| {
            let mut s = Scene::default();
            p.build_scene(frame, t, 0.0, &[HandPose::default(); 2], &mut s);
            let b = bodies(&s);
            assert!(b.len() <= 1, "only the fleeing one: {}", b.len());
            b.first().map(|g| (g.pos, g.scale))
        };
        // Called a miss: it starts off from that frame.
        let mut f = tg.frame;
        while p.fleeing.is_empty() {
            f += 48;
            p.update(f, 10.0, &mut Vec::new());
        }
        let missed = p.fleeing[0].f0;
        assert_eq!(missed, f);
        let start = drawn(&p, missed, 10.0).expect("in flight");
        // Paused part way.
        let paused = missed + secs(0.2);
        p.update(paused, 10.2, &mut Vec::new());
        let held = drawn(&p, paused, 10.2).expect("still in flight");
        assert!((0..3).map(|k| (held.0[k] - start.0[k]).powi(2)).sum::<f32>() > 0.1, "it has moved");
        assert_eq!(drawn(&p, paused, 40.2), Some(held), "thirty seconds paused hold it");
        p.update(paused, 40.2, &mut Vec::new());
        assert_eq!(p.fleeing.len(), 1);
        // The count-in starts beats back and plays up to the pause.
        for back in [secs(2.0), secs(1.0), secs(0.1)] {
            p.update(paused - back, 41.0, &mut Vec::new());
            assert_eq!(drawn(&p, paused - back, 41.0), Some(held), "{back} frames back it waits");
            assert_eq!(p.fleeing.len(), 1, "and is not sent off twice");
        }
        // Past the pause it flies on, smaller, and is gone in time.
        let on = drawn(&p, paused + secs(0.1), 42.0).expect("flies on");
        assert!(on.1[0] < held.1[0]);
        let gone = missed + secs(f64::from(FLEE_SECS));
        assert_eq!(drawn(&p, gone, 42.3), None);
        p.update(gone, 42.3, &mut Vec::new());
        assert!(p.fleeing.is_empty());
    }
}

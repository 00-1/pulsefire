//! The lessons' demonstrations for twins, tough enemies and bursts (GAME_DESIGN §7), drawn
//! on the song clock. The judge never sees them. The ghost shots of the L R
//! and MINE lessons are in `game.rs`, the hold's bead with the holds.

use super::*;

/// Twins shown before the player does them alone.
const TWINS: usize = 2;
/// The ghost shots leave the blasters this long before a twin's beat and
/// both land on it.
const FLIGHT_SECS: f32 = 0.9;
const DASH: f32 = 0.22;
const PITCH: f32 = 0.4;

/// The first target is a burst's first pip. The judge numbers only the rest.
fn starts_burst(from: &[Target]) -> bool {
    matches!(from, [p, q, ..] if p.id == q.id && p.sub == 0 && p.form == Form::Plain && matches!(q.role, Role::Pip(_)))
}

impl Play {
    /// Where `hand`'s shots leave its blaster, or about there if it is lost.
    pub(super) fn muzzle(&self, hand: usize, hp: &HandPose) -> [f32; 3] {
        if hp.valid {
            let o = math::quat_rotate(hp.rot, [0.0, 0.0, -0.13]);
            return [hp.pos[0] + o[0], hp.pos[1] + o[1], hp.pos[2] + o[2]];
        }
        let head = a(self.judge.arena.head);
        let side = if hand == 0 { -0.2 } else { 0.2 };
        [head[0] + side, head[1] - 0.35, head[2] - 0.3]
    }

    /// `Demo::TwinGhost`: a dashed shot grows from each blaster to its half
    /// of the first twins. Both arrive together, on the beat.
    pub(super) fn twin_demo_scene(&self, frame: i64, hands: &[HandPose; 2], scene: &mut Scene) {
        let targets = self.judge.targets();
        let twins = targets.iter().enumerate().filter_map(|(i, tg)| match tg.role {
            Role::TwinHalf { partner } if partner > i => Some([i, partner]),
            _ => None,
        });
        for pair in twins.take(TWINS) {
            let to_hit = (targets[pair[0]].frame - frame) as f32 / self.rate as f32;
            if !(0.0..FLIGHT_SECS).contains(&to_hit) || pair.iter().any(|&i| self.judge.state(i) != TargetState::Pending) {
                continue;
            }
            for i in pair {
                let tg = &targets[i];
                let hand = usize::from(tg.kind == NoteKind::Right);
                self.ghost_ray(frame, tg, hand, &hands[hand], 1.0 - to_hit / FLIGHT_SECS, scene);
            }
        }
    }

    /// One example per family. Follow the actual parts, including the
    /// mirrored crossing on retry and the guard's exposed diamond.
    pub(super) fn tough_demo_scene(&self, frame: i64, hands: &[HandPose; 2], scene: &mut Scene) {
        let mut examples = [None; 3];
        // Leave a gap between shots at 90 BPM, long enough for the
        // previous hit window to close before showing the next pull.
        let flight = i64::from(self.rate) / 2;
        for (i, tg) in self.judge.targets().iter().enumerate() {
            let family = match tg.form {
                Form::Armour { .. } => 0,
                Form::Splitter | Form::Shard { .. } => 1,
                Form::Guard { .. } => 2,
                _ => continue,
            };
            if *examples[family].get_or_insert(tg.id) != tg.id {
                continue;
            }
            let left = tg.frame - frame;
            if (1..flight).contains(&left) && self.judge.state(i) == TargetState::Pending {
                // Either hand can play the whole phrase. Prefer the tracked
                // blaster, but respect an explicit one-hand chart.
                let hand = match tg.kind {
                    NoteKind::Left => 0,
                    NoteKind::Right => 1,
                    _ => usize::from(hands[1].valid || !hands[0].valid),
                };
                self.ghost_ray(frame, tg, hand, &hands[hand], 1.0 - left as f32 / flight as f32, scene);
                break;
            }
        }
    }

    fn ghost_ray(&self, frame: i64, tg: &Target, hand: usize, hp: &HandPose, progress: f32, scene: &mut Scene) {
        self.ghost_line(self.seen_at(tg, frame), hand, hp, progress, scene);
    }

    /// `Demo::SlugShot`: ghost shots reach out for the first slug, one after
    /// another, until a real one brings it down.
    pub(super) fn slug_demo_scene(&self, frame: i64, hands: &[HandPose; 2], scene: &mut Scene) {
        let obstacles = self.judge.obstacles();
        let Some(o) = obstacles.list().first().filter(|o| o.is_slug() && obstacles.next_index() == 0) else { return };
        // Not in the player's face.
        if o.distance(frame, self.rate) < 3.0 {
            return;
        }
        let Some(at) = o.slug_at(frame, self.rate) else { return };
        let solo = matches!(self.judge.targets().first(), Some(t) if t.kind == NoteKind::Left);
        let hand = usize::from(!solo && (hands[1].valid || !hands[0].valid));
        let age = (frame - o.fired(self.rate)) as f32 / self.rate as f32;
        self.ghost_line(a(self.judge.arena.head + at), hand, &hands[hand], (age / FLIGHT_SECS).fract(), scene);
    }

    fn ghost_line(&self, to: [f32; 3], hand: usize, hp: &HandPose, progress: f32, scene: &mut Scene) {
        let from = self.muzzle(hand, hp);
        let d = [0, 1, 2].map(|k| to[k] - from[k]);
        let len = dot3(d, d).sqrt().max(1e-3);
        let reach = len * progress;
        let (rot, c) = (math::quat_look(d), scale3(self.view.hands[hand], 0.6));
        for k in 0..(reach / PITCH) as usize {
            let m = (k as f32 * PITCH + DASH / 2.0) / len;
            scene.push(MeshId::Cube, [0, 1, 2].map(|k| from[k] + d[k] * m), [0.008, 0.008, DASH], rot, [c[0], c[1], c[2], 0.8]);
        }
    }

    /// `Demo::BurstSweep`: a ghost bead crosses the pips of each coming burst
    /// at the burst's own pace, and is on the first when its beat comes.
    pub(super) fn burst_demo_scene(&self, frame: i64, scene: &mut Scene) {
        let targets = self.judge.targets();
        let head = a(self.judge.arena.head);
        for i in self.judge.visible_range(frame) {
            let first = &targets[i];
            if !starts_burst(&targets[i..]) || frame >= first.frame || self.judge.state(i) != TargetState::Pending {
                continue;
            }
            let pips = &targets[i..];
            let pips = &pips[..pips.iter().take_while(|p| p.id == first.id).count()];
            let Some(step) = pips.get(1).map(|p| (p.frame - first.frame).max(1)) else { continue };
            // It rests on the last pip for a step, then starts over.
            let turn = step * pips.len() as i64;
            let u = (frame - first.frame).rem_euclid(turn) as f32 / step as f32;
            for k in 0..3 {
                let at = u - 0.12 * k as f32;
                if at < 0.0 {
                    break;
                }
                let n = (at as usize).min(pips.len() - 1);
                let (p, q) = (self.seen_at(&pips[n], frame), self.seen_at(&pips[(n + 1).min(pips.len() - 1)], frame));
                let mut at = [0, 1, 2].map(|j| p[j] + (q[j] - p[j]) * (at - n as f32).min(1.0));
                // On the near side of the shells, so that none hides it.
                let toward = math::normalize([0, 1, 2].map(|j| head[j] - at[j]));
                let r = self.judge.radius * 1.3;
                at = [0, 1, 2].map(|j| at[j] + toward[j] * r);
                let s = self.judge.tube_radius() * 0.5 * (1.0 - 0.25 * k as f32);
                scene.push(MeshId::Gem, at, [s; 3], QUAT_ID, [1.0, 1.0, 1.0, 0.9 - 0.25 * k as f32]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_game::tutorial::{stage_chart, Stage};

    fn lesson(stage: Stage, frame: impl Fn(&Play) -> i64) -> (Play, i64) {
        let mut p = Play::new(&stage_chart(stage, 4), 48_000, [0.0, 1.6, 0.0]);
        p.view.demo = stage.demo();
        let now = frame(&p);
        p.update(now, 1.0, &mut Vec::new());
        (p, now)
    }

    fn draw(p: &Play, frame: i64) -> Scene {
        let mut s = Scene::default();
        p.build_scene(frame, 1.0, 0.0, &[HandPose::default(); 2], &mut s);
        s
    }

    fn dashes(s: &Scene, colour: [f32; 3]) -> Vec<[f32; 4]> {
        let c = scale3(colour, 0.6);
        s.lists[MeshId::Cube as usize].iter().filter(|i| i.scale[2] == DASH && i.color[..3] == c).map(|i| i.pos).collect()
    }

    #[test]
    fn twin_ghosts_grow_together_and_then_leave_the_player_alone() {
        let twin = |p: &Play, n: usize| p.judge.targets()[2 * n].frame;
        let count = |n: usize, before: i64| {
            let (p, now) = lesson(Stage::Twins, |p| twin(p, n) - before);
            let s = draw(&p, now);
            p.view.hands.map(|c| dashes(&s, c).len())
        };
        let [far, near] = [count(0, 30_000), count(0, 4_800)];
        assert!(far[0] > 0 && far[0] < near[0], "{far:?} {near:?}");
        assert!(far[0].abs_diff(far[1]) <= 1 && near[0].abs_diff(near[1]) <= 1);
        assert!(count(1, 4_800)[0] > 0);
        assert_eq!((count(0, 48_000), count(2, 4_800)), ([0; 2], [0; 2]));
        // Out of the lesson there are none.
        let (mut p, now) = lesson(Stage::Twins, |p| twin(p, 0) - 4_800);
        p.view.demo = None;
        assert!(p.view.hands.iter().all(|&c| dashes(&draw(&p, now), c).is_empty()));
    }

    #[test]
    fn the_burst_bead_crosses_the_pips_at_their_pace() {
        // The second burst has four pips half a beat apart.
        let (p, _) = lesson(Stage::Bursts, |_| 0);
        let targets = p.judge.targets().to_vec();
        let i = targets.iter().enumerate().filter(|(i, _)| starts_burst(&targets[*i..])).nth(1).unwrap().0;
        let step = targets[i + 1].frame - targets[i].frame;
        let bead = |before: i64| {
            let (p, now) = lesson(Stage::Bursts, |_| targets[i].frame - before);
            let s = draw(&p, now);
            s.lists[MeshId::Gem as usize].iter().filter(|g| g.color == [1.0, 1.0, 1.0, 0.9]).map(|g| g.pos).next_back().map(|at| (p, now, at))
        };
        // One turn is four steps: on the second pip three steps ahead.
        for (before, pip) in [(3 * step, 1), (2 * step, 2), (step, 3)] {
            let (p, now, at) = bead(before).expect("a bead");
            let near = |k: usize| {
                let q = p.seen_at(&targets[i + k], now);
                let eye = [0.0, 1.6, 0.0];
                let dir = |v: [f32; 4]| math::normalize([0, 1, 2].map(|j| v[j] - eye[j]));
                dot3(dir(at), dir([q[0], q[1], q[2], 0.0]))
            };
            assert!(near(pip) > 0.99999, "{before}: {}", near(pip));
        }
        assert!(bead(0).is_none(), "gone once it is the player's turn");
    }

    #[test]
    fn the_first_mine_takes_a_ghost_shot_and_costs_nothing() {
        let first = |p: &Play| p.judge.targets().iter().find(|t| t.kind == NoteKind::Mine).unwrap().frame;
        let mut p = Play::new(&stage_chart(Stage::Mines, 4), 48_000, [0.0, 1.6, 0.0]);
        p.view.demo = Stage::Mines.demo();
        let lead = (DEMO_LEAD_SECS * 48_000.0) as i64;
        let mut cues = Vec::new();
        let shots = |cues: &[Cue]| cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)).count();
        p.update(first(&p) - lead - 480, 1.0, &mut cues);
        assert_eq!(shots(&cues), 0);
        p.update(first(&p) - lead, 1.01, &mut cues);
        assert_eq!(shots(&cues), 1);
        assert!(p.demo_shot.is_some() && p.score.mine_hit == 0);
        // Once an attempt, however many mines follow.
        p.update(first(&p) + 96_000, 3.0, &mut cues);
        assert_eq!(shots(&cues), 1);
    }

    #[test]
    fn ghosts_reach_for_the_first_slug_until_it_is_down() {
        use pulsefire_core::geom::Ray;
        use pulsefire_core::judge::{Input, InputKind};
        use pulsefire_game::tutorial::{later_bits, Tutorial};

        let t = Tutorial::warm_up(later_bits([Stage::Slug]), None).unwrap();
        let start = || {
            let mut p = Play::new(&t.chart(4), 48_000, [0.0, 1.6, 0.0]);
            p.set_obstacles(t.obstacles(4, 48_000, false));
            p.view.demo = t.stage().demo();
            p
        };
        let slugs = t.obstacles(4, 48_000, false);
        let count = |p: &Play, frame: i64| dashes(&draw(p, frame), p.view.hands[1]).len();
        let mut p = start();
        let fired = slugs[0].fired(48_000);
        p.update(fired - 480, 1.0, &mut Vec::new());
        assert_eq!(count(&p, fired - 480), 0);
        let (near, far) = (count(&p, fired + 9_600), count(&p, fired + 38_400));
        assert!(0 < near && near < far, "{near} {far}");
        // It is on the slug: a shot along it counts, and ends the demonstration.
        let frame = fired + 38_400;
        let from = p.muzzle(1, &HandPose::default());
        let end = *dashes(&draw(&p, frame), p.view.hands[1]).last().unwrap();
        let v = |p: &[f32]| Vec3 { x: p[0], y: p[1], z: p[2] };
        let ray = Ray { origin: v(&from), dir: v(&end) - v(&from) };
        let passed = p.score.obstacles_passed;
        p.feed(Input { frame, hand: Hand::Right, kind: InputKind::Press, ray }, 1.0, &mut Vec::new());
        p.update(frame, 1.0, &mut Vec::new());
        assert_eq!(p.score.obstacles_passed, passed + 1);
        assert_eq!(count(&p, frame), 0);
        assert_eq!(count(&p, slugs[1].fired(48_000) + 38_400), 0, "the second one is the player's");
    }

    #[test]
    fn tough_shows_one_example_per_family_on_the_selected_gun() {
        for (hand, gun) in [(Hand::Left, 0), (Hand::Right, 1)] {
            let chart = stage_chart(Stage::Tough, 4).one_handed(hand);
            let mut p = Play::with_arena(&chart, 48_000, Arena { seated: true, ..Arena::default() });
            p.view.demo = Stage::Tough.demo();
            let from = p.muzzle(gun, &HandPose::default());
            let mut cues = Vec::new();
            for (i, tg) in p.judge.targets().to_vec().iter().enumerate() {
                let now = tg.frame - 4_800;
                p.update(now, 1.0, &mut cues);
                let scene = draw(&p, now);
                let ray = dashes(&scene, p.view.hands[gun]);
                assert!(dashes(&scene, p.view.hands[1 - gun]).is_empty());
                // Plate and core, parent and both shards, exposed spot.
                assert_eq!(!ray.is_empty(), matches!(i, 0 | 1 | 5..=7 | 11), "part {i}");
                if let Some(end) = ray.last() {
                    let aim = p.seen_at(tg, now);
                    let dir = |v: &[f32]| math::normalize([0, 1, 2].map(|k| v[k] - from[k]));
                    assert!(dot3(dir(end), dir(&aim)) > 0.99999);
                    assert!(dashes(&draw(&p, tg.frame), p.view.hands[gun]).is_empty());
                }
            }
            p.update(p.judge.last_frame() + 48_000, 2.0, &mut cues);
            assert_eq!(p.score.miss, 14, "ghosts never play for us");
        }
    }
}

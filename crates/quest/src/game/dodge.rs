//! Match the immediate dodge cue to the head samples sent to the judge.

use super::*;
use super::neck::Head;
use pulsefire_core::obstacle::{Kind, Obstacle};

/// A ducked beam's posts pass at about arm's length to each side.
const POST_PAN: f32 = 0.9;
/// Each post is quieter than the beam's own whoosh at the same gain.
const POST_GAIN: f32 = 0.6;
/// A wall or beam breaking on the player, as loud as the crunch over it
/// (0.45): the voice itself peaks under the crunch's.
const SMASH_GAIN: f32 = 0.45;

impl Play {
    /// A lesson's own obstacles, before its first frame.
    pub fn set_obstacles(&mut self, list: Vec<Obstacle>) {
        self.judge.set_obstacles(list);
        self.dodge = self.judge.obstacles().clone();
        self.clearance = Default::default();
        self.head_through = i64::MIN;
        self.turned_through = i64::MIN;
        self.heads = AimQueue::default();
    }

    /// Where the head is at song frame `frame` (as drawn), polled at `now`;
    /// None while it is not tracked. Call before `update` each frame.
    pub fn head_input(&mut self, now: i64, frame: i64, head: Option<[f32; 3]>, t: f64, cues: &mut Vec<Cue>) {
        self.head_pose_input(now, frame, head.map(|h| (h, QUAT_ID)), t, cues);
    }

    /// As `head_input`, with the head's turn: a wall, beam or slug judges
    /// the eyes or the head as if level, whichever is clearer (`neck`).
    pub fn head_pose_input(&mut self, now: i64, frame: i64, head: Option<([f32; 3], Quat)>, t: f64, cues: &mut Vec<Cue>) {
        self.gunships_turning(frame, cues);
        let hold = self.rest_holds(frame);
        self.rest.follow(head.map(|(p, r)| Head::new(p, r, self.judge.arena.head)), t, hold);
        let head = self.rest.head(self.dodge.current()).map(|h| h + self.judge.arena.head);
        // A rewind can reach the same window while its original poses
        // are still queued. Do not overwrite the only clear pose, or
        // give a second chance to dodge an already answered wall.
        if frame > self.head_through && self.dodge.wants(frame) {
            self.head_through = frame;
            if let Some(h) = head {
                self.dodge.sample(frame, h - self.judge.arena.head);
                self.heads.push(frame, Input::head(frame, h).ray);
            }
        }
        self.heads.drain_to(now.saturating_sub(self.judge.windows.late_grace), Hand::Left, InputKind::Head, &mut self.pending);
        if self.dodge.closes().is_some_and(|end| frame > end) {
            let tracked = self.dodge.tracked_clear().is_some();
            if let Some((o, hit)) = self.dodge.close() {
                self.clearance.finish(o, hit, tracked, t);
                self.dodge_feedback(o, hit, t, cues);
            }
        } else {
            self.clearance.track(&self.dodge, &self.tempo, self.rate, frame, head.map(|h| h - self.judge.arena.head));
        }
        let done = self.dodge.next_index() > self.judge.obstacles().next_index();
        if let Some(sync) = self.judge.dodge_sync(now, done) {
            self.pending.push(sync);
        }
    }

    /// The arena as walls and beams see it: centred where the head rests.
    pub(crate) fn dodge_arena(&self) -> Arena {
        Arena { head: self.judge.arena.head + self.rest.offset(), ..self.judge.arena }
    }

    /// A pause can fall between the dodge sound and the score settling
    /// after late inputs. Only repeat a warning if both are still pending.
    pub(crate) fn pending_obstacles(&self) -> &[Obstacle] {
        &self.judge.obstacles().list()[self.first_pending()..]
    }

    pub(super) fn first_pending(&self) -> usize {
        self.judge.obstacles().next_index().max(self.dodge.next_index())
    }

    pub(super) fn judged_dodge(&mut self, outcome: &Outcome, t: f64, cues: &mut Vec<Cue>) {
        if self.dodge.current().is_some_and(|o| o.frame == outcome.target_frame) {
            if let Some((o, _)) = self.dodge.close() {
                self.dodge_feedback(o, outcome.judgement == Judgement::MineHit, t, cues);
            }
        }
    }

    /// A slug shot down: the live tracker lets go of it too, and it bursts.
    pub(super) fn slug_shot(&mut self, o: &Outcome, t: f64, cues: &mut Vec<Cue>) {
        if self.dodge.current().is_some_and(|w| w.frame == o.target_frame) {
            self.dodge.close();
            self.clearance = Default::default();
        }
        let hand = o.hand.unwrap_or(Hand::Right);
        for tr in self.tracers.iter_mut().filter(|tr| tr.hit.is_none() && tr.hand == hand && t - tr.t0 < TRACER_SECS) {
            tr.hit = Some(t);
        }
        // Unpitched: it is on no beat, so it must not sound like a note.
        cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::SlugPop, pan: self.listener.pan(o.pos), gain: 0.7, variant: o.frame as u32 }));
        cues.push(Cue::Haptic { hand: hand as usize, amplitude: 0.5, ms: 18 });
        let pos = a(o.pos);
        self.push_fx(Fx { kind: FxKind::Shock { radius: 0.7, secs: 0.18 }, pos, t0: t, colour: [0.4, 0.2, 0.16] });
        if !self.view.reduce_motion {
            obstacles::slug::burst(pos, self.judge.arena.head, o.frame as u32, &mut self.particles, MAX_PARTICLES, t);
        }
        // The shot goes on into the gunship that fired it.
        let fired = self.judge.obstacles().list().iter().find(|w| w.is_slug() && w.frame == o.target_frame).copied();
        let gunner = fired.and_then(|w| obstacles::gunner::burst(&w, &self.view, o.frame, self.rate, self.judge.arena.head, &mut self.particles, MAX_PARTICLES, t));
        if let Some(pos) = gunner {
            let tone = Gunship::tone_variant(crate::obstacle_audio::engine_tone(self.view.theme));
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Gunship(Gunship::Boom), pan: self.listener.pan(v(pos)), gain: 1.0, variant: tone }));
            self.push_fx(Fx { kind: FxKind::Shock { radius: 2.2, secs: 0.28 }, pos, t0: t, colour: [0.4, 0.2, 0.16] });
        }
    }

    fn dodge_feedback(&mut self, o: Obstacle, hit: bool, t: f64, cues: &mut Vec<Cue>) {
        if self.fail_t.is_some() {
            return;
        }
        let (sfx, gain, amplitude, ms) = if hit { (Sfx::MineHit, 0.45, 0.8, 60) } else { (Sfx::Whoosh, 0.6, 0.4, 18) };
        // A beam ducked under goes over and behind, buzzing as it leaves; a
        // slug flies on past with a falling zip; each passes in the biome's
        // tone, as their rush or engine came.
        let tone = crate::obstacle_audio::engine_tone(self.view.theme);
        let seed = o.frame as u32;
        let pass = if o.is_slug() { Sfx::slug_variant(seed) } else { Sfx::whoosh_variant(o.kind == Kind::Beam, seed) };
        let variant = if hit { seed } else { Sfx::toned_whoosh(pass, tone) };
        cues.push(Cue::Sfx(SfxCmd { sfx, pan: obstacles::pan(&o), gain, variant }));
        if hit && !o.is_slug() {
            // Under the crunch, what hit: the wall coming apart, or the
            // beam's buzz shorting out, in the voice its rush came in.
            let variant = Sfx::smash_variant(o.kind == Kind::Beam, tone);
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Smash, pan: obstacles::pan(&o), gain: SMASH_GAIN, variant }));
        }
        if !hit && o.kind == Kind::Beam {
            // Its posts go by at both sides: a gate, not a wall.
            for (k, pan) in [-POST_PAN, POST_PAN].into_iter().enumerate() {
                let variant = Sfx::toned_whoosh(Sfx::post_variant((o.frame as u32).wrapping_mul(2).wrapping_add(k as u32)), tone);
                cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Whoosh, pan, gain: POST_GAIN, variant }));
            }
        }
        for hand in 0..2 {
            cues.push(Cue::Haptic { hand, amplitude, ms });
        }
        if hit && self.view.reduce_motion {
            // As for a mine: a still mark, out among the targets.
            self.push_fx(Fx { kind: FxKind::Mark(Judgement::MineHit), pos: obstacles::mark(&o, a(self.dodge_arena().head), self.judge.arena.strike), t0: t, colour: MINE_RIM });
        } else if hit {
            // The colours drain for a moment, as after a mine.
            self.mine_hit = t;
            obstacles::crash(&o, &self.view, a(self.dodge_arena().head), &mut self.particles, MAX_PARTICLES, t);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_core::obstacle::Level;

    const RATE: u32 = 48_000;
    const MS: i64 = 48;

    fn run() -> (Chart, Play, Obstacle) {
        // One obstacle, with room to rewind around it.
        let chart = Chart::parse(
            "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any d2\ntap 9600 2 any d2\n",
        ).unwrap();
        let mut play = Play::with_arena(&chart, RATE, Arena { obstacles: Level::Full, ..Arena::default() });
        play.set_no_fail(true);
        let [wall] = play.pending_obstacles() else { panic!("one obstacle expected") };
        let wall = *wall;
        (chart, play, wall)
    }

    fn poll(play: &mut Play, wall: Obstacle, now: i64, shown: i64, clear: bool, cues: &mut Vec<Cue>) {
        let h = play.judge.arena.head + if clear { wall.way_out() } else { Vec3::ZERO };
        let now = wall.frame + now * MS;
        play.head_input(now, wall.frame + shown * MS, Some(a(h)), 1.0, cues);
        play.update(now, 1.0, cues);
    }

    fn dodge_sounds(cues: &[Cue]) -> Vec<Sfx> {
        cues.iter().filter_map(|c| match c {
            Cue::Sfx(s) if s.sfx == Sfx::Whoosh && Sfx::whoosh_post(s.variant) => None,
            Cue::Sfx(s) if matches!(s.sfx, Sfx::MineHit | Sfx::Whoosh) => Some(s.sfx),
            _ => None,
        }).collect()
    }

    #[test]
    fn a_ducked_beam_whooshes_overhead_between_its_posts_and_a_wall_at_the_side() {
        for kind in [Kind::WallLeft, Kind::WallRight, Kind::Beam] {
            let (_, mut play, first) = run();
            let o = Obstacle { kind, ..first };
            let beam = kind == Kind::Beam;
            play.set_obstacles(vec![o]);
            let mut cues = Vec::new();
            for shown in (-600..=600).step_by(10) {
                poll(&mut play, o, shown, shown, shown == 20, &mut cues);
            }
            let (posts, heard): (Vec<&SfxCmd>, Vec<&SfxCmd>) = cues.iter().filter_map(|c| match c {
                Cue::Sfx(s) if s.sfx == Sfx::Whoosh => Some(s),
                _ => None,
            }).partition(|s| Sfx::whoosh_post(s.variant));
            let [w] = heard[..] else { panic!("one whoosh expected for {kind:?}: {heard:?}") };
            assert_eq!(Sfx::whoosh_hz(w.variant) > 0.0, beam);
            assert_eq!(w.pan, obstacles::pan(&o));
            if beam {
                // One post at each side, each with its own air, under the beam.
                let [l, r] = posts[..] else { panic!("two posts expected: {posts:?}") };
                assert_eq!((l.pan, r.pan), (-POST_PAN, POST_PAN));
                assert_ne!(l.variant, r.variant);
                // A post is the quieter sound at the same gain (`synth/overhead.rs`).
                assert!(l.gain <= w.gain && r.gain <= w.gain);
            } else {
                assert!(posts.is_empty(), "{kind:?} has no posts: {posts:?}");
            }
            // Hit, it crashes: no gate is heard going by.
            let (_, mut play, _) = run();
            play.set_obstacles(vec![o]);
            let mut cues = Vec::new();
            for shown in (-600..=600).step_by(10) {
                poll(&mut play, o, shown, shown, false, &mut cues);
            }
            assert!(!cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Whoosh)), "{kind:?} whooshed when hit");
        }
    }

    #[test]
    fn a_wall_a_beam_and_its_posts_and_a_slug_pass_in_the_biomes_tone() {
        for id in ["undertow", "ember-relay", "salt-radio"] {
            let theme = pulsefire_game::catalogue::theme(id);
            let tone = crate::obstacle_audio::engine_tone(theme);
            for kind in [Kind::WallLeft, Kind::Beam, Kind::Slug { az: -12, el: 4 }] {
                let (_, mut play, first) = run();
                play.view.theme = theme;
                let o = Obstacle { kind, ..first };
                play.set_obstacles(vec![o]);
                let mut cues = Vec::new();
                for shown in (-600..=600).step_by(10) {
                    poll(&mut play, o, shown, shown, shown == 20, &mut cues);
                }
                let heard: Vec<&SfxCmd> = cues.iter().filter_map(|c| match c {
                    Cue::Sfx(s) if s.sfx == Sfx::Whoosh => Some(s),
                    _ => None,
                }).collect();
                assert_eq!(heard.len(), if kind == Kind::Beam { 3 } else { 1 }, "{id} {kind:?}");
                for s in heard {
                    // The tone, as the rush before it had, to the byte.
                    assert!((Sfx::whoosh_tone(s.variant) - tone).abs() < 0.5 / 127.0, "{id} {kind:?}: {s:?}");
                    // A slug dodged zips on past from its own side; it is
                    // no wall gone by (`synth/overhead/zip.rs`).
                    let zip = Sfx::whoosh_hz(Sfx::slug_variant(0));
                    match kind {
                        Kind::Slug { .. } => assert_eq!((Sfx::whoosh_hz(s.variant), s.pan), (zip, obstacles::pan(&o)), "{id}"),
                        _ => assert_eq!(Sfx::whoosh_hz(s.variant) > 0.0, kind == Kind::Beam),
                    }
                }
            }
        }
    }

    #[test]
    fn a_wall_or_beam_that_hits_breaks_under_the_crunch_in_the_biomes_tone() {
        for id in ["undertow", "ember-relay", "salt-radio"] {
            let theme = pulsefire_game::catalogue::theme(id);
            let tone = crate::obstacle_audio::engine_tone(theme);
            for kind in [Kind::WallLeft, Kind::WallRight, Kind::Beam, Kind::Slug { az: 10, el: 0 }] {
                for passed in [false, true] {
                    let (_, mut play, first) = run();
                    play.view.theme = theme;
                    let o = Obstacle { kind, ..first };
                    play.set_obstacles(vec![o]);
                    let mut cues = Vec::new();
                    for shown in (-600..=600).step_by(10) {
                        poll(&mut play, o, shown, shown, passed && shown == 20, &mut cues);
                    }
                    let sfx = |want: Sfx| -> Vec<SfxCmd> {
                        cues.iter().filter_map(|c| match c {
                            Cue::Sfx(s) if s.sfx == want => Some(*s),
                            _ => None,
                        }).collect()
                    };
                    let smash = sfx(Sfx::Smash);
                    if passed || o.is_slug() {
                        // A slug has its own pop; a cleared one, its whoosh.
                        assert!(smash.is_empty(), "{id} {kind:?} passed={passed}: {smash:?}");
                        continue;
                    }
                    let ([s], [crunch]) = (&smash[..], &sfx(Sfx::MineHit)[..]) else { panic!("{id} {kind:?}: {cues:?}") };
                    assert_eq!(*s, SfxCmd { sfx: Sfx::Smash, pan: crunch.pan, gain: SMASH_GAIN, variant: Sfx::smash_variant(kind == Kind::Beam, tone) }, "{id} {kind:?}");
                    assert!(s.gain <= crunch.gain);
                }
            }
        }
    }

    fn check(play: &Play, chart: &Chart, cues: &[Cue], passed: bool) {
        let sounds = dodge_sounds(cues);
        assert_eq!(sounds, [if passed { Sfx::Whoosh } else { Sfx::MineHit }]);
        let saved = Replay::from_bytes(&play.replay.to_bytes()).unwrap();
        let (back, _) = saved.play_back(chart).unwrap();
        for score in [&play.score, &back] {
            assert_eq!((score.obstacles_passed, score.obstacles_hit), if passed { (1, 0) } else { (0, 1) });
        }
        // Watch at 120, 90 and 72 Hz, and with a stall longer than the window.
        let beat = play.judge.obstacles().list()[0].frame;
        for step in [400, 533, 667, 12_000] {
            let mut watch = Play::with_arena(chart, RATE, saved.arena());
            let mut heard = Vec::new();
            let mut next = 0;
            for now in (beat - 2 * i64::from(RATE)..=beat + i64::from(RATE)).step_by(step) {
                watch.watch(&saved.inputs, &mut next, now, now as f64 / f64::from(RATE), &mut heard);
            }
            assert_eq!(next, saved.inputs.len());
            assert_eq!(dodge_sounds(&heard), sounds, "watch step {step}");
            assert_eq!(watch.score.score, back.score);
            assert_eq!(watch.score.obstacles_hit, back.obstacles_hit);
        }
    }

    #[test]
    fn the_displayed_window_decides_the_sound_score_and_watch_at_both_offset_extremes() {
        for lead in [-400, -240, -140, -60, -40, 10, 410] {
            for clear in [false, true] {
                let (chart, mut play, wall) = run();
                let mut cues = Vec::new();
                for shown in (-600..=600).step_by(10) {
                    poll(&mut play, wall, shown - lead, shown, clear && shown == 20, &mut cues);
                    if shown == 20 {
                        assert!(dodge_sounds(&cues).is_empty(), "inclusive edge, lead {lead}");
                        assert!(play.judge.obstacles().current().is_some());
                    }
                    if shown == 30 {
                        assert_eq!(dodge_sounds(&cues).len(), 1, "immediate cue, lead {lead}");
                    }
                }
                check(&play, &chart, &cues, clear);
                assert_eq!(play.replay.to_bytes()[4], if lead < -50 { 8 } else { 7 });
            }
        }
    }

    #[test]
    fn a_pause_during_a_delayed_window_keeps_the_remaining_chance_to_dodge() {
        let (chart, mut play, wall) = run();
        let mut cues = Vec::new();
        poll(&mut play, wall, 130, -10, false, &mut cues);
        play.replay.record_pause(wall.frame + 130 * MS);
        for shown in [-2000, -80, -10, 0, 20, 30, 80] {
            poll(&mut play, wall, shown + 140, shown, shown == 20, &mut cues);
        }
        check(&play, &chart, &cues, true);
    }

    #[test]
    fn a_rewind_cannot_replace_the_first_lean_or_undo_a_collision() {
        for clear in [false, true] {
            for pause in [0, 30] {
                let (chart, mut play, wall) = run();
                let mut cues = Vec::new();
                poll(&mut play, wall, 0, 0, clear, &mut cues);
                if pause > 0 {
                    poll(&mut play, wall, pause, pause, false, &mut cues);
                    assert_eq!(play.first_pending(), 1, "no second wall or warning");
                }
                assert_eq!(play.judge.obstacles().current(), Some(&wall));
                play.replay.record_pause(wall.frame + pause * MS);
                for f in [-2000, -80, -10, 0, 10, 30, 60, 130] {
                    poll(&mut play, wall, f, f, f <= 0 && !clear, &mut cues);
                }
                check(&play, &chart, &cues, clear);
            }
        }
    }

    /// Drift by `drift` for 20 s before the wall, then stand at `drift + lean`
    /// as it passes. Whether the wall was passed, judged and replayed.
    fn drift_then(drift: Vec3, lean: Vec3) -> bool {
        let (chart, mut play, wall) = run();
        let mut cues = Vec::new();
        let start = wall.frame - 25 * i64::from(RATE);
        let mut shown_clear = false;
        for i in 0..(26 * 90) {
            let f = start + i * i64::from(RATE) / 90;
            let secs = (wall.frame - f) as f32 / RATE as f32;
            let out = if secs < 1.0 && secs > -0.03 { lean } else { Vec3::ZERO };
            let judged = play.dodge.wants(f);
            play.head_input(f, f, Some(a(play.judge.arena.head + drift + out)), f as f64 / f64::from(RATE), &mut cues);
            // The lit edge, drawn from the same head, goes out in the window.
            shown_clear |= judged && obstacles::edge_out(&wall, play.rest.head(Some(&wall))) > 0.0;
            play.update(f, f as f64 / f64::from(RATE), &mut cues);
        }
        let passed = dodge_sounds(&cues) == [Sfx::Whoosh];
        assert_eq!(shown_clear, passed, "the edge goes out exactly for a pass");
        let saved = Replay::from_bytes(&play.replay.to_bytes()).unwrap();
        let (back, _) = saved.play_back(&chart).unwrap();
        assert_eq!((back.obstacles_passed, back.obstacles_hit), if passed { (1, 0) } else { (0, 1) }, "replay agrees");
        assert_eq!((play.score.obstacles_passed, play.score.obstacles_hit), (back.obstacles_passed, back.obstacles_hit));
        passed
    }

    #[test]
    fn a_dodge_is_measured_from_where_the_head_has_drifted_to() {
        let (_, _, wall) = run();
        let out = wall.way_out();
        assert!(drift_then(Vec3::ZERO, out), "a lean from the start passes");
        assert!(!drift_then(Vec3::ZERO, Vec3::ZERO), "standing still is hit");
        // Drifted towards the open side: standing still is no longer a pass.
        assert!(!drift_then(out, Vec3::ZERO), "drift alone does not dodge");
        assert!(drift_then(out, out), "the full lean from there passes");
        // Drifted away from it: the same lean as anyone else still passes.
        assert!(drift_then(-out, out), "a lean from the far side passes");
        assert!(!drift_then(-out, out * 0.5), "half a lean does not");
    }

    #[test]
    fn walls_are_drawn_where_the_head_rests() {
        let (_, mut play, wall) = run();
        let mut cues = Vec::new();
        let drift = v([0.12, -0.04, 0.0]);
        let start = wall.frame - 25 * i64::from(RATE);
        for i in 0..(20 * 90) {
            let f = start + i * i64::from(RATE) / 90;
            play.head_input(f, f, Some(a(play.judge.arena.head + drift)), f as f64 / f64::from(RATE), &mut cues);
        }
        let off = play.dodge_arena().head - play.judge.arena.head;
        assert!((off.x - drift.x).abs() < 0.01 && (off.y - drift.y).abs() < 0.01 && off.z == 0.0, "{off:?}");
    }
}

//! Match the immediate dodge cue to the head samples sent to the judge.

use super::*;
use pulsefire_core::obstacle::Obstacle;

impl Play {
    /// A lesson's own obstacles, before its first frame.
    pub fn set_obstacles(&mut self, list: Vec<Obstacle>) {
        self.judge.set_obstacles(list);
        self.dodge = self.judge.obstacles().clone();
        self.head_through = i64::MIN;
        self.heads = AimQueue::default();
    }

    /// Where the head is at song frame `frame` (as drawn), polled at `now`;
    /// None while it is not tracked. Call before `update` each frame.
    pub fn head_input(&mut self, now: i64, frame: i64, head: Option<[f32; 3]>, t: f64, cues: &mut Vec<Cue>) {
        // A rewind can reach the same window while its original poses
        // are still queued. Do not overwrite the only clear pose, or
        // give a second chance to dodge an already answered wall.
        if frame > self.head_through && self.dodge.wants(frame) {
            self.head_through = frame;
            if let Some(h) = head.map(v) {
                self.dodge.sample(frame, h - self.judge.arena.head);
                self.heads.push(frame, Input::head(frame, h).ray);
            }
        }
        self.heads.drain_to(now - self.judge.windows.late_grace, Hand::Left, InputKind::Head, &mut self.pending);
        if self.dodge.closes().is_some_and(|end| frame > end) {
            if let Some((o, hit)) = self.dodge.close() {
                self.dodge_feedback(o, hit, t, cues);
            }
        }
        let done = self.dodge.next_index() > self.judge.obstacles().next_index();
        if let Some(sync) = self.judge.dodge_sync(now, done) {
            self.pending.push(sync);
        }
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

    fn dodge_feedback(&mut self, o: Obstacle, hit: bool, t: f64, cues: &mut Vec<Cue>) {
        if self.fail_t.is_some() {
            return;
        }
        let (sfx, gain, amplitude, ms) = if hit { (Sfx::MineHit, 0.45, 0.8, 60) } else { (Sfx::Whoosh, 0.6, 0.25, 10) };
        cues.push(Cue::Sfx(SfxCmd { sfx, pan: obstacles::pan(&o), gain, variant: o.frame as u32 }));
        for hand in 0..2 {
            cues.push(Cue::Haptic { hand, amplitude, ms });
        }
        if hit && self.view.reduce_motion {
            // As for a mine: a still mark, out among the targets.
            self.push_fx(Fx { kind: FxKind::Mark(Judgement::MineHit), pos: obstacles::mark(&o, a(self.judge.arena.head), self.judge.arena.strike), t0: t, colour: MINE_RIM });
        } else if hit {
            // The colours drain for a moment, as after a mine.
            self.mine_hit = t;
            obstacles::crash(&o, &self.view, a(self.judge.arena.head), &mut self.particles, MAX_PARTICLES, t);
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
            Cue::Sfx(s) if matches!(s.sfx, Sfx::MineHit | Sfx::Whoosh) => Some(s.sfx),
            _ => None,
        }).collect()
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
}

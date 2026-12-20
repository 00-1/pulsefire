//! A gunship whose slug is still in the air is heard turning away
//! (`obstacles::gunner`, GAME_DESIGN Volleys). Sent as it happens, not
//! scheduled with the song: a slug shot down first takes its gunship along,
//! which breaks with a boom instead.

use super::*;

/// Under the engine coming in (0.6) and its eye's whine (0.45): it says the
/// shot is on its way, and must not cover the slug's own sound as it lands.
const LEAVE_GAIN: f32 = 0.35;

impl Play {
    /// Each gunship that started its turn since the last call, up to song
    /// frame `frame` as drawn. A rewind does not send one twice, and the
    /// first call, as a section starts, does not send those long gone.
    pub(super) fn gunships_turning(&mut self, frame: i64, cues: &mut Vec<Cue>) {
        let rate = self.rate;
        let from = if self.turned_through == i64::MIN { frame - 1 } else { self.turned_through };
        if frame <= from {
            return;
        }
        self.turned_through = frame;
        if self.fail_t.is_some() {
            return;
        }
        let out = (obstacles::gunner::OUT_SECS * rate as f32) as i64;
        let tone = Gunship::tone_variant(crate::obstacle_audio::engine_tone(self.view.theme));
        let turning = self.pending_obstacles().iter().filter(|o| o.is_slug() && (from + 1..=frame).contains(&(o.frame - out)));
        for o in turning {
            cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Gunship(Gunship::Leave), pan: obstacles::pan(o), gain: LEAVE_GAIN, variant: tone }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::find;
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::obstacle::{Level, Obstacle};

    const RATE: u32 = 48_000;
    const STEP: i64 = 480;

    fn play() -> (Play, Vec<Obstacle>) {
        let song = crate::songbank::Prepared::build(find("moth-parade").unwrap(), RATE);
        let mut p = Play::with_arena(song.chart(Difficulty::Hard), RATE, Arena { obstacles: Level::Full, ..Arena::default() });
        p.set_no_fail(true);
        let slugs: Vec<_> = p.pending_obstacles().iter().filter(|o| o.is_slug()).copied().collect();
        assert!(slugs.len() >= 2, "a song with gunships");
        (p, slugs)
    }

    fn leaves(cues: &[Cue]) -> Vec<&SfxCmd> {
        cues.iter().filter_map(|c| match c {
            Cue::Sfx(s) if s.sfx == Sfx::Gunship(Gunship::Leave) => Some(s),
            _ => None,
        }).collect()
    }

    #[test]
    fn each_gunship_is_heard_turning_away_once_on_its_side_and_is_gone_before_its_slug_lands() {
        let (mut p, slugs) = play();
        p.view.theme = pulsefire_game::catalogue::theme("undertow");
        let o = slugs[0];
        let out = (obstacles::gunner::OUT_SECS * RATE as f32) as i64;
        let len = (Sfx::Gunship(Gunship::Leave).length_secs() * RATE as f32) as i64;
        let mut cues = Vec::new();
        let mut heard = None;
        for f in (o.fired(RATE)..o.frame).step_by(STEP as usize) {
            let before = cues.len();
            p.gunships_turning(f, &mut cues);
            if !leaves(&cues[before..]).is_empty() {
                heard.get_or_insert(f);
            }
        }
        let [s] = leaves(&cues)[..] else { panic!("one turn expected: {cues:?}") };
        assert_eq!(s.pan, obstacles::pan(&o));
        assert_eq!(s.variant, Gunship::tone_variant(-1.0), "under the sea it sounds soft");
        assert!(s.gain < 0.45, "under the engine and the whine");
        // As it starts its turn, and quiet again before the slug arrives.
        let at = heard.unwrap();
        assert!(at >= o.frame - out && at < o.frame - out + STEP);
        assert!(at + len < o.frame);
        // A rewind over the same frames, as after a pause, sends nothing more.
        cues.clear();
        for f in (o.fired(RATE)..o.frame).step_by(STEP as usize) {
            p.gunships_turning(f, &mut cues);
        }
        assert!(leaves(&cues).is_empty());
    }

    #[test]
    fn a_gunship_already_broken_by_the_shot_does_not_turn_away() {
        let (mut p, slugs) = play();
        p.view.theme = pulsefire_game::catalogue::theme("ember-relay");
        let o = slugs[0];
        let out = (obstacles::gunner::OUT_SECS * RATE as f32) as i64;
        let free = |p: &Play, f: i64| !p.judge.targets().iter().any(|t| (t.frame - f).abs() < 8_000);
        let shot = (o.fired(RATE) + 12_000..o.frame - out).step_by(STEP as usize).find(|&f| free(&p, f)).expect("a spare moment");
        let mut cues = Vec::new();
        p.update(shot - STEP, 1.0, &mut cues);
        let muzzle = Arena::default().head + Vec3 { x: 0.2, y: -0.4, z: -0.3 };
        let dir = Arena::default().head + o.slug_at(shot, RATE).unwrap() - muzzle;
        p.feed(Input { frame: shot, hand: Hand::Right, kind: InputKind::Press, ray: Ray { origin: muzzle, dir } }, 1.01, &mut cues);
        p.update(shot, 1.01, &mut cues);
        // Over the furnaces it breaks hard.
        let hard = Gunship::tone_variant(1.0);
        assert!(cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Gunship(Gunship::Boom) && s.variant == hard)), "it broke: {cues:?}");
        cues.clear();
        for f in (shot..o.frame).step_by(STEP as usize) {
            p.gunships_turning(f, &mut cues);
        }
        assert!(leaves(&cues).is_empty(), "{cues:?}");
    }
}

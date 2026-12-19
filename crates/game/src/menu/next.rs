//! The step offered on the results (GAME_DESIGN §7 Results): down a
//! difficulty after a fail, up one after a good clear, or the song a run
//! has just opened. One button, one press, no words about it.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NextStep {
    /// The same song on another difficulty, at once.
    Level(Difficulty),
    /// The same chart again with No-Fail (a fail on Easy).
    NoFail,
    /// Song select on a song this run unlocked.
    NewSong(usize),
}

impl NextStep {
    pub(super) fn look(self) -> (Icon, &'static str) {
        match self {
            NextStep::Level(d) => (Icon::Bars(level(d) as u8 + 1), diff_label(d)),
            NextStep::NoFail => (Icon::Heart, "NO-FAIL"),
            NextStep::NewSong(_) => (Icon::Gift, "NEW"),
        }
    }
}

/// Place in `Difficulty::ALL`, easiest first.
fn level(d: Difficulty) -> usize {
    Difficulty::ALL.iter().position(|&x| x == d).expect("every difficulty is listed")
}

impl FrontEnd {
    pub(super) fn next_step(&self) -> Option<NextStep> {
        let (r, prog) = self.result.as_ref()?;
        let s = &self.songs[r.song];
        if s.tutorial || self.tour_run.is_some() {
            return None;
        }
        let at = level(r.difficulty);
        if !r.cleared() {
            // 1 LIFE is meant to end early: RETRY is the answer to that.
            return match at.checked_sub(1) {
                _ if r.modifier == Modifier::OneLife => None,
                Some(i) => Some(NextStep::Level(Difficulty::ALL[i])),
                None => Some(NextStep::NoFail),
            };
        }
        if let Some(&i) = prog.songs_unlocked.first() {
            return Some(NextStep::NewSong(i));
        }
        // Stars are shared across modifiers. Only a medal proves that
        // the harder chart was cleared with this particular modifier.
        let up = *Difficulty::ALL.get(at + 1)?;
        let ready = r.grade >= Grade::A && !r.no_fail && r.speed_pct == 100;
        let fresh = match r.modifier {
            Modifier::None => self.profile.record(s.id, up).is_none_or(|b| b.stars == 0),
            m => !r.assist && self.profile.medals(s.id, up) & m.medal_bit() == 0,
        };
        (ready && fresh && progress::difficulty_unlocked(&self.profile, s, up)).then_some(NextStep::Level(up))
    }

    pub(super) fn take_next_step(&mut self, cmds: &mut Vec<Command>) {
        let Some(step) = self.next_step() else { return };
        let Some((song, d, speed, modifier)) = self.result.as_ref().map(|(r, _)| (r.song, r.difficulty, r.speed_pct, r.modifier)) else { return };
        let (d, no_fail) = match step {
            NextStep::NewSong(i) => return self.open_record(i, self.difficulty_for(i), cmds),
            NextStep::Level(d) => (d, false),
            NextStep::NoFail => (d, true),
        };
        // Song select follows, so SONGS comes back to the chart just played.
        (self.song, self.difficulty, self.section) = (song, d, 0);
        self.start(song, d, no_fail, speed, None, cmds);
        self.current_modifier = modifier;
        // The arena stays where it was, as on RETRY.
        self.start_retry = true;
    }

    /// The chosen difficulty, or Hard where that is a locked Expert.
    fn difficulty_for(&self, song: usize) -> Difficulty {
        if progress::difficulty_unlocked(&self.profile, &self.songs[song], self.difficulty) { self.difficulty } else { Difficulty::Hard }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_no_collisions, Driver};
    use super::*;
    use crate::progress::tests::run;

    fn finish(d: &mut Driver, r: RunResult) -> Option<NextStep> {
        d.fe.song_finished(r, &mut Vec::new());
        d.frame(MenuInput::default());
        d.take();
        assert_eq!(d.fe.layout().find(Act::NextStep).is_some(), d.fe.next_step().is_some());
        assert_no_collisions(d.fe.layout(), "results with a next step");
        d.fe.next_step()
    }

    #[test]
    fn a_fail_offers_an_easier_run_that_starts_at_once() {
        let mut d = Driver::new();
        let fail = |diff, m| RunResult { modifier: m, ..run(1, diff, Grade::F, 10, false) };
        assert_eq!(finish(&mut d, fail(Difficulty::Hard, Modifier::OneLife)), None);
        assert_eq!(finish(&mut d, fail(Difficulty::Hard, Modifier::Mirror)), Some(NextStep::Level(Difficulty::Normal)));
        d.click(Act::NextStep);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 100, section: None }));
        assert_eq!((d.fe.screen(), d.fe.run_modifier(), d.fe.start_is_retry()), (Screen::Playing, Modifier::Mirror, true));
        assert_eq!((d.fe.song, d.fe.difficulty), (1, Difficulty::Normal), "SONGS comes back to it");
        assert_eq!(finish(&mut d, fail(Difficulty::Easy, Modifier::None)), Some(NextStep::NoFail));
        d.click(Act::NextStep);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Easy, no_fail: true, speed_pct: 100, section: None }));
        assert!(!d.fe.no_fail, "for this run only");
    }

    #[test]
    fn a_good_clear_offers_the_next_difficulty_until_it_is_cleared() {
        let mut d = Driver::new();
        d.fe.profile.tutorial_done = true;
        // No song opens in these: only the difficulty is in question.
        let songs = d.fe.songs.clone();
        let opens = |d: &Driver| d.fe.result().is_some_and(|(_, p)| !p.songs_unlocked.is_empty());
        let mut go = |diff, grade, no_fail| {
            let step = finish(&mut d, run(1, diff, grade, 1_000, no_fail));
            assert!(!opens(&d), "{} songs, one unlocked", songs.len());
            step
        };
        assert_eq!(go(Difficulty::Easy, Grade::B, false), None);
        assert_eq!(go(Difficulty::Easy, Grade::S, true), None);
        assert_eq!(go(Difficulty::Easy, Grade::A, false), Some(NextStep::Level(Difficulty::Normal)));
        assert_eq!(go(Difficulty::Normal, Grade::F, false), Some(NextStep::Level(Difficulty::Easy)));
        assert_eq!(go(Difficulty::Easy, Grade::A, false), Some(NextStep::Level(Difficulty::Normal)), "a fail is not a clear");
    }

    #[test]
    fn a_modifier_climbs_until_its_own_medal_is_won() {
        let mut d = Driver::new();
        let id = d.fe.songs[1].id;
        // Older save with a clear but no assist field or medals.
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\nbest {id} normal 0 900 8000 B 0 0 1 1\n")).unwrap();
        let easy = |modifier, assist| RunResult { modifier, assist, ..run(1, Difficulty::Easy, Grade::A, 1000, false) };
        assert_eq!(finish(&mut d, easy(Modifier::None, false)), None);
        d.fe.profile.add_medals(id, Difficulty::Normal, Modifier::Mirror.medal_bit());
        assert_eq!(finish(&mut d, easy(Modifier::OneHand, true)), None);
        assert_eq!(finish(&mut d, easy(Modifier::OneHand, false)), Some(NextStep::Level(Difficulty::Normal)));
        d.click(Act::NextStep);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        finish(&mut d, RunResult { modifier: Modifier::OneHand, ..run(1, Difficulty::Normal, Grade::C, 800, false) });
        d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(finish(&mut d, easy(Modifier::OneHand, false)), None);
    }

    #[test]
    fn a_run_that_opens_a_song_offers_it() {
        let mut d = Driver::new();
        let locked = d.fe.songs.iter().position(|s| !s.tutorial && !progress::song_unlocked(&d.fe.profile, s)).expect("a locked song");
        d.fe.song_finished(run(1, Difficulty::Easy, Grade::S, 1_000, false), &mut Vec::new());
        // Whatever the stars say here: the step follows the run's own news.
        d.fe.result.as_mut().unwrap().1.songs_unlocked = vec![locked];
        d.fe.difficulty = Difficulty::Expert;
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(d.fe.next_step(), Some(NextStep::NewSong(locked)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.screen(), d.fe.song, d.fe.difficulty), (Screen::SongSelect, locked, Difficulty::Hard));
    }

    #[test]
    fn five_buttons_fit_whatever_the_weakest_section_is_called() {
        let mut d = Driver::new();
        for i in 0..d.fe.sections(1).len() {
            for diff in Difficulty::ALL {
                let mut sections = vec![progress::SectionAcc { acc_bp: 9_900, judged: 20 }; d.fe.sections(1).len()];
                sections[i].acc_bp = 5_000;
                finish(&mut d, RunResult { sections, ..run(1, diff, Grade::F, 10, false) });
                d.fe.set_replay_available(true);
                d.frame(MenuInput::default());
                let l = d.fe.layout();
                assert_no_collisions(l, "five buttons");
                let row: Vec<_> = l.buttons.iter().filter(|b| b.rect.y == -0.51).collect();
                assert_eq!(row.len(), 5);
                assert!(row.iter().all(|b| b.rect.hw >= 0.064 && b.rect.x.abs() + b.rect.hw <= l.w / 2.0 - 0.01), "{row:?}");
                assert!(row.iter().all(|b| b.content().icon.is_some()), "{row:?}");
            }
        }
    }
}

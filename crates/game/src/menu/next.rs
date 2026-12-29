//! The step offered on the results (GAME_DESIGN §7 Results): down a
//! difficulty after a fail, up one after a good clear, a new song, a
//! missing medal, another song with stars in reach, or a missing mission. One button, one press, no words about it.

use super::*;
use crate::missions::{self, Goal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum NextStep {
    /// The same song on another difficulty, at once.
    Level(Difficulty),
    /// Same chart and settings at an adjacent practice speed.
    Tempo(u32),
    /// The same chart again with No-Fail (a fail on Easy).
    NoFail,
    /// Song select on a song this run unlocked.
    NewSong(usize),
    /// From the lessons into a first song, on Easy.
    First(usize),
    /// Another open song with a first play, stars or a medal in reach.
    Song(usize),
    /// Preview a reachable first Normal star before starting.
    NormalCard(usize),
    /// Chase a missing medal on this chart.
    Medal(Modifier),
    /// The same chart again for a mission this run came close to.
    Mission(Goal),
}

impl NextStep {
    pub(super) fn look(self) -> (Icon, String) {
        match self {
            NextStep::Level(d) => (Icon::Bars(level(d) as u8 + 1), diff_label(d).into()),
            NextStep::Tempo(p) => (Icon::Clock, speed_label(p)),
            NextStep::NoFail => (Icon::Heart, "NO-FAIL".into()),
            NextStep::Medal(m) => {
                let (icon, name) = modifier_look(m);
                (icon, name.into())
            }
            NextStep::Mission(g) => (g.icon(), g.number().to_string()),
            NextStep::NewSong(_) => (Icon::Gift, "NEW".into()),
            NextStep::First(_) => (Icon::Play, "EASY".into()),
            NextStep::Song(_) | NextStep::NormalCard(_) => (Icon::Skip, "NEXT".into()),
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
        if self.tour_run.is_some() {
            return None;
        }
        if s.tutorial {
            return self.profile.records.is_empty().then(|| self.unplayed(r.song).next().map(NextStep::First)).flatten();
        }
        let at = level(r.difficulty);
        let speed = PRACTICE_SPEEDS.iter().position(|&p| p == r.speed_pct)?;
        if !r.won() {
            if r.modifier == Modifier::OneLife {
                return None;
            }
            let down = at.checked_sub(1).map(|i| Difficulty::ALL[i]);
            if self.quick_losses >= 2 && r.speed_pct == 100 {
                return Some(down.map_or(NextStep::NoFail, NextStep::Level));
            }
            // On Easy, No-Fail just carried this run. Offer slower practice
            // while there is a lower tempo, then leave the usual RETRY.
            if down.is_none() && r.carried() {
                return PRACTICE_SPEEDS.get(speed + 1).copied().map(NextStep::Tempo);
            }
            // Keep the first fallback. Break repeated trips between levels.
            // Two stars require an unflagged A. For modifiers check the
            // actual medal, since stars are shared across modifiers.
            let mastered = down.is_some_and(|d| match r.modifier {
                Modifier::None => self.profile.record(s.id, d).is_some_and(|b| b.stars >= 2),
                m => self.profile.medals(s.id, d) & m.medal_bit() != 0,
            });
            let stuck = self.profile.record(s.id, r.difficulty).is_some_and(|b| b.plays > 1 && b.stars == 0);
            if r.speed_pct < 100 || (mastered && stuck) {
                if let Some(&p) = PRACTICE_SPEEDS.get(speed + 1) {
                    return Some(NextStep::Tempo(p));
                }
            }
            return Some(down.map_or(NextStep::NoFail, NextStep::Level));
        }
        if speed > 0 {
            return (r.grade >= Grade::A).then(|| NextStep::Tempo(PRACTICE_SPEEDS[speed - 1]));
        }
        if let Some(&i) = prog.songs_unlocked.first() {
            return Some(NextStep::NewSong(i));
        }
        if let Some(step) = self.climb(r, at) {
            return Some(step);
        }
        // Keep discovery ahead of stars for both hand modes. Other
        // modifiers only travel to familiar charts with a medal in reach.
        if matches!(r.modifier, Modifier::None | Modifier::OneHand) {
            if let Some(i) = self.discovery(r) {
                return Some(NextStep::Song(i));
            }
            if r.difficulty == Difficulty::Easy {
                if let Some(step) = self.normal_step(r) {
                    return Some(step);
                }
            }
        }
        self.reward_chase(r).map(NextStep::Song).or_else(|| self.mission_chase(r))
    }

    /// With nothing else to earn: this chart again for a mission just
    /// missed, or the least played familiar chart with one missing. A run
    /// far off leads elsewhere, so A/X never circles on one chart.
    fn mission_chase(&self, r: &RunResult) -> Option<NextStep> {
        if self.estimated_run || !missions::counts(r) {
            return None;
        }
        let (d, all) = (r.difficulty, (1u8 << missions::PER_CHART) - 1);
        let s = &self.songs[r.song];
        let st = self.stats_for(r.song, r.modifier)?[level(d)];
        if st.hits == 0 {
            return None;
        }
        let done = self.profile.missions(s.id, d);
        let close = missions::goals(s.id, &st).into_iter().enumerate().find(|&(i, g)| done >> i & 1 == 0 && g.close(r));
        if let Some((_, g)) = close {
            return Some(NextStep::Mission(g));
        }
        let here = self.rating(r.song, d, r.modifier)?;
        let total = self.profile.total_stars();
        let familiar = |&i: &usize| {
            let s = &self.songs[i];
            i != r.song && !s.tutorial && s.unlock_stars <= total && progress::difficulty_unlocked(&self.profile, s, d) && self.profile.missions(s.id, d) != all
        };
        (0..self.songs.len())
            .filter(familiar)
            .filter_map(|i| {
                let plays = self.profile.record(self.songs[i].id, d).filter(|b| b.grade != Grade::F)?.plays;
                let lv = self.rating(i, d, r.modifier).filter(|&lv| lv <= here)?;
                Some((plays, here - lv, i))
            })
            .min()
            .map(|(_, _, i)| NextStep::Song(i))
    }

    fn normal_step(&self, r: &RunResult) -> Option<NextStep> {
        let normal = Difficulty::Normal;
        let current = self.profile.record(self.songs[r.song].id, normal);
        let first_try = (!r.no_fail && current.is_none()).then_some(NextStep::Level(normal));
        if self.estimated_run {
            return first_try;
        }
        // Once Easy has paid out everywhere, find the smallest step
        // to another star. An old failure still leaves a star to earn.
        let total = self.profile.total_stars();
        let mut best = None;
        for (i, song) in self.songs.iter().enumerate() {
            if song.tutorial || song.unlock_stars > total {
                continue;
            }
            if self.profile.record(song.id, Difficulty::Easy).is_none_or(|b| b.stars == 0) {
                return first_try;
            }
            let record = self.profile.record(song.id, normal);
            if record.is_some_and(|b| b.stars > 0) {
                continue;
            }
            let Some(lv) = self.rating(i, normal, r.modifier) else {
                continue;
            };
            let key = (lv, record.map_or(0, |b| b.plays), i != r.song, i);
            best = Some(best.map_or(key, |old| key.min(old)));
        }
        match best {
            Some((_, _, _, i)) if i != r.song => Some(NextStep::NormalCard(i)),
            // Keep direct starts for first tries and safe retries.
            _ if r.no_fail && current.is_none_or(|b| b.stars == 0) => Some(NextStep::Level(normal)),
            Some(_) if current.is_some() => Some(NextStep::NormalCard(r.song)),
            _ => first_try,
        }
    }

    fn rating(&self, i: usize, d: Difficulty, modifier: Modifier) -> Option<u8> {
        let lv = self.stats_for(i, modifier)?[level(d)].level;
        (lv > 0).then_some(lv)
    }

    /// Another chart on this difficulty where repeating the clear earns stars or a medal.
    fn reward_chase(&self, r: &RunResult) -> Option<usize> {
        if self.estimated_run {
            return None;
        }
        let d = r.difficulty;
        let rating = |i| self.rating(i, d, r.modifier);
        let here = rating(r.song)?;
        let stars = r.stars();
        // A strong ranked clear can stretch one LV. Keep safety settings
        // and lighter clears on familiar ground.
        let chase_stars = matches!(r.modifier, Modifier::None | Modifier::OneHand);
        let medal = r.medal_bits();
        if !chase_stars && medal == 0 {
            return None;
        }
        let ceiling = here.saturating_add(u8::from(stars >= 2));
        let total = self.profile.total_stars();
        let n = self.songs.len();
        (1..n)
            .filter_map(|k| {
                let i = (r.song + k) % n;
                let s = &self.songs[i];
                if s.tutorial || s.unlock_stars > total || !progress::difficulty_unlocked(&self.profile, s, d) {
                    return None;
                }
                let lv = rating(i)?;
                let record = self.profile.record(s.id, d);
                let (won, plays) = record.map_or((0, 0), |b| (b.stars, b.plays));
                // Prefer the largest gain, then the closest challenge. Rotate
                // ties through less played charts in setlist order.
                let rank = if chase_stars && lv <= ceiling && won < stars {
                    won
                } else {
                    // Medal-only targets stay at or below this LV on proven
                    // charts. For sudden death require an existing FC too.
                    let best = record?;
                    if medal == 0
                        || lv > here
                        || best.flagged()
                        || best.grade == Grade::F
                        || (r.modifier == Modifier::OneLife && !best.full_combo)
                        || self.profile.medals(s.id, d) & medal != 0
                    {
                        return None;
                    }
                    3 // after every possible star gain
                };
                Some(((rank, lv.abs_diff(here), plays), i))
            })
            .min_by_key(|&(rank, _)| rank)
            .map(|(_, i)| i)
    }

    /// The same song after a good clear: a level up, or a missing medal.
    fn climb(&self, r: &RunResult, at: usize) -> Option<NextStep> {
        if r.grade < Grade::A || r.no_fail {
            return None;
        }
        let s = &self.songs[r.song];
        // Stars are shared across modifiers. Only a medal proves that
        // the harder chart was cleared with this particular modifier.
        if let Some(&up) = Difficulty::ALL.get(at + 1) {
            let fresh = match r.modifier {
                Modifier::None => self.profile.record(s.id, up).is_none_or(|b| b.stars == 0),
                m => !r.assist && self.profile.medals(s.id, up) & m.medal_bit() == 0,
            };
            if fresh && progress::difficulty_unlocked(&self.profile, s, up) {
                return Some(NextStep::Level(up));
            }
        }
        // Stay on familiar ground for a first try at a new challenge.
        // Never suggest changing how many hands the player uses.
        if r.assist || r.grade < Grade::S || r.modifier == Modifier::OneHand {
            return None;
        }
        let won = self.profile.medals(s.id, r.difficulty);
        [Modifier::Mirror, Modifier::Fade, Modifier::OneLife]
            .into_iter()
            .find(|&m| won & m.medal_bit() == 0 && (m != Modifier::OneLife || r.full_combo))
            .map(NextStep::Medal)
    }

    pub(super) fn take_next_step(&mut self, cmds: &mut Vec<Command>) {
        let Some(step) = self.next_step() else { return };
        let Some((r, _)) = &self.result else { return };
        let song = r.song;
        let (d, no_fail, speed, modifier) = match step {
            NextStep::NewSong(i) => return self.open_chart(i, self.difficulty_for(i), cmds),
            NextStep::Song(i) | NextStep::NormalCard(i) => {
                let target = if matches!(step, NextStep::NormalCard(_)) { Difficulty::Normal } else { r.difficulty };
                (self.difficulty, self.modifier, self.speed_pct, self.no_fail) = (target, r.modifier, r.speed_pct, r.no_fail);
                return self.open_chart(i, self.difficulty_for(i), cmds);
            }
            NextStep::First(i) => {
                // Same hands as in the lessons.
                let modifier = if r.modifier == Modifier::OneHand { Modifier::OneHand } else { Modifier::None };
                (self.song, self.difficulty, self.section, self.speed_pct, self.modifier) = (i, Difficulty::Easy, 0, 100, modifier);
                self.start(i, Difficulty::Easy, false, 100, None, cmds);
                self.current_modifier = modifier;
                return;
            }
            NextStep::Medal(m) => {
                self.modifier = m;
                self.no_fail = false;
                (r.difficulty, false, 100, m)
            }
            NextStep::Mission(_) => (r.difficulty, false, 100, r.modifier),
            NextStep::Level(d) => (d, r.no_fail, r.speed_pct, r.modifier),
            NextStep::Tempo(p) => (r.difficulty, r.no_fail, p, r.modifier),
            NextStep::NoFail => (r.difficulty, true, r.speed_pct, r.modifier),
        };
        // Song select follows, so SONGS comes back to the chart just played.
        (self.song, self.difficulty, self.section, self.speed_pct) = (song, d, 0, speed);
        self.start(song, d, no_fail, speed, None, cmds);
        self.current_modifier = modifier;
        // The arena stays where it was, as on RETRY.
        self.start_retry = true;
    }

    /// Stay near the last clear. If every new song is a stretch,
    /// take the smallest jump. Setlist order breaks ties.
    fn discovery(&self, r: &RunResult) -> Option<usize> {
        let mut songs = self.unplayed(r.song);
        let Some(here) = self.rating(r.song, r.difficulty, r.modifier).filter(|_| !self.estimated_run) else {
            return songs.next();
        };
        let ceiling = here.saturating_add(u8::from(r.stars() >= 2));
        // Unplayed songs can't have Expert unlocked. Rate the actual preview.
        let target = r.difficulty.min(Difficulty::Hard);
        songs.min_by_key(|&i| match self.rating(i, target, r.modifier) {
            Some(lv) => (lv > ceiling, lv.abs_diff(here)),
            None => (true, u8::MAX),
        })
    }

    fn unplayed(&self, from: usize) -> impl Iterator<Item = usize> + '_ {
        let n = self.songs.len();
        let stars = self.profile.total_stars();
        (1..n).map(move |k| (from + k) % n).filter(move |&i| {
            let s = &self.songs[i];
            !s.tutorial && stars >= s.unlock_stars && Difficulty::ALL.into_iter().all(|d| self.profile.record(s.id, d).is_none())
        })
    }

    /// The chosen difficulty, or Hard where that is a locked Expert.
    fn difficulty_for(&self, song: usize) -> Difficulty {
        if progress::difficulty_unlocked(&self.profile, &self.songs[song], self.difficulty) {
            self.difficulty
        } else {
            Difficulty::Hard
        }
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
    fn carried_easy_suggests_practice_without_repeating_no_fail() {
        for (speed, next) in [(100, Some(90)), (90, Some(75)), (75, None)] {
            let mut d = Driver::new();
            let mut r = run(1, Difficulty::Easy, Grade::D, 400, true);
            r.counts = [0, 0, 24, 76, 0, 0];
            r.speed_pct = speed;
            assert_eq!(finish(&mut d, r), next.map(NextStep::Tempo));
            if let Some(speed_pct) = next {
                d.click(Act::NextStep);
                assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Easy, no_fail: true, speed_pct, section: None }));
            }
        }
    }

    #[test]
    fn an_old_clear_leads_to_a_medal_ladder_on_the_same_chart() {
        let mut d = Driver::new();
        let id = d.fe.songs[1].id;
        d.fe.profile =
            Profile::parse(&format!("pulsefire-profile 1\nbest {id} easy 0 900 9700 S 0 0 1 3\nbest {id} normal 0 900 8000 B 0 0 1 1\nmedal {id} normal 15\n"))
                .unwrap();
        let difficulty = Difficulty::Easy;
        let clear = |modifier, full_combo| RunResult { modifier, full_combo, ..run(1, difficulty, Grade::S, 1000, false) };
        for (r, want) in [
            (RunResult { assist: true, ..clear(Modifier::None, true) }, Some(NextStep::Song(2))),
            (RunResult { no_fail: true, ..clear(Modifier::None, true) }, Some(NextStep::Song(2))),
            (clear(Modifier::OneHand, true), Some(NextStep::Song(2))),
        ] {
            assert_eq!(finish(&mut d, r), want);
        }
        let mut current = Modifier::None;
        for target in [Modifier::Mirror, Modifier::Fade, Modifier::OneLife] {
            if target == Modifier::OneLife {
                assert_eq!(finish(&mut d, clear(current, false)), None);
            }
            let sections = vec![progress::SectionAcc { acc_bp: 9000, judged: 20 }; d.fe.sections(1).len()];
            assert_eq!(finish(&mut d, RunResult { sections, ..clear(current, true) }), Some(NextStep::Medal(target)));
            d.fe.set_replay_available(true);
            d.frame(MenuInput::default());
            assert_no_collisions(d.fe.layout(), "medal and replay");
            d.click(Act::NextStep);
            assert!(d.take().contains(&Command::StartSong { song: 1, difficulty, no_fail: false, speed_pct: 100, section: None }));
            assert_eq!((d.fe.run_modifier(), d.fe.chosen_modifier()), (target, target));
            current = target;
        }
        assert_eq!(finish(&mut d, clear(current, true)), None);
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(saved.medals(id, difficulty), 15);
        assert_eq!(saved.record(id, Difficulty::Normal).unwrap().score, 900);
    }

    #[test]
    fn songs_remembers_the_last_tempo_step() {
        let mut d = Driver::new();
        for a in [Act::Play, Act::Tempo, Act::Tempo, Act::Start] {
            d.click(a);
        }
        let attempt = |speed_pct| RunResult { speed_pct, ..run(1, Difficulty::Normal, Grade::A, 1000, false) };
        for speed in [75, 90] {
            finish(&mut d, attempt(speed));
            d.click(Act::NextStep);
        }
        finish(&mut d, attempt(100));
        d.click(Act::ToSongSelect);
        d.click(Act::Start);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 100, section: None }));
    }

    #[test]
    fn new_song_keeps_the_players_choice_after_leaving_records() {
        let mut d = Driver::new();
        d.fe.songs[3].unlock_stars = 1;
        for a in [Act::Records, Act::RecordFilter, Act::RecordFilter, Act::Record(1, Difficulty::Normal), Act::Mods, Act::Start] {
            d.click(a);
        }
        assert_eq!(d.fe.run_modifier(), Modifier::Fade);
        let clear = RunResult { modifier: Modifier::Fade, ..run(1, Difficulty::Normal, Grade::A, 1000, false) };
        assert_eq!(finish(&mut d, clear), Some(NextStep::NewSong(3)));
        d.click(Act::NextStep);
        d.click(Act::Start);
        assert_eq!(d.fe.run_modifier(), Modifier::Fade);
    }

    #[test]
    fn practice_climbs_to_a_real_medal_only_at_full_speed() {
        let mut d = Driver::new();
        let id = d.fe.songs[1].id;
        let difficulty = Difficulty::Normal;
        let modifier = Modifier::OneHand;
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\nbest {id} normal 0 900 8000 B 0 0 1 1\n")).unwrap();
        let attempt = |speed_pct| RunResult { speed_pct, modifier, ..run(1, difficulty, Grade::A, 1500, false) };
        for (speed, target) in [(75, 90), (90, 100)] {
            assert_eq!(finish(&mut d, attempt(speed)), Some(NextStep::Tempo(target)));
            assert_eq!(d.fe.profile.medals(id, difficulty), 0);
            assert_eq!(d.fe.profile.record(id, difficulty).unwrap().score, 900);
            d.click(Act::NextStep);
            assert!(d.take().contains(&Command::StartSong { song: 1, difficulty, no_fail: false, speed_pct: target, section: None }));
            assert_eq!(d.fe.run_modifier(), modifier);
        }
        finish(&mut d, attempt(100));
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(saved.medals(id, difficulty), modifier.medal_bit());
    }

    #[test]
    fn quick_losses_promote_the_lower_level_until_a_longer_run() {
        let mut d = Driver::new();
        for quick in [true, true, false] {
            d.fe.track_loss(quick);
            let step = finish(&mut d, run(1, Difficulty::Hard, Grade::F, 10, false));
            assert_eq!(step, Some(NextStep::Level(Difficulty::Normal)));
            let layout = d.fe.layout();
            let b = &layout.buttons[layout.find(Act::NextStep).unwrap()];
            assert_eq!(b.look == ButtonLook::Primary, d.fe.quick_losses == 2);
        }
    }

    #[test]
    fn tempo_steps_keep_safety_settings_and_retry_speed() {
        let mut d = Driver::new();
        let difficulty = Difficulty::Hard;
        let attempt = |grade, modifier, no_fail| RunResult { speed_pct: 90, modifier, ..run(1, difficulty, grade, 100, no_fail) };
        assert_eq!(finish(&mut d, attempt(Grade::F, Modifier::OneLife, false)), None);
        assert_eq!(finish(&mut d, attempt(Grade::F, Modifier::Mirror, false)), Some(NextStep::Tempo(75)));
        assert_eq!(finish(&mut d, attempt(Grade::B, Modifier::Mirror, true)), None);
        assert_eq!(finish(&mut d, attempt(Grade::A, Modifier::Mirror, true)), Some(NextStep::Tempo(100)));
        d.click(Act::NextStep);
        let start = Command::StartSong { song: 1, difficulty, no_fail: true, speed_pct: 100, section: None };
        assert!(d.take().contains(&start));
        finish(&mut d, run(1, difficulty, Grade::B, 100, true));
        d.click(Act::Retry);
        assert!(d.take().contains(&start));
        assert_eq!(d.fe.run_modifier(), Modifier::Mirror);
    }

    #[test]
    fn a_failed_promotion_keeps_the_harder_chart_until_the_slowest_speed() {
        let mut d = Driver::new();
        let id = d.fe.songs[1].id;
        let easy = Difficulty::Easy;
        let fail = |speed_pct, modifier| RunResult { speed_pct, modifier, ..run(1, Difficulty::Normal, Grade::F, 10, false) };
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\nbest {id} easy 0 900 9000 A 0 0 1 2\n")).unwrap();
        assert_eq!(finish(&mut d, fail(100, Modifier::None)), Some(NextStep::Level(easy)));
        assert_eq!(finish(&mut d, fail(100, Modifier::Mirror)), Some(NextStep::Level(easy)));
        d.fe.profile.add_medals(id, easy, Modifier::Mirror.medal_bit());
        assert_eq!(finish(&mut d, fail(100, Modifier::Mirror)), Some(NextStep::Tempo(90)));
        assert_eq!(finish(&mut d, fail(100, Modifier::None)), Some(NextStep::Tempo(90)));
        d.click(Act::NextStep);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 90, section: None }));
        assert_eq!(finish(&mut d, fail(90, Modifier::None)), Some(NextStep::Tempo(75)));
        d.click(Act::ToSongSelect);
        d.take();
        d.click(Act::Start);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 90, section: None }));
        assert_eq!(finish(&mut d, fail(75, Modifier::None)), Some(NextStep::Level(easy)));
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
        // A plain pass, or No-Fail: on to a song not heard yet.
        assert_eq!(go(Difficulty::Easy, Grade::B, false), Some(NextStep::Song(2)));
        assert_eq!(go(Difficulty::Easy, Grade::S, true), Some(NextStep::Song(2)));
        assert_eq!(go(Difficulty::Easy, Grade::A, false), Some(NextStep::Level(Difficulty::Normal)));
        assert_eq!(go(Difficulty::Normal, Grade::F, false), Some(NextStep::Level(Difficulty::Easy)));
        assert_eq!(go(Difficulty::Easy, Grade::A, false), Some(NextStep::Level(Difficulty::Normal)), "a fail is not a clear");
    }

    #[test]
    fn a_plain_pass_leads_through_every_open_song_then_to_normal() {
        let mut d = Driver::new();
        d.fe.profile.tutorial_done = true;
        let pass = |song, difficulty| run(song, difficulty, Grade::C, 1_000, false);
        assert_eq!(finish(&mut d, pass(1, Difficulty::Easy)), Some(NextStep::Song(2)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.screen(), d.fe.song, d.fe.difficulty), (Screen::SongSelect, 2, Difficulty::Easy));
        assert!(d.take().contains(&Command::Preview(Some(2))), "heard before it is started");
        // Every open song has been played: a first try at Normal.
        assert_eq!(finish(&mut d, pass(2, Difficulty::Easy)), Some(NextStep::Level(Difficulty::Normal)));
        assert_eq!(finish(&mut d, pass(2, Difficulty::Normal)), None);
        // A locked Expert on the next song falls back to Hard.
        d.fe.profile.records.retain(|r| r.0 != d.fe.songs[2].id);
        assert_eq!(finish(&mut d, pass(1, Difficulty::Expert)), Some(NextStep::Song(2)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.song, d.fe.difficulty), (2, Difficulty::Hard));
    }

    fn rate_song(d: &mut Driver, song: usize, full: u8, single: u8) {
        let stats = |level| [ChartStats { level, notes: 100, hits: 100, mines: 0, nps: 2.0 }; 4];
        d.fe.set_chart_stats(song, stats(full), stats(single));
    }

    #[test]
    fn discovery_tracks_hand_mode_and_avoids_a_jump_until_ready() {
        let mut d = Driver::new();
        d.fe = FrontEnd::new(Profile::default(), crate::catalogue::songs());
        rate_song(&mut d, 1, 5, 5);
        rate_song(&mut d, 2, 6, 3);
        rate_song(&mut d, 3, 3, 6);
        let mut r = run(1, Difficulty::Easy, Grade::B, 100, false);
        assert_eq!(finish(&mut d, r.clone()), Some(NextStep::Song(3)));
        r.modifier = Modifier::OneHand;
        assert_eq!(d.fe.discovery(&r), Some(2));
        r.grade = Grade::A;
        assert_eq!(d.fe.discovery(&r), Some(3));
        r.no_fail = true;
        assert_eq!(d.fe.discovery(&r), Some(2));
        rate_song(&mut d, 2, 6, 9);
        assert_eq!(finish(&mut d, r), Some(NextStep::Song(3)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.song, d.fe.no_fail, d.fe.chosen_modifier()), (3, true, Modifier::OneHand));
    }

    #[test]
    fn easy_graduation_previews_the_lightest_normal_for_the_active_hand() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\nbest glasswork easy 0 900 8000 B 0 0 1 1\n").unwrap();
        rate_song(&mut d, 1, 7, 3);
        rate_song(&mut d, 2, 3, 7);
        rate_song(&mut d, 3, 1, 1); // locked
        let pass = run(2, Difficulty::Easy, Grade::C, 100, true);
        assert_eq!(finish(&mut d, pass.clone()), Some(NextStep::Level(Difficulty::Normal)));
        let single = RunResult { modifier: Modifier::OneHand, ..pass };
        assert_eq!(finish(&mut d, single), Some(NextStep::NormalCard(1)));
        d.click(Act::NextStep);
        assert!(d.take().contains(&Command::Preview(Some(1))));
        d.click(Act::Start);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: true, speed_pct: 100, section: None }));
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
    }

    #[test]
    fn failed_normal_in_a_v1_save_does_not_end_the_star_trail() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse(concat!(
            "pulsefire-profile 1\n",
            "best glasswork easy 0 900 8000 B 0 0 1 1\n",
            "best ember-relay easy 0 900 8000 B 0 0 1 1\n",
            "best glasswork normal 0 100 3000 F 0 0 3 0\n"
        ))
        .unwrap();
        let pass = |i, level| run(i, level, Grade::B, 1000, false);
        for i in 1..=2 {
            rate_song(&mut d, i, 4, 4);
        }
        assert_eq!(finish(&mut d, pass(1, Difficulty::Easy)), Some(NextStep::NormalCard(2)), "fresh chart wins a tie");
        d.click(Act::NextStep);
        assert_eq!((d.fe.song, d.fe.difficulty), (2, Difficulty::Normal));
        finish(&mut d, pass(2, Difficulty::Normal));
        d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(finish(&mut d, pass(1, Difficulty::Easy)), Some(NextStep::NormalCard(1)), "preview before retry");
        assert_eq!(finish(&mut d, pass(1, Difficulty::Normal)), Some(NextStep::NewSong(3)));
    }

    #[test]
    fn no_fail_leads_past_lantern_drift_with_the_same_hand() {
        let mut d = Driver::new();
        d.fe = FrontEnd::new(Profile::default(), crate::catalogue::songs());
        let pass = |i, level| RunResult { modifier: Modifier::OneHand, ..run(i, level, Grade::C, 100, true) };
        let (easy, normal) = (Difficulty::Easy, Difficulty::Normal);
        for (song, step) in [(1, NextStep::Song(2)), (2, NextStep::Song(3)), (3, NextStep::NewSong(4))] {
            assert_eq!(finish(&mut d, pass(song, easy)), Some(step));
            d.click(Act::NextStep);
            d.click(Act::Start);
        }
        assert_eq!(finish(&mut d, pass(4, easy)), Some(NextStep::Level(normal)));
        d.click(Act::NextStep);
        assert!(d.take().contains(&Command::StartSong { song: 4, difficulty: normal, no_fail: true, speed_pct: 100, section: None }));
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        rate_song(&mut d, 1, 5, 3);
        rate_song(&mut d, 4, 4, 4);
        assert_eq!(finish(&mut d, pass(4, normal)), Some(NextStep::Song(1)));
        d.click(Act::NextStep);
        d.click(Act::Start);
        assert_eq!(finish(&mut d, pass(1, normal)), Some(NextStep::NewSong(5)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.song, d.fe.no_fail, d.fe.chosen_modifier()), (5, true, Modifier::OneHand));
    }

    #[test]
    fn old_easy_clears_lead_to_a_fourth_star_and_new_song() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\nbest glasswork easy 0 900 8000 B 0 0 1 1\nbest ember-relay easy 0 900 8000 B 0 0 1 1\n").unwrap();
        let pass = |i| RunResult { modifier: Modifier::OneHand, ..run(i, Difficulty::Normal, Grade::C, 1000, false) };
        rate_song(&mut d, 1, 4, 3);
        rate_song(&mut d, 2, 3, 4);
        assert_eq!(finish(&mut d, pass(1)), None, "too hard one-handed");
        rate_song(&mut d, 2, 5, 3);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::NextStep).is_some(), "rating arrived while Results was open");
        assert_eq!(finish(&mut d, pass(1)), Some(NextStep::Song(2)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.song, d.fe.difficulty, d.fe.chosen_modifier()), (2, Difficulty::Normal, Modifier::OneHand));
        assert!(d.take().contains(&Command::Preview(Some(2))));
        assert_eq!(finish(&mut d, pass(2)), Some(NextStep::NewSong(3)));
        assert_eq!(Profile::parse(&d.fe.profile.to_text()).unwrap().total_stars(), 4);
    }

    #[test]
    fn star_targets_respect_locks_grade_caps_and_level() {
        let mut d = Driver::new();
        for i in 0..5 {
            rate_song(&mut d, i, 4, 4);
        }
        let chase = |d: &Driver, grade, assist| d.fe.reward_chase(&RunResult { assist, ..run(1, Difficulty::Expert, grade, 1000, false) });
        let save = |d: &mut Driver, i, diff, grade| {
            progress::record_result(&mut d.fe.profile, &d.fe.songs, &run(i, diff, grade, 1000, false));
        };
        save(&mut d, 1, Difficulty::Hard, Grade::C);
        save(&mut d, 3, Difficulty::Hard, Grade::C);
        assert_eq!(chase(&d, Grade::A, false), None, "locked song and locked Expert");
        save(&mut d, 2, Difficulty::Hard, Grade::C);
        rate_song(&mut d, 2, 5, 5);
        assert_eq!(chase(&d, Grade::B, false), None);
        assert_eq!(chase(&d, Grade::A, false), Some(2));
        save(&mut d, 3, Difficulty::Expert, Grade::B);
        assert_eq!(chase(&d, Grade::A, false), Some(2), "two stars before one");
        rate_song(&mut d, 2, 6, 6);
        assert_eq!(chase(&d, Grade::A, false), Some(3));
        assert_eq!(chase(&d, Grade::S, true), None);
    }

    #[test]
    fn next_carries_a_medal_chase_between_proven_charts() {
        for modifier in [Modifier::Mirror, Modifier::Fade, Modifier::OneLife, Modifier::OneHand] {
            let mut d = Driver::new();
            let pass = |song| RunResult { modifier, ..run(song, Difficulty::Normal, Grade::B, 1000, false) };
            let id = d.fe.songs[2].id;
            d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\nbest {id} normal 0 900 8000 B 0 0 1 1\n")).unwrap();
            // No missions left to send the player back for.
            for i in [1, 2] {
                let id = d.fe.songs[i].id;
                d.fe.profile.add_missions(id, Difficulty::Normal, 7);
            }
            rate_song(&mut d, 1, 4, 4);
            rate_song(&mut d, 2, 5, 5);
            assert_eq!(finish(&mut d, pass(1)), None);
            rate_song(&mut d, 2, 4, 4);
            if modifier == Modifier::OneLife {
                assert_eq!(finish(&mut d, pass(1)), None);
                progress::record_result(&mut d.fe.profile, &d.fe.songs, &RunResult { full_combo: true, ..run(2, Difficulty::Normal, Grade::B, 900, false) });
            }
            assert_eq!(finish(&mut d, RunResult { assist: true, ..pass(1) }), None);
            assert_eq!(finish(&mut d, pass(1)), Some(NextStep::Song(2)));
            d.click(Act::NextStep);
            assert_eq!((d.fe.song, d.fe.difficulty, d.fe.chosen_modifier()), (2, Difficulty::Normal, modifier));
            assert_eq!(finish(&mut d, pass(2)), None);
            d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
            assert_eq!(finish(&mut d, pass(1)), None);
        }
    }

    #[test]
    fn with_nothing_else_to_earn_next_is_a_mission_in_reach() {
        let mut d = Driver::new();
        let st = progress::ChartStats { notes: 200, hits: 200, mines: 0, nps: 2.0, level: 4 };
        let normal = Difficulty::Normal;
        // Every open song cleared as well as this run; the third stays locked.
        for i in [1, 2] {
            d.fe.set_chart_stats(i, [st; 4], [st; 4]);
            let id = d.fe.songs[i].id;
            d.fe.profile.insert(id, crate::profile::Record { difficulty: normal, chart_hash: 0, score: 900, acc_bp: 8_000, grade: Grade::B, full_combo: false, no_fail: false, plays: 3, stars: 1, assist: false });
        }
        let pass = |combo, perfect, strays| RunResult { max_combo: combo, counts: [perfect, 0, 0, 1, 0, strays], ..run(1, normal, Grade::B, 800, false) };
        // 100, 150 and 0 are asked for. One just missed comes first.
        assert_eq!(finish(&mut d, pass(100, 135, 9)), Some(NextStep::Mission(Goal::Perfect(150))));
        assert!(d.fe.layout().buttons.iter().any(|b| b.act == Act::NextStep && b.text == "150"));
        d.fe.no_fail = true;
        d.click(Act::NextStep);
        assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { song: 1, no_fail: false, speed_pct: 100, .. })));
        assert_eq!(finish(&mut d, pass(10, 10, 3)), Some(NextStep::Mission(Goal::NoStrays)));
        // Far off all of them: another chart that still has some.
        assert_eq!(finish(&mut d, pass(10, 10, 9)), Some(NextStep::Song(2)));
        let id = d.fe.songs[2].id;
        d.fe.profile.add_missions(id, normal, 7);
        assert_eq!(finish(&mut d, pass(10, 10, 9)), None);
        assert_eq!(finish(&mut d, RunResult { assist: true, ..pass(100, 149, 0) }), None, "would not count");
        // All done here.
        finish(&mut d, pass(100, 150, 0));
        assert_eq!(finish(&mut d, pass(99, 149, 1)), None);
    }

    #[test]
    fn a_modifier_climbs_until_its_own_medal_is_won() {
        let mut d = Driver::new();
        let id = d.fe.songs[1].id;
        // Older save with a clear but no assist field or medals.
        d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\nbest {id} normal 0 900 8000 B 0 0 1 1\n")).unwrap();
        let easy = |modifier, assist| RunResult { modifier, assist, ..run(1, Difficulty::Easy, Grade::A, 1000, false) };
        assert_eq!(finish(&mut d, easy(Modifier::None, false)), Some(NextStep::Song(2)));
        d.fe.profile.add_medals(id, Difficulty::Normal, Modifier::Mirror.medal_bit());
        assert_eq!(finish(&mut d, easy(Modifier::OneHand, true)), Some(NextStep::Song(2)));
        assert_eq!(finish(&mut d, easy(Modifier::OneHand, false)), Some(NextStep::Level(Difficulty::Normal)));
        d.click(Act::NextStep);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        finish(&mut d, RunResult { modifier: Modifier::OneHand, ..run(1, Difficulty::Normal, Grade::C, 800, false) });
        d.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(finish(&mut d, easy(Modifier::OneHand, false)), Some(NextStep::Song(2)));
        d.click(Act::NextStep);
        assert_eq!((d.fe.screen(), d.fe.chosen_modifier()), (Screen::SongSelect, Modifier::OneHand), "still one hand");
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
                let row: Vec<_> = l.buttons.iter().filter(|b| b.rect.y == super::super::RESULTS_BUTTONS_Y).collect();
                assert_eq!(row.len(), 5);
                assert!(row.iter().all(|b| b.rect.hw >= 0.064 && b.rect.x.abs() + b.rect.hw <= l.w / 2.0 - 0.01), "{row:?}");
                assert!(row.iter().all(|b| b.content().icon.is_some()), "{row:?}");
            }
        }
    }
}

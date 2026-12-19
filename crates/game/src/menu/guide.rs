//! The guided first launch (GAME_DESIGN §7): STAND or SIT, one timing step,
//! the tutorial, then the first song on Easy. Every step can be skipped, and
//! a player who has done any of it starts on the title as usual.

use super::*;

/// Tap offsets past this are the output's own delay (Bluetooth), not the
/// player's habit: the picture is then held back to match.
const LATE_OUTPUT_MS: i32 = 60;

/// Icons of the steps, along the top of the guide's panels.
const STEPS: [Icon; 4] = [Icon::Stand, Icon::Pulse, Icon::Target, Icon::Play];

impl FrontEnd {
    /// Host: lead new players through the first launch. Without it they
    /// start on the title (tools and tests).
    pub fn set_guided(&mut self, on: bool) {
        self.guided = on;
        self.begin_guide();
    }

    /// Opens the guide for a profile nobody has played on.
    pub(super) fn begin_guide(&mut self) {
        if !self.guided {
            return;
        }
        self.difficulty = self.usual_difficulty();
        self.open_difficulty();
        if self.screen == Screen::Title && !players::in_use(&self.profile) && self.songs.iter().any(|s| s.tutorial) {
            self.screen = Screen::Welcome;
            self.anchor = true;
            self.dirty = true;
        }
    }

    /// No song cleared yet: the title leaves out TOUR, DAILY, RECORDS and
    /// REWARDS until one is.
    pub(super) fn early(&self) -> bool {
        self.guided && self.profile.tours.is_empty() && !self.profile.records.iter().any(|(_, r)| r.grade != Grade::F || r.stars > 0)
    }

    /// The difficulty played most, the harder of two equals. Easy at first.
    fn usual_difficulty(&self) -> Difficulty {
        let plays = |d| self.profile.records.iter().filter(|(_, r)| r.difficulty == d).map(|(_, r)| u64::from(r.plays)).sum::<u64>();
        Difficulty::ALL.into_iter().filter(|&d| plays(d) > 0).max_by_key(|&d| plays(d)).unwrap_or(Difficulty::Easy)
    }

    /// Hard where the selected song's Expert is still locked.
    pub(super) fn open_difficulty(&mut self) {
        if !self.songs[self.song].tutorial {
            self.browse_expert(|fe| progress::difficulty_unlocked(&fe.profile, &fe.songs[fe.song], Difficulty::Expert));
        }
    }

    /// The calibration on screen is the guide's one step.
    pub(super) fn guiding(&self) -> bool {
        self.screen == Screen::Calibrate && self.cal_return == Screen::Welcome
    }

    pub(super) fn choose_posture(&mut self, seated: bool, cmds: &mut Vec<Command>) {
        if self.profile.settings.flag(Key::Seated) != seated {
            self.profile.settings.set(Key::Seated, i32::from(seated));
            cmds.push(Command::SettingChanged(Key::Seated));
        }
        self.settings_dirty = false;
        cmds.push(Command::SaveProfile);
        // The timing step needs real clicks on a real clock.
        let timed = self.calibration_enabled && !self.estimated_input && self.audio_fault == AudioFault::None;
        if timed {
            self.activate_quiet(Act::Calibrate, cmds);
        } else {
            self.guide_timed(None, cmds);
        }
    }

    /// The guide's clicks were accepted (`Some`: their median) or skipped.
    pub(super) fn guide_timed(&mut self, median_ms: Option<f32>, cmds: &mut Vec<Command>) {
        if let Some(ms) = median_ms {
            let input = self.profile.settings.set(Key::InputOffset, ms.round() as i32);
            let visual = if input.abs() > LATE_OUTPUT_MS { -input } else { 0 };
            self.profile.settings.set(Key::VisualOffset, visual);
            self.profile.calibrated = true;
            self.calibration_done();
            cmds.push(Command::SettingChanged(Key::InputOffset));
            cmds.push(Command::SettingChanged(Key::VisualOffset));
            self.flush_settings(cmds);
        }
        let solo = self.profile.settings.flag(Key::OneHand);
        self.activate_quiet(if solo { Act::TutorialOneHand } else { Act::Tutorial }, cmds);
        self.cal = None;
    }

    /// The steps as icons: done in green, the current one gold.
    pub(super) fn guide_steps(l: &mut Layout<Act>, at: usize) {
        const PX: f32 = 0.0065;
        const PITCH: f32 = 0.13;
        let side = crate::icon::SIZE as f32 * PX;
        for (i, icon) in STEPS.into_iter().enumerate() {
            let x = PITCH * (i as f32 - (STEPS.len() - 1) as f32 * 0.5);
            let colour = match i.cmp(&at) {
                std::cmp::Ordering::Less => ui::ACCENT,
                std::cmp::Ordering::Equal => ui::GOLD,
                std::cmp::Ordering::Greater => ui::DIM,
            };
            l.icon(icon, x - side * 0.5, -0.385, PX, colour);
        }
    }

    pub(super) fn welcome_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.4, 0.95);
        l.label("PULSEFIRE", 0.0, 0.43, 0.020, Align::Centre, ui::ACCENT);
        for (seated, icon, text, x) in [(false, Icon::Stand, "STAND", -0.31), (true, Icon::Chair, "SIT", 0.31)] {
            // The last choice, when coming back from the next step.
            let look = if self.profile.settings.flag(Key::Seated) == seated { ButtonLook::Primary } else { ButtonLook::Normal };
            l.icon_button(Act::Posture(seated), Rect::new(x, -0.03, 0.59, 0.30), icon, text, true, look);
        }
        let settings = &self.profile.settings;
        let solo = settings.flag(Key::OneHand);
        let look = if solo { ButtonLook::Selected } else { ButtonLook::Normal };
        l.chip(Act::Toggle(Key::OneHand), Rect::new(-0.21, 0.21, 0.39, 0.09), Icon::OneHand, if solo { "1 HAND" } else { "2 HANDS" }, true, look);
        let hand = Key::DominantHand;
        l.chip(Act::Toggle(hand), Rect::new(0.21, 0.21, 0.39, 0.09), hand.icon(), settings.display(hand), true, ButtonLook::Normal);
        l.icon_button(Act::Back, Rect::new(0.0, -0.275, 0.36, 0.08), Icon::Skip, "SKIP", true, ButtonLook::Normal);
        if matches!(self.audio_fault, AudioFault::Off | AudioFault::Retrying) {
            let ready = self.audio_fault == AudioFault::Off;
            l.chip(Act::RetryAudio, Rect::new(0.43, -0.275, 0.42, 0.07), Icon::Speaker, "NO AUDIO", ready, ButtonLook::Selected);
        }
        Self::guide_steps(&mut l, 0);
        l
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{assert_no_collisions, run_step, Driver};
    use super::*;
    use crate::progress::tests::run;

    fn guided() -> Driver {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_guided(true);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.screen(), Screen::Welcome);
        assert_no_collisions(d.fe.layout(), "welcome");
        d
    }

    fn started(cmds: &[Command], song: usize) -> bool {
        cmds.iter().any(|c| matches!(c, Command::StartSong { song: s, difficulty: Difficulty::Easy, speed_pct: 100, section: None, .. } if *s == song))
    }

    #[test]
    fn a_first_launch_leads_to_the_first_song_on_easy() {
        let mut d = guided();
        d.click(Act::Posture(true));
        let cmds = d.take();
        assert!(cmds.contains(&Command::SettingChanged(Key::Seated)) && cmds.contains(&Command::SaveProfile));
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        assert_no_collisions(d.fe.layout(), "guide, clicks");
        d.click(Act::CalStart);
        run_step(&mut d, 30, 3);
        assert_no_collisions(d.fe.layout(), "guide, clicks done");
        d.take();
        // One step, then straight into the lessons.
        d.click(Act::CalAccept);
        let cmds = d.take();
        assert!(started(&cmds, 0) && cmds.contains(&Command::SaveProfile), "{cmds:?}");
        assert_eq!(d.fe.screen(), Screen::Playing);
        let p = &d.fe.profile;
        assert!(p.calibrated && p.settings.flag(Key::Seated));
        assert!((28..=32).contains(&p.settings.get(Key::InputOffset)));
        assert_eq!(p.settings.get(Key::VisualOffset), 0);
        // The lessons lead on to a song, with A/X as well as the laser.
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::B, 500, false), &mut Vec::new());
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "tutorial results");
        d.take();
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert!(started(&d.take(), 1));
        assert!(!d.fe.start_is_retry(), "a new song faces the player afresh");
        // Next launch: the title.
        let mut p = d.fe.profile.clone();
        p.tutorial_done = true;
        let mut d = Driver::new();
        d.fe.profile = p;
        d.fe.set_guided(true);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn a_late_output_holds_the_picture_back() {
        let mut d = guided();
        d.click(Act::Posture(false));
        d.click(Act::CalStart);
        run_step(&mut d, 180, 3);
        d.click(Act::CalAccept);
        let s = &d.fe.profile.settings;
        assert!((178..=182).contains(&s.get(Key::InputOffset)));
        assert_eq!(s.get(Key::VisualOffset), -s.get(Key::InputOffset));
    }

    #[test]
    fn skipping_the_guide_saves_the_hand_choice_for_the_next_launch() {
        let mut d = guided();
        d.click(Act::Toggle(Key::OneHand));
        d.click(Act::Toggle(Key::DominantHand));
        assert_no_collisions(d.fe.layout(), "left only");
        d.take();
        d.click(Act::Back);
        assert!(d.take().contains(&Command::SaveProfile));
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe = FrontEnd::new(saved, crate::progress::tests::songs());
        d.fe.set_guided(true);
        d.click(Act::Posture(false));
        assert_eq!(d.fe.profile.settings.dominant_hand(), Hand::Left);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
    }

    #[test]
    fn every_step_can_be_skipped_or_undone() {
        // To the title, where CALIBRATE is still on offer.
        let mut d = guided();
        d.click(Act::Back);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.screen(), Screen::Title);
        let l = d.fe.layout();
        assert_eq!(l.buttons[l.find(Act::Calibrate).unwrap()].look, ButtonLook::Selected);
        // B/Y from the clicks returns to the posture, then on past the timing.
        let mut d = guided();
        d.click(Act::Posture(false));
        d.click(Act::CalStart);
        d.frame(MenuInput { back: true, ..Default::default() });
        assert!(d.take().contains(&Command::Calibration(CalCommand::Stop)));
        assert_eq!(d.fe.screen(), Screen::Welcome);
        d.click(Act::Posture(false));
        d.click(Act::CalSkip);
        assert!(started(&d.take(), 0));
        assert!(!d.fe.profile.calibrated, "nothing was measured");
        // Leaving the lessons shows the songs, on Easy.
        d.fe.pause(&mut Vec::new());
        d.click(Act::QuitSong);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!((d.fe.selected_song(), d.fe.difficulty), (1, Difficulty::Easy));
    }

    #[test]
    fn unsteady_clicks_offer_another_try_or_the_lessons() {
        let mut d = guided();
        d.click(Act::Posture(false));
        d.click(Act::CalStart);
        run_step(&mut d, 0, 90);
        assert!(d.fe.layout().find(Act::CalAccept).is_none());
        assert!(d.fe.layout().find(Act::CalRetry).is_some());
        assert_no_collisions(d.fe.layout(), "guide, unsteady clicks");
        d.click(Act::CalSkip);
        assert!(started(&d.take(), 0));
    }

    #[test]
    fn without_sound_the_guide_goes_on_to_the_lessons() {
        for estimated in [false, true] {
            let mut d = guided();
            if estimated {
                d.fe.estimated_input = true;
            } else {
                d.fe.set_audio_fault(AudioFault::Off);
                d.click(Act::RetryAudio);
                assert!(d.take().contains(&Command::RetryAudio));
                assert_no_collisions(d.fe.layout(), "welcome without sound");
            }
            d.click(Act::Posture(false));
            assert!(started(&d.take(), 0));
        }
    }

    #[test]
    fn the_title_grows_after_a_first_clear() {
        let extras = [Act::Tour, Act::Records, Act::Rewards];
        let mut d = guided();
        d.fe.set_players(0, Default::default());
        d.fe.set_day(20_805);
        d.click(Act::Back);
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "a new player's title");
        assert!(extras.iter().all(|&a| d.fe.layout().find(a).is_none()));
        for a in [Act::Play, Act::Tutorial, Act::TutorialOneHand, Act::Calibrate, Act::Settings, Act::Players] {
            assert!(d.fe.layout().find(a).is_some(), "{a:?}");
        }
        for (grade, there) in [(Grade::F, false), (Grade::C, true)] {
            d.fe.song_finished(run(1, Difficulty::Easy, grade, 100, false), &mut Vec::new());
            d.click(Act::ToSongSelect);
            d.click(Act::Back);
            d.frame(MenuInput::default());
            assert!(extras.iter().all(|&a| d.fe.layout().find(a).is_some() == there), "{grade:?}");
        }
    }

    #[test]
    fn a_clear_on_no_fail_grows_the_title_whatever_came_first() {
        for order in [[false, true], [true, false]] {
            let mut d = guided();
            for no_fail in order {
                let grade = if no_fail { Grade::B } else { Grade::F };
                d.fe.song_finished(run(1, Difficulty::Easy, grade, if no_fail { 400 } else { 500 }, no_fail), &mut Vec::new());
            }
            assert!(!d.fe.early(), "no-fail first: {}", order[0]);
            // The same from the save.
            let mut again = Driver::new();
            again.fe.profile = Profile::parse(&d.fe.profile.to_text()).unwrap();
            again.fe.set_guided(true);
            assert!(!again.fe.early());
        }
    }

    #[test]
    fn song_select_opens_on_the_difficulty_played_most() {
        for (bests, want) in [
            ("", Difficulty::Easy),
            ("best a easy 0 1 8000 B 0 0 1 1\n", Difficulty::Easy),
            ("best a easy 0 1 8000 B 0 0 2 1\nbest b hard 0 1 8000 B 0 0 2 1\n", Difficulty::Hard),
            ("best a normal 0 1 8000 B 0 0 2 1\nbest b normal 0 1 8000 B 0 0 2 1\nbest b hard 0 1 8000 B 0 0 3 1\n", Difficulty::Normal),
        ] {
            let mut d = Driver::new();
            d.fe.profile = Profile::parse(&format!("pulsefire-profile 1\n{bests}")).unwrap();
            d.fe.set_guided(true);
            assert_eq!(d.fe.difficulty, want, "{bests}");
        }
    }

    #[test]
    fn a_returning_player_can_start_the_first_song_offered() {
        // Expert played most, on another song: Glasswork's may be locked.
        let save = |more: &str| {
            let mut p = Profile::parse(&format!("pulsefire-profile 1\nbest ember-relay hard 1 1 8000 B 0 0 1 2\nbest ember-relay expert 1 1 8000 B 0 0 5 2\n{more}")).unwrap();
            p.tutorial_done = true;
            p
        };
        for (more, want) in [("", Difficulty::Hard), ("best glasswork hard 1 1 8000 B 0 0 1 2\n", Difficulty::Expert)] {
            let mut launch = Driver::new();
            launch.fe.profile = save(more);
            launch.fe.set_guided(true);
            let mut slot = Driver::new();
            let mut slots: [Profile; players::PLAYERS] = Default::default();
            slots[1] = save(more);
            slot.fe.set_players(0, slots);
            slot.fe.set_guided(true);
            slot.fe.switch_player(1, &mut Vec::new());
            for (mut d, how) in [(launch, "launch"), (slot, "slot")] {
                d.frame(MenuInput::default());
                assert_eq!(d.fe.difficulty, want, "{how}");
                d.click(Act::Play);
                d.take();
                d.click(Act::Start);
                assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { song: 1, difficulty, .. } if *difficulty == want)), "{how}");
            }
        }
    }

    #[test]
    fn only_untouched_slots_are_guided() {
        let mut d = Driver::new();
        let mut slots: [Profile; players::PLAYERS] = Default::default();
        slots[1].tutorial_done = true;
        d.fe.profile.calibrated = true;
        d.fe.set_players(0, slots);
        d.fe.set_guided(true);
        for (n, want) in [(1, Screen::Title), (2, Screen::Welcome), (0, Screen::Title)] {
            d.fe.switch_player(n, &mut Vec::new());
            d.frame(MenuInput::default());
            assert_eq!(d.fe.screen(), want, "player {n}");
        }
        d.fe.clear_player(0, &mut Vec::new());
        assert_eq!(d.fe.screen(), Screen::Welcome, "an emptied slot starts over");
    }
}

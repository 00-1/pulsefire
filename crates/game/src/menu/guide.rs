//! The guided first launch (GAME_DESIGN §7): STAND or SIT, the tutorial,
//! then the first song on Easy. Every step can be skipped, and a player who
//! has done any of it starts on the title as usual.
//!
//! The timing step (24 clicks) comes first only on Bluetooth, whose delay
//! would spoil the lessons. Elsewhere the first song's own hits show whether
//! it is needed at all, and its results offer it if so.

use super::*;

/// Tap offsets past this are the output's own delay (Bluetooth), not the
/// player's habit: the picture is then held back to match.
pub(super) const LATE_OUTPUT_MS: i32 = 60;

/// The guide takes taps by itself when they were this steady (median
/// deviation) and this near the beat. Others wait for the player's ACCEPT:
/// a late output or a habit of tapping off the beat deserves a look.
const STEADY_MS: f32 = 15.0;
const NEAR_MS: f32 = LATE_OUTPUT_MS as f32;
/// How long the result shows before that, seconds.
const TAKE_SECS: f64 = 0.9;

/// Hits of a song that say as much as the clicks, and how well their mean
/// must be known (standard error).
const HEARD_HITS: u32 = 40;
const HEARD_ERROR_MS: f64 = 5.0;
/// A song this near the beat needs no correction (`RunResult::offset_hint`).
const HEARD_NEAR_MS: f64 = 12.0;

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
        self.guided && self.profile.tours.is_empty() && !self.profile.records.iter().any(|(_, r)| r.stars > 0)
    }

    /// Host: health running out does not end this song. Until a first song
    /// is cleared, an Easy one becomes No-Fail there instead.
    pub fn spares(&self, d: Difficulty) -> bool {
        d == Difficulty::Easy && self.early()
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
        self.screen == Screen::Calibrate && matches!(self.cal_return, Screen::Welcome | Screen::Results)
    }

    /// Real clicks on a real clock: without them there is nothing to tap to.
    fn can_click(&self) -> bool {
        self.calibration_enabled && !self.estimated_input && self.audio_fault == AudioFault::None
    }

    /// Bluetooth is late by more than a lesson forgives.
    fn clicks_first(&self) -> bool {
        self.host_route == Some(AudioRoute::Bluetooth)
    }

    /// The song on the results is a new player's, whose timing nobody has
    /// measured yet: the next step is the clicks.
    pub(super) fn clicks_due(&self) -> bool {
        let song = self.result.as_ref().is_some_and(|(r, _)| !self.songs[r.song].tutorial);
        self.guided && song && self.tour_run.is_none() && self.can_click() && !self.profile.calibrated && !self.clicks_declined
    }

    /// A song just ended. If its hits lay on the beat, the offsets are right
    /// as they are, and the clicks are never asked for.
    pub(super) fn hear_first_song(&mut self) {
        if !self.clicks_due() || self.estimated_run || self.offset_advice != OffsetAdvice::Ready {
            return;
        }
        let Some((r, _)) = &self.result else { return };
        let hits = r.counts[..3].iter().sum::<u32>();
        let on_beat = r.timing_ms.is_some_and(|(mean, sd)| mean.abs() <= HEARD_NEAR_MS && sd / f64::from(hits.max(1)).sqrt() <= HEARD_ERROR_MS);
        if hits >= HEARD_HITS && on_beat {
            self.profile.calibrated = true;
            self.calibration_done();
            self.settings_dirty = false; // the results save the profile
        }
    }

    /// A timing step just ended.
    pub(super) fn plan_steady_taps(&mut self) {
        let good = match self.cal.as_ref().map(|c| &c.step) {
            Some(Step::Review(Ok(r))) => r.mad_ms <= STEADY_MS && r.median_ms.abs() <= NEAR_MS,
            _ => false,
        };
        self.cal_auto = (good && self.guiding()).then_some(self.t + TAKE_SECS);
    }

    /// Goes on to the lessons once steady taps have been shown.
    pub(super) fn take_steady_taps(&mut self, cmds: &mut Vec<Command>) {
        let Some(at) = self.cal_auto else { return };
        if !self.guiding() || self.audio_off() || !matches!(self.cal.as_ref().map(|c| &c.step), Some(Step::Review(_))) {
            self.cal_auto = None;
            self.dirty = true;
        } else if self.t >= at {
            self.cal_auto = None;
            self.activate(Act::CalAccept, None, None, cmds);
        }
    }

    pub(super) fn choose_posture(&mut self, seated: bool, cmds: &mut Vec<Command>) {
        if self.profile.settings.flag(Key::Seated) != seated {
            self.profile.settings.set(Key::Seated, i32::from(seated));
            cmds.push(Command::SettingChanged(Key::Seated));
        }
        self.settings_dirty = false;
        cmds.push(Command::SaveProfile);
        if self.clicks_first() && self.can_click() {
            self.activate_quiet(Act::Calibrate, cmds);
        } else {
            self.start_lessons(cmds);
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
        if self.cal_return == Screen::Results {
            // Back to the results, where the usual next step waits. The
            // song's own hint was measured with the old offset.
            self.clicks_declined |= median_ms.is_none();
            self.discard_offset_advice();
            self.go(Screen::Results, cmds);
            self.cal = None;
            return;
        }
        self.start_lessons(cmds);
    }

    /// The guide's lessons, with or without clicks before them.
    fn start_lessons(&mut self, cmds: &mut Vec<Command>) {
        let solo = self.profile.settings.flag(Key::OneHand);
        self.activate_quiet(if solo { Act::TutorialOneHand } else { Act::Tutorial }, cmds);
        self.cal = None;
        self.first_lessons = true;
        self.leave_lessons_for_later(cmds);
    }

    /// The first lessons were started or skipped: either way the rest come
    /// before the first chart that needs them.
    pub(super) fn leave_lessons_for_later(&mut self, cmds: &mut Vec<Command>) {
        if !self.profile.tutorial_done {
            self.profile.untaught = crate::tutorial::later_bits(crate::tutorial::LATER);
            cmds.push(Command::SaveProfile);
        }
    }

    /// Host: the tutorial starting now is the first launch's short one.
    pub fn first_lessons(&self) -> bool {
        self.first_lessons
    }

    /// Host: the lessons before a song are over. Its start, once more.
    pub fn start_again(&self) -> Option<Command> {
        let (song, difficulty, no_fail) = self.current?;
        Some(Command::StartSong { song, difficulty, no_fail, speed_pct: self.current_speed, section: self.current_section })
    }

    /// Host: these lessons (`tutorial::later_bits`) are being played.
    pub fn taught(&mut self, bits: u8) {
        self.profile.untaught &= !bits;
    }

    /// The steps as icons: done in green, the current one gold. The clicks
    /// are one of them only where they come first.
    pub(super) fn guide_steps(&self, l: &mut Layout<Act>, now: Icon) {
        let steps: Vec<Icon> = STEPS.into_iter().filter(|&i| i != Icon::Pulse || now == Icon::Pulse || (self.clicks_first() && self.can_click())).collect();
        let at = steps.iter().position(|&i| i == now).unwrap_or(0);
        const PX: f32 = 0.0065;
        const PITCH: f32 = 0.13;
        let side = crate::icon::SIZE as f32 * PX;
        for (i, &icon) in steps.iter().enumerate() {
            let x = PITCH * (i as f32 - (steps.len() - 1) as f32 * 0.5);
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
        // The name stands in the valley over the panel (`quest/src/title.rs`).
        for (seated, icon, text, x) in [(false, Icon::Stand, "STAND", -0.31), (true, Icon::Chair, "SIT", 0.31)] {
            // The last choice, when coming back from the next step.
            let look = if self.profile.settings.flag(Key::Seated) == seated { ButtonLook::Primary } else { ButtonLook::Normal };
            l.icon_button(Act::Posture(seated), Rect::new(x, 0.03, 0.59, 0.42), icon, text, true, look);
        }
        let settings = &self.profile.settings;
        let solo = settings.flag(Key::OneHand);
        let look = if solo { ButtonLook::Selected } else { ButtonLook::Normal };
        l.chip(Act::Toggle(Key::OneHand), Rect::new(-0.42, 0.35, 0.39, 0.09), Icon::OneHand, if solo { "1 HAND" } else { "2 HANDS" }, true, look);
        let hand = Key::DominantHand;
        l.chip(Act::Toggle(hand), Rect::new(0.0, 0.35, 0.39, 0.09), hand.icon(), settings.display(hand), true, ButtonLook::Normal);
        // REDUCE MOTION, before the first ride rather than after it.
        let calm = Key::ReduceMotion;
        let look = if settings.flag(calm) { ButtonLook::Selected } else { ButtonLook::Normal };
        l.chip(Act::Toggle(calm), Rect::new(0.42, 0.35, 0.39, 0.09), calm.icon(), "CALM", true, look);
        l.icon_button(Act::Back, Rect::new(0.0, -0.275, 0.36, 0.08), Icon::Skip, "SKIP", true, ButtonLook::Normal);
        if matches!(self.audio_fault, AudioFault::Off | AudioFault::Retrying) {
            let ready = self.audio_fault == AudioFault::Off;
            l.chip(Act::RetryAudio, Rect::new(0.43, -0.275, 0.42, 0.07), Icon::Speaker, "NO AUDIO", ready, ButtonLook::Selected);
        }
        self.guide_steps(&mut l, Icon::Stand);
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

    /// The guide with the sound on Bluetooth, where the clicks come first.
    fn guided_late() -> Driver {
        let mut d = guided();
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut Vec::new());
        d
    }

    /// A first song whose hits averaged `mean` ms late.
    fn heard(mean: f64, sd: f64, hits: u32) -> RunResult {
        RunResult { counts: [hits, 0, 0, 1, 0, 0], timing_ms: Some((mean, sd)), ..run(1, Difficulty::Easy, Grade::B, 500, false) }
    }

    /// Guide, lessons and a first song on Easy, as `r` went.
    fn first_song(r: RunResult) -> Driver {
        let mut d = guided();
        d.click(Act::Posture(false));
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::B, 500, false), &mut Vec::new());
        d.click(Act::NextStep);
        d.fe.song_finished(r, &mut d.cmds);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.screen(), Screen::Results);
        d
    }

    #[test]
    fn a_first_song_on_the_beat_never_asks_for_the_clicks() {
        let mut d = first_song(heard(6.0, 30.0, 100));
        assert!(d.fe.profile.calibrated);
        assert_ne!(d.fe.next_step(), Some(next::NextStep::Clicks));
        // Nothing left to do on the title either.
        d.click(Act::ToSongSelect);
        d.click(Act::Back);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Calibrate).is_none());
        // Too few or too wild to tell, or off the beat: they are offered.
        for r in [heard(6.0, 30.0, 20), heard(3.0, 90.0, 100), heard(40.0, 30.0, 100), heard(-40.0, 30.0, 100)] {
            let d = first_song(r);
            assert!(!d.fe.profile.calibrated);
            assert_eq!(d.fe.next_step(), Some(next::NextStep::Clicks));
        }
    }

    #[test]
    fn a_first_song_off_the_beat_leads_to_the_clicks_and_back() {
        let mut d = first_song(heard(30.0, 20.0, 100));
        assert_no_collisions(d.fe.layout(), "results that offer the clicks");
        let usual = {
            let mut p = first_song(heard(30.0, 20.0, 100));
            p.fe.clicks_declined = true;
            p.fe.next_step()
        };
        // The default button leads there, on and back.
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "clicks after a song");
        d.frame(MenuInput { confirm: true, ..Default::default() });
        run_step(&mut d, 30, 3);
        let t = d.fe.t;
        while d.fe.screen() == Screen::Calibrate && d.fe.t < t + 2.0 {
            d.frame(MenuInput::default());
        }
        assert_eq!(d.fe.screen(), Screen::Results);
        assert!(d.take().contains(&Command::SaveProfile));
        assert!(d.fe.profile.calibrated);
        assert!((28..=32).contains(&d.fe.profile.settings.get(Key::InputOffset)));
        assert_eq!(d.fe.next_step(), usual, "then on as usual");
        assert!(d.fe.layout().find(Act::ApplyOffset).is_none(), "not corrected twice");
    }

    #[test]
    fn the_clicks_after_a_song_can_be_declined_once_and_for_all() {
        for skip in [true, false] {
            let mut d = first_song(heard(30.0, 20.0, 100));
            d.click(Act::NextStep);
            if skip {
                d.click(Act::CalSkip);
            } else {
                d.frame(MenuInput { back: true, ..Default::default() });
            }
            assert_eq!(d.fe.screen(), Screen::Results);
            assert!(!d.fe.profile.calibrated && d.fe.next_step() != Some(next::NextStep::Clicks));
            d.click(Act::Retry);
            d.fe.song_finished(heard(30.0, 20.0, 100), &mut Vec::new());
            d.frame(MenuInput::default());
            assert_ne!(d.fe.next_step(), Some(next::NextStep::Clicks));
        }
        // The headset taken off in the middle is not a refusal.
        let mut d = first_song(heard(30.0, 20.0, 100));
        d.click(Act::NextStep);
        d.click(Act::CalStart);
        d.fe.interrupt_calibration(&mut Vec::new());
        assert_eq!((d.fe.screen(), d.fe.next_step()), (Screen::Results, Some(next::NextStep::Clicks)));
        // The one-press correction does as well.
        d.click(Act::ApplyOffset);
        assert!(d.fe.profile.calibrated && d.fe.next_step() != Some(next::NextStep::Clicks));
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 30);
    }

    #[test]
    fn bluetooth_has_its_clicks_before_the_lessons() {
        let mut d = guided_late();
        d.click(Act::Posture(false));
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        d.click(Act::CalSkip);
        assert!(started(&d.take(), 0));
    }

    fn started(cmds: &[Command], song: usize) -> bool {
        cmds.iter().any(|c| matches!(c, Command::StartSong { song: s, difficulty: Difficulty::Easy, speed_pct: 100, section: None, .. } if *s == song))
    }

    #[test]
    fn a_first_launch_leads_to_the_first_song_on_easy() {
        // Away from Bluetooth the lessons start at once.
        let mut d = guided();
        d.click(Act::Posture(true));
        let cmds = d.take();
        assert!(started(&cmds, 0) && cmds.contains(&Command::SettingChanged(Key::Seated)) && cmds.contains(&Command::SaveProfile));
        assert_eq!((d.fe.screen(), d.fe.profile.calibrated), (Screen::Playing, false));
        let mut d = guided_late();
        d.click(Act::Posture(true));
        let cmds = d.take();
        assert!(cmds.contains(&Command::SettingChanged(Key::Seated)) && cmds.contains(&Command::SaveProfile));
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        assert_no_collisions(d.fe.layout(), "guide, clicks");
        d.click(Act::CalStart);
        run_step(&mut d, 30, 3);
        assert_no_collisions(d.fe.layout(), "guide, clicks done");
        d.take();
        // Steady taps are taken without a press or a number to read, then
        // straight into the lessons.
        assert!(d.fe.layout().buttons.is_empty());
        assert!(d.fe.layout().labels.iter().all(|l| !l.text.contains("MS") && !l.text.contains(|c: char| c.is_ascii_digit())));
        let t = d.fe.t;
        while d.fe.screen() == Screen::Calibrate && d.fe.t < t + 2.0 {
            d.frame(MenuInput::default());
        }
        assert!(d.fe.t - t >= TAKE_SECS - 0.1, "the result shows first");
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
        let mut d = guided_late();
        d.click(Act::Posture(false));
        d.click(Act::CalStart);
        run_step(&mut d, 180, 3);
        // Far off the beat: the player decides, still without numbers.
        for _ in 0..200 {
            d.frame(MenuInput::default());
        }
        assert_no_collisions(d.fe.layout(), "guide, late taps");
        assert!(d.fe.layout().labels.iter().all(|l| !l.text.contains("MS")));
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
        d.click(Act::Toggle(Key::ReduceMotion));
        assert_no_collisions(d.fe.layout(), "left only, calm");
        d.take();
        d.click(Act::Back);
        assert!(d.take().contains(&Command::SaveProfile));
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe = FrontEnd::new(saved, crate::progress::tests::songs());
        d.fe.set_guided(true);
        d.click(Act::Posture(false));
        assert_eq!(d.fe.profile.settings.dominant_hand(), Hand::Left);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        assert!(d.fe.profile.settings.flag(Key::ReduceMotion));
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
        let later = crate::tutorial::later_bits(crate::tutorial::LATER);
        assert_eq!(d.fe.profile.untaught, later, "mines and twins still get their lesson");
        // B/Y from the clicks returns to the posture, then on past the timing.
        let mut d = guided_late();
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
        d.hold(Act::QuitSong);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!((d.fe.selected_song(), d.fe.difficulty), (1, Difficulty::Easy));
        assert_eq!((d.fe.profile.tutorial_done, d.fe.profile.untaught), (false, later));
    }

    #[test]
    fn unsteady_clicks_offer_another_try_or_the_lessons() {
        let mut d = guided_late();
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
            let mut d = guided_late();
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

    /// LOW for a new player, seated or not.
    #[test]
    fn a_new_player_starts_with_few_obstacles() {
        use pulsefire_core::obstacle::Level;
        for seated in [false, true] {
            let mut d = guided();
            d.click(Act::Posture(seated));
            assert_eq!((d.fe.profile.settings.flag(Key::Seated), d.fe.profile.settings.obstacles()), (seated, Level::Low));
        }
    }

    #[test]
    fn the_title_grows_after_a_first_clear() {
        let extras = [Act::Tour, Act::Records];
        let mut d = guided();
        d.fe.set_players(0, Default::default());
        d.fe.set_day(20_805);
        d.click(Act::Back);
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "a new player's title");
        assert!(extras.iter().all(|&a| d.fe.layout().find(a).is_none()));
        for a in [Act::Play, Act::Tutorial, Act::Calibrate, Act::Settings, Act::Players] {
            assert!(d.fe.layout().find(a).is_some(), "{a:?}");
        }
        assert_eq!(d.fe.layout().buttons.len(), 5);
        // One lesson button, for the hands chosen.
        d.fe.profile.settings.set(Key::OneHand, 1);
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::TutorialOneHand).is_some() && d.fe.layout().find(Act::Tutorial).is_none());
        d.fe.profile.settings.set(Key::OneHand, 0);
        // Done with both: only what is left to do shows.
        (d.fe.profile.tutorial_done, d.fe.profile.calibrated) = (true, true);
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(d.fe.layout().buttons.iter().map(|b| b.act).collect::<Vec<_>>(), [Act::Play, Act::Players, Act::Settings]);
        assert_no_collisions(d.fe.layout(), "title after the guide");
        for (grade, there) in [(Grade::F, false), (Grade::C, true)] {
            d.fe.song_finished(run(1, Difficulty::Easy, grade, 100, false), &mut Vec::new());
            d.click(Act::ToSongSelect);
            d.click(Act::Back);
            d.frame(MenuInput::default());
            assert!(extras.iter().all(|&a| d.fe.layout().find(a).is_some() == there), "{grade:?}");
        }
        // With everything there: PLAY and five more, REWARDS inside RECORDS.
        d.fe.set_day(20_805);
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "the whole title");
        let all = [Act::Play, Act::Tour, Act::Daily, Act::Records, Act::Players, Act::Settings];
        assert_eq!(d.fe.layout().buttons.iter().map(|b| b.act).collect::<Vec<_>>(), all);
        d.click(Act::Records);
        d.click(Act::Rewards);
        d.click(Act::Back);
        assert_eq!(d.fe.screen(), Screen::Records);
        d.click(Act::Back);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn song_select_shows_practice_choices_after_a_first_try_or_three_stars() {
        let extras = [Act::NoFail, Act::Tempo, Act::Section, Act::Mods];
        let shown = |d: &Driver| extras.map(|a| d.fe.layout().find(a).is_some());
        let mut d = guided();
        d.click(Act::Back);
        d.click(Act::Play);
        assert_eq!(shown(&d), [false; 4]);
        assert!(d.fe.layout().find(Act::Autoplay).is_none());
        assert_no_collisions(d.fe.layout(), "a new player's song select");
        assert_eq!(d.fe.layout().buttons[d.fe.default_focus().unwrap()].act, Act::Start);
        // Trying the song brings them for it, a fail too, and not for others.
        let song = d.fe.selected_song();
        d.fe.song_finished(run(song, Difficulty::Easy, Grade::F, 100, false), &mut Vec::new());
        d.click(Act::ToSongSelect);
        assert_eq!(shown(&d), [true; 4]);
        d.click(Act::NextSong);
        assert_eq!(shown(&d), [false; 4]);
        // One already switched on stays in sight.
        d.fe.no_fail = true;
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(shown(&d), [true; 4]);
        d.fe.no_fail = false;
        // Three stars bring them everywhere.
        d.fe.song_finished(run(song, Difficulty::Easy, Grade::S, 900, false), &mut Vec::new());
        assert!(d.fe.profile.total_stars() >= SIMPLE_STARS);
        d.click(Act::ToSongSelect);
        for _ in 0..3 {
            assert_eq!(shown(&d), [true; 4]);
            d.click(Act::NextSong);
        }
    }

    #[test]
    fn a_clear_on_no_fail_grows_the_title_whatever_came_first() {
        for order in [[false, true], [true, false]] {
            let mut d = guided();
            assert!(d.fe.spares(Difficulty::Easy) && !d.fe.spares(Difficulty::Normal));
            for no_fail in order {
                let grade = if no_fail { Grade::B } else { Grade::F };
                d.fe.song_finished(run(1, Difficulty::Easy, grade, if no_fail { 400 } else { 500 }, no_fail), &mut Vec::new());
            }
            assert!(!d.fe.early(), "no-fail first: {}", order[0]);
            assert!(!d.fe.spares(Difficulty::Easy));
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

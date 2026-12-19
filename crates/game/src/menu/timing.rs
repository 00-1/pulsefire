//! A run played with poll-time estimates can show grades but earns no records.
use super::{ui, Act, Align, FrontEnd, Layout, Screen};

/// A result's timing belongs to the output heard during this attempt.
/// A silent or mixed-output attempt can still have a valid score.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum OffsetAdvice {
    Ready,
    Applied,
    Unavailable,
}

impl FrontEnd {
    /// XR host only. A tap against a poll cannot calibrate the output
    /// for a later run timed at the actual trigger edge.
    pub fn set_xr_clock_available(&mut self, available: bool) {
        let estimated = !available;
        if self.estimated_input == estimated {
            return;
        }
        self.estimated_input = estimated;
        self.set_calibration_enabled(available, self.rate);
        if estimated && matches!(self.screen, Screen::Playing | Screen::Paused) {
            self.estimated_run = true;
        }
    }

    /// Keep the decision through pause, retrying clock conversion and
    /// subsequent legs of the same TOUR or ENDLESS run.
    pub(super) fn start_timing(&mut self) {
        // A stream whose route lookup failed must not retune the last
        // known device in the profile. Hosts without routes have neither.
        self.offset_advice = if self.audio_off() || self.host_route != self.profile.route {
            OffsetAdvice::Unavailable
        } else {
            OffsetAdvice::Ready
        };
        let continuing = self
            .tour_run
            .as_ref()
            .is_some_and(|r| !r.over && !r.played.is_empty())
            || self
                .endless
                .as_ref()
                .is_some_and(|r| !r.over && r.cleared > 0);
        self.estimated_run = self.estimated_input || (continuing && self.estimated_run);
    }

    /// Invalidate through pause, results and replay until a fresh start.
    pub(super) fn discard_offset_advice(&mut self) {
        self.offset_advice = OffsetAdvice::Unavailable;
        self.dirty |= self.screen == Screen::Results;
    }

    pub(super) fn result_offset(&self) -> Option<i32> {
        if self.screen != Screen::Results || self.estimated_run || self.offset_advice == OffsetAdvice::Unavailable {
            return None;
        }
        self.result.as_ref()?.0.offset_hint()
    }

    /// Includes a section pass started before XR time conversion recovered.
    pub fn estimated_run(&self) -> bool {
        self.estimated_run
    }

    pub(super) fn tour_header(&self, layout: &mut Layout<Act>, showing_run: bool, key: &str) {
        if self.estimated_input || (showing_run && self.estimated_run) {
            layout.label("PRACTICE", -0.76, 0.47, ui::SMALL_PX, Align::Left, ui::WARN);
        } else {
            self.run_mark(layout, key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::{assert_no_collisions, Driver};
    use crate::profile::{Daily, Profile};
    use crate::progress::tests::{run, songs};
    use pulsefire_core::chart::Difficulty::Normal;
    use pulsefire_core::modifier::Modifier;
    use pulsefire_core::score::{Grade, ScoreState};

    fn practice(d: &mut Driver) {
        d.frame(Default::default());
        let layout = d.fe.layout();
        assert!(layout.labels.iter().any(|l| l.text == "PRACTICE"));
        assert_no_collisions(layout, "estimated timing");
    }

    #[test]
    fn estimated_song_is_practice_until_a_fresh_start_with_conversion() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_xr_clock_available(false);
        d.fe.set_players(0, Default::default());
        d.fe.switch_player(1, &mut Vec::new());
        practice(&mut d);
        assert!(d.fe.layout().find(Act::Calibrate).is_none());
        let id = d.fe.songs[1].id;
        d.fe.profile.daily = Some(Daily {
            day: 1,
            song: id.into(),
            modifier: Modifier::Mirror,
            unknown_modifier: None,
            done: false,
            streak: 0,
            best: 0,
        });
        d.click(Act::Play);
        d.click(Act::Mods);
        practice(&mut d);
        d.click(Act::Start);
        assert!(d.fe.estimated_run());
        d.fe.pause(&mut Vec::new());
        d.fe.set_xr_clock_available(true);
        d.click(Act::Resume);
        let mut r = run(1, Normal, Grade::S, 10_000, false);
        r.modifier = Modifier::Mirror;
        assert!(r.offset_hint().is_some());
        d.fe.song_finished(r.clone(), &mut Vec::new());
        practice(&mut d);
        assert!(d.fe.layout().find(Act::ApplyOffset).is_none());
        assert!(d.fe.profile.records.is_empty());
        assert_eq!(d.fe.profile.total_medals(), 0);
        assert!(!d.fe.profile.daily.as_ref().unwrap().done);
        assert_eq!(d.fe.profile.career.combo, 0);
        assert!(!d.fe.result().unwrap().1.new_best);

        d.click(Act::Retry);
        assert!(!d.fe.estimated_run());
        d.fe.song_finished(r, &mut Vec::new());
        d.frame(Default::default());
        assert!(d.fe.layout().find(Act::ApplyOffset).is_some());
        assert!(d.fe.result().unwrap().1.new_best);
        assert_eq!(d.fe.profile.total_medals(), 1);
        assert!(d.fe.profile.daily.as_ref().unwrap().done);
    }

    #[test]
    fn a_tour_cannot_bank_an_earlier_estimated_leg_after_recovery() {
        let mut d = Driver::new();
        for diff in [
            Normal,
            pulsefire_core::chart::Difficulty::Easy,
            pulsefire_core::chart::Difficulty::Hard,
        ] {
            crate::progress::record_result(
                &mut d.fe.profile,
                &songs(),
                &run(1, diff, Grade::S, 10, false),
            );
        }
        d.fe.set_xr_clock_available(false);
        d.click(Act::Tour);
        practice(&mut d);
        d.click(Act::StartTour);
        for song in 1..=4 {
            if song > 1 {
                d.click(Act::NextTourSong);
            }
            assert!(d.fe.estimated_run());
            d.fe.song_finished(run(song, Normal, Grade::S, 1_000, false), &mut Vec::new());
            d.fe.set_xr_clock_available(true);
        }
        assert_eq!(d.fe.tour_run().unwrap().score(), 4_000);
        assert!(d.fe.profile.tours.is_empty());
        assert_eq!(d.fe.profile.total_stars(), 9);
    }

    #[test]
    fn endless_keeps_playing_without_banking_estimated_drops() {
        let mut d = Driver::new();
        d.fe = FrontEnd::new(Profile::default(), crate::catalogue::songs());
        d.fe.set_xr_clock_available(false);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        practice(&mut d);
        d.click(Act::StartTour);
        let mut score = ScoreState::new(Normal, false);
        score.score = 1_000;
        score.max_combo = 10;
        d.fe.set_xr_clock_available(true);
        d.fe.endless_cleared(&score, &mut Vec::new());
        assert!(d.fe.estimated_run());
        d.fe.endless_paused(&score, &mut Vec::new());
        d.fe.endless_failed(&score, &mut Vec::new());
        practice(&mut d);
        assert_eq!(d.fe.endless_run().unwrap().cleared, 1);
        assert!(d.fe.profile.tours.is_empty());
        assert_eq!(d.fe.profile.career.combo, 0);
    }
}

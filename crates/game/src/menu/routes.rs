//! Per-output calibration and the NEW AUDIO prompt.

use super::{AudioFault, AudioRoute, ButtonLook, Command, FrontEnd, Key, Profile, Screen, Step};

/// Short name of an audio output for menus.
pub fn route_label(r: AudioRoute) -> &'static str {
    match r {
        AudioRoute::BuiltIn => "SPEAKER",
        AudioRoute::Wired => "WIRED",
        AudioRoute::Bluetooth => "BT",
        AudioRoute::Usb => "USB",
        AudioRoute::Other => "AUDIO",
    }
}

fn live_offsets(profile: &Profile) -> (i32, i32) {
    (profile.settings.get(Key::InputOffset), profile.settings.get(Key::VisualOffset))
}

// Keep NEW AUDIO across a relaunch only when another route is known.
pub(super) fn initial_guess(profile: &Profile) -> Option<(i32, i32)> {
    let route = profile.route?;
    let new = profile.route_offsets(route).is_none() && !profile.route_offsets.is_empty();
    // Files from before the guess was saved: the live offsets are all there is.
    new.then(|| profile.route_guess.unwrap_or_else(|| live_offsets(profile)))
}

impl FrontEnd {
    /// Host: the audio output in use (after every stream open). Offsets are
    /// kept per route: leaving a route stores its live offsets, entering a
    /// known route restores its own, and entering an unknown one keeps the
    /// current values and flags CALIBRATE. The first route ever reported
    /// adopts the existing offsets. An unknown output keeps saved offsets,
    /// but we cannot apply a previous stream's timing suggestion to it.
    pub fn set_audio_route(&mut self, route: Option<AudioRoute>, cmds: &mut Vec<Command>) {
        if route.is_none() || self.host_route != route {
            self.discard_offset_advice();
        }
        self.host_route = route;
        let Some(new) = route else { return };
        if self.profile.route == Some(new) {
            return;
        }
        let first = self.profile.route.is_none();
        // A review (including CHECK) measures the old output. Leave as on
        // Back before restoring offsets, keeping only already accepted edits.
        if !first && self.screen == Screen::Calibrate && self.cal.as_ref().is_some_and(|c| !matches!(c.step, Step::Done)) {
            self.leave_calibration(cmds);
            self.settings_dirty = false; // saved below with the new route
        }
        // Unknown trailing fields describe only the outgoing guess.
        self.profile.tails.remove("guess");
        let live = live_offsets(&self.profile);
        if self.profile.route_guess != Some(live) {
            self.profile.store_route_offsets();
        }
        self.profile.route = Some(new);
        match self.profile.route_offsets(new) {
            Some((i, v)) => {
                self.profile.route_guess = None;
                self.profile.settings.set(Key::InputOffset, i);
                self.profile.settings.set(Key::VisualOffset, v);
                cmds.push(Command::SettingChanged(Key::InputOffset));
                cmds.push(Command::SettingChanged(Key::VisualOffset));
            }
            None => {
                self.profile.route_guess = (!first).then_some(live);
            }
        }
        cmds.push(Command::SaveProfile);
        self.dirty = true;
    }

    pub(super) fn audio_off(&self) -> bool {
        matches!(self.audio_fault, AudioFault::Off | AudioFault::Retrying)
    }

    /// Only offer calibration on a working output. Keep the guess while
    /// the pause panel needs its right column for NO AUDIO and RETRY.
    pub fn route_prompt(&self) -> bool {
        self.profile.route_guess.is_some() && self.calibration_enabled && !self.audio_off()
    }

    pub(super) fn calibration_look(&self) -> ButtonLook {
        if self.profile.calibrated && self.profile.route_guess.is_none() { ButtonLook::Normal } else { ButtonLook::Selected }
    }

    /// The offsets now belong to the current audio route.
    pub(super) fn calibration_done(&mut self) {
        self.profile.tails.remove("guess");
        self.profile.store_route_offsets();
        self.profile.route_guess = None;
        self.settings_dirty = true;
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::{tests::Driver, Act};

    #[test]
    fn silent_menus_offer_retry_instead_of_a_display_clock_calibration() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_fault(AudioFault::Off);
        d.frame(Default::default());
        d.click(Act::Calibrate);
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(d.fe.layout().find(Act::RetryAudio).is_some());
        d.click(Act::Settings);
        d.click(Act::Page(d.fe.settings_page_of(Key::MusicVolume).unwrap() as u8));
        assert!(d.fe.layout().find(Act::Calibrate).is_none());
        d.take();
        d.click(Act::RetryAudio);
        assert_eq!(d.take(), [Command::RetryAudio]);
        d.fe.set_audio_fault(AudioFault::None);
        d.click(Act::Calibrate);
        assert_eq!(d.fe.screen(), Screen::Calibrate);
    }

    #[test]
    fn losing_the_output_before_start_keeps_the_step_and_the_saved_offsets() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.profile.settings.set(Key::InputOffset, 70);
        d.fe.set_guided(true);
        d.fe.host_route = Some(AudioRoute::Bluetooth);
        d.click(Act::Posture(false));
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        d.fe.interrupt_calibration(&mut Vec::new());
        d.fe.set_audio_fault(AudioFault::Off);
        d.frame(Default::default());
        assert!(d.fe.layout().find(Act::CalStart).is_none());
        d.take();
        d.click(Act::RetryAudio);
        assert_eq!(d.take(), [Command::RetryAudio]);
        assert!(d.fe.layout().find(Act::CalStart).is_none());
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 70);
        d.fe.set_audio_fault(AudioFault::None);
        d.click(Act::CalStart);
        assert!(d.fe.calibration_running());
    }

    #[test]
    fn retry_precedes_a_new_route_prompt_until_sound_returns() {
        let mut d = Driver::new();
        let mut cmds = Vec::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut cmds);
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.pause(&mut cmds);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut cmds);
        d.frame(Default::default());
        let guess = d.fe.profile.route_guess;
        assert!(guess.is_some() && d.fe.layout().find(Act::Calibrate).is_some());
        d.take();

        for _ in 0..2 {
            d.fe.set_audio_route(None, &mut cmds);
            d.fe.set_audio_fault(AudioFault::Off);
            d.frame(Default::default());
            assert!(d.fe.layout().find(Act::Calibrate).is_none());
            assert!(d.fe.layout().labels.iter().any(|l| l.text == "NO AUDIO"));
            d.click(Act::RetryAudio);
            assert_eq!(d.take(), [Command::RetryAudio]);
            let panel = d.fe.layout();
            assert!(!panel.buttons[panel.find(Act::RetryAudio).unwrap()].enabled);
            assert_eq!(d.fe.screen(), Screen::Paused);
        }

        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut cmds);
        d.fe.set_audio_fault(AudioFault::None);
        d.frame(Default::default());
        assert_eq!(d.fe.profile.route_guess, guess);
        assert!(d.fe.layout().find(Act::RetryAudio).is_none());
        assert!(d.fe.layout().find(Act::Calibrate).is_some());
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "NEW AUDIO"));
    }
}

//! Per-output calibration and the NEW AUDIO prompt.

use super::{AudioRoute, ButtonLook, Command, FrontEnd, Key, Profile, Screen, Step};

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
    /// adopts the existing offsets. `None` (unknown) changes nothing.
    pub fn set_audio_route(&mut self, route: Option<AudioRoute>, cmds: &mut Vec<Command>) {
        let Some(new) = route else { return };
        self.host_route = route;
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

    /// The current audio output has no calibrated offsets yet.
    pub fn route_prompt(&self) -> bool {
        self.profile.route_guess.is_some() && self.calibration_enabled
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

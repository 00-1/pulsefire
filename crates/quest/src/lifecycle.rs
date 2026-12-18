//! Android activity + OpenXR session bookkeeping for the Quest main loop,
//! kept free of device types so every transition is tested on the host.
//!
//! `xr_app` feeds it Android lifecycle events, XR session state changes and
//! per-frame view/render validity; it answers with what to do: begin/end the
//! session, exit, suspend the game, bring it back to the foreground, and
//! whether trigger input is live and the trigger gates must be reset (so a
//! trigger held across an interruption needs a release before it fires).

/// The OpenXR session states the loop reacts to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrState {
    Ready,
    Synchronized,
    Visible,
    Focused,
    Stopping,
    Exiting,
    LossPending,
    Other,
}

/// What the loop must do after a session state change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionAction {
    None,
    /// `xrBeginSession`, then per-session setup (refresh rate, perf levels).
    Begin,
    /// `xrEndSession`.
    End,
    /// Leave the main loop.
    Exit,
}

/// What to do with the game this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameCall {
    /// Views invalid or nothing to render: suspend the game (once).
    Suspend,
    /// Still unrenderable and already suspended: leave the game alone.
    Skip,
    /// Run `App::frame`; `foreground` first when coming back from a suspend
    /// with focus (song select restarts its preview).
    Frame { foreground: bool },
}

#[derive(Debug, Default)]
pub struct Lifecycle {
    /// The XR session is begun (between READY and STOPPING).
    running: bool,
    /// The Android activity is resumed.
    resumed: bool,
    /// The XR session has input focus.
    focused: bool,
    /// The activity is being destroyed: exit is requested once.
    quit: bool,
    exit_requested: bool,
    /// The game is suspended (paused, preview stopped) until foregrounded.
    suspended: bool,
    /// A pause is due (Android pause, focus loss, session stop, audio loss);
    /// taken once per loop iteration by [`Lifecycle::take_pause`].
    pending_pause: bool,
    /// Trigger gates must be reset before the next input sync.
    reset_gates: bool,
}

impl Lifecycle {
    pub fn running(&self) -> bool {
        self.running
    }

    pub fn suspended(&self) -> bool {
        self.suspended
    }

    /// Android `onResume`.
    pub fn resume(&mut self) {
        self.resumed = true;
    }

    /// Android `onPause` (`destroy`: `onDestroy`): pause the game; a destroy
    /// also asks the session to exit.
    pub fn pause(&mut self, destroy: bool) {
        self.resumed = false;
        self.reset_gates = true;
        self.pending_pause = true;
        self.quit |= destroy;
    }

    /// True once after a destroy: call `xrRequestExitSession` (if the
    /// session is not running, just leave the loop).
    pub fn take_exit_request(&mut self) -> bool {
        let first = self.quit && !self.exit_requested;
        self.exit_requested |= first;
        first
    }

    pub fn session(&mut self, state: XrState) -> SessionAction {
        match state {
            XrState::Ready => {
                self.running = true;
                SessionAction::Begin
            }
            XrState::Focused => {
                self.focused = true;
                SessionAction::None
            }
            XrState::Visible | XrState::Synchronized => {
                // SYNCHRONIZED also covers a dropped VISIBLE event.
                // FOCUSED -> VISIBLE: system menu or Home overlay over the game.
                self.pending_pause |= self.focused;
                self.focused = false;
                self.reset_gates = true;
                SessionAction::None
            }
            XrState::Stopping => {
                self.pending_pause = true;
                self.reset_gates = true;
                self.running = false;
                self.focused = false;
                SessionAction::End
            }
            XrState::Exiting | XrState::LossPending => SessionAction::Exit,
            XrState::Other => SessionAction::None,
        }
    }

    /// XR events were dropped: a trigger edge may be lost, re-arm the gates.
    pub fn events_lost(&mut self) {
        self.reset_gates = true;
    }

    /// The audio stream went away (or a reopened one arrived): pause.
    pub fn audio_lost(&mut self) {
        self.pending_pause = true;
    }

    /// A pause is due: suspend the game now (also when the session is not
    /// running, so audio stops at once). The gates reset with it.
    pub fn take_pause(&mut self) -> bool {
        let due = std::mem::take(&mut self.pending_pause);
        if due {
            self.suspended = true;
            self.reset_gates = true;
        }
        due
    }

    /// Reset the trigger gates before this frame's input sync?
    pub fn take_gate_reset(&mut self) -> bool {
        std::mem::take(&mut self.reset_gates)
    }

    /// Sync actions and read triggers/buttons this frame?
    pub fn input_live(&self) -> bool {
        self.focused && self.resumed && !self.quit
    }

    /// After the frame wait and view location: suspend, skip or run the game.
    pub fn frame(&mut self, views_ok: bool, should_render: bool) -> FrameCall {
        if !views_ok || !should_render {
            self.reset_gates = true;
            if self.suspended {
                return FrameCall::Skip;
            }
            self.suspended = true;
            return FrameCall::Suspend;
        }
        let foreground = self.suspended && self.input_live();
        if foreground {
            self.suspended = false;
        }
        FrameCall::Frame { foreground }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Shot;
    use crate::game::HandPose;
    use crate::harness::Driver;
    use crate::math;
    use crate::trigger::{Sample, Trigger};
    use pulsefire_core::chart::Hand;
    use pulsefire_game::{Act, Profile, Screen};

    /// A started app: READY, SYNCHRONIZED, VISIBLE, FOCUSED and resumed.
    fn started() -> Lifecycle {
        let mut lc = Lifecycle::default();
        lc.resume();
        for s in [XrState::Ready, XrState::Synchronized, XrState::Visible, XrState::Focused] {
            lc.session(s);
        }
        assert!(!lc.take_pause(), "start-up is not an interruption");
        lc
    }

    #[test]
    fn start_up_runs_without_a_pause_and_with_live_input() {
        let mut lc = started();
        assert!(lc.running() && lc.input_live());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
    }

    #[test]
    fn synchronized_after_lost_visible_event_disables_input_and_pauses_once() {
        let mut lc = started();
        lc.events_lost();
        lc.session(XrState::Synchronized);
        assert!(!lc.input_live());
        assert!(lc.take_pause());
        assert!(!lc.take_pause());
        lc.session(XrState::Focused);
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    }

    #[test]
    fn visible_then_focused_in_one_drain_still_pauses_once_and_foregrounds_once() {
        let mut lc = started();
        lc.take_gate_reset();
        lc.session(XrState::Visible);
        lc.session(XrState::Focused);
        assert!(lc.take_gate_reset(), "a trigger held over the overlay needs a release");
        assert!(lc.take_pause());
        assert!(!lc.take_pause());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
    }

    #[test]
    fn stopping_ends_the_session_and_pauses_without_another_frame() {
        let mut lc = started();
        assert_eq!(lc.session(XrState::Stopping), SessionAction::End);
        assert!(!lc.running() && !lc.input_live());
        assert!(lc.take_pause());
        // Back: READY begins again, focus returns, the first frame foregrounds.
        assert_eq!(lc.session(XrState::Ready), SessionAction::Begin);
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false }, "not focused yet");
        lc.session(XrState::Focused);
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    }

    #[test]
    fn invalid_views_suspend_once_and_valid_views_foreground_once() {
        let mut lc = started();
        lc.take_gate_reset();
        assert_eq!(lc.frame(false, true), FrameCall::Suspend);
        assert_eq!(lc.frame(true, false), FrameCall::Skip);
        assert_eq!(lc.frame(false, false), FrameCall::Skip);
        assert!(lc.take_gate_reset());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
        assert!(!lc.take_gate_reset());
    }

    #[test]
    fn android_pause_holds_the_game_until_resume() {
        let mut lc = started();
        lc.pause(false);
        assert!(lc.take_pause() && !lc.input_live());
        // The session may keep rendering (still FOCUSED) while the activity is paused.
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        lc.resume();
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    }

    #[test]
    fn destroy_requests_exit_once_and_never_foregrounds() {
        let mut lc = started();
        lc.pause(true);
        assert!(lc.take_exit_request());
        assert!(!lc.take_exit_request());
        lc.resume();
        assert!(lc.take_pause());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        assert_eq!(lc.session(XrState::Exiting), SessionAction::Exit);
        assert_eq!(lc.session(XrState::LossPending), SessionAction::Exit);
    }

    /// The Quest main loop around a real [`App`]: lifecycle, trigger gates
    /// fed from a simulated right/left trigger, the ideal audio device.
    struct Sim {
        lc: Lifecycle,
        d: Driver,
        gates: [Trigger; 2],
        /// Physical trigger state and its last change time (XrTime = mono here).
        down: [bool; 2],
        changed_at: [i64; 2],
        /// Trigger changes since the last sync.
        changed: [bool; 2],
        /// Shots fired by gate presses (menu or gameplay).
        fired: usize,
    }

    impl Sim {
        fn new() -> Sim {
            let mut d = Driver::new(Profile::default());
            d.idle(3);
            let mut s = Sim { lc: started(), d, gates: Default::default(), down: [false; 2], changed_at: [0; 2], changed: [false; 2], fired: 0 };
            s.frames(2); // gates see the triggers up: armed
            s
        }

        fn set_trigger(&mut self, h: usize, down: bool) {
            if self.down[h] != down {
                self.down[h] = down;
                self.changed[h] = true;
                self.changed_at[h] = self.d.t_ns;
            }
        }

        /// One loop iteration as `xr_app::run` does it.
        fn frame(&mut self, views_ok: bool, should_render: bool) {
            if self.lc.take_pause() {
                self.d.app.suspend(&mut self.d.host);
            }
            if !self.lc.running() {
                self.d.tick_audio();
                return;
            }
            if self.lc.take_gate_reset() {
                self.gates = Default::default();
            }
            let mut shots = Vec::new();
            let mut held = [false; 2];
            if self.lc.input_live() {
                for h in 0..2 {
                    held[h] = self.down[h];
                    let e = self.gates[h].sync_edges(Some(Sample { down: self.down[h], changed: self.changed[h], last_change_time: self.changed_at[h] }));
                    self.changed[h] = false;
                    if let Some(t) = e.press {
                        let pos = crate::harness::HANDS[h];
                        shots.push(Shot { hand: h, pose: HandPose { pos, rot: math::quat_look(self.d.aim[h]), valid: true }, mono_ns: t });
                    }
                }
            }
            self.fired += shots.len();
            match self.lc.frame(views_ok, should_render) {
                FrameCall::Suspend => {
                    self.d.app.suspend(&mut self.d.host);
                    self.d.tick_audio();
                }
                FrameCall::Skip => self.d.tick_audio(),
                FrameCall::Frame { foreground } => {
                    if foreground {
                        self.d.app.foreground(&mut self.d.host);
                    }
                    self.d.held = held;
                    self.d.step(&shots, None);
                }
            }
        }

        fn frames(&mut self, n: usize) {
            for _ in 0..n {
                self.frame(true, true);
            }
        }

        /// Aim at `act` and pull and release the right trigger through the gate.
        fn click(&mut self, act: Act) {
            self.d.point(act);
            self.set_trigger(1, true);
            self.frame(true, true);
            self.set_trigger(1, false);
            self.frame(true, true);
        }

        /// Home pressed and the game reopened at once: focus lost, the
        /// activity paused and resumed, focus back, in two event drains.
        fn home_and_back(&mut self) {
            self.lc.session(XrState::Visible);
            self.lc.pause(false);
            self.frame(true, true);
            self.lc.resume();
            self.lc.session(XrState::Focused);
            self.frame(true, true);
        }

        fn preview_playing(&self) -> bool {
            self.d.host.deck.mixer.playing()
        }
    }

    #[test]
    fn overlay_mid_song_pauses_and_a_held_trigger_cannot_press_resume() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        assert_eq!(s.d.screen(), Screen::Playing);
        // Trigger pulled as the system overlay opens; VISIBLE and FOCUSED
        // arrive in one drain when it closes.
        s.set_trigger(1, true);
        s.lc.session(XrState::Visible);
        s.lc.session(XrState::Focused);
        s.frame(true, true);
        assert_eq!(s.d.screen(), Screen::Paused);
        // Aim at RESUME with the trigger still held: nothing fires.
        s.d.point(Act::Resume);
        let fired = s.fired;
        s.frames(10);
        assert_eq!(s.fired, fired, "held trigger fired after the overlay");
        assert_eq!(s.d.screen(), Screen::Paused);
        s.set_trigger(1, false);
        s.frame(true, true);
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
    }

    #[test]
    fn session_stop_and_restart_pauses_the_song_and_keeps_it_paused() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        let at = s.d.app.running().map(|(_, _, f)| f).unwrap();
        // STOPPING with no frame after it, then a while with no session.
        assert_eq!(s.lc.session(XrState::Stopping), SessionAction::End);
        s.frames(45);
        assert_eq!(s.d.screen(), Screen::Paused);
        assert!(!s.preview_playing(), "music stops with the session");
        assert_eq!(s.lc.session(XrState::Ready), SessionAction::Begin);
        s.lc.session(XrState::Synchronized);
        s.lc.session(XrState::Visible);
        s.lc.session(XrState::Focused);
        s.frames(30);
        assert_eq!(s.d.screen(), Screen::Paused, "a restarted session never resumes play by itself");
        assert_eq!(s.d.app.running().map(|(_, _, f)| f), Some(at), "frozen at the stop");
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
    }

    #[test]
    fn tracking_loss_on_song_select_stops_the_preview_and_brings_it_back() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.frames(5);
        assert!(s.preview_playing());
        for _ in 0..20 {
            s.frame(false, true);
        }
        assert!(!s.preview_playing(), "preview stops while the views are invalid");
        s.frame(true, true);
        s.frames(2);
        assert_eq!(s.d.screen(), Screen::SongSelect);
        assert!(s.preview_playing(), "preview restarts with valid views");
    }

    #[test]
    fn rapid_home_and_back_on_song_select_and_calibration() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.frames(5);
        for _ in 0..3 {
            s.home_and_back();
        }
        s.frames(2);
        assert_eq!(s.d.screen(), Screen::SongSelect);
        assert!(s.preview_playing(), "preview back after Home");
        s.click(Act::Back);
        s.click(Act::Calibrate);
        s.click(Act::CalStart);
        assert!(s.d.app.fe.calibration_running());
        s.home_and_back();
        assert_eq!(s.d.screen(), Screen::Title, "interrupted calibration is discarded");
        assert!(!s.d.app.fe.calibration_running());
        s.frames(5);
        assert!(!s.preview_playing(), "no click track left playing");
    }

    #[test]
    fn rapid_home_and_back_during_a_hold_pauses_and_resumes_cleanly() {
        let mut s = Sim::new();
        s.d.press(Act::Play);
        s.d.press(Act::Start);
        // The bot plays until it is inside a hold.
        let n = s.d.bot_until(90 * 120, |d| {
            d.app.running().is_some_and(|(p, _, _)| [Hand::Left, Hand::Right].iter().any(|&h| p.judge.active_hold(h).is_some()))
        });
        assert!(n < 90 * 120, "no hold reached");
        let strays = s.d.app.running().unwrap().0.score.stray;
        s.set_trigger(1, true);
        s.home_and_back();
        s.home_and_back();
        assert_eq!(s.d.screen(), Screen::Paused);
        s.frames(10);
        assert_eq!(s.d.screen(), Screen::Paused, "held trigger presses nothing");
        s.set_trigger(1, false);
        s.frame(true, true);
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
        s.d.bot_until(90 * 4, |_| false);
        assert_eq!(s.d.app.running().unwrap().0.score.stray, strays, "the resume click is not a stray");
    }
}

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

mod tracking;
use tracking::HeadTracking;
pub use tracking::HEAD_GRACE_NS;

// XR_EXT_user_presence is independent of focus. xrBeginSession queues
// a fresh reading on supporting systems, but there is no query to repair
// a missing change event during a running session.
#[derive(Debug, Default, PartialEq, Eq)]
enum Presence {
    #[default]
    PresentOrUnsupported,
    Absent,
    AwaitingView,
}

/// One hand's confirm, back and menu actions. Both confirm and back can
/// resume a paused song. Like a trigger, each must be seen up after a
/// break in input before a reported change to down counts as a press.
#[derive(Default)]
pub struct MenuGates {
    buttons: [crate::trigger::Trigger; 3],
    centered: bool,
}

/// A frozen frame or poller must not run down a menu hold timer.
/// Allow several missed frames even at 72 Hz, well below the 400 ms
/// repeat delay and the 1.5 s needed to erase a player.
#[derive(Default)]
pub struct HoldWatch(Option<i64>);

impl HoldWatch {
    pub fn interrupted(&mut self, now: i64, sync: i64) -> bool {
        const LIMIT: i64 = 100_000_000;
        let previous = self.0.replace(sync);
        now.saturating_sub(sync) > LIMIT
            || previous.is_some_and(|last| sync.saturating_sub(last) > LIMIT)
    }
}

/// A/X share one menu action. Only a fresh press can start a slot
/// deletion, and only that same hand can keep its timer running.
#[derive(Default)]
pub struct ConfirmHold(Option<usize>);

impl ConfirmHold {
    pub fn sync(&mut self, hand: usize, pressed: bool, down: bool) {
        if pressed {
            self.0 = Some(hand);
        } else if !down && self.0 == Some(hand) {
            self.0 = None;
        }
    }

    pub fn held(&self) -> bool {
        self.0.is_some()
    }
}

/// Below the menu's navigation threshold (0.6), but loose enough that a worn
/// stick resting off centre still counts as let go.
const STICK_REST: f32 = 0.5;

impl MenuGates {
    /// An inactive XR action reports zero. Only an active reading below
    /// [`STICK_REST`] proves this hand has released the stick.
    pub fn stick(&mut self, sample: Option<[f32; 2]>) -> [f32; 2] {
        let Some([x, y]) = sample.filter(|[x, y]| x.is_finite() && y.is_finite()) else {
            self.centered = false;
            return [0.0; 2];
        };
        self.centered |= x.abs().max(y.abs()) < STICK_REST;
        if self.centered { [x, y] } else { [0.0; 2] }
    }

    pub fn confirm_down(&self) -> bool {
        self.buttons[0].down()
    }

    /// Fresh presses of confirm, back and menu, in raw XrTime.
    pub fn sync(&mut self, samples: [Option<crate::trigger::Sample>; 3]) -> [Option<i64>; 3] {
        std::array::from_fn(|i| self.buttons[i].sync(samples[i]))
    }
}

/// A session that shows nothing for this long after lost events may be one
/// the runtime wants ended ([`Lifecycle::probe_end`]).
pub const PROBE_NS: i64 = 2_000_000_000;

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
    /// A pause is due after draining events or locating the head.
    pending_pause: bool,
    audio_pending: bool,
    /// When the last frame was to be seen.
    last_display: Option<i64>,
    /// Trigger gates must be reset before the next input sync.
    reset_gates: bool,
    presence: Presence,
    /// Events were lost: one of them may have been STOPPING. Since when
    /// nothing has been shown, once that is known.
    unsure: Option<Option<i64>>,
    tracking: HeadTracking,
    quit_since: Option<i64>,
    quit_only: bool,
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
        self.unsure = None;
        match state {
            // Destroyed while the session was still starting: the loop leaves.
            XrState::Ready if self.quit => SessionAction::None,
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
                // STOPPING and earlier focus events can arrive after a
                // successful probe. Clear stale focus before the next READY,
                // but never call xrEndSession twice.
                self.focused = false;
                if !self.running {
                    return SessionAction::None;
                }
                self.pending_pause = true;
                self.reset_gates = true;
                self.running = false;
                SessionAction::End
            }
            XrState::Exiting | XrState::LossPending => SessionAction::Exit,
            XrState::Other => SessionAction::None,
        }
    }

    /// XR reports a session-wide binding change, with no hand or
    /// guaranteed inactive sync between devices. On panels, discard
    /// queued actions and wait for release on both hands. During play
    /// preserve timed edges and holds on the other controller.
    pub fn bindings_changed(&mut self, playing: bool) {
        self.reset_gates |= !playing;
    }

    /// Either direction of a presence change (or a whole interruption)
    /// could have gone missing. Pause before accepting any more input.
    /// A later sensor event in this same drain still wins.
    pub fn events_lost(&mut self) {
        self.pending_pause |= !self.suspended;
        if self.presence == Presence::Absent {
            self.presence = Presence::AwaitingView;
        }
        self.reset_gates = true;
        if self.running {
            self.unsure = Some(None);
        }
    }

    /// Is it time to try `xrEndSession`? OpenXR cannot be asked for the
    /// session's state. If STOPPING was among the lost events, the runtime
    /// waits for that call with nothing on the display; in any other state
    /// it refuses it and nothing changes. `shown`: the last frame wait asked
    /// for a picture. True at most once every [`PROBE_NS`].
    pub fn probe_end(&mut self, shown: bool, now_ns: i64) -> bool {
        let Some(dark) = &mut self.unsure else { return false };
        if shown || !self.running {
            self.unsure = None;
            return false;
        }
        let due = now_ns - *dark.get_or_insert(now_ns) >= PROBE_NS;
        if due {
            *dark = Some(now_ns);
        }
        due
    }

    /// The audio stream went away (or a reopened one arrived): pause.
    pub fn audio_lost(&mut self) {
        self.pending_pause = true;
    }

    /// Keep drawing the pause panel during stream replacement. Neither a
    /// preview nor RESUME should start on the temporary display clock.
    pub fn audio_pending(&mut self, pending: bool) {
        if self.audio_pending != pending {
            self.audio_pending = pending;
            self.audio_lost();
        }
    }

    /// XR_EXT_user_presence (GDD §7: the proximity sensor pauses): taking the
    /// headset off pauses like a focus loss, and input stays dead until it is
    /// back on, so a controller knocked on the desk cannot fire or press.
    /// Putting it back on foregrounds the game (a run stays on its pause
    /// screen; song select restarts its preview).
    pub fn user_presence(&mut self, present: bool) {
        if !present && self.presence != Presence::Absent {
            self.pending_pause = true;
        }
        self.presence = if present { Presence::PresentOrUnsupported } else { Presence::Absent };
        self.reset_gates = true;
    }

    /// After the frame wait, before [`Self::view_input`]. The song runs on
    /// the audio clock through a compositor stall, so the next frame would
    /// judge targets nobody could see. A long one pauses instead, and
    /// RESUME plays those beats again. True if it did.
    pub fn display_gap(&mut self, display_ns: i64, playing: bool) -> bool {
        let gap = self.last_display.replace(display_ns).map_or(0, |last| display_ns.saturating_sub(last));
        let stalled = playing && !self.suspended && gap > STALL_NS;
        self.pending_pause |= stalled;
        // The host reads actions and plays early shot clicks before it
        // takes this pause. Discard stale presses before that sync too.
        self.reset_gates |= stalled;
        stalled
    }

    /// The runtime could not relate the new origin to the old arena.
    /// Don't judge another dodge until the player has seen the change.
    pub fn origin_lost(&mut self) {
        self.pending_pause = true;
        self.reset_gates = true;
    }

    /// May this frame supply input? Keep the song and its trigger gates
    /// live through a brief dropout. A manual pause is still foreground,
    /// so the app must tell us whether the controls are for live play.
    pub fn view_input(&mut self, renderable: bool, tracked: bool, display_ns: i64, playing: bool) -> bool {
        if !renderable {
            return false;
        }
        let previous = self.tracking;
        self.tracking = if tracked {
            HeadTracking::Tracked
        } else {
            previous.untracked(display_ns, self.suspended || self.pending_pause, playing)
        };
        // A pause can open on the last untracked frame of play. Even if
        // tracking returns immediately, discard any queued play presses
        // before syncing the menu, and require a fresh release.
        self.reset_gates |= previous.blocks_input() != self.tracking.blocks_input()
            || (tracked && !playing && previous.lost_pose());
        if self.tracking == HeadTracking::Lost && previous != HeadTracking::Lost {
            log::warn!("head tracking lost");
            self.pending_pause |= !self.suspended;
        }
        // After queue overflow fall back to the same checks as a system
        // without a sensor, but only on a fresh usable foreground view.
        if self.presence == Presence::AwaitingView && self.can_interact() {
            self.presence = Presence::PresentOrUnsupported;
            self.reset_gates = true;
        }
        !self.pending_pause && self.input_live()
    }

    /// The latest head pose is frozen or guessed: it may aim the camera but
    /// not decide a dodge. False on runtimes that never report tracking.
    pub fn head_lost(&self) -> bool {
        self.tracking.lost_pose()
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

    /// After view_input, allow polling solely for QUIT on a suspended run.
    /// XR_VIEW_STATE_ORIENTATION_TRACKED can outlast position tracking.
    /// Never foreground, recentre or restart audio on this partial pose.
    pub fn poll_quit(&mut self, paused: bool, rotating: bool, display_ns: i64) -> bool {
        let eligible = paused && rotating && self.suspended && self.tracking == HeadTracking::Lost
            && self.available() && self.presence == Presence::PresentOrUnsupported && !self.audio_pending;
        if !eligible || self.reset_gates {
            self.quit_since = None;
        }
        let enabled = eligible
            && display_ns.saturating_sub(*self.quit_since.get_or_insert(display_ns)) >= UNTRACKED_FALLBACK_NS;
        self.reset_gates |= enabled != self.quit_only;
        self.quit_only = enabled;
        enabled
    }

    /// Reset the trigger gates before this frame's input sync?
    pub fn take_gate_reset(&mut self) -> bool {
        std::mem::take(&mut self.reset_gates)
    }

    /// Sync actions and read triggers/buttons this frame?
    pub fn input_live(&self) -> bool {
        !self.audio_pending && self.presence == Presence::PresentOrUnsupported && self.can_interact()
    }

    /// Draw the player's hands? Not under the system menu or the Home
    /// overlay, which show their own. OpenXR only promises that the poses go
    /// invalid there if actions are still synced, and the game stops that.
    pub fn hands_shown(&self) -> bool {
        self.available()
    }

    fn can_interact(&self) -> bool {
        self.available() && !self.tracking.blocks_input()
    }

    fn available(&self) -> bool {
        self.running && self.focused && self.resumed && !self.quit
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

/// No picture for this long mid-song pauses it: about a beat. Shorter
/// hitches cost at most a target, and a pause would cost more.
pub const STALL_NS: i64 = 500_000_000;

/// Views that are valid but never reported tracked count as tracked after
/// this long. After tracking has worked, Lifecycle excludes untracked
/// views from the gate for the whole interruption.
pub const UNTRACKED_FALLBACK_NS: i64 = 5_000_000_000;

/// When the Quest loop may re-anchor the play space on the head, and on
/// which head pose (`PlaySpace::recentred`). A recentre is wanted at start,
/// on the game's request (tutorial step 1) and on a runtime reference space
/// change (long-press Meta). It runs between frames, only on a head pose
/// that was located in the current session and play space, tracked, and for
/// a display time at or after the runtime's change time: a pose from before
/// a session restart, from the old root, or dead-reckoned through a tracking
/// loss would face the arena the wrong way.
#[derive(Debug)]
pub struct RecentreGate {
    wanted: bool,
    /// `wanted` only because the game asked (`request`): `cancel` may drop
    /// it. Start-up and runtime space changes always go through.
    game_only: bool,
    /// Do not retry a failed height adjustment every display frame.
    failed: bool,
    /// The runtime's reference space change time (display-time ns).
    after: i64,
    /// The pause panel may face the player while the arena is locked.
    panel_pending: bool,
    /// Latest usable head: play-space position, yaw, display time.
    head: Option<([f32; 3], f32, i64)>,
    /// Display time of the first valid-but-untracked view in a row.
    untracked_since: Option<i64>,
}

impl Default for RecentreGate {
    /// Wants a recentre: face the player on start.
    fn default() -> RecentreGate {
        RecentreGate { wanted: true, game_only: false, failed: false, after: i64::MIN, panel_pending: false, head: None, untracked_since: None }
    }
}

impl RecentreGate {
    /// The game asked to face the player (`App::take_recentre`).
    pub fn request(&mut self) {
        if !self.wanted {
            self.game_only = true;
        }
        self.wanted = true;
    }

    /// The game no longer wants its request (`App::take_recentre_cancel`:
    /// AUTO RECENTRE stopped waiting). A start-up or runtime recentre
    /// still pending is kept.
    pub fn cancel(&mut self) {
        if self.game_only {
            self.wanted = false;
            self.game_only = false;
        }
    }

    /// `XrEventDataReferenceSpaceChangePending`: views located for display
    /// times before `change_ns` are still in the old space.
    pub fn space_change_pending(&mut self, change_ns: i64) {
        self.wanted = true;
        self.game_only = false;
        self.after = self.after.max(change_ns);
        self.panel_pending = true;
        self.head = None;
    }

    /// Called after locating this frame. Leave the arena request pending.
    pub fn take_panel_reanchor(&mut self) -> bool {
        self.due(true).is_some() && std::mem::take(&mut self.panel_pending)
    }

    /// A pause can start and end in one event drain, without an intervening
    /// view. Keep any request but discard the pre-interruption pose.
    pub fn interrupted(&mut self) {
        self.head = None;
        self.untracked_since = None;
    }

    /// This frame's `xrLocateViews`: `pose` is the head (position, yaw) for
    /// live, valid, renderable views, `tracked` when both position and orientation
    /// are also tracked, `display_ns` the frame's predicted display time.
    pub fn views(&mut self, pose: Option<([f32; 3], f32)>, tracked: bool, display_ns: i64) {
        let Some((pos, yaw)) = pose.filter(|(p, yaw)| yaw.is_finite() && p.iter().all(|v| v.is_finite())) else {
            self.interrupted();
            return;
        };
        let usable = if tracked {
            self.untracked_since = None;
            true
        } else {
            let since = *self.untracked_since.get_or_insert(display_ns);
            display_ns - since >= UNTRACKED_FALLBACK_NS
        };
        self.head = usable.then_some((pos, yaw, display_ns));
    }

    /// The head to recentre on now, if one is wanted and allowed
    /// (`can`: `App::can_recentre`, false during a run).
    pub fn due(&self, can: bool) -> Option<([f32; 3], f32)> {
        if !(self.wanted && can) {
            return None;
        }
        self.head.filter(|h| h.2 >= self.after).map(|h| (h.0, h.1))
    }

    /// The five-second fallback can face a menu, but cannot measure a
    /// LOCAL floor. A later tracked pose can still establish its height.
    pub fn tracked_height(&self, can: bool) -> Option<f32> {
        let (pos, _, time) = self.head?;
        (can && (!self.failed || self.wanted) && self.untracked_since.is_none() && time >= self.after).then_some(pos[1])
    }

    /// The play space moved: the stored head is in the old space.
    pub fn done(&mut self) {
        self.failed = false;
        self.panel_pending = false;
        self.wanted = false;
        self.game_only = false;
        self.head = None;
    }

    /// Creating the new space failed: give up until the next request.
    pub fn failed(&mut self) {
        self.failed = true;
        self.panel_pending = false;
        self.wanted = false;
        self.game_only = false;
    }

    pub fn wanted(&self) -> bool {
        self.wanted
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

    #[test]
    fn menu_holds_need_recent_input_and_regular_frames() {
        const MS: i64 = 1_000_000;
        let mut watch = HoldWatch::default();
        assert!(!watch.interrupted(0, MS)); // poll finished after frame began
        assert!(!watch.interrupted(40 * MS, MS));
        assert!(watch.interrupted(110 * MS, MS)); // stalled poll
        assert!(watch.interrupted(120 * MS, 119 * MS));
        assert!(!watch.interrupted(130 * MS, 130 * MS));
        assert!(watch.interrupted(2000 * MS, 2000 * MS)); // stalled frame
    }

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
    fn each_stick_needs_a_live_center_after_an_interruption() {
        let [mut left, mut right] = [MenuGates::default(), MenuGates::default()];
        let push = [0.8, -0.4];
        let idle = [0.0; 2];
        for gap in [None, Some([f32::NAN, 0.0])] {
            left.stick(Some(idle));
            right.stick(Some(idle));
            assert_eq!(left.stick(Some(push)), push);
            assert_eq!(left.stick(gap), idle);
            assert_eq!(left.stick(Some([0.0, -STICK_REST])), idle);
            assert_eq!(left.stick(Some(push)), idle);
            assert_eq!(right.stick(Some(push)), push);
            left.stick(Some([0.45, -0.25]));
            assert_eq!(left.stick(Some(push)), push);
            left = MenuGates::default();
            assert_eq!(left.stick(Some(push)), idle);
        }
    }

    #[test]
    fn rebinding_does_not_interrupt_live_play_or_clear_a_pending_reset() {
        let mut lc = started();
        lc.take_gate_reset();
        lc.bindings_changed(true);
        assert!(!lc.take_gate_reset());
        lc.bindings_changed(false);
        lc.bindings_changed(true);
        assert!(lc.take_gate_reset());
        assert!(!lc.take_gate_reset());
        assert!(lc.input_live() && !lc.take_pause());
    }

    #[test]
    fn start_up_runs_without_a_pause_and_with_live_input() {
        let mut lc = started();
        assert!(lc.running() && lc.input_live());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
    }

    #[test]
    fn hands_vanish_under_the_system_menu_and_not_on_the_pause_panel() {
        let mut lc = started();
        assert!(lc.hands_shown());
        lc.session(XrState::Visible);
        assert!(lc.take_pause() && !lc.hands_shown());
        // The arena and the pause panel are still drawn behind the menu.
        assert!(matches!(lc.frame(true, true), FrameCall::Frame { .. }));
        lc.session(XrState::Focused);
        assert!(lc.hands_shown());
        // Waiting for the sound takes the input, but not the player's hands.
        lc.audio_pending(true);
        assert!(!lc.input_live() && lc.hands_shown());
    }

    #[test]
    fn stream_replacement_holds_foreground_across_refocus() {
        let mut lc = started();
        lc.audio_pending(true);
        assert!(lc.take_pause());
        lc.session(XrState::Visible);
        lc.session(XrState::Focused);
        lc.take_pause();
        lc.take_gate_reset();
        for t in 0..3 {
            lc.audio_pending(true);
            assert!(!lc.take_pause());
            assert!(!lc.view_input(true, true, t, false));
            assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        }
        lc.audio_pending(false);
        assert!(lc.take_pause());
        assert!(lc.take_gate_reset());
        assert!(lc.view_input(true, true, 4, false));
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    }

    #[test]
    fn a_stop_lost_with_its_event_is_found_by_asking() {
        let mut lc = Lifecycle::default();
        let sec = 1_000_000_000;
        assert!(!lc.probe_end(false, 0));
        lc.session(XrState::Ready);
        lc.session(XrState::Focused);
        assert!(!lc.probe_end(false, 9 * sec), "no event was lost");
        lc.events_lost();
        assert!(!lc.probe_end(false, 10 * sec));
        assert!(!lc.probe_end(false, 11 * sec));
        assert!(lc.probe_end(false, 12 * sec));
        assert!(!lc.probe_end(false, 13 * sec), "not on every frame");
        assert!(lc.probe_end(false, 14 * sec), "the headset may stay off for long");
        // The runtime took the call: the same as its event.
        assert_eq!(lc.session(XrState::Stopping), SessionAction::End);
        assert_eq!(lc.session(XrState::Stopping), SessionAction::None, "STOPPING queued during the probe");
        assert!(!lc.running() && !lc.probe_end(false, 20 * sec));

        // A picture, or any later state, says the session goes on.
        assert_eq!(lc.session(XrState::Ready), SessionAction::Begin);
        lc.events_lost();
        assert!(!lc.probe_end(true, 30 * sec) && !lc.probe_end(false, 40 * sec));
        lc.events_lost();
        lc.session(XrState::Visible);
        assert!(!lc.probe_end(false, 41 * sec) && !lc.probe_end(false, 50 * sec));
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
    fn a_session_that_gets_ready_after_a_destroy_is_not_begun() {
        let mut lc = Lifecycle::default();
        lc.pause(true);
        assert!(lc.take_exit_request());
        assert_eq!(lc.session(XrState::Ready), SessionAction::None);
        assert!(!lc.running());
    }

    #[test]
    fn stopping_ends_the_session_and_pauses_without_another_frame() {
        let mut lc = started();
        assert_eq!(lc.session(XrState::Stopping), SessionAction::End);
        assert!(!lc.running() && !lc.input_live());
        assert!(lc.take_pause());
        // Only part of the state sequence survived the lost events.
        lc.session(XrState::Focused);
        assert_eq!(lc.session(XrState::Stopping), SessionAction::None);
        assert!(!lc.take_pause());
        // Back: READY begins again, focus returns, the first frame foregrounds.
        assert_eq!(lc.session(XrState::Ready), SessionAction::Begin);
        assert!(!lc.input_live());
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
    fn only_a_lasting_loss_of_established_tracking_suspends() {
        const MS: i64 = 1_000_000;
        let mut lc = started();
        assert!(lc.view_input(true, false, 0, false), "runtime without TRACKED bits");
        assert!(!lc.view_input(false, true, 0, false), "hidden frame");
        assert!(lc.view_input(true, false, 0, false));
        assert!(!lc.take_pause());
        assert!(lc.view_input(true, true, 0, false));
        lc.take_gate_reset();
        // Dropouts under the limit play on without the head, however many.
        for start in [0, 200 * MS] {
            assert!(lc.view_input(true, true, start, true) && !lc.head_lost());
            for t in [1, 80, 150] {
                assert!(lc.view_input(true, false, start + t * MS, true) && lc.head_lost());
            }
            assert!(!lc.take_gate_reset() && !lc.take_pause(), "held triggers stay held");
        }
        assert!(!lc.view_input(true, false, 351 * MS, true));
        assert!(lc.take_gate_reset() && lc.take_pause());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        assert!(!lc.view_input(true, false, 0, true));
        assert!(!lc.take_pause(), "pause just once");
        lc.take_gate_reset();
        assert!(lc.view_input(true, true, 0, true));
        assert!(lc.take_gate_reset());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    }

    #[test]
    fn partial_tracking_polls_only_after_an_uninterrupted_pause() {
        let mut lc = started();
        assert!(lc.view_input(true, true, 0, true));
        lc.view_input(true, false, 1, true);
        assert!(!lc.view_input(true, false, 200 * MS, true));
        assert!(lc.take_pause());
        lc.take_gate_reset();
        let wait = UNTRACKED_FALLBACK_NS;
        assert!(!lc.poll_quit(true, true, wait));
        assert!(!lc.poll_quit(true, true, 2 * wait - 1));
        assert!(!lc.poll_quit(true, false, 2 * wait));
        assert!(!lc.poll_quit(true, true, 3 * wait));
        assert!(lc.poll_quit(true, true, 4 * wait));
        assert!(lc.take_gate_reset());
        assert!(lc.poll_quit(true, true, 4 * wait + MS));
        assert!(!lc.take_gate_reset());
        assert!(lc.head_lost() && !lc.input_live());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        lc.user_presence(false);
        assert!(!lc.poll_quit(true, true, 5 * wait));
        assert!(lc.take_pause() && lc.take_gate_reset());
        lc.user_presence(true);
        assert!(!lc.poll_quit(true, true, 6 * wait));
        lc.take_gate_reset();
        assert!(lc.poll_quit(true, true, 7 * wait));
        assert!(lc.take_gate_reset());
        assert!(lc.view_input(true, true, 8 * wait, false));
        assert!(!lc.poll_quit(true, true, 8 * wait));
        assert!(lc.take_gate_reset(), "discard queued pulls before RESUME");
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
    }

    #[test]
    fn headset_off_pauses_once_and_kills_input_until_it_is_back_on() {
        let mut lc = started();
        lc.take_gate_reset();
        lc.user_presence(false);
        assert!(lc.take_pause() && !lc.input_live());
        assert!(lc.take_gate_reset());
        // A repeated absent event is not a second pause.
        lc.user_presence(false);
        assert!(!lc.take_pause());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        lc.user_presence(true);
        assert!(!lc.take_pause() && lc.input_live() && lc.take_gate_reset());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: false });
        // Present events alone never pause.
        lc.user_presence(true);
        assert!(!lc.take_pause());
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

    // Recentre gate (`RecentreGate`, used by xr_app around `PlaySpace::recentred`).

    const MS: i64 = 1_000_000;

    #[test]
    fn cancel_drops_only_the_games_own_request() {
        let mut g = RecentreGate::default();
        g.views(Some(([0.0, 1.6, 0.0], 0.0)), true, 10 * MS);
        // Start-up recentre survives a cancel.
        g.cancel();
        assert!(g.due(true).is_some(), "start-up kept");
        g.done();
        // A game request (AUTO RECENTRE) under a run, then cancelled:
        // the space must not re-face when the run ends.
        g.views(Some(([0.0, 1.6, 0.0], 0.5)), true, 21 * MS);
        g.request();
        assert_eq!(g.due(false), None, "under a run");
        g.cancel();
        assert_eq!(g.due(true), None, "cancelled");
        assert!(!g.wanted());
        // A runtime space change during a game request is kept on cancel.
        g.request();
        g.space_change_pending(15 * MS);
        g.cancel();
        assert!(g.wanted() && g.due(true).is_none(), "the pose from before the change is not used");
        g.views(Some(([0.0, 1.6, 0.0], 0.5)), true, 22 * MS);
        assert!(g.due(true).is_some(), "runtime change kept");
        g.done();
        // Cancel then a new request (host order) stands.
        g.cancel();
        g.request();
        g.views(Some(([0.0, 1.6, 0.0], 0.2)), true, 32 * MS);
        assert!(g.due(true).is_some());
    }

    #[test]
    fn start_up_recentre_waits_for_tracked_views() {
        let mut g = RecentreGate::default();
        assert_eq!(g.due(true), None, "no views yet");
        g.views(Some(([0.0, 1.6, 0.0], 0.3)), false, 10 * MS);
        assert_eq!(g.due(true), None, "valid but untracked");
        g.views(Some(([0.1, 1.6, 0.0], 0.4)), true, 21 * MS);
        assert_eq!(g.due(true), Some(([0.1, 1.6, 0.0], 0.4)));
        g.done();
        assert_eq!(g.due(true), None, "once");
        assert!(!g.wanted());
    }

    #[test]
    fn pending_manual_recentre_across_stopping_and_ready_uses_the_new_session_views() {
        let mut lc = started();
        let mut g = RecentreGate::default();
        g.views(Some(([0.0, 1.6, 0.0], 0.0)), true, 10 * MS);
        g.due(true).expect("start-up recentre");
        g.done();
        // Located in the new space the next frame.
        g.views(Some(([0.0, 1.6, 0.0], 0.0)), true, 21 * MS);
        // During a run the request waits (the arena is fixed).
        g.request();
        assert_eq!(g.due(false), None);
        // The player takes the headset off: STOPPING ends the session.
        assert_eq!(lc.session(XrState::Stopping), SessionAction::End);
        g.interrupted();
        // The run ended meanwhile (pause/quit): recentring is allowed, but
        // the only head pose is from the stopped session.
        assert_eq!(g.due(true), None, "no pose from the stopped session");
        // Back on, turned 90 degrees: READY begins a new session.
        assert_eq!(lc.session(XrState::Ready), SessionAction::Begin);
        assert_eq!(g.due(true), None, "no frame located yet in the new session");
        // The first frames of the new session are not tracked yet.
        g.views(Some(([0.0, 1.6, 0.0], 0.0)), false, 5_000 * MS);
        assert_eq!(g.due(true), None, "stale (untracked) pose after the restart");
        g.views(Some(([0.5, 1.5, -0.2], 1.57)), true, 5_011 * MS);
        assert_eq!(g.due(true), Some(([0.5, 1.5, -0.2], 1.57)), "the fresh tracked head from the new session");
        g.done();
        assert_eq!(g.due(true), None);
    }

    #[test]
    fn tracking_loss_during_a_system_recentre_waits_for_tracked_views_after_the_change() {
        let mut g = RecentreGate::default();
        g.views(Some(([0.0, 1.6, 0.0], 0.0)), true, 0);
        g.due(true).expect("start-up");
        g.done();
        g.views(Some(([0.0, 1.6, 0.0], 0.2)), true, 100 * MS);
        // Long-press Meta: the runtime changes the space at 200 ms.
        g.space_change_pending(200 * MS);
        assert_eq!(g.due(true), None, "pose from before the change");
        // Tracking is lost across the change: positions are dead-reckoned
        // (valid, not tracked), then views go invalid.
        g.views(Some(([0.3, 1.6, 0.0], 0.2)), false, 211 * MS);
        assert_eq!(g.due(true), None, "untracked after the change");
        g.views(None, false, 222 * MS);
        assert_eq!(g.due(true), None, "invalid views");
        g.views(Some(([0.3, 1.6, 0.0], 0.2)), false, 233 * MS);
        assert_eq!(g.due(true), None);
        // Tracking is back.
        g.views(Some(([0.4, 1.6, 0.1], -0.6)), true, 244 * MS);
        assert_eq!(g.due(true), Some(([0.4, 1.6, 0.1], -0.6)));
        // A second change while waiting moves the bar later.
        g.space_change_pending(300 * MS);
        assert_eq!(g.due(true), None, "pose from before the second change");
        g.views(Some(([0.4, 1.6, 0.1], -0.5)), true, 300 * MS);
        assert_eq!(g.due(true), Some(([0.4, 1.6, 0.1], -0.5)));
    }

    #[test]
    fn a_system_recentre_can_move_the_pause_panel_once_without_moving_the_run() {
        let mut g = RecentreGate::default();
        g.done();
        let head = ([0.2, 1.6, 0.1], 0.4);
        g.views(Some(head), true, 20);
        g.space_change_pending(20);
        assert!(!g.take_panel_reanchor(), "cached before the event");
        g.views(Some(head), false, 21);
        assert!(!g.take_panel_reanchor());
        g.views(Some(head), true, 22);
        assert!(g.take_panel_reanchor());
        assert!(!g.take_panel_reanchor());
        assert_eq!(g.due(false), None, "paused and resumed runs stay fixed");
        assert_eq!(g.due(true), Some(head), "still pending on results");
    }

    #[test]
    fn an_unknown_origin_stops_input_until_the_pause_is_taken() {
        let mut lc = started();
        lc.take_gate_reset();
        lc.origin_lost();
        assert!(!lc.view_input(true, true, 1, true));
        assert!(lc.take_gate_reset() && lc.take_pause());
        assert!(!lc.take_pause());
    }

    #[test]
    fn a_runtime_that_never_reports_tracked_still_recentres_after_the_fallback() {
        let mut g = RecentreGate::default();
        let mut t = 0;
        while t < UNTRACKED_FALLBACK_NS {
            g.views(Some(([0.0, 1.6, 0.0], 0.1)), false, t);
            assert_eq!(g.due(true), None, "{t}");
            t += 11 * MS;
        }
        g.views(Some(([0.0, 1.6, 0.0], 0.1)), false, t);
        assert_eq!(g.due(true), Some(([0.0, 1.6, 0.0], 0.1)));
        // An invalid frame restarts the wait.
        g.views(None, false, t + 11 * MS);
        g.views(Some(([0.0, 1.6, 0.0], 0.1)), false, t + 22 * MS);
        assert_eq!(g.due(true), None);
    }

    #[test]
    fn recentre_survives_doff_and_long_loss_without_using_a_desk_pose() {
        let mut lc = started();
        let mut g = RecentreGate::default();
        let old = ([0.0, 1.6, 0.0], 0.0);
        let new = ([0.2, 1.5, 0.4], 1.57);
        g.views(lc.view_input(true, true, 0, false).then_some(old), true, 0);
        g.done();
        g.views(Some(old), true, 10 * MS);
        lc.user_presence(false);
        g.request();
        assert!(lc.take_pause());
        g.interrupted();
        assert_eq!(g.due(true), None, "no pre-pause head");
        g.views(lc.view_input(true, true, 0, false).then_some(old), true, 20 * MS);
        assert_eq!(g.due(true), None, "tracked on a desk");
        lc.user_presence(true);
        for t in [30 * MS, 6_000 * MS] {
            g.views(lc.view_input(true, false, 0, false).then_some(old), false, t);
            assert_eq!(g.due(true), None, "no time limit on real tracking loss");
        }
        g.views(lc.view_input(true, true, 0, false).then_some(new), true, 6_011 * MS);
        assert_eq!(g.due(false), None, "fixed arena");
        assert_eq!(g.due(true), Some(new));
    }

    #[test]
    fn a_failed_recentre_gives_up_until_the_next_request() {
        let mut g = RecentreGate::default();
        g.views(Some(([0.0, 1.6, 0.0], 0.0)), true, 0);
        assert!(g.due(true).is_some());
        g.failed();
        assert_eq!(g.due(true), None);
        g.request();
        assert!(g.due(true).is_some(), "the head is still in the current space");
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
        /// Time without a picture before the next frame.
        stall: i64,
    }

    impl Sim {
        fn new() -> Sim {
            let mut d = Driver::new(Profile::default());
            d.idle(3);
            let mut s = Sim { lc: started(), d, gates: Default::default(), down: [false; 2], changed_at: [0; 2], changed: [false; 2], fired: 0, stall: 0 };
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
            self.frame_with_tracking(views_ok, should_render, true);
        }

        fn frame_with_tracking(&mut self, views_ok: bool, should_render: bool, tracked: bool) {
            if self.lc.take_pause() {
                self.d.app.suspend(&mut self.d.host);
            }
            if !self.lc.running() {
                self.d.tick_audio();
                return;
            }
            // The bot plays between frames of this loop: only `stall` counts.
            self.lc.display_gap(self.d.t_ns - 1_000_000_000 / 90 - std::mem::take(&mut self.stall), false);
            self.lc.display_gap(self.d.t_ns, self.d.app.playing());
            let live = self.lc.view_input(views_ok && should_render, tracked, self.d.t_ns, self.d.app.playing());
            if self.lc.take_gate_reset() {
                self.gates = Default::default();
            }
            let mut shots = Vec::new();
            let mut held = [false; 2];
            if live {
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
            if self.lc.take_pause() {
                self.d.app.suspend(&mut self.d.host);
            }
            match self.lc.frame(views_ok, should_render) {
                FrameCall::Suspend => {
                    self.d.app.suspend(&mut self.d.host);
                    self.d.tick_audio();
                }
                FrameCall::Skip => self.d.tick_audio(),
                FrameCall::Frame { foreground } => {
                    if foreground {
                        self.d.app.fe.reanchor();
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
            self.d.host.deck.playing()
        }
    }

    #[test]
    fn runtime_loss_mid_song_suspends_before_clean_exit() {
        use crate::xr_exit::{finish, runtime};
        use openxr::sys::Result as Code;

        for code in [Code::ERROR_SESSION_LOST, Code::ERROR_INSTANCE_LOST] {
            let mut s = Sim::new();
            s.click(Act::Play);
            s.click(Act::Start);
            s.d.bot_until(90 * 3, |_| false);
            assert_eq!(s.d.screen(), Screen::Playing);
            assert!(s.preview_playing());
            let wait = Err(code).map_err(runtime("wait frame"));
            finish(wait, &mut s.d.app, &mut s.d.host).unwrap();
            s.d.tick_audio();
            assert_eq!(s.d.screen(), Screen::Paused);
            assert!(!s.preview_playing());
        }
    }

    #[test]
    fn terminal_events_stop_preview_even_in_the_same_drain_as_android_pause() {
        for state in [XrState::Exiting, XrState::LossPending] {
            let mut s = Sim::new();
            s.click(Act::Play);
            s.frames(5);
            assert!(s.preview_playing());
            s.lc.pause(true);
            assert_eq!(s.lc.session(state), SessionAction::Exit);
            crate::xr_exit::finish(Ok(()), &mut s.d.app, &mut s.d.host).unwrap();
            s.d.tick_audio();
            assert!(!s.preview_playing());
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
    fn a_single_untracked_view_cannot_press_resume_on_a_manual_pause() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        assert!(s.d.app.playing());
        s.d.app.pause(&mut s.d.host);
        s.d.point(Act::Resume);
        assert!(!s.lc.suspended() && !s.d.app.playing());
        let fired = s.fired;
        s.set_trigger(1, true);
        s.frame_with_tracking(true, true, false);
        assert!(!s.lc.input_live() && !s.lc.suspended());
        s.frames(2);
        assert_eq!(s.fired, fired, "no press while frozen or held on recovery");
        assert_eq!(s.d.screen(), Screen::Paused);
        s.set_trigger(1, false);
        s.frames(1);
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
    }

    #[test]
    fn opening_a_menu_during_grace_discards_queued_and_in_flight_polls() {
        use crate::input_poll::{Config, Raw, Shared};
        let mut lc = started();
        let mut shared = Shared::default();
        let mut frame = |shared: &mut Shared, tracked, playing, ns| {
            let live = lc.view_input(true, tracked, ns, playing);
            shared.configure(Config { live, ..Default::default() }, lc.take_gate_reset(), ns, 11 * MS);
            assert!(!lc.take_pause());
            shared.take()
        };
        frame(&mut shared, true, true, 0);
        assert_eq!(frame(&mut shared, false, true, 11 * MS).press, [None; 2]);
        let poll = shared.start();
        assert!(poll.config.live, "a song still accepts shots");
        let back = [Raw { back: Some(22 * MS), ..Default::default() }, Raw::default()];
        shared.apply(poll, back, 15 * MS, 0, |_| false);
        // A manual pause opened while the last view was untracked.
        // The next frame already has tracking again.
        assert!(frame(&mut shared, true, false, 22 * MS).back.is_none());
        shared.apply(poll, back, 23 * MS, 0, |_| false);
        assert!(shared.take().back.is_none());
        shared.apply(shared.start(), back, 27 * MS, 0, |_| false);
        assert!(shared.take().back.is_some(), "fresh B/Y after the gate reset");
    }

    #[test]
    fn lasting_head_loss_freezes_the_song_and_needs_a_fresh_resume() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        let fired = s.fired;
        while s.d.screen() == Screen::Playing && s.lc.input_live() {
            s.frame_with_tracking(true, true, false);
        }
        assert_eq!(s.d.screen(), Screen::Paused, "before anything else is judged");
        let at = s.d.app.running().unwrap().2;
        s.set_trigger(1, true);
        s.frame_with_tracking(true, true, false);
        s.d.point(Act::Resume);
        s.set_trigger(1, false);
        s.frame_with_tracking(true, true, false);
        s.set_trigger(1, true);
        s.frame_with_tracking(true, true, false);
        s.frames(5);
        assert_eq!(s.fired, fired, "no press on loss, while lost or on recovery");
        assert_eq!(s.d.screen(), Screen::Paused);
        assert_eq!(s.d.app.running().unwrap().2, at);
        s.set_trigger(1, false);
        s.frames(1);
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
    }

    #[test]
    fn only_a_gap_between_two_frames_of_play_counts_as_a_stall() {
        const FRAME: i64 = 11_111_111;
        let mut lc = started();
        lc.take_gate_reset();
        assert!(!lc.display_gap(90 * STALL_NS, true), "the first frame follows nothing");
        assert!(!lc.display_gap(90 * STALL_NS + FRAME, true));
        assert!(!lc.display_gap(92 * STALL_NS, false), "a menu may wait for a song to load");
        assert!(!lc.display_gap(93 * STALL_NS, true), "exactly the limit");
        assert!(!lc.take_pause());
        assert!(!lc.take_gate_reset(), "a hitch keeps live holds");
        assert!(lc.display_gap(94 * STALL_NS + 1, true));
        assert!(!lc.view_input(true, true, 94 * STALL_NS + 1, true), "no polling before the pause");
        assert!(lc.take_gate_reset(), "before the input sync and early shot click");
        assert!(lc.take_pause());
        assert!(!lc.display_gap(96 * STALL_NS, true), "already paused");
    }

    #[test]
    fn a_long_stall_of_the_picture_pauses_before_unseen_targets_are_judged() {
        for (ms, pauses) in [(200, false), (480, false), (1000, true)] {
            let mut s = Sim::new();
            s.click(Act::Play);
            s.click(Act::Start);
            s.d.bot_until(90 * 8, |_| false);
            s.frame(true, true);
            assert_eq!(s.d.screen(), Screen::Playing);
            let at = s.d.app.running().unwrap().2;
            // The sound plays on; the next frame is this much later.
            for _ in 0..ms * 90 / 1000 {
                s.d.t_ns += 1_000_000_000 / 90;
                s.stall += 1_000_000_000 / 90;
                s.d.tick_audio();
            }
            let misses = s.d.app.running().unwrap().0.score.miss;
            s.frame(true, true);
            assert_eq!(s.d.screen() == Screen::Paused, pauses, "{ms} ms");
            if pauses {
                let (play, _, now) = s.d.app.running().unwrap();
                assert_eq!((play.score.miss, now), (misses, at), "nothing unseen was judged");
                s.frames(5);
                s.click(Act::Resume);
                assert_eq!(s.d.screen(), Screen::Playing);
                s.frames(90);
                assert_eq!(s.d.screen(), Screen::Playing, "one stall pauses once");
            }
        }
    }

    #[test]
    fn a_face_button_held_through_tracking_loss_cannot_resume_on_return() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        for _ in 0..5 {
            s.frame_with_tracking(true, true, false);
        }
        s.frames(1);
        assert_eq!(s.d.screen(), Screen::Playing, "a flicker plays on");
        for _ in 0..16 {
            s.frame_with_tracking(true, true, false);
        }
        s.frames(1);
        assert_eq!(s.d.screen(), Screen::Paused);

        let mut buttons = MenuGates::default();
        let mut sync = |down: [bool; 3]| {
            s.d.tick_audio();
            let now = s.d.t_ns;
            let [confirm, back, menu] = buttons.sync(down.map(|down| Some(Sample { down, changed: true, last_change_time: now })));
            let input = crate::app::Input {
                t: now as f64 / 1e9, now_ns: now, display_ns: now, head: crate::harness::HEAD,
                confirm, back, menu: menu.is_some(), ..Default::default()
            };
            s.d.app.frame(&input, &mut s.d.host, &mut s.d.scene);
            s.d.screen()
        };
        assert_eq!(sync([true; 3]), Screen::Paused);
        assert_eq!(sync([false, true, false]), Screen::Paused);
        assert_eq!(sync([false; 3]), Screen::Paused);
        assert_eq!(sync([false, true, false]), Screen::Playing, "B/Y pressed after release");
    }

    #[test]
    fn headset_off_mid_song_pauses_and_a_desk_bump_cannot_fire() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        assert_eq!(s.d.screen(), Screen::Playing);
        let at = s.d.app.running().map(|(_, _, f)| f).unwrap();
        s.lc.user_presence(false);
        s.frames(30);
        assert_eq!(s.d.screen(), Screen::Paused);
        assert_eq!(s.d.app.running().map(|(_, _, f)| f), Some(at), "frozen at the doff");
        // Controller knocked on the desk while off the head: nothing fires.
        let fired = s.fired;
        s.d.point(Act::Resume);
        s.set_trigger(1, true);
        s.frames(5);
        s.set_trigger(1, false);
        s.frames(5);
        assert_eq!(s.fired, fired, "a trigger fired with the headset off");
        // Back on: still paused until RESUME is pressed.
        s.lc.user_presence(true);
        s.frames(30);
        assert_eq!(s.d.screen(), Screen::Paused, "putting the headset on never resumes play by itself");
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
    }

    #[test]
    fn lost_don_event_recovers_without_resuming_on_a_held_trigger() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.click(Act::Start);
        s.d.bot_until(90 * 3, |_| false);
        s.lc.user_presence(false);
        s.frames(2);
        s.d.point(Act::Resume);
        s.set_trigger(1, true);
        s.lc.session(XrState::Visible);
        s.lc.session(XrState::Focused);
        s.frames(2);
        assert!(!s.lc.input_live(), "focus alone cannot override the sensor");

        s.lc.events_lost();
        s.frames(3);
        assert!(s.lc.input_live());
        assert_eq!(s.d.screen(), Screen::Paused);
        s.set_trigger(1, false);
        s.frames(2);
        s.click(Act::Resume);
        assert_eq!(s.d.screen(), Screen::Playing);
    }

    #[test]
    fn overflow_waits_for_live_views_and_respects_a_new_absence() {
        let mut lc = started();
        assert!(lc.view_input(true, true, 0, false));
        lc.events_lost();
        assert!(lc.take_pause());
        assert_eq!(lc.frame(true, true), FrameCall::Frame { foreground: true });
        lc.user_presence(false);
        lc.events_lost();
        assert!(lc.take_pause());
        assert!(!lc.input_live());
        assert!(!lc.view_input(false, true, 0, false));
        assert!(!lc.view_input(true, false, 0, false));
        lc.pause(false);
        assert!(!lc.view_input(true, true, 0, false));
        lc.resume();
        assert!(!lc.input_live());
        lc.user_presence(false);
        assert!(!lc.view_input(true, true, 0, false));
        lc.user_presence(true);
        assert!(!lc.view_input(true, true, 0, false), "not before the host has taken the pause");
        assert!(lc.take_pause());
        assert!(lc.view_input(true, true, 0, false));
    }

    #[test]
    fn headset_off_on_song_select_stops_the_preview_and_brings_it_back() {
        let mut s = Sim::new();
        s.click(Act::Play);
        s.frames(5);
        assert!(s.preview_playing());
        s.lc.user_presence(false);
        s.frames(5);
        assert!(!s.preview_playing(), "preview plays to an empty room");
        s.lc.user_presence(true);
        s.frames(5);
        assert!(s.preview_playing());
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
        assert!(s.d.app.title_music, "the title's music, no click track left playing");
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

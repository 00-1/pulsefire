//! Held controls repeat: a held thumbstick keeps moving focus, and a held
//! A/X on a focused - or + keeps stepping, as a held trigger already does.
//! Long lists (records, rewards, settings values) take one hold instead of
//! a press per step. A held < or > on song select flips through the songs,
//! slower, so each one is seen and heard on the way past.
//!
//! A button that needs a hold (QUIT on pause, the bin on PLAYERS) and is let
//! go too soon says HOLD for a moment while its fill drains back, so a tap
//! that did nothing tells the player what it wants instead of looking lost.

use super::*;

/// A held stick first waits this long, then moves focus every `STICK_EVERY`.
pub(super) const STICK_DELAY: f64 = 0.45;
pub(super) const STICK_EVERY: f64 = 0.16;

/// The direction a stick past the dead zone points focus in (dominant axis).
fn direction([sx, sy]: [f32; 2]) -> (f32, f32) {
    if sx.abs() > sy.abs() { (sx.signum(), 0.0) } else { (0.0, sy.signum()) }
}

/// How long a button that ends something is held before it goes through.
pub const HOLD_SECS: f64 = 1.5;

impl Act {
    /// Goes through only once held for `HOLD_SECS` (trigger or A/X): the
    /// bin under a player slot, and QUIT on pause, which ends the run.
    /// A stray pull while reaching for RESUME cannot throw a run away.
    pub fn needs_hold(self) -> bool {
        matches!(self, Act::ClearPlayer(_) | Act::QuitSong)
    }
}

/// After a hold is let go too soon, the button says HOLD this long.
pub(super) const HINT_SECS: f64 = 1.5;
/// And a full fill drains back over this long (less for a shorter fill).
pub(super) const DRAIN_SECS: f64 = 0.25;
/// The word a let-go button shows.
pub(super) const HINT: &str = "HOLD";

/// A held < or > moves to the next song this often: slow enough to read
/// each card and hear its preview start, about three songs a second.
pub(super) const SONG_EVERY: f64 = 0.30;

/// A - or +, or a song arrow, that a held trigger or A/X keeps pressing.
pub(super) fn steps(act: Act) -> bool {
    matches!(act, Act::Dec(_) | Act::Inc(_) | Act::LabTurn(..) | Act::PrevSong | Act::NextSong | Act::CalNudge(_))
}

/// When a repeat that was due at `next` comes again. After a hitch it is
/// one step and a fresh interval, not a burst.
pub(super) fn next_repeat(act: Act, next: f64, t: f64) -> f64 {
    let every = if matches!(act, Act::PrevSong | Act::NextSong) { SONG_EVERY } else { REPEAT_EVERY };
    if next + every > t { next + every } else { t + every }
}

impl FrontEnd {
    /// Focus moves from this frame's stick: one step on a fresh push, then
    /// repeats while it stays pushed. A screen change (`go`) or a press
    /// stops the repeat, and the stick must come back to centre before it
    /// moves focus on the new panel.
    pub(super) fn stick_step(&mut self, input: &MenuInput) -> Option<(f32, f32)> {
        let mag = input.stick[0].abs().max(input.stick[1].abs());
        if mag < 0.3 {
            self.stick_armed = true;
            self.stick_repeat = None;
            return None;
        }
        if mag <= 0.6 {
            self.stick_repeat = None;
            return None;
        }
        if self.stick_armed {
            self.stick_armed = false;
            self.stick_repeat = Some(self.t + STICK_DELAY);
            return Some(direction(input.stick));
        }
        match self.stick_repeat {
            Some(next) if self.t >= next => {
                // After a hitch, one step and a fresh interval, not a burst.
                self.stick_repeat = Some((next + STICK_EVERY).max(self.t));
                Some(direction(input.stick))
            }
            _ => None,
        }
    }

    /// A/X pressed on a focused -, + or song arrow: repeat it while A/X stays down and
    /// focus stays on it.
    pub(super) fn arm_confirm_repeat(&mut self, act: Act) {
        if steps(act) {
            self.confirm_repeat = Some((act, self.t + REPEAT_DELAY));
        }
    }

    pub(super) fn repeat_confirm(&mut self, input: &MenuInput, cmds: &mut Vec<Command>) {
        let Some((act, next)) = self.confirm_repeat else { return };
        let still = self.focus.map(|i| self.layout.buttons[i].act) == Some(act);
        if !input.confirm_held || !still {
            self.confirm_repeat = None;
        } else if self.t >= next {
            self.confirm_repeat = Some((act, next_repeat(act, next, self.t)));
            self.activate_quiet(act, cmds);
        }
    }

    pub(super) fn start_hold(&mut self, act: Act, trigger: Option<usize>, cmds: &mut Vec<Command>) {
        self.hold = Some((act, self.t, trigger));
        cmds.push(Command::Feedback { hand: trigger.map(hand_of), kind: Feedback::Select, source: self.button_source(self.focus) });
    }

    /// Goes through once held long enough; letting go or leaving the button
    /// drops it.
    pub(super) fn run_hold(&mut self, input: &MenuInput, cmds: &mut Vec<Command>) {
        let Some((act, since, trigger)) = self.hold else {
            // The hint ends once its time is up and no new hold is under way.
            if self.let_go.is_some_and(|(_, at, _)| self.t - at >= HINT_SECS) {
                self.let_go = None;
                self.dirty = true;
            }
            return;
        };
        let (down, on) = match trigger {
            Some(h) => (input.trigger_held[h], self.hover[h]),
            None => (input.confirm_held, self.focus),
        };
        if !down || on.and_then(|i| self.layout.buttons.get(i)).map(|b| b.act) != Some(act) {
            self.hold = None;
            // Too soon: the button says HOLD while its fill drains back.
            self.let_go = Some((act, self.t, self.hold_fill(since)));
            self.dirty = true;
        } else if self.t - since >= HOLD_SECS {
            self.hold = None;
            self.let_go = None;
            self.dirty = true;
            // The button goes with the slot or the panel: no stale focus.
            self.focus = None;
            self.activate(act, trigger.map(hand_of), on, cmds);
        }
    }

    /// How full a hold begun at `since` is now, 0 to 1.
    fn hold_fill(&self, since: f64) -> f32 {
        ((self.t - since) / HOLD_SECS).clamp(0.0, 1.0) as f32
    }

    /// How full the held button is, or the let-go one as it drains back.
    pub(super) fn shown_fill(&self) -> Option<(Act, f32)> {
        match (self.hold, self.let_go) {
            (Some((act, since, _)), _) => Some((act, self.hold_fill(since))),
            (None, Some((act, at, fill))) => {
                let k = fill - ((self.t - at) / DRAIN_SECS) as f32;
                (k > 0.0).then_some((act, k))
            }
            (None, None) => None,
        }
    }

    /// While a let-go hint lasts, its button reads HOLD. A button with an
    /// icon alone (the bin) shows the word in place of the icon, small, as
    /// its neighbours' chips are.
    pub(super) fn hint_hold(&self, l: &mut Layout<Act>) {
        let Some((act, _, _)) = self.let_go else { return };
        if let Some(b) = l.buttons.iter_mut().find(|b| b.act == act && b.enabled) {
            if b.text.is_empty() {
                b.icon = None;
                b.small = true;
            }
            b.text = HINT.into();
        }
    }

    /// The held button fills from the left in blocks and flat tones
    /// (`fill_steps`); a let-go one drains back down the same steps.
    pub(super) fn build_hold(&self, out: &mut Vec<Quad>) {
        let Some((act, k)) = self.shown_fill() else { return };
        let Some(b) = self.layout.buttons.iter().find(|b| b.act == act) else { return };
        let left = b.rect.x - b.rect.hw;
        for (l, r, tone) in fill_steps::blocks(k, b.rect.hw * 2.0) {
            let p = self.pose.to_world(pulsefire_core::geom::v3(left + (l + r) / 2.0, b.rect.y, 0.011 + crate::ui::HOVER_LIFT));
            let c = [ui::WARN[0] * tone, ui::WARN[1] * tone, ui::WARN[2] * tone, 0.9];
            out.push(Quad { pos: [p.x, p.y, p.z], size: [r - l, b.rect.hh * 2.0, 0.004], rot: self.pose.quat(), colour: c });
        }
    }
}

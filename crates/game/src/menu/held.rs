//! Held controls repeat: a held thumbstick keeps moving focus, and a held
//! A/X on a focused - or + keeps stepping, as a held trigger already does.
//! Long lists (records, rewards, settings values) take one hold instead of
//! a press per step.

use super::*;

/// A held stick first waits this long, then moves focus every `STICK_EVERY`.
pub(super) const STICK_DELAY: f64 = 0.45;
pub(super) const STICK_EVERY: f64 = 0.16;

/// The direction a stick past the dead zone points focus in (dominant axis).
fn direction([sx, sy]: [f32; 2]) -> (f32, f32) {
    if sx.abs() > sy.abs() { (sx.signum(), 0.0) } else { (0.0, sy.signum()) }
}

/// A - or + that a held trigger or A/X keeps pressing.
pub(super) fn steps(act: Act) -> bool {
    matches!(act, Act::Dec(_) | Act::Inc(_) | Act::LabTurn(..))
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

    /// A/X pressed on a focused - or +: repeat it while A/X stays down and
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
            self.confirm_repeat = Some((act, next + REPEAT_EVERY));
            self.activate_quiet(act, cmds);
        }
    }
}

//! Resolve panel presses before stick navigation can move the target.

use super::*;

impl FrontEnd {
    /// A consumed press ends input dispatch even if the button was disabled.
    pub(super) fn handle_press(&mut self, input: &MenuInput, pointing: usize, had_focus: bool, cmds: &mut Vec<Command>) -> bool {
        let hands = [pointing, 1 - pointing];
        if !self.calibration_running() {
            if let Some(h) = hands
                .into_iter()
                .find(|&h| input.trigger_down[h] && self.hover[h].is_some())
            {
                self.active = Some(h);
                self.press(self.hover[h], Some(h), cmds);
                return true;
            }
            // A pull off the panel can still switch the laser.
            if let Some(h) = hands
                .into_iter()
                .find(|&h| input.trigger_down[h] && input.rays[h].is_some())
            {
                self.active = Some(h);
            }
            // Past every button, a pull shows the rest of the results.
            if self.screen == Screen::Results && input.trigger_down.contains(&true) && self.can_skip_tally() {
                self.finish_tally(cmds);
                return true;
            }
        }
        if input.confirm {
            // A disappearing RETRY must not turn a confirm into RESUME.
            let target = if had_focus { self.focus } else { self.default_focus() };
            self.press(target, None, cmds);
            return true;
        }
        false
    }

    pub(super) fn repeat_settings(&mut self, input: &MenuInput, cmds: &mut Vec<Command>) {
        for h in 0..2 {
            if let Some((act, next)) = self.repeat[h] {
                let still = self.hover[h].map(|i| self.layout.buttons[i].act) == Some(act);
                if !input.trigger_held[h] || !still {
                    self.repeat[h] = None;
                } else if self.t >= next {
                    self.repeat[h] = Some((act, held::next_repeat(act, next, self.t)));
                    self.activate_quiet(act, cmds);
                }
            }
        }
    }
}

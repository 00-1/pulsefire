//! On SETTINGS a sideways stick push along the tab row opens the tab it
//! lands on, so browsing the pages takes no A/X press per tab; a held stick
//! walks them all. A push up from the rows lands on the open tab, never on
//! a neighbour that would leave focus on a tab that is not shown.

use super::*;

impl FrontEnd {
    /// The settings tab button `i` is, if it is one.
    fn tab_at(&self, i: Option<usize>) -> Option<u8> {
        match self.layout.buttons[i?].act {
            Act::Page(p) if self.screen == Screen::Settings && !self.lab_open() => Some(p),
            _ => None,
        }
    }

    /// A new stick move from button `from` chose `next`: from the rows onto
    /// the tab row, the open tab instead.
    pub(super) fn onto_tabs(&self, from: usize, next: Option<usize>) -> Option<usize> {
        if self.tab_at(next).is_none() || self.tab_at(Some(from)).is_some() {
            return next;
        }
        self.layout.find(Act::Page(self.settings_page as u8)).or(next)
    }

    /// A stick push along `(dx, dy)` moved focus to `next`: a sideways step
    /// from tab to tab opens the new tab.
    pub(super) fn follow_tabs(&mut self, next: Option<usize>, dy: f32, cmds: &mut Vec<Command>) {
        if dy != 0.0 || next == self.focus || self.tab_at(self.focus).is_none() {
            return;
        }
        if let Some(page) = self.tab_at(next) {
            self.activate_quiet(Act::Page(page), cmds);
        }
    }
}

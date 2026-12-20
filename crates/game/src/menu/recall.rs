//! BACK puts the stick where the player left: on the title after SETTINGS,
//! its first push lands on SETTINGS, not PLAY. A/X with nothing in focus
//! still presses the main button.

use super::*;

/// Screens with entries that open another screen BACK returns from.
const HUBS: [Screen; 4] = [Screen::Title, Screen::SongSelect, Screen::Settings, Screen::Records];

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Recall {
    /// Per hub: the button in focus when it was left, and the screen it led to.
    left: [Option<(Act, Screen)>; HUBS.len()],
    /// The button the stick starts on, set when BACK returns to a hub.
    back_to: Option<Act>,
}

fn hub(s: Screen) -> Option<usize> {
    HUBS.iter().position(|&h| h == s)
}

impl Recall {
    /// `go` from `was` to `to`; `left_on` was in focus, `by_back` if BACK did it.
    pub(super) fn moved(&mut self, was: Screen, to: Screen, left_on: Option<Act>, by_back: bool) {
        self.back_to = hub(to).and_then(|i| self.left[i]).filter(|&(_, child)| by_back && child == was).map(|(act, _)| act);
        if let Some(i) = hub(was) {
            self.left[i] = left_on.map(|act| (act, to));
        }
    }
}

impl FrontEnd {
    /// Call at the top of `go`, while the old panel is still the layout.
    pub(super) fn recall_leaving(&mut self, to: Screen) {
        let left_on = self.focus.and_then(|i| self.layout.buttons.get(i)).map(|b| b.act);
        let by_back = matches!(self.flash, Some((Act::Back, t)) if t == self.t);
        self.recall.moved(self.screen, to, left_on, by_back);
    }

    /// Where the first stick push lands while nothing is in focus.
    pub(super) fn stick_start(&self) -> Option<usize> {
        let back = self.recall.back_to.and_then(|act| self.layout.find(act));
        back.filter(|&i| self.layout.buttons[i].enabled).or_else(|| self.default_focus())
    }
}

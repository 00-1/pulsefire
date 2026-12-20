//! BACK puts the stick where the player left: on the title after SETTINGS,
//! its first push lands on SETTINGS, not PLAY. A/X with nothing in focus
//! still presses the main button.
//!
//! SETTINGS starts the stick on the open tab's top row, not on BACK under
//! its last one: the player came to change something, and the top row was
//! nine pushes away. A/X with nothing in focus still presses BACK.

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
        back.filter(|&i| self.layout.buttons[i].enabled).or_else(|| self.top_setting()).or_else(|| self.default_focus())
    }

    /// SETTINGS: the open tab's top row, its leftmost control (a row's -,
    /// or its toggle). Not the tabs above it, nor BACK below. LAB has its
    /// own panel and keeps the usual start.
    fn top_setting(&self) -> Option<usize> {
        if self.screen != Screen::Settings || self.lab_open() {
            return None;
        }
        let b = &self.layout.buttons;
        (0..b.len())
            .filter(|&i| b[i].enabled && !matches!(b[i].act, Act::Page(_) | Act::Back))
            .min_by(|&i, &j| b[j].rect.y.total_cmp(&b[i].rect.y).then(b[i].rect.x.total_cmp(&b[j].rect.x)))
    }
}

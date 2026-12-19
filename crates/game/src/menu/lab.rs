//! The LAB page (`debug.pulsefire.lab`): turns the knobs of
//! `pulsefire_core::knobs` inside the headset. It lies over SETTINGS or the
//! pause menu and is no screen of its own, so a paused song stays paused.

use super::{Act, Command, FrontEnd, Screen};
use crate::icon::Icon;
use crate::ui::{self, Align, ButtonLook, Layout, Rect};
use pulsefire_core::knobs::{self, Knob};

/// Rows on one page: no taller than the pause menu.
const ROWS: usize = 5;
pub(super) const PAGES: usize = Knob::ALL.len().div_ceil(ROWS);

pub(super) struct Lab {
    open: bool,
    page: usize,
    /// Each knob's B, kept while A (the default) is tried against it.
    tuned: Vec<f32>,
}

impl FrontEnd {
    /// Host: offer LAB in SETTINGS and on the pause menu.
    pub fn enable_lab(&mut self) {
        self.lab = Some(Lab { open: false, page: 0, tuned: Knob::ALL.iter().map(|&k| knobs::get(k)).collect() });
        self.dirty = true;
    }

    /// Whether the page is up. Whatever pause has to say comes first.
    pub(super) fn lab_open(&self) -> bool {
        let urgent = self.screen == Screen::Paused && (self.quit_only || self.hand_lost.is_some() || self.route_prompt() || self.audio_fault != super::AudioFault::None);
        self.lab.as_ref().is_some_and(|l| l.open) && matches!(self.screen, Screen::Settings | Screen::Paused) && !urgent
    }

    pub(super) fn close_lab(&mut self) {
        if let Some(l) = &mut self.lab {
            l.open = false;
        }
    }

    pub(super) fn lab_act(&mut self, act: Act, cmds: &mut Vec<Command>) {
        let Some(lab) = &mut self.lab else { return };
        self.dirty = true;
        let (k, to) = match act {
            Act::Lab => {
                lab.open = !lab.open;
                self.focus = None;
                self.hover = [None; 2];
                return;
            }
            Act::LabPage(p) => {
                lab.page = usize::from(p) % PAGES;
                return;
            }
            Act::LabTurn(k, up) => {
                // From A, the first step leaves from the default.
                let v = k.turned(knobs::get(k), if up { 1 } else { -1 });
                lab.tuned[k as usize] = v;
                (k, v)
            }
            Act::LabAb(k) => {
                let default = k.spec().default;
                (k, if knobs::get(k) == default { lab.tuned[k as usize] } else { default })
            }
            _ => return,
        };
        let from = knobs::get(k);
        if from != to {
            knobs::set(k, to);
            cmds.push(Command::Knob { knob: k, from, to });
        }
    }

    pub(super) fn lab_button(&self, l: &mut Layout<Act>, at: Rect) {
        if self.lab.is_some() {
            l.icon_button(Act::Lab, at, Icon::Gear, "LAB", true, ButtonLook::Normal);
        }
    }

    pub(super) fn lab_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.2, 0.8);
        let Some(lab) = &self.lab else { return l };
        l.icon(Icon::Gear, -0.55, 0.362, 0.0115, ui::ACCENT);
        l.label("LAB", -0.40, 0.356, ui::HEAD_PX, Align::Left, ui::ACCENT);
        for p in 0..PAGES {
            let look = if p == lab.page { ButtonLook::Selected } else { ButtonLook::Normal };
            l.button(Act::LabPage(p as u8), Rect::new(0.10 + 0.13 * p as f32, 0.315, 0.11, 0.075), format!("{}", p + 1), true, look);
        }
        for (i, &k) in Knob::ALL.iter().skip(lab.page * ROWS).take(ROWS).enumerate() {
            let (s, v, y) = (k.spec(), knobs::get(k), 0.195 - 0.10 * i as f32);
            let tuned = lab.tuned[k as usize];
            l.label(s.label, -0.56, y + 0.023, ui::SMALL_PX, Align::Left, ui::TEXT);
            l.button(Act::LabTurn(k, false), Rect::new(-0.06, y, 0.10, 0.075), "-", v > s.lo, ButtonLook::Normal);
            l.label(format!("{v}"), 0.13, y + 0.023, ui::SMALL_PX, Align::Centre, ui::GOLD);
            l.button(Act::LabTurn(k, true), Rect::new(0.32, y, 0.10, 0.075), "+", v < s.hi, ButtonLook::Normal);
            let b = v != s.default;
            l.button(Act::LabAb(k), Rect::new(0.49, y, 0.14, 0.075), if b { "B" } else { "A" }, b || tuned != s.default, if b { ButtonLook::Selected } else { ButtonLook::Normal });
        }
        l.icon_button(Act::Lab, Rect::new(0.0, -0.325, 0.5, 0.08), Icon::Back, "BACK", true, ButtonLook::Primary);
        l
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::{assert_no_collisions, Driver};
    use crate::menu::MenuInput;

    // The only test of this crate that turns knobs: they are shared.
    #[test]
    fn lab_turns_knobs_in_settings_and_pause_and_never_leaves_the_song() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        assert!(d.fe.layout().find(Act::Lab).is_none(), "hidden unless asked for");
        d.fe.enable_lab();
        for p in 0..d.fe.settings_pages() {
            d.click(Act::Page(p as u8));
            assert_no_collisions(d.fe.layout(), "settings with LAB");
        }
        d.click(Act::Lab);
        let mut seen = 0;
        for p in 0..PAGES {
            d.click(Act::LabPage(p as u8));
            assert_no_collisions(d.fe.layout(), &format!("lab page {p}"));
            seen += Knob::ALL.iter().filter(|&&k| d.fe.layout().find(Act::LabTurn(k, true)).is_some()).count();
        }
        assert_eq!(seen, Knob::ALL.len());

        // Up two, back to A, and B again.
        let k = Knob::HitStop;
        let s = k.spec();
        d.click(Act::LabPage(0));
        d.click(Act::LabTurn(k, true));
        d.click(Act::LabTurn(k, true));
        let tuned = k.turned(s.default, 2);
        assert_eq!(knobs::get(k), tuned);
        for want in [s.default, tuned, s.default] {
            d.click(Act::LabAb(k));
            assert_eq!(knobs::get(k), want);
        }
        // A held A/X on a focused + keeps turning, as a held trigger does.
        d.fe.focus = d.fe.layout().find(Act::LabTurn(k, true));
        d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
        for _ in 0..45 {
            d.frame(MenuInput { confirm_held: true, ..Default::default() });
        }
        d.frame(MenuInput::default());
        assert!(knobs::get(k) > tuned, "the hold repeats");
        knobs::set(k, s.default);
        let back = MenuInput { back: true, ..Default::default() };
        d.frame(back);
        assert_eq!(d.fe.screen(), Screen::Settings, "B/Y closes LAB first");
        d.frame(back);
        assert_eq!(d.fe.screen(), Screen::Title);

        // Over a paused song.
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.pause(&mut Vec::new());
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "pause with LAB");
        d.click(Act::Lab);
        assert!(d.fe.lab_open());
        // A lost controller must show at once.
        d.fe.set_hand_lost(Some(pulsefire_core::Hand::Left));
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Resume).is_some());
        d.fe.set_hand_lost(None);
        d.frame(MenuInput::default());
        assert!(d.fe.lab_open());
        d.frame(back);
        assert_eq!(d.fe.screen(), Screen::Paused, "the song stays paused");
        assert!(!d.fe.lab_open());
        d.click(Act::Lab);
        d.frame(back);
        d.frame(back);
        assert_eq!(d.fe.screen(), Screen::Playing);
        d.fe.pause(&mut Vec::new());
        assert!(!d.fe.lab_open(), "the next pause starts with its own menu");
    }
}

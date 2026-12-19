//! Host-visible settings tabs and live trigger feedback on the input tab.

use super::{FrontEnd, Key, Screen, SettingsGroup, SETTINGS_ROWS};

impl FrontEnd {
    /// Restrict the settings screen to the keys the host applies.
    pub fn set_visible_settings(&mut self, keys: &[Key]) {
        self.visible_keys = keys.to_vec();
        self.settings_page = self.settings_page.min(self.settings_pages() - 1);
        self.dirty = true;
    }

    /// Settings tabs shown, in order: the groups holding a visible key.
    pub fn settings_groups(&self) -> impl Iterator<Item = SettingsGroup> + '_ {
        SettingsGroup::ALL.into_iter().filter(|&g| self.visible_keys.iter().any(|&k| SettingsGroup::of(k) == g))
    }

    /// Number of settings pages (tabs; at least one).
    pub fn settings_pages(&self) -> usize {
        self.settings_groups().count().max(1)
    }

    /// Settings page (tab) holding `k`'s row, if the host shows it.
    pub fn settings_page_of(&self, k: Key) -> Option<usize> {
        if !self.visible_keys.contains(&k) {
            return None;
        }
        let group = SettingsGroup::of(k);
        self.settings_groups().position(|g| g == group)
    }

    /// The page with the PULL row is open: the host should call
    /// [`FrontEnd::set_pull`] every frame.
    pub fn wants_pull(&self) -> bool {
        self.screen == Screen::Settings && self.settings_page_of(Key::FirePoint) == Some(self.settings_page)
    }

    /// How far each hand's fire button is pulled, 0..=1, for the PULL row.
    pub fn set_pull(&mut self, pull: [f32; 2]) {
        // In steps of 2%: a resting button does not rebuild the page.
        let pull = pull.map(|p| (p.clamp(0.0, 1.0) * 50.0).round() / 50.0);
        if pull != self.pull {
            self.pull = pull;
            self.dirty = true;
        }
    }

    /// Rows on settings page `page`, in the host's order.
    pub(super) fn settings_rows(&self, page: usize) -> impl Iterator<Item = Key> + '_ {
        let g = self.settings_groups().nth(page);
        self.visible_keys.iter().copied().filter(move |&k| Some(SettingsGroup::of(k)) == g).take(SETTINGS_ROWS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu::tests::{assert_no_collisions, Driver};
    use crate::menu::{progress, ui, Act, ButtonLook, Difficulty, Grade, HAND_COLOURS};
    use crate::progress::tests::{run, songs};

    #[test]
    fn large_menu_moves_the_pointer_plane_and_survives_reload() {
        use crate::{menu::MenuInput, Profile};
        use pulsefire_core::geom::{v3, Ray};

        let mut d = Driver::new();
        d.click(Act::Settings);
        let normal = d.fe.pose().centre;
        d.click(Act::Toggle(Key::LargeMenu));
        assert!((d.fe.pose().centre.z - normal.z * 0.8).abs() < 1e-5);
        d.click(Act::Back);
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe = FrontEnd::new(saved, songs());

        // Seated, turned away from world forward, only a left ray.
        let head = v3(0.4, 1.0, 0.3);
        let mut cmds = Vec::new();
        d.fe.update(0.0, head, 1.3, &MenuInput::default(), &mut cmds);
        let pose = d.fe.pose();
        assert!(((pose.centre - head).len() - 1.84_f32.hypot(0.2)).abs() < 1e-5);
        let l = d.fe.layout();
        let r = l.buttons[l.find(Act::Play).unwrap()].rect;
        let target = pose.to_world(v3(r.x, r.y, 0.0));
        let origin = head + v3(-0.2, -0.3, 0.0);
        let ray = Ray { origin, dir: target - origin };
        let mut input = MenuInput { rays: [Some(ray), None], ..Default::default() };
        d.fe.update(0.1, head, 1.3, &input, &mut cmds);
        let (_, end, over) = d.fe.pointers()[0].unwrap();
        assert!(over && (end - target).len() < 1e-5);
        input.trigger_down[0] = true;
        d.fe.update(0.2, head, 1.3, &input, &mut cmds);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
    }

    #[test]
    fn large_pause_keeps_even_the_stone_rim_above_the_score() {
        use crate::menu::MenuInput;
        let mut d = Driver::new();
        d.click(Act::Settings);
        let normal = d.fe.pose();
        for enabled in [true, false, true] {
            d.click(Act::Toggle(Key::LargeMenu));
            assert_eq!(d.fe.pose() != normal, enabled);
        }
        d.click(Act::Back);
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.pause(&mut Vec::new());
        d.frame(MenuInput::default());
        let mut boxes = Vec::new();
        d.fe.build(&mut boxes);
        assert!(!boxes.is_empty());
        for q in boxes {
            let bottom = q.pos[1] - q.size[1] * 0.5;
            let near = -q.pos[2] - q.size[2] * 0.5;
            assert!((1.6 - bottom).atan2(near).to_degrees() < 14.0);
        }
        d.click(Act::Resume);
        assert_eq!(d.fe.screen(), Screen::Playing);
    }

    #[test]
    fn one_hand_defaults_follow_the_player_and_allow_session_overrides() {
        use crate::{menu::Modifier, Profile};
        let mut d = Driver::new();
        d.click(Act::Settings);
        d.click(Act::Dec(Key::DominantHand));
        d.click(Act::Toggle(Key::OneHand));
        d.click(Act::Back);
        assert_eq!(d.fe.modifier, Modifier::OneHand);
        assert!(d.fe.one_hand_runs);
        let focus = d.fe.default_focus().unwrap();
        assert_eq!(d.fe.layout().buttons[focus].act, Act::TutorialOneHand);

        d.click(Act::Play);
        d.click(Act::PrevSong);
        assert_eq!(d.fe.layout().buttons[d.fe.default_focus().unwrap()].act, Act::TutorialOneHand);
        assert!(d.fe.layout().find(Act::Tutorial).is_some());
        d.click(Act::NextSong);
        d.click(Act::Mods);
        assert_eq!(d.fe.modifier, Modifier::None);
        let saved = Profile::parse(&d.fe.profile.to_text()).unwrap();
        d.fe = FrontEnd::new(saved, songs());
        assert_eq!(d.fe.tutorial_hand(), "1 HAND L");
        assert!(d.fe.one_hand_runs);
        d.click(Act::Play);
        d.click(Act::Start);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);

        d.fe = FrontEnd::new(d.fe.profile.clone(), songs());
        d.click(Act::Settings);
        d.click(Act::Toggle(Key::OneHand));
        assert!(!d.fe.one_hand_runs);
        assert_eq!(d.fe.modifier, Modifier::None);
    }

    #[test]
    fn settings_pages_hold_every_row_without_collisions_and_skip_locked_arenas() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        let pages = d.fe.settings_pages();
        assert_eq!(pages, SettingsGroup::ALL.len());
        for g in SettingsGroup::ALL {
            let n = Key::ALL.iter().filter(|&&k| SettingsGroup::of(k) == g && k != Key::Blaster).count();
            assert!((1..=SETTINGS_ROWS).contains(&n), "{g:?} has {n} rows");
        }
        let mut seen = Vec::new();
        for p in 0..pages {
            d.click(Act::Page(p as u8));
            let l = d.fe.layout();
            assert_no_collisions(l, &format!("settings page {}", p + 1));
            let tab = &l.buttons[l.find(Act::Page(p as u8)).unwrap()];
            assert_eq!(tab.look, ButtonLook::Selected);
            assert_eq!(tab.text, SettingsGroup::ALL[p].label());
            for k in Key::ALL {
                if l.find(Act::Inc(k)).is_some() || l.find(Act::Toggle(k)).is_some() {
                    assert_eq!(d.fe.settings_page_of(k), Some(p));
                    seen.push(k);
                }
            }
        }
        let mut want = Vec::new();
        for g in SettingsGroup::ALL {
            want.extend(Key::ALL.iter().filter(|&&k| SettingsGroup::of(k) == g && k != Key::Blaster));
        }
        assert_eq!(seen, want, "every row once, tab by tab");
        // ARENA: everything locked at 0 stars.
        d.click(Act::Inc(Key::Arena));
        assert_eq!(d.fe.profile.settings.get(Key::Arena), 0);
        // 30 stars open DUSK; AURORA (45) and MIDNIGHT (60) are skipped; no FC: no PURE.
        let songs = songs();
        for s in 0..5 {
            for diff in [Difficulty::Easy, Difficulty::Normal] {
                progress::record_result(&mut d.fe.profile, &songs, &run(s, diff, Grade::S, 9_000, false));
            }
        }
        d.click(Act::Inc(Key::Arena));
        d.click(Act::Inc(Key::Arena));
        assert_eq!(d.fe.profile.settings.display(Key::Arena), "DUSK");
        let mut fc = run(1, Difficulty::Hard, Grade::S, 9_000, false);
        fc.full_combo = true;
        progress::record_result(&mut d.fe.profile, &songs, &fc);
        d.click(Act::Inc(Key::Arena));
        assert_eq!(d.fe.profile.settings.display(Key::Arena), "PURE");
        d.click(Act::Dec(Key::Arena));
        assert_eq!(d.fe.profile.settings.display(Key::Arena), "DUSK");
        // Re-entering settings opens page 1.
        d.click(Act::Back);
        d.click(Act::Settings);
        assert!(d.fe.layout().find(Act::Inc(Key::InputOffset)).is_some());
    }

    #[test]
    fn the_pull_row_shows_the_live_depth_against_the_fire_point() {
        let mut d = Driver::new();
        assert!(!d.fe.wants_pull());
        d.click(Act::Settings);
        d.fe.settings_page = d.fe.settings_page_of(Key::FirePoint).unwrap();
        assert!(d.fe.wants_pull());
        d.fe.profile.settings.set(Key::FirePoint, 3);
        let (_, left, right) = HAND_COLOURS[d.fe.profile.settings.get(Key::HandColours) as usize];
        // Right end of a hand's bar, and the gold mark.
        let ends = |d: &Driver| {
            let l = d.fe.settings_layout();
            let y = l.buttons[l.find(Act::Inc(Key::FirePoint)).unwrap()].rect.y;
            [left, right, ui::GOLD].map(|c| l.fills.iter().find(|f| f.1 == c && (f.0.y - y).abs() < 0.04).map(|f| if c == ui::GOLD { f.0.x } else { f.0.x + f.0.hw }))
        };
        assert_eq!(ends(&d)[..2], [None, None], "at rest");
        d.fe.dirty = false;
        d.fe.set_pull([0.004, 0.0]);
        assert!(!d.fe.dirty, "a resting button rebuilds nothing");
        d.fe.set_pull([0.3, 0.6]);
        assert!(d.fe.dirty);
        let [l, r, gold] = ends(&d).map(|x| x.unwrap());
        assert!(l < gold && gold < r, "left short of 50%, right past it: {l} {gold} {r}");
        d.fe.set_pull([0.5, 1.0]);
        assert!((ends(&d)[0].unwrap() - gold).abs() < 1e-4, "the bar meets the mark at the fire point");
        assert_no_collisions(&d.fe.settings_layout(), "pull row");
    }

    #[test]
    fn changing_host_keys_clamps_the_tab_and_updates_pull_tracking() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        d.click(Act::Page(3));
        d.fe.set_visible_settings(&[Key::FirePoint, Key::Seated]);
        assert_eq!(d.fe.settings_page, 1);
        assert!(!d.fe.wants_pull());
        d.fe.set_visible_settings(&[Key::FirePoint]);
        assert!(d.fe.wants_pull());
        d.fe.set_visible_settings(&[]);
        assert_eq!(d.fe.settings_pages(), 1);
        assert_eq!(d.fe.settings_groups().count(), 0);
        assert_eq!(d.fe.settings_rows(0).count(), 0);
        assert!(!d.fe.wants_pull());
        d.click(Act::Back);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn settings_screen_lists_only_host_keys() {
        let mut d = Driver::new();
        d.fe.set_visible_settings(&[Key::InputOffset, Key::Seated]);
        d.click(Act::Settings);
        let l = d.fe.layout();
        assert!(l.find(Act::Inc(Key::InputOffset)).is_some());
        assert!(l.find(Act::Inc(Key::Haptics)).is_none());
        // Two tabs (INPUT, COMFORT); AUDIO and VISUAL have no rows.
        assert_eq!(d.fe.settings_pages(), 2);
        assert_eq!(d.fe.settings_page_of(Key::Seated), Some(1));
        assert_eq!(d.fe.settings_page_of(Key::Haptics), None);
        d.click(Act::Page(1));
        let l = d.fe.layout();
        assert!(l.find(Act::Toggle(Key::Seated)).is_some());
        assert_eq!(l.buttons[l.find(Act::Page(1)).unwrap()].text, "COMFORT");
    }
}

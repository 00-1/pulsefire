//! REWARDS (GAME_DESIGN §7): tracer colours, target shells, arenas and
//! blasters in four columns. Open ones are buttons that put them on; locked ones show
//! what they ask for.

use super::*;
use super::results_news::{goal_line, goal_width, medal_goal, mission_goal};
use crate::profile::{ARENA_MISSIONS, ARENA_PURE, BLASTER_MEDAL, BLASTER_MEDAL_COUNT, BLASTER_TOUR, BLASTER_TOUR_LEAST, SHELL_ENDLESS_RUNS, SHELL_MISSIONS, TRACER_MEDAL, TRACER_MEDAL_COUNT, TRACER_STREAKS};

const W: f32 = 2.16;
/// Per column: its setting, name, left edge and the width of its buttons,
/// as its longest name needs. Only tracers and arenas have a colour in front.
const COLS: [(Key, &str, f32, f32); 4] =
    [(Key::TracerColour, "TRACER", -1.04, 0.28), (Key::Shell, "SHELL", -0.575, 0.30), (Key::Arena, "ARENA", 0.01, 0.33), (Key::Blaster, "BLASTER", 0.575, 0.27)];
const ROW_Y: f32 = 0.27;
const ROW_PITCH: f32 = 0.088;
/// The goal lines at the foot: their text line, where BACK ends, and the
/// space between two of them.
const GOALS_Y: f32 = -0.445 + 3.5 * ui::SMALL_PX;
const GOALS_LEFT: f32 = -0.74;
const GOALS_GAP: f32 = 0.10;

/// How long an arena row is pointed at before the world changes to it, so
/// sweeping the pointer over the column does not flash the whole view.
const ARENA_DWELL: f64 = 0.35;

/// What REWARDS shows beside its panel: the choice pointed at, locked or
/// not, else the one that is on. Indices into the `profile` tables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RewardPreview {
    pub panel: PanelPose,
    pub tracer: usize,
    pub shell: usize,
    pub blaster: usize,
    /// Set only while an arena row is pointed at.
    pub arena: Option<usize>,
    /// When the pointer came to this row: the preview starts over then, with
    /// the shot if it is a tracer's.
    pub since: f64,
    pub shot_first: bool,
}

/// What a locked reward asks for: an icon, a short text, or both.
type Need = (Option<Icon>, String);

/// A second icon after a locked row's first, where the text has no room:
/// the difficulty bars of the tour that opens a blaster.
fn second_icon(k: Key, i: usize) -> Option<Icon> {
    (k == Key::Blaster && i == BLASTER_TOUR).then_some(Icon::Bars(BLASTER_TOUR_LEAST as u8 + 1))
}

impl FrontEnd {
    /// The columns: their setting, and per row the name, a colour to show,
    /// whether it is open and what it asks for.
    pub(super) fn reward_rows(&self, k: Key) -> Vec<(&'static str, Option<[f32; 3]>, bool, Need)> {
        let p = &self.profile;
        let stars = |n: u32| (None, format!("*{n}"));
        match k {
            Key::TracerColour => TRACER_COLOURS
                .iter()
                .enumerate()
                .map(|(i, &(name, colour, n))| {
                    let streak = TRACER_STREAKS.iter().find(|s| s.0 == i);
                    let need = match (i, streak) {
                        (_, Some(&(_, days))) => (Some(Icon::Daily), days.to_string()),
                        (TRACER_MEDAL, _) => (Some(Icon::Medal), TRACER_MEDAL_COUNT.to_string()),
                        (TRACER_TOUR, _) => (Some(Icon::Tour), String::new()),
                        _ => stars(n),
                    };
                    (name, Some(colour), progress::tracer_unlocked(p, i), need)
                })
                .collect(),
            Key::Shell => SHELLS
                .iter()
                .enumerate()
                .map(|(i, &(name, n))| {
                    let endless = SHELL_ENDLESS_RUNS.iter().find(|s| s.0 == i);
                    let need = match (SHELL_MISSIONS.iter().find(|s| s.0 == i), endless) {
                        (Some((_, n)), _) => (Some(Icon::Spark), n.to_string()),
                        (_, Some((_, drops))) => (Some(Icon::Endless), drops.to_string()),
                        _ => stars(n),
                    };
                    (name, None, progress::shell_unlocked(p, i), need)
                })
                .collect(),
            Key::Blaster => BLASTERS
                .iter()
                .enumerate()
                .map(|(i, &(name, n))| {
                    let need = match i {
                        BLASTER_TOUR => (Some(Icon::Tour), String::new()),
                        BLASTER_MEDAL => (Some(Icon::Medal), BLASTER_MEDAL_COUNT.to_string()),
                        _ => stars(n),
                    };
                    (name, None, progress::blaster_unlocked(p, i), need)
                })
                .collect(),
            _ => ARENAS
                .iter()
                .enumerate()
                .map(|(i, &(name, n))| {
                    let need = match ARENA_MISSIONS.iter().find(|a| a.0 == i) {
                        Some((_, n)) => (Some(Icon::Spark), n.to_string()),
                        None if i == ARENA_PURE => (None, "FC".into()),
                        None => stars(n),
                    };
                    let (_, accent) = crate::catalogue::arena_palette(i, self.songs[self.song].id);
                    (name, Some(accent), progress::arena_unlocked(p, i), need)
                })
                .collect(),
        }
    }

    pub(super) fn inspect_reward(&mut self, target: Option<usize>) {
        let aim = match target.map(|i| self.layout.buttons[i].act) {
            Some(Act::Equip(k, i)) => Some((k, i)),
            _ => None,
        };
        if aim != self.reward_aim.0 {
            self.reward_aim = (aim, self.t);
        }
    }

    pub(super) fn tick_arena(&mut self) {
        if self.t - self.reward_aim.1 >= ARENA_DWELL {
            self.arena_look = self.reward_aim.0.filter(|r| r.0 == Key::Arena).map(|r| r.1);
        }
    }

    /// None off the REWARDS screen.
    pub fn reward_preview(&self) -> Option<RewardPreview> {
        if self.screen != Screen::Rewards {
            return None;
        }
        let aimed = self.reward_aim.0;
        let pick = |k: Key, on: usize| aimed.filter(|r| r.0 == k).map_or(on, |r| usize::from(r.1));
        let p = &self.profile;
        let tracer = p.settings.get(Key::TracerColour) as usize;
        Some(RewardPreview {
            panel: self.pose,
            tracer: pick(Key::TracerColour, if progress::tracer_unlocked(p, tracer) { tracer } else { 0 }),
            shell: pick(Key::Shell, progress::shell_for(p)),
            blaster: pick(Key::Blaster, progress::blaster_for(p)),
            arena: self.arena_look.map(usize::from),
            since: self.reward_aim.1,
            shot_first: aimed.is_some_and(|r| r.0 == Key::TracerColour),
        })
    }

    /// Put on an open reward (locked buttons are not pressable).
    pub(super) fn equip(&mut self, k: Key, i: u8, cmds: &mut Vec<Command>) {
        let open = self.reward_rows(k).get(usize::from(i)).is_some_and(|r| r.2);
        if !open || self.profile.settings.get(k) == i32::from(i) {
            return;
        }
        self.profile.settings.set(k, i32::from(i));
        self.settings_dirty = true;
        self.dirty = true;
        cmds.push(Command::SettingChanged(k));
    }

    pub(super) fn rewards_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(W, 1.0);
        let p = &self.profile;
        let side = crate::icon::SIZE as f32 * ui::SMALL_PX;
        l.label("REWARDS", -1.04, 0.47, ui::BODY_PX, Align::Left, ui::TEXT);
        // What has been collected towards them.
        let stars = format!("* {}", p.total_stars());
        l.label(stars, 1.04, 0.47, ui::SMALL_PX, Align::Right, ui::GOLD);
        let streak = p.daily.as_ref().map_or(0, |d| d.best);
        for (icon, text, x) in [(Icon::Spark, p.total_missions().to_string(), -0.18), (Icon::Medal, p.total_medals().to_string(), 0.05), (Icon::Daily, format!("X{streak}"), 0.28)] {
            l.icon(icon, x, 0.47 + 0.0065, ui::SMALL_PX, ui::GOLD);
            l.label(text, x + side + 0.02, 0.47, ui::SMALL_PX, Align::Left, ui::GOLD);
        }
        for (k, name, left, bw) in COLS {
            l.label(name, left + 0.045, 0.375, ui::SMALL_PX, Align::Left, ui::DIM);
            for (i, (name, colour, open, (icon, text))) in self.reward_rows(k).into_iter().enumerate() {
                let y = ROW_Y - ROW_PITCH * i as f32;
                if let Some(colour) = colour {
                    let dim = if open { 1.0 } else { 0.3 };
                    l.fill(Rect::new(left + 0.015, y, 0.03, 0.062), colour.map(|v| v * dim), dim);
                }
                let on = open && p.settings.get(k) == i as i32;
                let look = if on { ButtonLook::Selected } else { ButtonLook::Normal };
                l.button(Act::Equip(k, i as u8), Rect::new(left + 0.045 + bw / 2.0, y, bw, ROW_PITCH - 0.02), name, open, look);
                let row = l.buttons.last_mut().expect("just pushed");
                row.small = true;
                row.previewable = true;
                if open {
                    continue;
                }
                let mut x = left + 0.058 + bw;
                for icon in [icon, second_icon(k, i)].into_iter().flatten() {
                    l.icon(icon, x, y + side / 2.0, ui::SMALL_PX, ui::WARN);
                    x += side + 0.012;
                }
                if !text.is_empty() {
                    l.label(text, x, y + 3.5 * ui::SMALL_PX, ui::SMALL_PX, Align::Left, ui::WARN);
                }
            }
        }
        l.icon_button(Act::Back, Rect::new(-0.90, -0.445, 0.26, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
        self.next_goals(&mut l);
        l
    }

    /// Right of BACK, what missions and medals open next and how many are
    /// still missing ("@12 [spark] ARENA ORCHID"), as results name them
    /// after a run. A goal goes once all its rewards are open.
    fn next_goals(&self, l: &mut Layout<Act>) {
        let goals = [(mission_goal(&self.profile), Icon::Spark), (medal_goal(&self.profile), Icon::Medal)];
        let mut right = W / 2.0 - 0.06;
        for ((what, n), icon) in goals.into_iter().filter_map(|(g, i)| Some((g?, i))) {
            let head = format!("@{n}");
            let x = right - goal_width(&head, &what);
            if x < GOALS_LEFT {
                break;
            }
            goal_line(l, &head, icon, &what, x, GOALS_Y);
            right = x - GOALS_GAP;
        }
    }
}

//! RECORDS (GAME_DESIGN §7): the whole setlist on one panel, a row per song
//! and a cell per difficulty with its best grade. A press opens that chart.
//! The stick also stops on locked cells, and the footer says what opens them.

use super::*;
use crate::missions::{goals, Goal, PER_CHART};

/// Grid area: rows share it, so a longer setlist gets flatter cells.
const TOP: f32 = 0.385;
const HEIGHT: f32 = 0.74;
/// The fewest rows the area is split into (a short list keeps its shape).
const MIN_ROWS: usize = 10;
const TITLE_X: f32 = -0.72;
const CELL_X: f32 = 0.0;
const CELL_PITCH: f32 = 0.175;

// Selected buttons carry white digits, even when the laser brightens the face.
fn crown_face(n: usize) -> [f32; 3] {
    players::PLAYER_COLOURS[n].map(|c| c * 0.35)
}

// Keep two leading digits when even millions overflow the five-cell field.
fn large(n: u64) -> String {
    let exponent = n.ilog10() - 1;
    format!("{}E{exponent}", n / 10u64.pow(exponent))
}

/// Seven digits plus sign fit beside a seven-digit result.
pub(super) fn difference(d: i128) -> String {
    if d.unsigned_abs() <= 9_999_999 {
        return format!("{d:+}");
    }
    // A difference between two u64 scores always fits in magnitude.
    let sign = if d < 0 { '-' } else { '+' };
    format!("{sign}{}", short(d.unsigned_abs() as u64))
}

/// `7`, `12.3K`, `4.56M`: at most five characters.
fn short(n: u64) -> String {
    match n {
        0..=9_999 => n.to_string(),
        10_000..=99_999 => format!("{}.{}K", n / 1000, n % 1000 / 100),
        100_000..=999_999 => format!("{}K", n / 1000),
        1_000_000..=9_999_999 => format!("{}.{:02}M", n / 1_000_000, n % 1_000_000 / 10_000),
        10_000_000..=9_999_999_999 => format!("{}M", n / 1_000_000),
        _ => large(n),
    }
}

/// `0:07`, `99:59` (hours and minutes), then whole hours.
fn hours(secs: u64) -> String {
    match secs / 3600 {
        h @ 0..=99 => format!("{h}:{:02}", secs / 60 % 60),
        h @ 100..=9_999 => format!("{h}H"),
        _ => "9999+".into(),
    }
}

impl FrontEnd {
    /// Count time spent in runs, whether or not they are finished. It is
    /// saved with the next result or setting.
    pub(super) fn count_play_time(&mut self, dt: f64) {
        // Longer gaps are the headset asleep, not play.
        if dt > 0.0 && dt < 0.25 {
            self.play_secs += dt;
            if self.play_secs >= 1.0 {
                self.play_secs -= 1.0;
                self.profile.career.secs = self.profile.career.secs.saturating_add(1);
            }
        }
    }

    /// The setlist in unlock order, without the tutorial (it has no grades).
    fn record_rows(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.songs.len()).filter(|&i| !self.songs[i].tutorial).collect();
        v.sort_by_key(|&i| self.songs[i].unlock_stars);
        v
    }

    /// Song select on this chart, keeping practice settings only in the grade view.
    pub(super) fn open_record(&mut self, song: usize, d: Difficulty, cmds: &mut Vec<Command>) {
        if self.show_crowns || self.record_filter != Modifier::None {
            self.modifier = self.record_filter;
        }
        if self.show_crowns || self.show_missions || self.record_filter != Modifier::None {
            self.no_fail = false;
            self.speed_pct = 100;
        }
        self.open_chart(song, d, cmds);
    }

    pub(super) fn open_chart(&mut self, song: usize, d: Difficulty, cmds: &mut Vec<Command>) {
        self.song = song;
        self.resume_expert = false;
        self.difficulty = d;
        self.section = 0;
        self.go(Screen::SongSelect, cmds);
    }

    pub(super) fn records_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.0);
        let p = &self.profile;
        let rows = self.record_rows();
        let bit = self.record_filter.medal_bit();
        let mut earned = 0;
        if (self.show_crowns || self.show_missions || bit != 0) && p.settings.flag(Key::Assist) {
            l.label("AA", 0.76, 0.47, ui::SMALL_PX, Align::Right, ui::WARN);
        } else {
            // What the stars have opened.
            l.chip(Act::Rewards, Rect::new(0.675, 0.44, 0.21, 0.085), Icon::Gift, format!("*{}", p.total_stars()), true, ButtonLook::Normal);
        }
        let cell_x = |i: usize| CELL_X + CELL_PITCH * i as f32;
        for i in 0..4 {
            let half = crate::icon::SIZE as f32 * ui::SMALL_PX / 2.0;
            l.icon(Icon::Bars(i as u8 + 1), cell_x(i) - half, 0.46, ui::SMALL_PX, ui::DIM);
        }
        let pitch = HEIGHT / rows.len().max(MIN_ROWS) as f32;
        for (row, &si) in rows.iter().enumerate() {
            let s = &self.songs[si];
            let y = TOP - pitch * (row as f32 + 0.5);
            let text_y = y + 3.5 * ui::SMALL_PX;
            let open = progress::song_unlocked(p, s);
            l.fill(Rect::new(-0.75, y, 0.025, pitch - 0.02), if open { s.accent } else { [0.2, 0.2, 0.25] }, 1.0);
            l.label(s.title.to_uppercase(), TITLE_X, text_y, ui::SMALL_PX, Align::Left, if open { ui::TEXT } else { ui::DIM });
            let before = earned;
            for (i, d) in Difficulty::ALL.into_iter().enumerate() {
                let open = open && progress::difficulty_unlocked(p, s, d);
                let empty = if open { "-" } else { "@" };
                let (text, accent) = if self.show_crowns {
                    let leader = self.crown(s.id, d).map(|(n, _)| n);
                    earned += usize::from(leader == Some(self.player));
                    match leader {
                        Some(n) if open => ((n + 1).to_string(), Some(crown_face(n))),
                        _ => (empty.into(), None),
                    }
                } else if self.show_missions {
                    let n = p.missions(s.id, d).count_ones() as usize;
                    earned += n;
                    let played = open && p.record(s.id, d).is_some_and(|r| r.plays > 0);
                    let text = if n > 0 || played { format!("{n}/{PER_CHART}") } else { empty.into() };
                    (text, (n == PER_CHART).then_some(ui::GOLD))
                } else if bit == 0 {
                    let best = p.record(s.id, d).filter(|r| r.plays > 0);
                    (best.map_or(empty, |r| r.grade.label()).into(), best.is_some_and(|r| r.full_combo).then_some(ui::GOLD))
                } else if p.medals(s.id, d) & bit != 0 {
                    earned += 1;
                    ("✓".into(), Some(ui::GOLD))
                } else {
                    (empty.into(), None)
                };
                let look = if accent.is_some() { ButtonLook::Selected } else { ButtonLook::Normal };
                l.button(Act::Record(si, d), Rect::new(cell_x(i), y, CELL_PITCH - 0.01, pitch - 0.008), text, open, look);
                let cell = l.buttons.last_mut().unwrap();
                // The stick stops on a locked chart too, so the footer can
                // say what opens it, as the laser already could. A press
                // there is still refused.
                cell.previewable = true;
                if let Some(colour) = accent {
                    cell.accent = colour;
                }
            }
            let (text, col) = if !open {
                (format!("@{}", s.unlock_stars.saturating_sub(p.total_stars())), ui::WARN)
            } else if bit == 0 && !self.show_crowns && !self.show_missions {
                (format!("*{}", p.song_stars(s.id)), ui::GOLD)
            } else if self.show_missions {
                // The cells have their own totals; a two-digit one has no room.
                let count = earned - before;
                (count.to_string(), if count == Difficulty::ALL.len() * PER_CHART { ui::GOLD } else { ui::DIM })
            } else {
                let count = earned - before;
                let max = Difficulty::ALL.len();
                (format!("{count}/{max}"), if count == max { ui::GOLD } else { ui::DIM })
            };
            l.label(text, 0.76, text_y, ui::SMALL_PX, Align::Right, col);
        }
        if self.show_missions {
            let total = rows.len() * Difficulty::ALL.len() * PER_CHART;
            l.label(format!("{earned}/{total}"), -0.76, 0.47, ui::BODY_PX, Align::Left, ui::GOLD);
        } else if bit == 0 && self.shared_headset() {
            let look = if self.show_crowns { ButtonLook::Selected } else { ButtonLook::Normal };
            l.chip(Act::Crowns, Rect::new(-0.585, 0.44, 0.35, 0.085), Icon::Crown, "CROWNS", true, look);
            l.buttons.last_mut().unwrap().accent = if self.show_crowns { crown_face(self.player) } else { players::PLAYER_COLOURS[self.player] };
        } else if bit == 0 {
            l.label("RECORDS", -0.76, 0.47, ui::BODY_PX, Align::Left, ui::TEXT);
        } else {
            let total = rows.len() * Difficulty::ALL.len();
            l.label(format!("{earned}/{total}"), -0.76, 0.47, ui::BODY_PX, Align::Left, ui::GOLD);
        }
        let (icon, name) = if self.show_missions { (Icon::Spark, "GOALS") } else { modifier_look(self.record_filter) };
        let look = if bit == 0 && !self.show_missions { ButtonLook::Normal } else { ButtonLook::Selected };
        l.chip(Act::RecordFilter, Rect::new(-0.22, 0.44, 0.35, 0.085), icon, name, true, look);
        l.icon_button(Act::Back, Rect::new(-0.62, -0.445, 0.26, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
        let detail = self.record_detail(&l);
        footer(&mut l, p, self.record_focus, detail);
        l
    }

    fn record_detail(&self, l: &Layout<Act>) -> Option<Detail> {
        let cell = l.buttons.get(self.record_focus?)?;
        let Act::Record(song, d) = cell.act else { return None };
        let s = &self.songs[song];
        if !cell.enabled {
            let need = s.unlock_stars.saturating_sub(self.profile.total_stars());
            return Some(if need > 0 { Detail::Stars(need) } else { Detail::HardClear });
        }
        if self.show_crowns {
            return Some(Detail::Race(Comparison {
                leader: self.crown(s.id, d),
                player: self.player,
                score: self.crown_score(self.player, s.id, d),
            }));
        }
        if self.show_missions {
            // The numbers for the hands the card would start with.
            let st = self.chart_stats(song)?[d as usize];
            let done = self.profile.missions(s.id, d);
            let mut bit = 1;
            return Some(Detail::Missions(goals(s.id, &st).map(|g| {
                let on = done & bit != 0;
                bit <<= 1;
                (g, on)
            })));
        }
        if let Some(r) = self.profile.record(s.id, d).filter(|r| r.plays > 0) {
            return Some(Detail::Best(*r));
        }
        // Grades retain the card's modifier. A medal overrides it on press.
        let modifier = if self.record_filter == Modifier::None { self.modifier } else { self.record_filter };
        Some(Detail::Chart(s.secs, self.stats_for(song, modifier)?[d as usize]))
    }

    pub(super) fn laser_button(&self) -> Option<usize> {
        self.pointer.iter().position(Option::is_some).and_then(|h| self.hover[h])
    }

    // A resting laser must not steal a stick selection on the next frame.
    pub(super) fn inspect_record(&mut self, previous_laser: Option<usize>, previous_focus: Option<usize>) {
        let laser = self.laser_button();
        let next = if self.focus != previous_focus {
            self.focus
        } else if laser != previous_laser {
            laser.or(self.focus)
        } else {
            return;
        };
        if next != self.record_focus {
            self.record_focus = next;
            // Keep the grid and all hit targets stable.
            self.layout.labels.retain(|m| m.y > TOP - HEIGHT);
            self.layout.icons.retain(|m| m.y > TOP - HEIGHT);
            let detail = self.record_detail(&self.layout);
            footer(&mut self.layout, &self.profile, next, detail);
        }
    }
}

enum Detail {
    Stars(u32),
    HardClear,
    Race(Comparison),
    Best(crate::profile::Record),
    Missions([(Goal, bool); PER_CHART]),
    Chart(u32, ChartStats),
}

struct Comparison {
    leader: Option<(usize, u64)>,
    player: usize,
    score: Option<u64>,
}

fn points(score: u64) -> String {
    if score < 1_000_000_000 { score.to_string() } else { short(score) }
}

fn footer(l: &mut Layout<Act>, p: &Profile, focus: Option<usize>, detail: Option<Detail>) {
    // Two hands and stick focus can light different cells. Trace the
    // footer back to just one row and column, even for a gold FC cell.
    let target = focus.filter(|_| detail.is_some()).map(|i| l.buttons[i].rect);
    for title in l.labels.iter_mut().filter(|m| m.x == TITLE_X) {
        if target.is_some_and(|r| (title.y - 3.5 * ui::SMALL_PX - r.y).abs() < r.hh) {
            title.colour = if matches!(detail, Some(Detail::Stars(_))) { ui::WARN } else { ui::ACCENT };
        } else if title.colour == ui::WARN {
            title.colour = ui::DIM;
        } else if title.colour == ui::ACCENT {
            title.colour = ui::TEXT;
        }
    }
    for bars in &mut l.icons {
        let active = target.is_some_and(|r| (bars.x - r.x).abs() < r.hw);
        bars.colour = if active { ui::ACCENT } else { ui::DIM };
    }
    if let Some(Detail::Stars(need)) = detail {
        l.label(format!("@  +{need} *"), 0.14, -0.445 + 3.5 * ui::BODY_PX, ui::BODY_PX, Align::Centre, ui::GOLD);
    } else if let Some(Detail::HardClear) = detail {
        let px = ui::SMALL_PX;
        let y = -0.445 + 3.5 * px;
        l.label("@ HARD  C", -0.44, y, px, Align::Left, ui::GOLD);
        for (x, icon) in [(0.06, Icon::Heart), (0.42, Icon::Magnet)] {
            l.icon(icon, x, y + px, px, ui::WARN);
            l.label("OFF", x + 0.075, y, px, Align::Left, ui::TEXT);
        }
    } else if let Some(Detail::Race(race)) = detail {
        let px = ui::SMALL_PX;
        let y = -0.445 + 3.5 * px;
        let mut entry = |x, icon, slot: Option<usize>, score: Option<u64>| {
            let colour = slot.map_or(ui::DIM, |n| players::PLAYER_COLOURS[n]);
            l.icon(icon, x, y + px, px, colour);
            let value = score.map_or_else(|| "-".into(), points);
            let text = slot.map_or_else(|| "-".into(), |n| format!("{}  {value}", n + 1));
            l.label(text, x + 0.075, y, px, Align::Left, colour);
        };
        entry(-0.44, Icon::Crown, race.leader.map(|v| v.0), race.leader.map(|v| v.1));
        entry(0.17, Icon::Person, Some(race.player), race.score);
    } else if let Some(Detail::Missions(all)) = detail {
        let px = ui::SMALL_PX;
        let y = -0.445 + 3.5 * px;
        for (i, (goal, done)) in all.into_iter().enumerate() {
            let x = -0.44 + 0.42 * i as f32;
            let (icon, text) = if done { (ui::GOLD, ui::GOLD) } else { (ui::ACCENT, ui::TEXT) };
            l.icon(goal.icon(), x, y + px, px, icon);
            l.label(goal.number().to_string(), x + 0.075, y, px, Align::Left, text);
        }
    } else if let Some(Detail::Best(r)) = detail {
        let px = ui::SMALL_PX;
        let y = -0.445 + 3.5 * px;
        let top = y + px;
        l.icon(Icon::Medal, -0.44, top, px, ui::GOLD);
        l.label(points(r.score), -0.365, y, px, Align::Left, ui::TEXT);
        l.label(pct(r.acc_bp), 0.015, y, px, Align::Left, ui::TEXT);
        l.icon(Icon::Play, 0.32, top, px, ui::ACCENT);
        l.label(short(r.plays.into()), 0.395, y, px, Align::Left, ui::TEXT);
        if r.no_fail {
            l.icon(Icon::Heart, 0.62, top, px, ui::WARN);
        }
        if r.assist {
            l.icon(Icon::Magnet, 0.70, top, px, ui::WARN);
        }
    } else {
        let totals = if let Some(Detail::Chart(secs, st)) = detail {
            [
                (Icon::Clock, mmss(secs)),
                (Icon::Target, short(st.notes.into())),
                (Icon::Mine, short(st.mines.into())),
                (Icon::Speed, format!("LV {}", st.level)),
            ]
        } else {
            // Lifetime totals: time, songs played, targets hit, longest combo.
            let plays = p.records.iter().fold(0u32, |n, (_, r)| n.saturating_add(r.plays));
            let c = &p.career;
            [(Icon::Clock, hours(c.secs)), (Icon::Play, short(plays.into())), (Icon::Target, short(c.hits)), (Icon::Chain, short(c.combo.into()))]
        };
        for (i, (icon, text)) in totals.into_iter().enumerate() {
            let x = -0.44 + 0.30 * i as f32;
            l.icon(icon, x, -0.445 + 4.5 * ui::SMALL_PX, ui::SMALL_PX, ui::ACCENT);
            l.label(text, x + 0.075, -0.445 + 3.5 * ui::SMALL_PX, ui::SMALL_PX, Align::Left, ui::TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locked_grid_cells_explain_the_first_gate_without_opening() {
        use super::super::tests::Driver;
        let mut d = Driver::new();
        d.click(Act::Records);
        let totals = d.fe.layout().clone();
        for (song, hint) in [(3, "@  +4 *"), (1, "@ HARD  C")] {
            let act = Act::Record(song, Difficulty::Expert);
            d.click(act);
            let l = d.fe.layout();
            assert_eq!(d.fe.screen(), Screen::Records);
            assert!(!l.buttons[l.find(act).unwrap()].enabled);
            assert!(l.labels.iter().any(|m| m.text == hint));
            assert_eq!(l.labels.iter().filter(|m| m.text == "OFF").count(), if song == 1 { 2 } else { 0 });
            d.frame(MenuInput::default());
            assert_eq!(d.fe.layout(), &totals);
        }
    }

    #[test]
    fn browse_saved_medals_and_start_a_missing_one() {
        use super::super::tests::{assert_no_collisions, Driver};
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\nmedal glasswork hard 5\nmedal retired easy 15\n").unwrap();
        d.fe.no_fail = true;
        d.fe.speed_pct = 75;
        d.click(Act::Records);
        d.click(Act::RecordFilter); // missions
        for m in Modifier::MEDALS {
            d.click(Act::RecordFilter);
            let l = d.fe.layout();
            assert_no_collisions(l, "medals");
            let cell = |i, diff| &l.buttons[l.find(Act::Record(i, diff)).unwrap()];
            assert!(l.buttons[l.find(Act::RecordFilter).unwrap()].content().icon.is_some());
            let won = matches!(m, Modifier::Mirror | Modifier::OneLife);
            assert_eq!(cell(1, Difficulty::Hard).text, if won { "✓" } else { "-" });
            assert!(l.labels.iter().any(|x| x.text == if won { "1/16" } else { "0/16" }));
            assert!(!cell(1, Difficulty::Expert).enabled && !cell(3, Difficulty::Easy).enabled);
        }
        d.click(Act::RecordFilter);
        assert_eq!((d.fe.record_filter, d.fe.modifier, d.fe.no_fail, d.fe.speed_pct), (Modifier::None, Modifier::None, true, 75));
        d.click(Act::RecordFilter);
        d.click(Act::RecordFilter);
        d.click(Act::Record(1, Difficulty::Normal));
        assert_eq!((d.fe.no_fail, d.fe.speed_pct), (false, 100));
        d.click(Act::Start);
        assert_eq!(d.fe.run_modifier(), Modifier::Mirror);
    }

    #[test]
    fn missions_are_counted_per_chart_and_open_the_chart_ready_to_earn_them() {
        use super::super::tests::{assert_no_collisions, Driver};
        let mut d = Driver::new();
        d.fe.profile = Profile::parse("pulsefire-profile 1\nbest glasswork easy 0 900 9000 A 0 0 1 2\nmission glasswork normal 7\nmission glasswork hard 5\nmission retired easy 7\n").unwrap();
        let st = ChartStats { notes: 200, hits: 200, mines: 0, nps: 2.0, level: 3 };
        d.fe.set_chart_stats(1, [st; 4], [st; 4]);
        (d.fe.no_fail, d.fe.speed_pct, d.fe.modifier) = (true, 75, Modifier::Mirror);
        d.click(Act::Records);
        d.click(Act::RecordFilter);
        let l = d.fe.layout().clone();
        assert_no_collisions(&l, "missions grid");
        let cell = |i, diff| &l.buttons[l.find(Act::Record(i, diff)).unwrap()];
        for (diff, text, look) in [
            (Difficulty::Easy, "0/3", ButtonLook::Normal),
            (Difficulty::Normal, "3/3", ButtonLook::Selected),
            (Difficulty::Hard, "2/3", ButtonLook::Normal),
        ] {
            assert_eq!((cell(1, diff).text.as_str(), cell(1, diff).look), (text, look), "{diff:?}");
        }
        assert_eq!(cell(2, Difficulty::Easy).text, "-");
        // Four listed songs; a retired one is left out.
        for text in ["5", "5/48"] {
            assert!(l.labels.iter().any(|m| m.text == text), "{text}");
        }
        // Pointing at a chart names its goals, gold where done.
        let ray = d.ray_at(Act::Record(1, Difficulty::Hard));
        d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        let l = d.fe.layout();
        assert_no_collisions(l, "missions detail");
        for (text, colour) in [("100", ui::GOLD), ("150", ui::TEXT)] {
            assert!(l.labels.iter().any(|m| m.text == text && m.colour == colour), "{text}");
        }
        d.click(Act::Record(1, Difficulty::Hard));
        assert_eq!((d.fe.no_fail, d.fe.speed_pct, d.fe.modifier), (false, 100, Modifier::Mirror));
        d.click(Act::Records);
        assert!(!d.fe.show_missions, "opens on the grades");
    }

    #[test]
    fn career_retains_partial_seconds_across_clock_jumps_and_saturates() {
        let mut fe = FrontEnd::new(Profile::default(), crate::progress::tests::songs());
        fe.profile.career.secs = u64::MAX - 1;
        for dt in [0.125, 0.25, -1.0, 3600.0, f64::NAN, f64::INFINITY] {
            fe.count_play_time(dt);
        }
        for frame in 1..=15 {
            fe.count_play_time(0.125);
            let saved = Profile::parse(&fe.profile.to_text()).unwrap();
            assert_eq!(saved.career.secs, if frame < 7 { u64::MAX - 1 } else { u64::MAX });
        }
    }

    #[test]
    fn totals_stay_short() {
        let n = [0, 9_999, 10_000, 99_999, 123_456, 1_234_567, 99_999_999].map(short);
        assert_eq!(n, ["0", "9999", "10.0K", "99.9K", "123K", "1.23M", "99M"]);
        assert_eq!([59, 3_900, 359_999, 360_000].map(hours), ["0:00", "1:05", "99:59", "100H"]);
    }
}

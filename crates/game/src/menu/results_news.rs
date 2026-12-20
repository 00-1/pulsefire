//! Stars and unlocks on the results panel.

use super::{modifier_look, ui, Act, Align, FrontEnd, Icon, Layout, Progress, ARENAS, BLASTERS, SHELLS, TRACER_COLOURS};
use crate::profile::{Profile, ARENA_MISSIONS, BLASTER_MEDAL, BLASTER_MEDAL_COUNT, SHELL_MISSIONS, TRACER_MEDAL, TRACER_MEDAL_COUNT};

/// Results unlock rows: 3 rows of up to 36 characters (about 1.4 m at
/// SMALL_PX) fit between the timing line and the offset button.
const NEWS_ROWS: usize = 3;
const NEWS_ROW_CHARS: usize = 36;

/// A locked reward as one dim SMALL_PX line from `x`: the lock and `head`,
/// `icon` (how it is earned), then `what` it opens. Results, TOUR and
/// ENDLESS name their next reward this way.
pub(super) fn goal_line(l: &mut Layout<Act>, head: &str, icon: Icon, what: &str, x: f32, y: f32) {
    let px = ui::SMALL_PX;
    let (gap, side) = goal_spaces();
    let hw = crate::font::text_width(head) as f32 * px;
    l.label(head, x, y, px, Align::Left, ui::DIM);
    l.icon(icon, x + hw + gap, y - 3.5 * px + side / 2.0, px, ui::DIM);
    l.label(what, x + hw + 2.0 * gap + side, y, px, Align::Left, ui::DIM);
}

/// The width of [`goal_line`].
pub(super) fn goal_width(head: &str, what: &str) -> f32 {
    let (gap, side) = goal_spaces();
    crate::font::text_width(head) as f32 * ui::SMALL_PX + 2.0 * gap + side + crate::font::text_width(what) as f32 * ui::SMALL_PX
}

/// One glyph advance either side of the icon, like the star's space, and
/// the icon's side.
fn goal_spaces() -> (f32, f32) {
    (crate::font::ADVANCE as f32 * ui::SMALL_PX, crate::icon::SIZE as f32 * ui::SMALL_PX)
}

/// The next reward that modifier medals open (ROSE, then LAUREL), and how
/// many medals are still missing for it. None once both are open.
pub(super) fn medal_goal(p: &Profile) -> Option<(String, u32)> {
    let total = p.total_medals();
    let goals = [(format!("TRACER {}", TRACER_COLOURS[TRACER_MEDAL].0), TRACER_MEDAL_COUNT), (format!("BLASTER {}", BLASTERS[BLASTER_MEDAL].0), BLASTER_MEDAL_COUNT)];
    let (what, n) = goals.into_iter().find(|g| g.1 > total)?;
    Some((what, n - total))
}

/// The next arena or shell that missions open, and how many missions are
/// still missing for it. None once all are open.
pub(super) fn mission_goal(p: &Profile) -> Option<(String, u32)> {
    let total = p.total_missions();
    let arenas = ARENA_MISSIONS.iter().map(|&(i, n)| (format!("ARENA {}", ARENAS[i].0), n));
    let shells = SHELL_MISSIONS.iter().map(|&(i, n)| (format!("SHELL {}", SHELLS[i].0), n));
    let (what, n) = arenas.chain(shells).filter(|g| g.1 > total).min_by_key(|g| g.1)?;
    Some((what, n - total))
}

/// Pack the results "new stars and unlocks" entries (GAME_DESIGN §7) into at
/// most `rows` rows of `max_chars`, in order, two spaces apart. Anything left
/// over is counted as `+N` at the end of the last row, never dropped silently.
fn pack_news(news: &[String], max_chars: usize, rows: usize) -> Vec<String> {
    const GAP: &str = "  ";
    let mut out = Vec::new();
    let mut remaining = news;
    while !remaining.is_empty() && out.len() < rows {
        // Always keep the first entry, even on a narrow panel.
        let mut count = 1;
        let mut width = remaining[0].len();
        for entry in &remaining[1..] {
            let next = width + GAP.len() + entry.len();
            if next > max_chars {
                break;
            }
            width = next;
            count += 1;
        }
        if out.len() + 1 == rows && count < remaining.len() {
            // Giving back an entry can add a digit to the overflow count.
            loop {
                let more = format!("+{}", remaining.len() - count);
                if count == 1 || width + GAP.len() + more.len() <= max_chars {
                    let mut row = remaining[..count].join(GAP);
                    row.push_str(GAP);
                    row.push_str(&more);
                    out.push(row);
                    return out;
                }
                count -= 1;
                width -= GAP.len() + remaining[count].len();
            }
        }
        out.push(remaining[..count].join(GAP));
        remaining = &remaining[count..];
    }
    out
}

impl FrontEnd {
    pub(super) fn results_news(&self, l: &mut Layout<Act>, prog: &Progress) {
        let mut news = Vec::new();
        if prog.stars_gained > 0 {
            news.push(format!("+{} *  TOTAL {}", prog.stars_gained, self.profile.total_stars()));
        }
        if prog.crown {
            news.push("+ CROWN".to_string());
        }
        if let Some(m) = prog.medal {
            news.push(format!("+ MEDAL {}", modifier_look(m).1));
        }
        if let Some(n) = prog.daily {
            news.push(format!("+ DAILY X{n}"));
        }
        for &i in &prog.songs_unlocked {
            news.push(format!("+ {}", self.songs[i].title.to_uppercase()));
        }
        if prog.expert_unlocked {
            news.push("+ EXPERT".to_string());
        }
        for &i in &prog.tracers_unlocked {
            news.push(format!("+ TRACER {}", TRACER_COLOURS[i].0));
        }
        for &i in &prog.shells_unlocked {
            news.push(format!("+ SHELL {}", SHELLS[i].0));
        }
        for &i in &prog.blasters_unlocked {
            news.push(format!("+ BLASTER {}", BLASTERS[i].0));
        }
        for &i in &prog.arenas_unlocked {
            news.push(format!("+ ARENA {}", ARENAS[i].0));
        }
        if prog.pure_unlocked {
            news.push("+ ARENA PURE".to_string());
        }
        let mut y = -0.155;
        let rows = pack_news(&news, NEWS_ROW_CHARS, NEWS_ROWS);
        let room = prog.songs_unlocked.is_empty() && rows.len() < NEWS_ROWS;
        for row in rows {
            l.label(row, 0.0, y, ui::SMALL_PX, Align::Centre, ui::GOLD);
            y -= 0.0655;
        }
        if !room {
            return;
        }
        let stars = self.next_goal();
        // Stars lead when the run earned some; a run that only won a medal
        // or met missions names what medals or missions open next.
        let other = prog.stars_gained == 0 || stars.is_none();
        let medals = (prog.medal.is_some() && other).then(|| self.next_medal_goal()).flatten().map(|g| (g, Icon::Medal));
        let missions = || (prog.missions != 0 && other).then(|| self.next_mission_goal()).flatten().map(|g| (g, Icon::Spark));
        if let Some(((what, n), icon)) = medals.or_else(missions) {
            // "@n", the medal or the missions' spark, then the reward,
            // centred as one.
            let head = format!("@{n}");
            goal_line(l, &head, icon, &what, -goal_width(&head, &what) / 2.0, y);
        } else if let Some((what, n)) = stars {
            l.label(format!("@{n} *  {what}"), 0.0, y, ui::SMALL_PX, Align::Centre, ui::DIM);
        }
    }

    /// [`medal_goal`], after a run that counts towards it.
    fn next_medal_goal(&self) -> Option<(String, u32)> {
        self.goal_run()?;
        medal_goal(&self.profile)
    }

    /// [`mission_goal`], after a run that counts towards it.
    fn next_mission_goal(&self) -> Option<(String, u32)> {
        self.goal_run()?;
        mission_goal(&self.profile)
    }

    /// Some for a run whose results may name a medal or mission goal: the
    /// same runs as the star goal, at any tempo.
    fn goal_run(&self) -> Option<()> {
        let (r, _) = self.result.as_ref()?;
        (!self.songs[r.song].tutorial && !self.estimated_run && self.tour_run.is_none()).then_some(())
    }

    /// The song that opens next, or the next reward once all are open, and
    /// the stars still missing for it. Only after a run that can earn some.
    fn next_goal(&self) -> Option<(String, u32)> {
        let (r, _) = self.result.as_ref()?;
        if self.songs[r.song].tutorial || r.speed_pct < 100 || self.estimated_run || self.tour_run.is_some() {
            return None;
        }
        let total = self.profile.total_stars();
        let next = |goals: &mut dyn Iterator<Item = (String, u32)>| goals.filter(|g| g.1 > total && g.1 < u32::MAX).min_by_key(|g| g.1);
        let named = |kind: &'static str| move |(name, stars): (&str, u32)| (format!("{kind} {name}"), stars);
        let (what, stars) = next(&mut self.songs.iter().map(|s| (s.title.to_uppercase(), s.unlock_stars))).or_else(|| {
            let tracers = TRACER_COLOURS.iter().map(|t| (t.0, t.2)).map(named("TRACER"));
            let shells = SHELLS.into_iter().map(named("SHELL"));
            next(&mut tracers.chain(shells).chain(ARENAS.into_iter().map(named("ARENA"))).chain(BLASTERS.into_iter().map(named("BLASTER"))))
        })?;
        Some((what, stars - total))
    }
}

#[cfg(test)]
mod tests {
    use super::pack_news;
    use crate::menu::tests::{assert_no_collisions, Driver};
    use crate::progress::tests::run;
    use pulsefire_core::chart::Difficulty;
    use pulsefire_core::score::Grade;

    #[test]
    fn results_show_the_stars_missing_for_the_next_song() {
        // Lantern Drift opens at 4 stars, Copper Circuit at 8.
        let mut d = Driver::new();
        let mut goal = |song, diff, grade| {
            d.fe.song_finished(run(song, diff, grade, 1_000, false), &mut Vec::new());
            d.frame(Default::default());
            assert_no_collisions(d.fe.layout(), "results with the next song");
            d.fe.layout().labels.iter().find(|l| l.text.starts_with('@')).map(|l| l.text.clone())
        };
        assert_eq!(goal(0, Difficulty::Easy, Grade::S), None, "the lessons earn no stars");
        assert_eq!(goal(1, Difficulty::Easy, Grade::F).as_deref(), Some("@4 *  LANTERN DRIFT"));
        assert_eq!(goal(1, Difficulty::Easy, Grade::S).as_deref(), Some("@1 *  LANTERN DRIFT"));
        assert_eq!(goal(1, Difficulty::Normal, Grade::S), None, "just opened: that is the news");
        assert_eq!(goal(1, Difficulty::Normal, Grade::S).as_deref(), Some("@2 *  COPPER CIRCUIT"));
    }

    #[test]
    fn with_every_song_open_results_name_the_next_reward() {
        let mut d = Driver::new();
        let top = d.fe.songs.iter().map(|s| s.unlock_stars).max().unwrap();
        // Three stars a chart, on songs of no list.
        let add = |d: &mut Driver, upto: u32| {
            d.fe.song_finished(run(1, Difficulty::Easy, Grade::S, 1_000, false), &mut Vec::new());
            let mut r = d.fe.profile.records[0].1;
            for i in 0.. {
                if d.fe.profile.total_stars() + 3 > upto {
                    break;
                }
                r.difficulty = Difficulty::ALL[i % 4];
                d.fe.profile.insert(&format!("x{}", i / 4), r);
            }
            d.fe.song_finished(run(1, Difficulty::Easy, Grade::S, 1_000, false), &mut Vec::new());
            d.frame(Default::default());
            assert_no_collisions(d.fe.layout(), "results with the next reward");
            let goal = d.fe.layout().labels.iter().find(|l| l.text.starts_with('@')).map(|l| l.text.clone());
            (d.fe.profile.total_stars(), goal)
        };
        assert!(top < 30);
        assert_eq!(add(&mut d, 30), (30, Some("@5 *  BLASTER RAIL".into())));
        assert_eq!(add(&mut d, 60), (60, Some("@15 *  BLASTER CAGE".into())));
        assert_eq!(add(&mut d, 129), (129, Some("@1 *  BLASTER DRAGON".into())));
        assert_eq!(add(&mut d, 132), (132, None), "nothing left to open with stars");
    }

    #[test]
    fn a_run_that_only_meets_missions_names_what_missions_open_next() {
        use crate::icon::Icon;
        use crate::menu::MenuInput;
        use crate::profile::{ARENA_MISSIONS, SHELL_MISSIONS};
        use crate::progress::{ChartStats, RunResult};
        let mut d = Driver::new();
        let stats = [ChartStats { notes: 200, hits: 200, mines: 0, nps: 2.0, level: 3 }; 4];
        d.fe.set_chart_stats(1, stats, stats);
        for i in 0..10 {
            d.fe.profile.add_missions(&format!("x{i}"), Difficulty::Easy, 1);
        }
        // Combo 100 of 200 meets the first; 150 Perfects the second.
        let combo = RunResult { max_combo: 120, counts: [140, 20, 0, 1, 0, 2], ..run(1, Difficulty::Normal, Grade::B, 1_000, false) };
        let perfect = RunResult { counts: [150, 10, 0, 1, 0, 2], ..combo.clone() };
        let goal = |d: &mut Driver, r: &RunResult| {
            d.fe.song_finished(r.clone(), &mut Vec::new());
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            assert_no_collisions(l, "results with a goal");
            let at = l.labels.iter().find(|x| x.text.starts_with('@'))?;
            let spark = l.icons.iter().any(|m| m.icon == Icon::Spark && m.colour == at.colour);
            let rest = l.labels.iter().find(|x| x.colour == at.colour && x.x > at.x && x.y == at.y).map(|x| x.text.clone());
            Some(if spark { format!("{} ~ {}", at.text, rest.unwrap_or_default()) } else { at.text.clone() })
        };
        // The first clear earns a star as well: stars lead.
        assert_eq!(goal(&mut d, &combo).as_deref(), Some("@3 *  LANTERN DRIFT"));
        // Only a mission this time: 12 of 24 for REEF.
        assert_eq!(goal(&mut d, &perfect).as_deref(), Some("@12 ~ ARENA REEF"));
        // Nothing new: back to the stars.
        assert_eq!(goal(&mut d, &perfect).as_deref(), Some("@3 *  LANTERN DRIFT"));
        // REEF opens (that is the news); ORBIT is next.
        for i in d.fe.profile.total_missions()..ARENA_MISSIONS[0].1 - 1 {
            d.fe.profile.add_missions(&format!("y{i}"), Difficulty::Easy, 1);
        }
        let clean = RunResult { counts: [150, 10, 0, 1, 0, 0], ..combo.clone() };
        assert_eq!(goal(&mut d, &clean).as_deref(), Some("@24 ~ SHELL ORBIT"));
        assert!(d.fe.layout().labels.iter().any(|x| x.text.contains("+ ARENA REEF")));
        // With every mission reward open, the line falls back to the stars.
        for i in d.fe.profile.total_missions()..SHELL_MISSIONS[2].1 {
            d.fe.profile.add_missions(&format!("z{i}"), Difficulty::Easy, 1);
        }
        let easy = |r: &RunResult| RunResult { difficulty: Difficulty::Easy, ..r.clone() };
        assert!(goal(&mut d, &easy(&combo)).is_some_and(|g| g.ends_with("*  LANTERN DRIFT")));
        assert!(goal(&mut d, &easy(&perfect)).is_some_and(|g| g.ends_with("*  LANTERN DRIFT")), "a mission met, none left to open");
        assert_eq!(d.fe.result().unwrap().1.missions, 0b010);
    }

    #[test]
    fn results_news_packs_rows_and_counts_the_overflow() {
        let news: Vec<String> = ["+2 *  TOTAL 14", "+ PARALLAX ENGINE", "+ EXPERT", "+ TRACER VIOLET", "+ SHELL PRISM", "+ ARENA MIDNIGHT", "+ ARENA PURE"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // Few entries: packed in order, nothing hidden.
        assert_eq!(pack_news(&news[..3], 36, 3), vec!["+2 *  TOTAL 14  + PARALLAX ENGINE", "+ EXPERT"]);
        // Everything: 3 rows within the width; the rest is counted, in order.
        let rows = pack_news(&news, 36, 3);
        assert!(rows.len() <= 3 && rows.iter().all(|r| r.len() <= 36), "{rows:?}");
        let last = rows.last().unwrap();
        let shown = rows.iter().map(|r| r.matches("+ ").count() + r.matches(" *").count()).sum::<usize>();
        let more: usize = last.rsplit("  +").next().unwrap().parse().unwrap_or(0);
        assert!(more > 0, "{rows:?}");
        assert_eq!(shown + more, news.len(), "{rows:?}");
        // A narrow panel still says how many are hidden.
        let rows = pack_news(&news, 18, 1);
        assert_eq!(rows, vec!["+2 *  TOTAL 14  +6".to_string()]);
        assert!(pack_news(&[], 36, 3).is_empty());
    }

    #[test]
    fn overflow_reserves_room_for_a_second_digit() {
        let news = vec![String::from("A"); 12];
        assert_eq!(pack_news(&news, 8, 1), ["A  +11"]);
        assert!(pack_news(&news, 8, 0).is_empty());
    }
}

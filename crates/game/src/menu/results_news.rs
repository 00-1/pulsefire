//! Stars and unlocks on the results panel.

use super::{modifier_look, ui, Act, Align, FrontEnd, Layout, Progress, ARENAS, SHELLS, TRACER_COLOURS};

/// Results unlock rows: 3 rows of up to 36 characters (about 1.4 m at
/// SMALL_PX) fit between the timing line and the offset button.
const NEWS_ROWS: usize = 3;
const NEWS_ROW_CHARS: usize = 36;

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
        for &i in &prog.arenas_unlocked {
            news.push(format!("+ ARENA {}", ARENAS[i].0));
        }
        if prog.pure_unlocked {
            news.push("+ ARENA PURE".to_string());
        }
        let mut y = -0.222;
        for row in pack_news(&news, NEWS_ROW_CHARS, NEWS_ROWS) {
            l.label(row, 0.0, y, ui::SMALL_PX, Align::Centre, ui::GOLD);
            y -= 0.0555;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pack_news;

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

//! RECORDS (GAME_DESIGN §7): the whole setlist on one panel, a row per song
//! and a cell per difficulty with its best grade. A press opens that chart.

use super::*;

/// Grid area: rows share it, so a longer setlist gets flatter cells.
const TOP: f32 = 0.385;
const HEIGHT: f32 = 0.74;
/// The fewest rows the area is split into (a short list keeps its shape).
const MIN_ROWS: usize = 10;
const CELL_X: f32 = 0.0;
const CELL_PITCH: f32 = 0.175;

impl FrontEnd {
    /// The setlist in unlock order, without the tutorial (it has no grades).
    fn record_rows(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.songs.len()).filter(|&i| !self.songs[i].tutorial).collect();
        v.sort_by_key(|&i| self.songs[i].unlock_stars);
        v
    }

    /// Song select on this chart, as a plain whole-song run.
    pub(super) fn open_record(&mut self, song: usize, d: Difficulty, cmds: &mut Vec<Command>) {
        self.song = song;
        self.difficulty = d;
        self.section = 0;
        self.go(Screen::SongSelect, cmds);
    }

    pub(super) fn records_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.0);
        let p = &self.profile;
        let rows = self.record_rows();
        l.label("RECORDS", -0.76, 0.47, ui::BODY_PX, Align::Left, ui::TEXT);
        l.label(format!("* {}", p.total_stars()), 0.76, 0.47, ui::SMALL_PX, Align::Right, ui::GOLD);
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
            l.label(s.title.to_uppercase(), -0.72, text_y, ui::SMALL_PX, Align::Left, if open { ui::TEXT } else { ui::DIM });
            let (text, col) = if open {
                (format!("*{}", p.song_stars(s.id)), ui::GOLD)
            } else {
                (format!("@{}", s.unlock_stars.saturating_sub(p.total_stars())), ui::WARN)
            };
            l.label(text, 0.76, text_y, ui::SMALL_PX, Align::Right, col);
            for (i, d) in Difficulty::ALL.into_iter().enumerate() {
                let open = open && progress::difficulty_unlocked(p, s, d);
                let best = p.record(s.id, d).filter(|r| r.plays > 0);
                let text = match best {
                    Some(r) => r.grade.label(),
                    None if open => "-",
                    None => "@",
                };
                // A full combo is lit gold.
                let fc = best.is_some_and(|r| r.full_combo);
                let look = if fc { ButtonLook::Selected } else { ButtonLook::Normal };
                l.button(Act::Record(si, d), Rect::new(cell_x(i), y, CELL_PITCH - 0.01, pitch - 0.008), text, open, look);
                if let Some(b) = l.buttons.last_mut().filter(|_| fc) {
                    b.accent = ui::GOLD;
                }
            }
        }
        l.icon_button(Act::Back, Rect::new(-0.62, -0.445, 0.26, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
        // Lifetime totals: songs played, targets hit, longest combo.
        let plays = p.records.iter().fold(0u32, |n, (_, r)| n.saturating_add(r.plays));
        let totals = [(Icon::Play, u64::from(plays)), (Icon::Target, p.career.hits), (Icon::Chain, u64::from(p.career.combo))];
        for (i, (icon, n)) in totals.into_iter().enumerate() {
            let x = -0.30 + 0.37 * i as f32;
            l.icon(icon, x, -0.445 + 4.5 * ui::SMALL_PX, ui::SMALL_PX, ui::ACCENT);
            l.label(n.to_string(), x + 0.075, -0.445 + 3.5 * ui::SMALL_PX, ui::SMALL_PX, Align::Left, ui::TEXT);
        }
        l
    }
}

//! How a chart moves: numbers for the sim report and the charter's tests
//! (GAME_DESIGN §5). Pulse notes count for the hand on their side, as the
//! autoplay hands take them; twins and mines are left out, and a burst is
//! its head.

use crate::song::{figures, mines};
use crate::song::{Section, Song};
use pulsefire_core::chart::{Chart, Note, NoteKind, Shape};
use pulsefire_core::rating::Rating;
use pulsefire_core::tempo::PPQ;
use std::collections::HashMap;

const BAR: u64 = 4 * PPQ as u64;
/// Two shots in a row by one hand closer than this are a jack, seconds.
pub const JACK_SECS: f64 = 0.3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flow {
    /// Of the notes in bars whose music was heard before, the share placed
    /// as in the closest earlier bar of that music (or its mirror image).
    pub repeat: f32,
    /// Share of melody steps whose targets move the way the pitch does.
    pub contour: f32,
    /// Consecutive notes for one hand closer than [`JACK_SECS`], per 100 notes
    /// (bursts and the free hand during a hold aside).
    pub jacks: f32,
    /// 95th percentile of one hand's travel between shots, degrees/second.
    pub speed: f32,
    /// Share of notes on the left.
    pub left: f32,
}

fn side(n: &Note) -> Option<usize> {
    match n.kind {
        NoteKind::Left => Some(0),
        NoteKind::Right => Some(1),
        NoteKind::Any if n.col != 3 => Some(usize::from(n.col > 3)),
        _ => None,
    }
}

/// A bar's notes as (offset, column, half rows, hand: -1, 0, 1).
type Bar = Vec<(u64, i32, i32, i32)>;

fn matches(a: &Bar, b: &Bar, mirror: bool) -> usize {
    a.iter().filter(|&&(t, c, r, h)| b.contains(&if mirror { (t, 6 - c, r, -h) } else { (t, c, r, h) })).count()
}

pub fn measure(song: &Song, chart: &Chart) -> Flow {
    let notes: Vec<&Note> = chart.notes.iter().filter(|n| n.kind != NoteKind::Mine && !matches!(n.shape, Shape::Twin { .. })).collect();
    let bar_of = |t: u64| (t / BAR) as usize;

    // The same music: equal events (pitch included) at equal offsets.
    let mut music: Vec<Vec<(u64, u8, u8)>> = vec![Vec::new(); song.bars as usize + 1];
    for e in song.events.iter().filter(|e| e.salience > 0) {
        music[bar_of(e.tick)].push((e.tick % BAR, e.instr as u8, e.note));
    }
    let mut bars: Vec<Bar> = vec![Vec::new(); song.bars as usize + 1];
    for n in &notes {
        let hand = match n.kind {
            NoteKind::Left => -1,
            NoteKind::Right => 1,
            _ => 0,
        };
        bars[bar_of(n.tick)].push((n.tick % BAR, i32::from(n.col), (n.row * 2.0) as i32, hand));
    }
    // The last drop is charted on its own, so it repeats only itself.
    let finale = song.finale_bars();
    let mut heard: HashMap<(bool, &Vec<(u64, u8, u8)>), Vec<usize>> = HashMap::new();
    let (mut same, mut again) = (0, 0);
    for b in 0..bars.len() {
        let earlier = heard.entry((finale.contains(&b), &music[b])).or_default();
        if !earlier.is_empty() {
            again += bars[b].len();
            same += earlier.iter().map(|&a| matches(&bars[b], &bars[a], false).max(matches(&bars[b], &bars[a], true))).max().unwrap_or(0);
        }
        earlier.push(b);
    }

    // Melody steps of up to a beat between neighbouring targets.
    let tune = song.lead_notes();
    let (mut with, mut steps) = (0, 0);
    for w in notes.windows(2) {
        if let (Some(a), Some(b)) = (tune.get(&w[0].tick), tune.get(&w[1].tick)) {
            let (a, b) = (a.note, b.note);
            if a != b && w[1].tick - w[0].tick <= u64::from(PPQ) {
                steps += 1;
                with += usize::from((b > a) == (w[1].row > w[0].row) && w[1].row != w[0].row);
            }
        }
    }

    let mut last: [Option<(f64, f32, f32)>; 2] = [None; 2];
    let (mut jacks, mut left, mut sided) = (0, 0, 0);
    let mut speeds = Vec::new();
    let mut prev = None;
    let mut held = 0;
    for n in &notes {
        let Some(h) = side(n) else {
            prev = None;
            continue;
        };
        sided += 1;
        left += usize::from(h == 0);
        let at = (chart.tempo.tick_to_seconds(n.tick), f32::from(n.col), n.row);
        if let Some(p) = last[h] {
            let dt = at.0 - p.0;
            jacks += usize::from(prev == Some(h) && dt < JACK_SECS);
            speeds.push(12.0 * (at.1 - p.1).hypot(at.2 - p.2) / dt.max(1e-3) as f32);
        }
        last[h] = Some(at);
        // Pips have used both hands, and a hold leaves one hand to play on.
        match n.shape {
            Shape::Hold { dur, .. } => held = n.tick + dur + u64::from(PPQ) / 2,
            Shape::Burst { .. } | Shape::Armour { .. } | Shape::Split { .. } => {
                prev = None;
                continue;
            }
            _ => {}
        }
        prev = (n.tick >= held).then_some(h);
    }
    speeds.sort_by(f32::total_cmp);
    let share = |n: usize, of: usize| if of == 0 { 0.0 } else { n as f32 / of as f32 };
    Flow {
        repeat: share(same, again),
        contour: share(with, steps),
        jacks: 100.0 * share(jacks, notes.len()),
        speed: speeds.get(speeds.len().saturating_sub(1) * 95 / 100).copied().unwrap_or(0.0),
        left: share(left, sided),
    }
}

/// Title and head of the sim report's flow table, for [`row`]s.
pub const HEADER: &str = "\n## Chart flow\n\nRepeat: notes placed as in an earlier bar of the same music, or mirrored. Contour: melody steps the targets follow. Jacks: one hand twice in a row within 300 ms, per 100 notes. Speed: p95 travel of one hand. Crossed: hand-coloured targets on the other hand's side. Turn: how far the middle of the action swings, 10th to 90th percentile. Row: targets in the fullest half row. Jerks: a hand thrown over 48 degrees and back within a second. Mines: all, then those in gates round a target. On way: single mines in a hand's path.\n\n| song | difficulty | notes | per s | repeat | contour | jacks | speed deg/s | left | crossed | turn deg | row | jerks | mines | on way |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n";

/// One chart's line of the flow table.
pub fn row(song: &Song, c: &Chart) -> String {
    let (f, m) = (measure(song, c), figures::moves(&c.notes, &c.tempo));
    let [all, gates, past, on] = mines::count(&c.notes);
    format!(
        "| {} | {} | {} | {:.1} | {:.0}% | {:.0}% | {:.1} | {:.0} | {:.0}% | {} | {:.0} | {:.0}% | {} | {} ({}) | {} of {} |\n",
        c.song,
        c.difficulty.name(),
        c.notes.len(),
        c.notes.len() as f64 / song.duration_secs(),
        f.repeat * 100.0,
        f.contour * 100.0,
        f.jacks,
        f.speed,
        f.left * 100.0,
        m.crossed,
        m.turn,
        m.row * 100.0,
        m.jerks,
        all,
        gates,
        on,
        past
    )
}

/// Title and head of the section table, for [`section_row`]s.
pub const SECTION_HEADER: &str = "\n## Charts by section\n\nTargets per second (every pip of a burst counts), then holds.\n\n| song | difficulty | intro | build | verse | break | drop | intro holds | build holds | verse holds | break holds | drop holds |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n";

/// One chart's line of the section table.
pub fn section_row(song: &Song, c: &Chart) -> String {
    const KINDS: [Section; 5] = [Section::Intro, Section::Build, Section::Verse, Section::Break, Section::Drop];
    let (mut secs, mut count, mut holds) = ([0.0f64; 5], [0usize; 5], [0usize; 5]);
    for (b, s) in song.bar_sections.iter().enumerate() {
        if let Some(k) = KINDS.iter().position(|x| x == s) {
            let t0 = b as u64 * BAR;
            secs[k] += song.tempo.tick_to_seconds(t0 + BAR) - song.tempo.tick_to_seconds(t0);
        }
    }
    for n in c.notes.iter().filter(|n| n.kind != NoteKind::Mine) {
        let s = song.bar_sections.get((n.tick / BAR) as usize);
        if let Some(k) = s.and_then(|s| KINDS.iter().position(|x| x == s)) {
            count[k] += 1 + usize::from(n.pips().0);
            holds[k] += usize::from(matches!(n.shape, Shape::Hold { .. }));
        }
    }
    let rate = |k: usize| if secs[k] > 0.0 { format!("{:.2}", count[k] as f64 / secs[k]) } else { "-".into() };
    let rates: Vec<String> = (0..KINDS.len()).map(rate).collect();
    format!("| {} | {} | {} | {} |\n", c.song, c.difficulty.name(), rates.join(" | "), holds.map(|h| h.to_string()).join(" | "))
}

/// Title and head of the rating table, for [`rating_row`]s.
pub const RATING_HEADER: &str = "\n## Chart rating\n\nEffort of aiming and of pulling the trigger (`core/src/rating.rs`); only comparisons mean anything. Step: times the difficulty below. Then the hard part (mean of the top fifth) of each kind of section.\n\n| song | difficulty | rating | aim | tap | step | intro | build | verse | break | drop | last drop |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n";

/// The hard part of one kind of section, `None` without any. The last of
/// several drops counts on its own with `finale`.
pub fn strain(song: &Song, r: &Rating, kind: Section, finale: bool) -> Option<f64> {
    let last = song.finale_bars();
    let within = |t: f64| {
        let b = (song.tempo.beat_at_seconds(t).max(0.0) / 4.0) as usize;
        song.bar_sections.get(b) == Some(&kind) && last.contains(&b) == finale
    };
    let any = song.bar_sections.iter().enumerate().any(|(b, s)| *s == kind && last.contains(&b) == finale);
    any.then(|| r.strain(within))
}

/// One chart's line of the rating table. `below`: the rating of the next
/// easier difficulty.
pub fn rating_row(song: &Song, c: &Chart, r: &Rating, below: Option<f64>) -> String {
    let cell = |kind, finale| strain(song, r, kind, finale).map_or("-".into(), |s| format!("{s:.1}"));
    let parts = [Section::Intro, Section::Build, Section::Verse, Section::Break, Section::Drop].map(|k| cell(k, false));
    let step = below.map_or("-".into(), |b| format!("{:.2}", r.total / b));
    format!("| {} | {} | {:.1} | {:.1} | {:.1} | {step} | {} | {} |\n", c.song, c.difficulty.name(), r.total, r.aim, r.tap, parts.join(" | "), cell(Section::Drop, true))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::CATALOGUE;
    use pulsefire_core::chart::Difficulty;

    #[test]
    fn charts_repeat_with_their_music_and_share_the_hands() {
        let mut follow = (0.0, 0);
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let f = measure(&song, &song.chart(d));
                let tag = format!("{} {d:?}: {f:?}", spec.id);
                // Known music moves a known way, but a long drop's second
                // half has figures of its own.
                assert!(f.repeat >= 0.45 && (spec.tutorial || f.repeat <= 0.9), "{tag}");
                // Easy keeps its rows in the middle, so some steps flatten.
                if d != Difficulty::Easy {
                    assert!(f.contour >= 0.9, "{tag}");
                }
                assert!((0.4..=0.6).contains(&f.left), "{tag}");
                assert!(f.jacks <= 3.0, "{tag}");
                assert!(f.speed <= 120.0, "{tag}");
                if d != Difficulty::Easy {
                    follow = (follow.0 + f.contour, follow.1 + 1);
                }
            }
        }
        assert!(follow.0 / follow.1 as f32 >= 0.95, "the tune is followed on {follow:?}");
    }

    /// In every song the hard part is a drop, every difficulty is a clear
    /// step up from the one below, and its name means about the same in all.
    #[test]
    fn drops_are_the_peak_and_difficulties_step_up() {
        let mut totals = vec![Vec::new(); Difficulty::ALL.len()];
        for spec in CATALOGUE.iter().filter(|s| !s.tutorial) {
            let song = Song::generate(*spec);
            let mut below = None;
            for (i, d) in Difficulty::ALL.into_iter().enumerate() {
                let r = pulsefire_core::rating::rate(&song.chart(d));
                let of = |k, finale| strain(&song, &r, k, finale).unwrap_or(0.0);
                let (first, last) = (of(Section::Drop, false), of(Section::Drop, true));
                let drop = first.max(last);
                // The last drop is the top of the song.
                let least = if d == Difficulty::Easy { 0.85 } else { 0.99 };
                assert!(last >= least * first, "{} {d:?}: {last:.1} in the last drop after {first:.1}", spec.id);
                for k in [Section::Intro, Section::Build, Section::Verse, Section::Break] {
                    // Easy has few shots anywhere: a tie will do.
                    assert!(drop >= 0.97 * of(k, false), "{} {d:?}: {k:?} {:.1} over the drop's {drop:.1}", spec.id, of(k, false));
                }
                if let Some(b) = below {
                    assert!(r.total >= 1.25 * b, "{} {d:?}: {:.1} after {b:.1}", spec.id, r.total);
                }
                below = Some(r.total);
                totals[i].push(r.total);
            }
        }
        for (d, t) in Difficulty::ALL.into_iter().zip(&totals) {
            let (low, high) = t.iter().fold((f64::MAX, 0.0f64), |(a, b), &x| (a.min(x), b.max(x)));
            assert!(high <= 2.3 * low, "{d:?}: from {low:.1} to {high:.1}");
        }
    }
}

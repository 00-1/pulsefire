//! How a chart moves: numbers for the sim report and the charter's tests
//! (GAME_DESIGN §5). Pulse notes count for the hand on their side, as the
//! autoplay hands take them; twins and mines are left out, and a burst is
//! its head.

use crate::song::{figures, leaves, mines};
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
    /// Share of melody steps whose targets move the way the pitch does. `None`
    /// where something else is shot between all the tune's notes.
    pub contour: Option<f32>,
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
            jacks += usize::from(prev == Some(h) && dt < JACK_SECS - 1e-6);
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
        contour: (steps > 0).then(|| share(with, steps)),
        jacks: 100.0 * share(jacks, notes.len()),
        speed: speeds.get(speeds.len().saturating_sub(1) * 95 / 100).copied().unwrap_or(0.0),
        left: share(left, sided),
    }
}

/// How a chart breathes and dances (GAME_DESIGN §5, Choreography).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dance {
    /// Of two shots in a row, the share where the second stands exactly
    /// across the middle from the first.
    pub mirror: f32,
    /// Longest time without a rest of more than a beat, seconds, and the bar
    /// it starts in.
    pub stream: (f64, u64),
    /// Longest rest between the first shot and the last, seconds.
    pub rest: f64,
    /// Fastest one hand has to travel between two shots, degrees a second,
    /// and the bar it arrives in.
    pub top_speed: (f32, u64),
}

pub fn dance(chart: &Chart) -> Dance {
    let secs = |t: u64| chart.tempo.tick_to_seconds(t);
    let mut out = Dance::default();
    let singles: Vec<&Note> = chart.notes.iter().filter(|n| n.kind != NoteKind::Mine && !matches!(n.shape, Shape::Twin { .. })).collect();
    let across = singles.windows(2).filter(|w| w[0].col != 3 && w[1].col == 6 - w[0].col).count();
    out.mirror = across as f32 / singles.len().saturating_sub(1).max(1) as f32;

    let shots: Vec<&Note> = chart.notes.iter().filter(|n| n.kind != NoteKind::Mine).collect();
    let Some(first) = shots.first() else { return out };
    let (mut from, mut end) = (first.tick, first.tick);
    let mut last: [Option<(u64, (f32, f32))>; 2] = [None; 2];
    let mut turn = 0;
    for n in shots {
        if n.tick > end + u64::from(PPQ) {
            from = n.tick;
        }
        out.rest = out.rest.max(secs(n.tick) - secs(end));
        end = end.max(n.end_tick());
        if secs(end) - secs(from) > out.stream.0 {
            out.stream = (secs(end) - secs(from), from / BAR);
        }
        let mut goes = |hand: usize, cell: (f32, f32)| {
            if let Some((t0, was)) = last[hand].filter(|l| l.0 < n.tick) {
                let v = 12.0 * (cell.0 - was.0).hypot(cell.1 - was.1) / (secs(n.tick) - secs(t0)) as f32;
                if v > out.top_speed.0 {
                    out.top_speed = (v, n.tick / BAR);
                }
            }
        };
        if let Shape::Twin { col2, row2 } = n.shape {
            let cells = [n.pip_cell(0), (f32::from(col2), row2)];
            goes(0, cells[0]);
            goes(1, cells[1]);
            last = cells.map(|c| Some((n.tick, c)));
            continue;
        }
        // A neutral one in the middle goes to the hand whose turn it is.
        let hand = side(n).unwrap_or(1 - turn);
        goes(hand, n.pip_cell(0));
        for (h, t, cell) in leaves(n, hand) {
            last[h] = Some((t, cell));
            turn = h;
        }
    }
    out
}

/// How closely a chart sings its tune (GAME_DESIGN §5, Choreography), over
/// the targets that fall on the tune's own notes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sung {
    /// How many there are.
    pub notes: usize,
    /// Correlation of pitch and height within each four-bar phrase.
    pub rise: f32,
    /// The same of pitch and column, each hand for itself, in a mirrored phrase
    /// from the other side.
    pub lean: f32,
    /// Of two in a row with time between them, the share for one hand.
    pub carried: f32,
}

pub fn sung(song: &Song, chart: &Chart) -> Sung {
    let tune = song.lead_notes();
    let at: Vec<(&Note, f32, (u32, bool))> = chart
        .notes
        .iter()
        .filter(|n| n.kind != NoteKind::Mine && !matches!(n.shape, Shape::Twin { .. }))
        .filter_map(|n| Some((n, f32::from(tune.get(&n.tick)?.note), song.phrase_at(n.tick))))
        .collect();
    let mut out = Sung { notes: at.len(), ..Sung::default() };
    // Pooled over the phrases, each about its own means, and across for each
    // hand about its own.
    let mut sums = [0.0f32; 6];
    for p in at.chunk_by(|a, b| a.2 .0 == b.2 .0) {
        let way = if p[0].2 .1 { -1.0 } else { 1.0 };
        let mut add = |of: Vec<(f32, f32)>, at: [usize; 3]| {
            let n = of.len().max(1) as f32;
            let (x0, y0) = (of.iter().map(|a| a.0).sum::<f32>() / n, of.iter().map(|a| a.1).sum::<f32>() / n);
            for (x, y) in of {
                sums[at[0]] += (x - x0) * (x - x0);
                sums[at[1]] += (y - y0) * (y - y0);
                sums[at[2]] += (x - x0) * (y - y0);
            }
        };
        add(p.iter().map(|a| (a.1, a.0.row)).collect(), [0, 1, 2]);
        for h in [0, 1] {
            add(p.iter().filter(|a| side(a.0) == Some(h)).map(|a| (a.1, way * f32::from(a.0.col))).collect(), [3, 4, 5]);
        }
    }
    let fit = |s: &[f32]| s[2] / (s[0] * s[1]).sqrt().max(1e-6);
    (out.rise, out.lean) = (fit(&sums[..3]), fit(&sums[3..]));
    let secs = |n: &Note| chart.tempo.tick_to_seconds(n.tick);
    let (mut same, mut pairs) = (0, 0);
    for w in at.windows(2).filter(|w| w[0].2 == w[1].2 && secs(w[1].0) - secs(w[0].0) >= crate::song::RUN_SECS) {
        if let (Some(a), Some(b)) = (side(w[0].0), side(w[1].0)) {
            pairs += 1;
            same += usize::from(a == b);
        }
    }
    out.carried = same as f32 / pairs.max(1) as f32;
    out
}

/// Title and head of the tune table, for [`sung_row`]s.
pub const SUNG_HEADER: &str = "\n## The tune in the targets\n\nRise: how closely height follows pitch inside a phrase (1 is exactly). Lean: the same across, hand by hand. Carried: of two notes of the tune with time between them, the share for one hand.\n\n| song | difficulty | on the tune | rise | lean | carried |\n|---|---|---:|---:|---:|---:|\n";

/// One chart's line of the tune table.
pub fn sung_row(song: &Song, c: &Chart) -> String {
    let s = sung(song, c);
    format!("| {} | {} | {} | {:.2} | {:.2} | {:.0}% |\n", c.song, c.difficulty.name(), s.notes, s.rise, s.lean, s.carried * 100.0)
}

/// How alike the places two charts use are: 1 for the same cells equally often.
pub fn alike(a: &Chart, b: &Chart) -> f32 {
    let cells = |c: &Chart| {
        let mut v = [0.0f32; 7 * 9];
        for n in c.notes.iter().filter(|n| n.kind != NoteKind::Mine) {
            v[usize::from(n.col.min(6)) * 9 + ((n.row * 2.0) as usize).min(8)] += 1.0;
        }
        v
    };
    let (a, b) = (cells(a), cells(b));
    let dot = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>();
    dot(&a, &b) / (dot(&a, &a) * dot(&b, &b)).sqrt().max(1e-6)
}

/// Title and head of the dance table, for [`dance_row`]s.
pub const DANCE_HEADER: &str = "\n## Rests and movement\n\nMirror: shots straight across the middle from the one before. Stream: longest time without a rest of more than a beat. Rest: the longest. Top speed: the fastest one hand must travel.\n\n| song | difficulty | mirror | stream s | from bar | rest s | top speed deg/s | at bar |\n|---|---|---:|---:|---:|---:|---:|---:|\n";

/// One chart's line of the dance table.
pub fn dance_row(c: &Chart) -> String {
    let d = dance(c);
    format!("| {} | {} | {:.0}% | {:.0} | {} | {:.1} | {:.0} | {} |\n", c.song, c.difficulty.name(), d.mirror * 100.0, d.stream.0, d.stream.1, d.rest, d.top_speed.0, d.top_speed.1)
}

/// Mean of [`alike`] over every two of `charts`.
pub fn sameness(charts: &[Chart]) -> f32 {
    let pairs: Vec<f32> = (0..charts.len()).flat_map(|i| (0..i).map(move |j| (i, j))).map(|(i, j)| alike(&charts[i], &charts[j])).collect();
    pairs.iter().sum::<f32>() / pairs.len().max(1) as f32
}

/// Title and head of the sim report's flow table, for [`row`]s.
pub const HEADER: &str = "\n## Chart flow\n\nRepeat: notes placed as in an earlier bar of the same music, or mirrored. Contour: melody steps the targets follow. Jacks: one hand twice in a row within 300 ms, per 100 notes. Speed: p95 travel of one hand. Crossed: hand-coloured targets on the other hand's side. Turn: how far the middle of the action swings, 10th to 90th percentile. Row: targets in the fullest half row. Jerks: a hand thrown over 48 degrees and back within a second. Mines: all, then those in gates round a target. On way: single mines in a hand's path.\n\n| song | difficulty | notes | per s | repeat | contour | jacks | speed deg/s | left | crossed | turn deg | row | jerks | mines | on way |\n|---|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n";

/// One chart's line of the flow table.
pub fn row(song: &Song, c: &Chart) -> String {
    let (f, m) = (measure(song, c), figures::moves(&c.notes, &c.tempo));
    let [all, gates, past, on] = mines::count(&c.notes);
    format!(
        "| {} | {} | {} | {:.1} | {:.0}% | {} | {:.1} | {:.0} | {:.0}% | {} | {:.0} | {:.0}% | {} | {} ({}) | {} of {} |\n",
        c.song,
        c.difficulty.name(),
        c.notes.len(),
        c.notes.len() as f64 / song.duration_secs(),
        f.repeat * 100.0,
        f.contour.map_or("-".into(), |c| format!("{:.0}%", c * 100.0)),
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
        let mut silent = Vec::new();
        for spec in CATALOGUE {
            let song = Song::generate(spec);
            for d in Difficulty::ALL {
                let f = measure(&song, &song.chart(d));
                let tag = format!("{} {d:?}: {f:?}", spec.id);
                // Known music moves a known way, but a long drop's second
                // half has figures of its own.
                assert!(f.repeat >= 0.35 && (spec.tutorial || f.repeat <= 0.9), "{tag}");
                // Easy keeps its rows in the middle, so some steps flatten.
                if d != Difficulty::Easy {
                    assert!(f.contour.map_or(true, |c| c >= 0.9), "{tag}");
                }
                assert!((0.4..=0.6).contains(&f.left), "{tag}");
                assert!(f.jacks <= 3.0, "{tag}");
                assert!(f.speed <= 120.0, "{tag}");
                if let (true, Some(c)) = (d != Difficulty::Easy, f.contour) {
                    follow = (follow.0 + c, follow.1 + 1);
                } else if d != Difficulty::Easy {
                    silent.push((spec.id, d));
                }
            }
        }
        assert!(follow.0 / follow.1 as f32 >= 0.95, "the tune is followed on {follow:?}");
        // Undertow's plucks fill every gap of its slow tune on Expert.
        assert_eq!(silent, [("undertow", Difficulty::Expert)], "no tune to follow");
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

    /// Charts of every song but the tutorial's, with the song.
    fn all(d: Difficulty) -> Vec<(Song, Chart)> {
        CATALOGUE
            .into_iter()
            .filter(|s| !s.tutorial)
            .map(|s| {
                let song = Song::generate(s);
                let chart = song.chart(d);
                (song, chart)
            })
            .collect()
    }

    #[test]
    fn every_chart_breathes() {
        for d in Difficulty::ALL {
            let most = if d < Difficulty::Hard { 20.0 } else { 35.0 };
            for (song, c) in all(d) {
                let m = dance(&c);
                let tag = format!("{} {d:?}: {m:?}", c.song);
                assert!(m.stream.0 <= most, "{tag}");
                assert!(m.rest >= 2.0, "{tag}");
                // A break opens with a bar to lower the arms in.
                let opens = (1..song.bar_sections.len()).filter(|&b| song.bar_sections[b] == Section::Break && song.bar_sections[b - 1] != Section::Break);
                for b in opens.map(|b| b as u64 * BAR) {
                    assert!(!c.notes.iter().any(|n| (b..b + BAR).contains(&n.tick)), "{tag}: bar {}", b / BAR);
                }
            }
        }
    }

    #[test]
    fn hands_move_together_as_well_as_apart_and_are_never_thrown() {
        for d in [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert] {
            for (_, c) in all(d) {
                let m = dance(&c);
                let tag = format!("{} {d:?}: {m:?}", c.song);
                assert!(m.mirror <= 0.35, "{tag}");
                // Targets stand on a grid: a hair over is the next cell.
                assert!(m.top_speed.0 <= 1.05 * crate::song::top_dps(d), "{tag}");
            }
        }
    }

    /// Height follows pitch, one hand carries a tune that leaves it time, and
    /// columns lean with the tune where the figure lets them.
    #[test]
    fn targets_sing_the_tune() {
        for (d, carried, lean) in [(Difficulty::Normal, 0.7, 0.2), (Difficulty::Hard, 0.6, 0.1), (Difficulty::Expert, 0.45, 0.0)] {
            let of: Vec<Sung> = all(d)
                .iter()
                .map(|(song, c)| {
                    let s = sung(song, c);
                    assert!(s.notes >= 40 && s.rise >= 0.8, "{} {d:?}: {s:?}", c.song);
                    s
                })
                .collect();
            let mean = |f: fn(&Sung) -> f32| of.iter().map(f).sum::<f32>() / of.len() as f32;
            assert!(mean(|s| s.carried) >= carried && mean(|s| s.lean) >= lean, "{d:?}: {of:#?}");
        }
    }

    #[test]
    fn songs_use_places_of_their_own() {
        for d in Difficulty::ALL {
            let charts: Vec<Chart> = all(d).into_iter().map(|a| a.1).collect();
            let same = sameness(&charts);
            assert!(same <= 0.8, "{d:?}: {same}");
        }
    }

    /// A build gets busier towards its drop, which opens on both hands.
    #[test]
    fn builds_grow_into_drops_that_open_wide() {
        for (song, c) in all(Difficulty::Hard) {
            let first = song.bar_sections.iter().position(|&s| s == Section::Drop).unwrap();
            let shots = |b: usize| c.notes.iter().filter(|n| n.kind != NoteKind::Mine && (n.tick / BAR) as usize == b).map(|n| 1 + usize::from(n.pips().0)).sum::<usize>();
            let build = song.bar_sections[..first].iter().rev().take_while(|&&s| s == Section::Build).count();
            let (early, late): (usize, usize) = ((first - build..first - build / 2).map(shots).sum(), (first - build / 2..first).map(shots).sum());
            assert!(late >= early, "{}: {early} then {late} shots in the build", c.song);
            let open = c.notes.iter().find(|n| n.tick == first as u64 * BAR);
            assert!(open.is_some_and(|n| matches!(n.shape, Shape::Twin { .. })), "{}: opens on {open:?}", c.song);
        }
    }
}

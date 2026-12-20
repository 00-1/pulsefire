//! Authored chart overrides (GAME_DESIGN §5). A hand-edited
//! `assets/charts/<song id>/<difficulty>.pfc` replaces the auto chart for
//! that song and difficulty. `build.rs` embeds the files at compile time, so
//! the APK carries them inside the native library and needs no asset
//! manager. Start from the auto chart: CI's `sim-out/charts/` has every one
//! as `<song>-<difficulty>.pfc`.
//!
//! An override must fit its song or it is refused and the auto chart plays:
//! same song id and difficulty, the song's exact tempo map (otherwise targets
//! drift off the music), every note ending before the song does, at least
//! one target to shoot, and timing windows, radius and lead (when given)
//! inside sane bounds, and playable with two hands (the Autoplay bot,
//! `core::autoplay`, must clear it flawlessly: no same-hand note while that
//! hand holds, no more simultaneous targets than hands), and every
//! `obstacle` line kept at OBSTACLES FULL, standing and seated, with two
//! hands and with 1 HAND on either side (on a beat
//! clear of twins and hold ends, spaced as `obstacle::spacing_beats` asks,
//! not in the first two bars or the last, never hiding a target, and not
//! riding in across a tempo step, where it would slide over the land). CI fails on any refused file (`tests` below), so the
//! device fallback is only a safety net.

use pulsefire_audio::song::Song;
use pulsefire_core::chart::{Chart, ChartError, Difficulty, Hand, NoteKind};
use pulsefire_core::judge::{Arena, Judge, Judgement};
use pulsefire_core::obstacle::Level;
use pulsefire_core::replay::Replay;

mod files {
    include!(concat!(env!("OUT_DIR"), "/authored_files.rs"));
}

/// Every embedded file: (song id, difficulty file stem, text).
pub fn files() -> &'static [(&'static str, &'static str, &'static str)] {
    files::FILES
}

/// The embedded text for (song, difficulty), if any.
pub fn file(song_id: &str, d: Difficulty) -> Option<&'static str> {
    files::FILES.iter().find(|(s, f, _)| *s == song_id && *f == d.name()).map(|(_, _, t)| *t)
}

/// Why an authored chart was refused.
#[derive(Clone, Debug, PartialEq)]
pub enum Reject {
    Parse(ChartError),
    Invalid(ChartError),
    /// The header names another song.
    WrongSong(String),
    /// The header names another difficulty than the file name.
    WrongDifficulty(Difficulty),
    /// The tempo lines differ from the song's tempo map.
    Tempo,
    /// Note `id` ends at `tick`, after the song's last tick `end`.
    PastEnd { id: u32, tick: u64, end: u64 },
    /// Only mines.
    NoTargets,
    /// `windows` must be 10 <= perfect < great < good <= 150 ms.
    Windows((u32, u32, u32)),
    /// `radius` must be 0.20..=0.70 m.
    Radius(f32),
    /// `lead` must be 0.8..=3.0 s.
    Lead(f32),
    /// Two hands cannot clear it: the flawless bot (`core::autoplay`) does
    /// not score a perfect run. `id` is the first note it could not hit
    /// Perfect (None when only a stray or a mine went wrong).
    Unplayable { id: Option<u32> },
    /// The `obstacle` line at `tick` would not be played: too early or late,
    /// too close to the one before, on a twin or a hold's end, or hiding a
    /// target (standing, or as the wall a seated player gets for a beam),
    /// with two hands or with 1 HAND on either side, or riding in across a
    /// tempo step (`obstacle::steady_approach`).
    Obstacle { tick: u64 },
}

pub const WINDOW_MS: (u32, u32) = (10, 150);
pub const RADIUS_M: (f32, f32) = (0.20, 0.70);
pub const LEAD_S: (f32, f32) = (0.8, 3.0);

/// Parse `text` and check it fits `song` at difficulty `d`.
pub fn check(text: &str, song: &Song, d: Difficulty) -> Result<Chart, Reject> {
    let c = Chart::parse(text).map_err(Reject::Parse)?;
    c.validate().map_err(Reject::Invalid)?;
    if c.song != song.spec.id {
        return Err(Reject::WrongSong(c.song));
    }
    if c.difficulty != d {
        return Err(Reject::WrongDifficulty(c.difficulty));
    }
    if !c.tempo.changes().eq(song.tempo.changes()) {
        return Err(Reject::Tempo);
    }
    let end = song.end_tick();
    if let Some(n) = c.notes.iter().find(|n| n.end_tick() > end) {
        return Err(Reject::PastEnd { id: n.id, tick: n.end_tick(), end });
    }
    if c.notes.iter().all(|n| n.kind == NoteKind::Mine) {
        return Err(Reject::NoTargets);
    }
    if let Some(w @ (p, g, o)) = c.windows_ms {
        if !(WINDOW_MS.0 <= p && p < g && g < o && o <= WINDOW_MS.1) {
            return Err(Reject::Windows(w));
        }
    }
    if let Some(r) = c.radius {
        if !(RADIUS_M.0..=RADIUS_M.1).contains(&r) {
            return Err(Reject::Radius(r));
        }
    }
    if let Some(l) = c.lead {
        if !(LEAD_S.0..=LEAD_S.1).contains(&l) {
            return Err(Reject::Lead(l));
        }
    }
    if let Some(id) = unplayable(&c) {
        return Err(Reject::Unplayable { id });
    }
    if let Some(tick) = dropped_obstacle(&c) {
        return Err(Reject::Obstacle { tick });
    }
    Ok(c)
}

/// The first `obstacle` line the game would leave out at OBSTACLES FULL,
/// standing or seated, with two hands or 1 HAND on either side: an authored
/// chart plays every one it places. 1 HAND moves lanes in and leaves notes
/// out (`Chart::one_handed`), so a wall can come to hide a target or fall
/// into the last bar; LOW keeps every second one by spacing alone.
fn dropped_obstacle(c: &Chart) -> Option<u64> {
    if c.obstacles.is_empty() {
        return None;
    }
    for chart in [c.clone(), c.one_handed(Hand::Left), c.one_handed(Hand::Right)] {
        if let Some(tick) = [false, true].into_iter().find_map(|seated| unplayed(&chart, seated, Level::Full).next()) {
            return Some(tick);
        }
    }
    None
}

/// The `obstacle` lines of `c` the game leaves out at `level`, in order.
fn unplayed(c: &Chart, seated: bool, level: Level) -> impl Iterator<Item = u64> + '_ {
    let j = Judge::new(c, CHECK_RATE, Arena { seated, obstacles: level, ..Arena::default() });
    let played: Vec<i64> = j.obstacles().list().iter().map(|o| o.frame).collect();
    c.obstacles.iter().map(|&(t, _)| t).filter(move |&t| !played.contains(&c.tempo.tick_to_frame(t, CHECK_RATE)))
}

/// Judge rate for the playability check (any rate judges the same notes).
const CHECK_RATE: u32 = 48_000;

/// `Some(first bad note)` when the flawless bot cannot clear `c` with two
/// hands, standing, seated or with the Easy lean to either side (the arenas
/// the Quest can judge a chart in, besides speed and assist which do not
/// change who can reach what). Runs where charts are picked: the song bank
/// worker on device, never the frame thread.
fn unplayable(c: &Chart) -> Option<Option<u32>> {
    let leans = [None, Some(Hand::Left), Some(Hand::Right)];
    let count = if c.difficulty == Difficulty::Easy { 3 } else { 1 };
    for arena in leans[..count].iter().flat_map(|&lean| [false, true].map(|seated| Arena { seated, lean, ..Arena::default() })) {
        // Playback judges inputs only. Skip the full ghost animation.
        let mut r = Replay::new(c, CHECK_RATE, &arena, true);
        r.inputs = pulsefire_core::autoplay::inputs(&Judge::new(c, CHECK_RATE, arena));
        let Ok((score, out)) = r.play_back(c) else { return Some(None) };
        let clean = score.perfect_run() && (score.stray, score.mine_hit, score.ticks_dropped, score.holds_broken) == (0, 0, 0, 0);
        if !clean {
            let bad = out.iter().find(|o| !matches!(o.judgement, Judgement::Perfect | Judgement::MinePassed));
            return Some(bad.and_then(|o| o.note_id));
        }
    }
    None
}

/// The chart a song plays at `d`.
pub struct Picked {
    pub chart: Chart,
    /// An authored override replaced the auto chart.
    pub authored: bool,
    /// An authored file exists but was refused (the auto chart plays).
    pub rejected: Option<Reject>,
}

/// The authored override for (`song`, `d`) when one is embedded and fits,
/// else the auto chart.
pub fn chart(song: &Song, d: Difficulty) -> Picked {
    pick(file(song.spec.id, d), song, d)
}

fn pick(text: Option<&str>, song: &Song, d: Difficulty) -> Picked {
    match text.map(|t| check(t, song, d)) {
        Some(Ok(chart)) => Picked { chart, authored: true, rejected: None },
        Some(Err(r)) => Picked { chart: song.chart(d), authored: false, rejected: Some(r) },
        None => Picked { chart: song.chart(d), authored: false, rejected: None },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::song::CATALOGUE;
    use pulsefire_core::obstacle::{spacing_beats, Kind as ObstacleKind};

    fn song() -> Song {
        Song::generate(CATALOGUE[1])
    }

    /// The auto Hard chart with its last note dropped and every Right
    /// note made a Pulse: an obviously different, valid authored chart.
    fn edited(song: &Song) -> String {
        let mut c = song.chart(Difficulty::Hard);
        c.notes.pop();
        for n in &mut c.notes {
            if n.kind == NoteKind::Right {
                n.kind = NoteKind::Any;
            }
        }
        c.to_text()
    }

    #[test]
    fn every_embedded_file_is_a_known_song_and_difficulty_and_fits() {
        for &(id, stem, text) in files() {
            let spec = CATALOGUE.iter().find(|s| s.id == id).unwrap_or_else(|| panic!("assets/charts/{id}: no catalogue song with that id"));
            let d = Difficulty::from_name(stem).unwrap_or_else(|| panic!("assets/charts/{id}/{stem}.pfc: not easy/normal/hard/expert"));
            let song = Song::generate(*spec);
            let c = check(text, &song, d).unwrap_or_else(|e| panic!("assets/charts/{id}/{stem}.pfc refused: {e:?}"));
            let p = chart(&song, d);
            assert!(p.authored && p.rejected.is_none());
            assert_eq!(p.chart.hash(), c.hash());
        }
    }

    #[test]
    fn a_fitting_override_replaces_the_auto_chart() {
        let s = song();
        let text = edited(&s);
        let p = pick(Some(&text), &s, Difficulty::Hard);
        assert!(p.authored, "{:?}", p.rejected);
        assert_eq!(p.chart.notes.len(), s.chart(Difficulty::Hard).notes.len() - 1);
        assert!(!p.chart.notes.iter().any(|n| n.kind == NoteKind::Right));
        assert_ne!(p.chart.hash(), s.chart(Difficulty::Hard).hash());
        // No file: the auto chart, untouched.
        let none = pick(None, &s, Difficulty::Hard);
        assert!(!none.authored && none.rejected.is_none());
        assert_eq!(none.chart.hash(), s.chart(Difficulty::Hard).hash());
    }

    #[test]
    fn placed_obstacles_play_only_when_every_one_would_be_met() {
        let s = song();
        let auto = s.chart(Difficulty::Hard);
        // Beats the game would choose itself, with the same kind standing
        // and seated: they fit both ways.
        let plan = |seated| {
            let a = Arena { seated, obstacles: Level::Full, ..Arena::default() };
            Judge::new(&auto, CHECK_RATE, a).obstacles().list().iter().filter(|o| !o.is_slug()).map(|o| (o.frame, o.kind)).collect::<Vec<_>>()
        };
        let seated = plan(true);
        let tick_of = |frame| (0..=s.end_tick()).step_by(480).find(|&t| auto.tempo.tick_to_frame(t, CHECK_RATE) == frame).unwrap();
        let both: Vec<(u64, ObstacleKind)> = plan(false).into_iter().filter(|o| seated.contains(o)).map(|(f, k)| (tick_of(f), k)).collect();
        assert!(!both.is_empty(), "{both:?}");
        let mut c = auto.clone();
        c.obstacles = both.clone();
        let p = pick(Some(&c.to_text()), &s, Difficulty::Hard);
        assert!(p.authored, "{:?}", p.rejected);
        assert_eq!(p.chart.obstacles, both);
        // One in the first bar, and one a beat after another: refused,
        // naming the line, and the auto chart plays.
        for extra in [(0, ObstacleKind::Beam), (both[0].0 + 480, ObstacleKind::WallLeft)] {
            let mut bad = c.clone();
            bad.obstacles.push(extra);
            bad.obstacles.sort_by_key(|o| o.0);
            let p = pick(Some(&bad.to_text()), &s, Difficulty::Hard);
            assert_eq!(p.rejected, Some(Reject::Obstacle { tick: extra.0 }));
            assert!(p.chart.obstacles.is_empty() && p.chart.hash() == auto.hash());
        }
    }

    /// Second Wind steps up from 105 to 140 BPM at its last drop. A wall or
    /// beam passing in the eight beats after the step would ride in at the
    /// new pace over land still at the old one, so the game leaves it out
    /// and the file is refused, naming the line. One a full approach after
    /// the step plays.
    #[test]
    fn a_placed_wall_or_beam_riding_in_across_a_tempo_step_is_refused() {
        let spec = CATALOGUE.iter().find(|s| s.id == "second-wind").unwrap();
        let s = Song::generate(*spec);
        let d = Difficulty::Hard;
        let step = s.tempo.changes().nth(1).expect("second wind steps up").tick;
        let kinds = [ObstacleKind::WallLeft, ObstacleKind::WallRight, ObstacleKind::Beam];
        // No targets for four bars either side of the step, so only the step
        // decides (the drop is too dense for a line to hide none).
        let mut quiet = s.chart(d);
        quiet.notes.retain(|n| n.end_tick() + 16 * 480 < step || n.tick > step + 16 * 480);
        let at = |beats: u64, kind| Chart { obstacles: vec![(step + beats * 480, kind)], ..quiet.clone() };
        // Every kind fits a full approach after the step.
        for kind in kinds {
            let p = pick(Some(&at(8, kind).to_text()), &s, d);
            assert!(p.authored, "{kind:?}: {:?}", p.rejected);
        }
        for beats in 1..8 {
            for kind in kinds {
                let c = at(beats, kind);
                assert_eq!(pick(Some(&c.to_text()), &s, d).rejected, Some(Reject::Obstacle { tick: c.obstacles[0].0 }), "{kind:?} {beats} beats after");
            }
        }
    }

    /// 1 HAND and LOW (the 16:15 review's gap). Parallax Engine Expert with
    /// every wall and beam the game itself would place standing: under 1
    /// HAND some of them hide a target that moved in, so the gate refuses
    /// the file until those lines go. What it accepts then plays every line
    /// one-handed on both sides, standing and seated, and LOW plays every
    /// second one of them, the first included, at LOW's spacing.
    #[test]
    fn placed_obstacles_hold_under_one_hand_and_low_keeps_a_spaced_subset() {
        let spec = CATALOGUE.iter().find(|s| s.id == "parallax-engine").unwrap();
        let s = Song::generate(*spec);
        let d = Difficulty::Expert;
        let mut c = s.chart(d);
        let a = Arena { obstacles: Level::Full, ..Arena::default() };
        let tick_of = |frame| (0..=s.end_tick()).step_by(480).find(|&t| c.tempo.tick_to_frame(t, CHECK_RATE) == frame).unwrap();
        c.obstacles = Judge::new(&c, CHECK_RATE, a).obstacles().list().iter().filter(|o| !o.is_slug()).map(|o| (tick_of(o.frame), o.kind)).collect();
        let two_hands = |c: &Chart| [false, true].into_iter().find_map(|seated| unplayed(c, seated, Level::Full).next());
        // What two hands seated cannot meet goes first; the rest is the test.
        while let Some(t) = two_hands(&c) {
            c.obstacles.retain(|o| o.0 != t);
        }
        let mut one_hand_only = Vec::new();
        while let Some(t) = dropped_obstacle(&c) {
            assert_eq!(pick(Some(&c.to_text()), &s, d).rejected, Some(Reject::Obstacle { tick: t }));
            one_hand_only.push(t);
            c.obstacles.retain(|o| o.0 != t);
        }
        assert!(!one_hand_only.is_empty(), "two hands and 1 HAND keep the same lines: the 1 HAND gate is untested");
        assert!(c.obstacles.len() >= 4, "{:?}", c.obstacles);
        let p = pick(Some(&c.to_text()), &s, d);
        assert!(p.authored, "{:?}", p.rejected);
        for hand in [Hand::Left, Hand::Right] {
            let one = p.chart.one_handed(hand);
            for seated in [false, true] {
                assert_eq!(unplayed(&one, seated, Level::Full).count(), 0, "{hand:?} seated {seated}");
                // LOW: the first line, then each next one at least LOW's
                // spacing on, all of them the chart's own.
                let all: Vec<u64> = one.obstacles.iter().map(|o| o.0).collect();
                let low: Vec<u64> = all.iter().copied().filter(|t| !unplayed(&one, seated, Level::Low).any(|u| u == *t)).collect();
                let gap = spacing_beats(d, Level::Low) * 480;
                assert_eq!(low.first(), all.first());
                assert!(low.windows(2).all(|w| w[1] >= w[0] + gap), "{low:?}");
                let mut want = vec![all[0]];
                for &t in &all[1..] {
                    if t >= want.last().unwrap() + gap {
                        want.push(t);
                    }
                }
                assert_eq!(low, want, "{hand:?} seated {seated}: LOW keeps the next line that is far enough on");
                let j = Judge::new(&one, CHECK_RATE, Arena { seated, obstacles: Level::Low, ..Arena::default() });
                assert_eq!(j.obstacles().list().iter().filter(|o| !o.is_slug()).count(), low.len(), "nothing but the chart's own");
            }
        }
    }

    #[test]
    fn misfits_are_refused_and_the_auto_chart_plays() {
        let s = song();
        let ok = edited(&s);
        let auto = s.chart(Difficulty::Hard).hash();
        let refuse = |text: &str, d: Difficulty| {
            let p = pick(Some(text), &s, d);
            assert!(!p.authored);
            assert_eq!(p.chart.hash(), s.chart(d).hash());
            p.rejected.expect("refused")
        };
        assert!(matches!(refuse("not a chart", Difficulty::Hard), Reject::Parse(_)));
        assert_eq!(refuse(&ok, Difficulty::Normal), Reject::WrongDifficulty(Difficulty::Hard));
        let other = ok.replacen(&format!("song {}", s.spec.id), "song nope", 1);
        assert_eq!(refuse(&other, Difficulty::Hard), Reject::WrongSong("nope".into()));
        let t0 = s.tempo.changes().next().unwrap();
        let tempo_line = format!("tempo 0 {}", pulsefire_core::chart::format_milli(t0.bpm_milli));
        assert!(ok.contains(&tempo_line), "{tempo_line}");
        let faster = ok.replacen(&tempo_line, &format!("tempo 0 {}", pulsefire_core::chart::format_milli(t0.bpm_milli + 1000)), 1);
        assert_eq!(refuse(&faster, Difficulty::Hard), Reject::Tempo);
        let end = s.end_tick();
        let late = format!("{ok}tap {} 999999 any d2\n", end + 1);
        assert!(matches!(refuse(&late, Difficulty::Hard), Reject::PastEnd { id: 999_999, .. }));
        let note = |l: &str| ["tap ", "mine ", "twin ", "hold ", "burst ", "armour ", "split ", "guard "].iter().any(|k| l.starts_with(k));
        let header: String = ok.lines().take_while(|l| !note(l)).map(|l| format!("{l}\n")).collect();
        assert!(header.contains("difficulty hard") && !header.contains("\ntap"), "{header}");
        let overflow = format!("{header}hold 480 1 L d2 dur={}", u64::MAX);
        assert_eq!(refuse(&overflow, Difficulty::Hard), Reject::Parse(ChartError::ShapeRange { id: 1 }));
        let far = format!("{header}tempo {} 120\ntap 480 1 L d2", u64::MAX);
        assert!(matches!(refuse(&far, Difficulty::Hard), Reject::Parse(ChartError::Syntax { msg: "tempo tick", .. })));
        assert_eq!(refuse(&format!("{header}mine 480 1 - d2\n"), Difficulty::Hard), Reject::NoTargets);
        assert!(matches!(refuse(&format!("{header}windows 30 20 90\ntap 480 1 any d2\n"), Difficulty::Hard), Reject::Windows(_)));
        assert!(matches!(refuse(&format!("{header}radius 2.5\ntap 480 1 any d2\n"), Difficulty::Hard), Reject::Radius(_)));
        assert!(matches!(refuse(&format!("{header}lead 0.2\ntap 480 1 any d2\n"), Difficulty::Hard), Reject::Lead(_)));
        // A Left tap in the middle of a Left hold: one hand cannot do both.
        let hold = format!("{header}hold 480 1 L d2 dur=1920\ntap 1440 2 L f2\n");
        assert!(pulsefire_core::chart::Chart::parse(&hold).is_ok_and(|c| c.validate().is_ok()), "parses and validates: only two hands make it unplayable");
        assert_eq!(refuse(&hold, Difficulty::Hard), Reject::Unplayable { id: Some(2) });
        for chord in [
            "tap 480 1 L a2\ntap 480 2 L c2\n",
            "tap 480 1 any a2\ntap 480 2 any d2\ntap 480 3 any g2\n",
        ] {
            assert!(matches!(refuse(&format!("{header}{chord}"), Difficulty::Hard), Reject::Unplayable { .. }));
        }
        // The Pulse prefers Left, but the fixed note needs that hand.
        let pair = format!("{header}tap 480 1 any a2\ntap 480 2 L c2\n");
        assert!(check(&pair, &s, Difficulty::Hard).is_ok());
        // Sane overrides pass.
        let tuned = pick(Some(&format!("{header}windows 30 60 100\nradius 0.4\nlead 1.5\ntap 480 1 any d2\n")), &s, Difficulty::Hard);
        assert!(tuned.authored, "{:?}", tuned.rejected);
        assert_eq!(tuned.chart.windows_ms, Some((30, 60, 100)));
        assert_ne!(tuned.chart.hash(), auto);
    }
}

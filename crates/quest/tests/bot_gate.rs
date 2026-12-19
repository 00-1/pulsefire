//! Regression gate: a perfect two-handed bot plays every chart of every song
//! through the real Quest `App` (menus, song bank, transport, audio-clock
//! judging, holds, twins, bursts, mines) and must get a perfect run: every
//! note Perfect, no strays, full combo, 100.00 %.
//!
//! A judge, charter, hold/twin or app-timing change that makes a perfect
//! player lose points fails here. A second pass plays with a steady but
//! imperfect human bot and must still full-combo. Release build only (a full setlist on the
//! lock-step deck): `cargo test --release --features desktop --test bot_gate`.
//! Three log-only passes (a slow reactor, two later hold onsets) print margins
//! without gating.

use pulsefire::harness::{BotStyle, Driver};
use pulsefire::render::MAX_INSTANCES;
use pulsefire_core::chart::Difficulty;
use pulsefire_core::judge::{Judgement, Part};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::score::Grade;
use pulsefire_game::profile::Record;
use pulsefire_game::{Act, Profile, Screen};

/// 90 Hz display frames per second.
const S: usize = 90;

/// A profile with every song open (a placeholder record carries the stars;
/// Expert still needs a Hard clear, which the gate plays first).
fn open_profile() -> Profile {
    let mut p = Profile { tutorial_done: true, calibrated: true, ..Profile::default() };
    for i in 0..4 {
        p.records.push((
            format!("zz-gate-{i}"),
            Record {
                difficulty: Difficulty::Normal,
                chart_hash: 0,
                score: 0,
                acc_bp: 0,
                grade: Grade::F,
                full_combo: false,
                no_fail: false,
                plays: 1,
                stars: 250,
                assist: false,
            },
        ));
    }
    p
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Targets {
    missed: u32,
    total: u32,
}

#[derive(Clone, Copy, Default)]
struct Breakdown {
    notes: Targets,
    pips: Targets,
}

impl Breakdown {
    fn record(&mut self, part: Part, judgement: Judgement) {
        use Judgement::*;
        if !matches!(judgement, Perfect | Great | Good | Miss) {
            return;
        }
        let targets = match part {
            Part::Note => &mut self.notes,
            Part::Pip(_) => &mut self.pips,
            _ => return,
        };
        targets.total += 1;
        targets.missed += u32::from(judgement == Miss);
    }
}

impl std::fmt::Display for Breakdown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "missed notes {}/{}, pips {}/{}",
            self.notes.missed, self.notes.total, self.pips.missed, self.pips.total)
    }
}

#[test]
fn misses_exclude_mines_strays_and_hold_or_twin_parts() {
    use Judgement::*;
    let mut b = Breakdown::default();
    for j in [Perfect, Great, Good, Miss, MineHit, MinePassed, Stray] {
        b.record(Part::Note, j);
    }
    b.record(Part::Pip(1), Good);
    b.record(Part::Pip(2), Miss);
    b.record(Part::Tick(1), Miss);
    b.record(Part::Break, Miss);
    b.record(Part::TwinHalf, Perfect);
    assert_eq!(b.notes, Targets { missed: 1, total: 4 });
    assert_eq!(b.pips, Targets { missed: 1, total: 2 });
}

/// What happened in one chart beyond its result.
struct Run {
    /// Holds the bot broke.
    breaks: usize,
    /// Missed notes and pips.
    missed: Breakdown,
    /// Misses whose shot was aimed inside the target: the chart's or the
    /// judge's fault, never the player's aim.
    unfair: Vec<(u32, u8)>,
    /// Overdrive charges spent: the bot presses as soon as one is full.
    overdrives: usize,
}

/// Whether a finished chart passes.
type Check = fn(&pulsefire_game::RunResult, &Run) -> bool;

/// Play every chart of every song in order (Easy..Expert, so the Hard clear
/// opens Expert) with the given bot and run modifier; returns the failures and the setlist's
/// misses per difficulty.
fn play_all(style: BotStyle, tag: &str, modifier: Modifier, check: Check) -> (Vec<String>, [Breakdown; 4]) {
    // BOT_SONG=static-bloom plays one song, to look into a failure.
    let only = std::env::var("BOT_SONG").ok();
    let (failures, totals, _) = play(style, tag, modifier, false, |_, id| only.as_deref().map_or(true, |o| o == id), check);
    (failures, totals)
}

/// `play_all` for the songs that `pick` (place in the setlist, id) names. With
/// `sound` on the real mixer. Without it nothing is heard: the synth is most
/// of a simulated frame's cost, and `a_silent_mixer_changes_no_verdict` shows
/// that shots are judged the same. Also returns a line per chart on how it went.
fn play(style: BotStyle, tag: &str, modifier: Modifier, sound: bool, pick: impl Fn(usize, &str) -> bool, check: Check) -> (Vec<String>, [Breakdown; 4], Vec<String>) {
    let mut d = Driver::new(open_profile());
    if !sound {
        d.silence();
    }
    let mut lines = Vec::new();
    // Per difficulty: charts, lowest accuracy, most misses (incl. mine hits)
    // and strays in one chart, broken holds.
    let mut spread = [(0usize, 10_000u32, 0u32, 0u32, 0usize); 4];
    let mut totals = [Breakdown::default(); 4];
    let mut bullseyes = [(0u32, 0u32); 4];
    d.idle(5);
    assert_eq!(d.screen(), Screen::Title);
    d.press(Act::Play);
    assert_eq!(d.screen(), Screen::SongSelect);
    for _ in Modifier::ALL {
        if d.app.fe.chosen_modifier() == modifier {
            break;
        }
        d.press(Act::Mods);
    }
    assert_eq!(d.app.fe.chosen_modifier(), modifier, "{tag}: modifier unreachable on {:?}", d.screen());

    let songs: Vec<(usize, &'static str)> =
        d.app.fe.songs.iter().enumerate().filter(|(_, s)| !s.tutorial).map(|(i, s)| (i, s.id)).collect();
    assert!(songs.len() >= 7, "setlist: {songs:?}");

    let mut failures = Vec::new();
    let mut charts = 0;
    let picked: Vec<_> = songs.iter().enumerate().filter(|(n, s)| pick(*n, s.1)).map(|(_, s)| *s).collect();
    assert!(!picked.is_empty(), "no such song (BOT_SONG?) in {songs:?}");
    for &(idx, id) in &picked {
        d.style = style.for_song(id);
        let mut guard = 0;
        while d.app.fe.selected_song() != idx {
            d.press(Act::NextSong);
            guard += 1;
            assert!(guard < 32, "could not select {id}");
        }
        for diff in Difficulty::ALL {
            d.press(Act::Diff(diff));
            d.press(Act::Start);
            d.strays.clear();
            d.breaks.clear();
            d.wide.clear();
            d.peak = (0, 0);
            let secs = d.app.fe.songs[idx].secs as usize;
            d.bot_step();
            let fastest = d.app.running().map(|(p, _, _)| fastest_hold(&p.judge));
            let mut chart = Breakdown::default();
            let mut misses: Vec<(u32, u8)> = Vec::new();
            let mut overdrives = 0;
            let total = &mut totals[diff as usize];
            // bot_until checks before each step, including just after the first above.
            let frames = 1 + d.bot_until(S * (secs + 60), |d| {
                if let Some((play, _, _)) = d.app.running() {
                    for o in play.outcomes() {
                        overdrives += usize::from(o.part == Part::Overdrive);
                        chart.record(o.part, o.judgement);
                        total.record(o.part, o.judgement);
                        if o.judgement == Judgement::Miss {
                            match o.part {
                                Part::Note => misses.extend(o.note_id.map(|id| (id, 0))),
                                Part::Pip(k) => misses.extend(o.note_id.map(|id| (id, k as u8))),
                                _ => {}
                            }
                        }
                    }
                }
                d.screen() == Screen::Results
            });
            misses.retain(|m| !d.wide.contains(m));
            let run = Run { breaks: d.breaks.len(), missed: chart, unfair: misses, overdrives };
            let line = match d.app.fe.result() {
                Some((r, _)) if d.screen() == Screen::Results => {
                    let seen = [chart.notes.missed + chart.pips.missed, chart.notes.total + chart.pips.total];
                    let scored = [r.counts[3], r.counts[..4].iter().sum::<u32>()];
                    assert_eq!(seen, scored, "{tag} {id} {diff:?}");
                    charts += 1;
                    let sp = &mut spread[diff as usize];
                    *sp = (sp.0 + 1, sp.1.min(r.acc_bp), sp.2.max(r.counts[3] + r.counts[4]), sp.3.max(r.counts[5]), sp.4 + d.breaks.len());
                    let centred = &mut bullseyes[diff as usize];
                    *centred = (centred.0 + r.bullseyes.0, centred.1 + r.bullseyes.1);
                    let line = format!(
                        "{tag} {id} {diff:?}: {frames} frames, counts {:?} (P/G/G/M/mine/stray), bullseyes {:?}, {overdrives} overdrives, {chart}, max combo {}, fc {}, acc {}, timing {:?}, {}, peak instances {:?}",
                        r.counts, r.bullseyes, r.max_combo, r.full_combo, r.acc_bp, r.timing_ms, fastest.unwrap_or_default(), d.peak
                    );
                    if r.difficulty != diff || !check(r, &run) {
                        failures.push(format!("{line} (played {:?}); unfair misses {:?}; strays {:?}; breaks {:?}", r.difficulty, run.unfair, d.strays, d.breaks));
                    }
                    line
                }
                _ => {
                    let l = format!("{tag} {id} {diff:?}: no results after {frames} frames (screen {:?})", d.screen());
                    failures.push(l.clone());
                    l
                }
            };
            println!("{line}");
            lines.push(line);
            // Past these the renderer drops effects, or a list reallocates on
            // the frame thread. Half the buffer is left for a worse player.
            if d.peak.0 > MAX_INSTANCES / 2 || d.peak.1 > 100 {
                failures.push(format!("{tag} {id} {diff:?}: {:?} (instances, fullest list in percent)", d.peak));
            }
            if d.screen() == Screen::Results {
                d.press(Act::ToSongSelect);
            }
            assert_eq!(d.screen(), Screen::SongSelect, "back to song select after {id} {diff:?}");
        }
    }
    println!("{tag}: {charts} charts played");
    for diff in Difficulty::ALL {
        let (n, acc, miss, stray, breaks) = spread[diff as usize];
        println!("{tag} {diff:?}: {n} charts, lowest acc {}.{:02} %, most misses {miss}, most strays {stray}, broken holds {breaks}, setlist {}, bullseyes {:?}", acc / 100, acc % 100, totals[diff as usize], bullseyes[diff as usize]);
    }
    (failures, totals, lines)
}

/// The fastest hold cursor on the strike shell (m/s) and how far behind it
/// a hand may trail, ms, before the ray leaves the tube.
fn fastest_hold(j: &pulsefire_core::judge::Judge) -> String {
    let rate = 48_000.0;
    let mut best = 0.0f32;
    for h in j.holds() {
        let n = 32;
        let secs = (h.end - h.start) as f32 / rate / n as f32;
        for k in 0..n {
            let a = j.hold_point(h, k as f32 / n as f32);
            let b = j.hold_point(h, (k + 1) as f32 / n as f32);
            best = best.max((b - a).len() / secs);
        }
    }
    if best == 0.0 {
        "no moving holds".into()
    } else {
        format!("fastest hold {best:.2} m/s (lag budget {:.0} ms)", j.tube_radius() / best * 1000.0)
    }
}

/// Same frames, verdicts, timing and drawn instances with and without sound,
/// for a player whose errors reach every grade.
#[test]
fn a_silent_mixer_changes_no_verdict() {
    let style = BotStyle { jitter_ms: 30.0, jitter_max_ms: 90.0, aim_deg: 1.5, ..BotStyle::human(0x51_1e) };
    let run = |sound| play(style, "sound check", Modifier::None, sound, |_, id| id == "parallax-engine", |_, _| true).2;
    let (sounding, silent) = std::thread::scope(|s| {
        let sounding = s.spawn(|| run(true));
        let silent = run(false);
        (sounding.join().unwrap(), silent)
    });
    assert_eq!(sounding.len(), 4);
    assert_eq!(sounding, silent);
}

/// On the real mixer. One player per thread, each with its share of the songs.
#[test]
fn perfect_bot_gets_a_perfect_run_on_every_chart() {
    const PLAYERS: usize = 4;
    let only = std::env::var("BOT_SONG").ok();
    let share = |k: usize| {
        let mine = |n: usize, id: &str| only.as_deref().map_or(n % PLAYERS == k, |o| o == id);
        play(BotStyle::default(), "perfect", Modifier::None, true, mine, |r, run| {
            // Every song is long enough to fill a charge and spend it.
            run.overdrives > 0 && r.counts[0] > 0 && r.counts[1..].iter().all(|&c| c == 0) && r.full_combo && r.acc_bp == 10_000 && r.bullseyes.0 == r.bullseyes.1
        })
    };
    let players = if only.is_some() { 1 } else { PLAYERS };
    let parts: Vec<_> = std::thread::scope(|s| {
        let parts: Vec<_> = (0..players).map(|k| { let share = &share; s.spawn(move || share(k)) }).collect();
        parts.into_iter().map(|p| p.join().unwrap()).collect()
    });
    let charts: usize = parts.iter().map(|p| p.2.len()).sum();
    let songs = pulsefire_game::catalogue::songs().iter().filter(|s| !s.tutorial).count();
    assert!(only.is_some() || charts == 4 * songs, "{charts} charts played of {songs} songs");
    let failures: Vec<String> = parts.into_iter().flat_map(|p| p.0).collect();
    assert!(failures.is_empty(), "imperfect runs:\n{}", failures.join("\n"));
}

/// A steady human (12 ms timing spread, 0.8 degree aim spread, 150 ms
/// hold onset reaction then 30 ms behind moving hold cursors, per-player aim
/// and timing bias) must never break a hold or hit a mine on any chart.
/// Easy: full combo. Normal: at most one wide note per setlist, no miss on a shot
/// aimed inside its target (`Run::unfair`), and >= 99.5 % of the setlist's
/// notes and pips hit. The player's own wide shots on burst pips (0.38 m at
/// 7 m) count towards the aggregate limit. Hard >= 97 % and Expert >= 90 %
/// per chart. Their pips (0.29 / 0.24 m) are aim-limited by design.
/// Hard and Expert: a quarter to 85 % of the hits are bullseyes, so aiming for
/// the middle is neither given nor out of reach.
/// Catches charts only a perfect player can clear: holds too fast to
/// track, twins or bursts too tight. Three players (seeds), parallel tests.
fn steady_human(seed: u64, modifier: Modifier) {
    let style = BotStyle::human(seed);
    let (by, bp, bt) = style.bias();
    let tag = format!("human {modifier:?} {seed:#x} (bias {by:+.2} / {bp:+.2} deg, {bt:+.1} ms)");
    let (mut failures, totals) = play_all(style, &tag, modifier, |r, run| {
        let [_, _, _, miss, mine, _] = r.counts;
        run.breaks == 0
            && mine == 0
            && (r.difficulty < Difficulty::Hard || (25..=85).contains(&(100 * r.bullseyes.0 / r.bullseyes.1.max(1))))
            && match r.difficulty {
                Difficulty::Easy => miss == 0 && r.full_combo,
                Difficulty::Normal => run.missed.notes.missed <= 1 && run.unfair.is_empty(),
                Difficulty::Hard => r.acc_bp >= 9_700,
                Difficulty::Expert => r.acc_bp >= 9_000,
            }
    });
    let Breakdown { notes, pips } = totals[Difficulty::Normal as usize];
    let (missed, total) = (notes.missed + pips.missed, notes.total + pips.total);
    if notes.missed > 1 {
        failures.push(format!("Normal setlist: {} wide notes (limit 1)", notes.missed));
    }
    if missed * 200 > total {
        failures.push(format!("Normal setlist: {missed} of {total} targets missed (limit 0.5 %)"));
    }
    assert!(failures.is_empty(), "charts a steady human cannot clear ({tag}):\n{}", failures.join("\n"));
}

#[test]
fn steady_human_bot_full_combos_easy_and_keeps_holds() {
    steady_human(0x5eed, Modifier::None);
}

#[test]
fn steady_human_bot_seed_2() {
    steady_human(0xb0b, Modifier::None);
}

#[test]
fn steady_human_bot_seed_3() {
    steady_human(0xca7, Modifier::None);
}

/// 1 HAND: the thinned charts hold up for the same two players, under the
/// same limits (every target reachable in time, nothing overlapping).
#[test]
fn one_hand_perfect_bot_gets_a_perfect_run_on_every_chart() {
    let (failures, _) = play_all(BotStyle::default(), "perfect 1 HAND", Modifier::OneHand, |r, _| {
        r.modifier == Modifier::OneHand && r.counts[0] > 0 && r.counts[1..].iter().all(|&c| c == 0) && r.full_combo && r.acc_bp == 10_000
    });
    assert!(failures.is_empty(), "imperfect runs:\n{}", failures.join("\n"));
}

#[test]
fn one_hand_steady_human_clears_every_chart() {
    steady_human(0xb0b, Modifier::OneHand);
}

/// Section practice wraps (GAME_DESIGN §10) replace the run's `Play` on the
/// XR thread (`App::frame`). For every song's densest Expert section, loop
/// it with the perfect bot and compare the wrap frames' `App::frame` time
/// with the steady frames of the same run; also time `Play::with_arena` +
/// drop alone for the section and the whole chart. Runner times, not Quest:
/// the log is for comparison; the gate is a wrap no slower than the
/// steady p99 plus 1 ms (a 120 Hz frame is 8.33 ms).
#[test]
fn section_wraps_cost_no_more_than_a_steady_frame() {
    use pulsefire::game::Play;
    use pulsefire::harness::STEP;
    use pulsefire::songbank::Prepared;
    use pulsefire_core::judge::{Arena, Form, TargetState};
    use pulsefire_game::practice;
    const RATE: u32 = 48_000;
    let mut p = open_profile();
    let mut d0 = Driver::new(Profile::default());
    d0.idle(2);
    let songs: Vec<(usize, &'static str)> = d0.app.fe.songs.iter().enumerate().filter(|(_, s)| !s.tutorial).map(|(i, s)| (i, s.id)).collect();
    drop(d0);
    for &(_, id) in &songs {
        p.records.push((
            id.to_string(),
            Record { difficulty: Difficulty::Hard, chart_hash: 0, score: 1, acc_bp: 9_000, grade: Grade::A, full_combo: false, no_fail: false, plays: 1, stars: 0, assist: false },
        ));
    }
    let mut d = Driver::new(p);
    d.idle(5);
    d.press(Act::Play);
    assert_eq!(d.screen(), Screen::SongSelect);
    let mut failures = Vec::new();
    let mut retried = false;
    let mut recovered = [false; 4];
    for &(idx, id) in &songs {
        let spec = pulsefire_audio::song::find(id).expect("catalogue song");
        let prep = Prepared::build(spec, RATE);
        let full = prep.chart(Difficulty::Expert);
        let secs = d.app.fe.sections(idx);
        let (si, sec) = secs
            .iter()
            .enumerate()
            .max_by_key(|(_, s)| practice::section_chart(full, s).notes.len())
            .map(|(i, s)| (i, s.clone()))
            .expect("sections");
        let chart = practice::section_chart(full, &sec);
        // Play construction + drop alone (best of 20: allocation and hashing, no cache noise).
        let build = |c: &pulsefire_core::chart::Chart| {
            (0..20)
                .map(|_| {
                    let t0 = std::time::Instant::now();
                    drop(std::hint::black_box(Play::with_arena(c, RATE, Arena::default())));
                    t0.elapsed().as_nanos() as u64
                })
                .min()
                .unwrap()
        };
        let (b_sec, b_full) = (build(&chart), build(full));

        let mut guard = 0;
        while d.app.fe.selected_song() != idx {
            d.press(Act::NextSong);
            guard += 1;
            assert!(guard < 32, "could not select {id}");
        }
        // Shift inputs relative to both loop boundaries. Keep a zero-offset control.
        let delay = [250, -150, 0][idx % 3];
        d.app.fe.profile.settings.set(pulsefire_game::Key::InputOffset, delay);
        d.app.fe.profile.settings.set(pulsefire_game::Key::VisualOffset, -delay);
        d.press(Act::Diff(Difficulty::Expert));
        for _ in 0..=si {
            d.press(Act::Section);
        }
        d.press(Act::Start);
        // Practise the same moves on the same beats as the full song.
        let arena = d.app.running().unwrap().0.judge.arena;
        let song = pulsefire_core::judge::Judge::new(full, RATE, arena);
        let span = full.tempo.tick_to_frame(sec.start_tick(), RATE)..full.tempo.tick_to_frame(sec.end_tick(), RATE);
        let expected: Vec<_> = song.obstacles().list().iter().copied().filter(|o| span.contains(&o.frame)).collect();
        let check = |d: &Driver| {
            let play = d.app.running().unwrap().0;
            assert_eq!(play.judge.obstacles().list(), expected, "{id} {}", sec.label);
            assert!(play.score.no_fail && play.score.score == 0);
            assert_eq!((play.score.obstacles_hit, play.score.obstacles_passed), (0, 0));
            assert_eq!(play.judge.obstacles().current(), expected.first());
        };
        check(&d);
        let best = |d: &Driver| d.app.fe.profile.practice_best(id, Difficulty::Expert, sec.start_bar, sec.bars);
        // Once per catalogue, stand still through a hit and retry from
        // pause. A partial attempt must not become a practice best.
        if !retried && !expected.is_empty() {
            d.dodges = false;
            d.bot_until(S * 90, |d| d.app.running().unwrap().0.score.obstacles_hit > 0);
            assert_eq!(d.app.running().unwrap().0.score.obstacles_hit, 1);
            d.app.pause(&mut d.host);
            d.dodges = true;
            d.press(Act::Resume);
            check(&d);
            assert_eq!(best(&d), None);
            retried = true;
        }
        // Drop timestamps across a shot and its release on the first pass.
        // Leave the second pass uninterrupted for comparison.
        let judge = &d.app.running().unwrap().0.judge;
        let mut planned = recovered;
        let mut gaps = std::collections::VecDeque::new();
        for (i, t) in judge.targets().iter().enumerate() {
            let kind = match t.form {
                Form::Armour { left: 0 } => 0,
                Form::Splitter => 1,
                Form::Shard { first: false } => 2,
                Form::Guard { .. } => 3,
                _ => continue,
            };
            if !planned[kind] {
                gaps.push_back((i, t.frame, kind));
                planned[kind] = true;
            }
        }
        let mut started = false;
        let (mut steady, mut wraps) = (Vec::new(), Vec::new());
        let mut last = d.app.running().map(|r| r.2).unwrap_or(0);
        // Until two wraps (at most two minutes).
        for _ in 0..S * 120 {
            // The wrap replaces Play, so sample the outgoing pass first.
            let sc = &d.app.running().unwrap().0.score;
            let passed = sc.obstacles_passed;
            let clean = sc.perfect_run() && sc.stray == 0 && sc.ticks_dropped == 0;
            if !started && gaps.front().is_some_and(|&(_, frame, _)| last < frame && frame <= last + STEP) {
                started = true;
                d.missing_anchors = 8;
            }
            let missing = d.missing_anchors > 0;
            d.bot_step();
            let Some((play, _, now)) = d.app.running() else { break };
            if missing {
                assert_eq!(now, last, "{id}: judged without a clock");
            } else if started {
                let (i, frame, kind) = gaps.pop_front().unwrap();
                let target = &play.judge.targets()[i];
                assert!(play.outcomes().iter().any(|o| o.note_id == Some(target.id) && o.frame == frame && o.error == 0), "{id} {target:?}");
                assert_eq!(play.judge.state(i), TargetState::Done(Judgement::Perfect), "{id} {target:?}");
                recovered[kind] = true;
                started = false;
            }
            if now < last - i64::from(RATE) {
                wraps.push(d.frame_ns);
                assert_eq!(passed as usize, expected.len(), "{id} pass {}", wraps.len());
                assert!(clean, "{id} pass {}", wraps.len());
                assert_eq!(best(&d), Some((10_000, true)), "{id}");
                check(&d);
            } else {
                steady.push(d.frame_ns);
            }
            last = now;
            if wraps.len() >= 2 {
                break;
            }
        }
        steady.sort_unstable();
        let pct = |q: f64| steady[((steady.len() - 1) as f64 * q) as usize];
        let (p50, p99, max) = (pct(0.5), pct(0.99), *steady.last().unwrap());
        let line = format!(
            "{id} Expert {} ({} notes): frame p50 {:.3} p99 {:.3} max {:.3} ms; wraps {:?} ms; Play build+drop section {:.3} ms, whole chart ({} notes) {:.3} ms",
            sec.label,
            chart.notes.len(),
            p50 as f64 / 1e6,
            p99 as f64 / 1e6,
            max as f64 / 1e6,
            wraps.iter().map(|w| (*w as f64 / 1e4).round() / 100.0).collect::<Vec<_>>(),
            b_sec as f64 / 1e6,
            full.notes.len(),
            b_full as f64 / 1e6
        );
        println!("{line}");
        if wraps.len() < 2 {
            failures.push(format!("{line}: saw {} wraps", wraps.len()));
        } else if wraps.iter().filter(|&&w| w > p99 + 1_000_000).count() > 1 {
            // One slow wrap can be scheduler noise; both slow is the wrap.
            failures.push(format!("{line}: wraps cost more than a steady p99 frame + 1 ms"));
        }
        d.app.pause(&mut d.host);
        d.press(Act::QuitSong);
        assert_eq!(d.screen(), Screen::SongSelect, "back to song select after {id}");
        // Back to the whole song for the next one.
        for _ in &secs {
            if d.app.fe.selected_section().is_none() {
                break;
            }
            d.press(Act::Section);
        }
        assert!(d.app.fe.selected_section().is_none(), "{id}: stuck in practice after cycling all sections");
    }
    assert_eq!(recovered, [true; 4], "missing clock recovery for armour, splitter, shard or guard");
    assert!(retried, "no obstacle to retry");
    assert!(failures.is_empty(), "section wraps:\n{}", failures.join("\n"));
}

/// Log-only (never fails): a slow reactor (200 ms hold onset, 60 ms behind
/// moving hold cursors, 1.2 degree aim spread, 18 ms timing spread) to show
/// how much margin `HOLD_ONSET_MS` (200) and the pip sizes leave below the
/// steady human. Read the summary lines (`slow ...: broken holds N`, most
/// misses per difficulty) in the CI log; the gated players are above.
#[test]
fn slow_reactor_log_only() {
    let style = BotStyle { jitter_ms: 18.0, jitter_max_ms: 45.0, aim_deg: 1.2, hold_lag_ms: 60.0, hold_onset_ms: 200.0, ..BotStyle::human(0x51_0e) };
    let (failures, _) = play_all(style, "slow", Modifier::None, |r, run| run.breaks == 0 && r.counts[4] == 0);
    println!("slow: {} charts with a broken hold or mine hit (log only)", failures.len());
    for f in &failures {
        println!("slow fail: {f}");
    }
}

/// Log-only: the steady human's aim and timing with a later hold onset
/// (250 and 300 ms against the judge's 200 ms `HOLD_ONSET_MS`): how many
/// holds break once the reaction outlasts the onset window plus
/// `TUBE_GRACE_MS`. Tells whether 200 ms has slack or sits at the edge.
fn hold_onset_sweep(onset: f32) {
    let style = BotStyle { hold_onset_ms: onset, ..BotStyle::human(0x5eed) };
    let tag = format!("onset {onset:.0}ms");
    let (failures, _) = play_all(style, &tag, Modifier::None, |_, run| run.breaks == 0);
    println!("{tag}: {} charts with a broken hold (log only)", failures.len());
}

// Independent tests let the sweeps runner play all three setlists in parallel.
#[test]
fn hold_onset_sweep_log_only_250ms() {
    hold_onset_sweep(250.0);
}

#[test]
fn hold_onset_sweep_log_only_300ms() {
    hold_onset_sweep(300.0);
}

//! Obstacles with health on (GAME_DESIGN §2, Obstacles; §7, health): bots
//! that lean and duck out of the way of walls, beams and slugs. OBSTACLES
//! LOW is the default setting (`game/src/profile.rs`), yet every other bot
//! run plays with obstacles off, and the game's obstacle tests play the
//! autoplayer's perfect shots beside made-up head paths with No-Fail on.
//! Here whole songs are played to be cleared, by players who sometimes
//! forget to move.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand};
use pulsefire_core::judge::{Arena, Judge, Judgement, Outcome, Part};
use pulsefire_core::obstacle::{Kind, Level};
use pulsefire_core::replay::Replay;
use pulsefire_core::score::{max_score_for, Grade, HEALTH_MAX};
use pulsefire_sim::{lean, play_run, Bot, Playthrough, RunRules};

const RATE: u32 = 48_000;

/// Every song's charts as the game plays them, with the song's id.
fn every_chart() -> impl Iterator<Item = (&'static str, Chart)> {
    CATALOGUE.iter().filter(|s| !s.tutorial).flat_map(|spec| {
        let song = Song::generate(*spec);
        Difficulty::ALL.map(move |d| (spec.id, pulsefire_game::authored::chart(&song, d).chart))
    })
}

/// The arena as the app sets it up (`arena_of`): the lean towards the
/// dominant hand is always passed, and the judge uses it on Easy.
fn arena(level: Level, seated: bool) -> Arena {
    Arena { obstacles: level, seated, lean: Some(Hand::Right), ..Arena::default() }
}

fn run(chart: &Chart, bot: Bot, arena: Arena) -> Playthrough {
    play_run(chart, bot, RATE, 90, 6, arena, RunRules::FAIL_ON)
}

fn dodges(p: &Playthrough) -> Vec<Judgement> {
    p.outcomes.iter().filter(|o| o.part == Part::Obstacle).map(|o| o.judgement).collect()
}

fn notes(p: &Playthrough) -> Vec<&Outcome> {
    p.outcomes.iter().filter(|o| o.part != Part::Obstacle).collect()
}

/// Shots that brought down a slug, by frame and hand.
fn slug_shots(p: &Playthrough) -> Vec<(i64, Option<Hand>)> {
    p.outcomes.iter().filter(|o| o.part == Part::Obstacle && o.hand.is_some()).map(|o| (o.frame, o.hand)).collect()
}

/// `off`'s notes without the strays that brought down a slug in `on`:
/// a shot wide of every target may meet a slug in the air instead.
fn notes_beside<'a>(off: &'a Playthrough, on: &Playthrough) -> Vec<&'a Outcome> {
    let shots = slug_shots(on);
    notes(off).into_iter().filter(|o| !(o.judgement == Judgement::Stray && shots.contains(&(o.frame, o.hand)))).collect()
}

/// Frame of the outcome that emptied the bar, if one did.
fn failed_frame(p: &Playthrough) -> Option<i64> {
    p.failed_at.map(|i| p.outcomes[i].frame)
}

#[test]
fn the_lean_is_out_in_the_window_and_back_after() {
    assert_eq!((lean(1.2), lean(0.25), lean(0.0), lean(-0.1), lean(-0.5)), (0.0, 1.0, 1.0, 1.0, 0.0));
}

/// Two ways to meet each chart, to keep CI time down: LOW standing (the
/// default), and FULL standing on Hard and Expert (beams and the most
/// slugs) or FULL seated on Easy and Normal (walls in place of beams).
fn ways(d: Difficulty) -> [(Level, bool); 2] {
    [(Level::Low, false), (Level::Full, matches!(d, Difficulty::Easy | Difficulty::Normal))]
}

/// A perfect player moves out of the way of everything: every wall, beam
/// and slug passed, the chart's full score with obstacles counted, S+ and
/// a full bar, on every chart. The run replays from its bytes to the same
/// result, so the head samples are kept. The same shots with a head that
/// never moves hit every obstacle: each breaks the combo and costs what a
/// mine does, and nothing else changes. Even so every chart is cleared at
/// LOW, where obstacles are far apart.
#[test]
fn a_perfect_dodger_passes_every_obstacle_and_one_who_stands_still_hits_each() {
    let still = Bot { dodge_miss: 1.0, ..Bot::PERFECT };
    let (mut walls, mut beams, mut slugs) = (0, 0, 0);
    let mut failed: Vec<String> = Vec::new();
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        for (level, seated) in ways(d) {
            let tag = format!("{id} {d:?} {level:?} seated {seated}");
            let a = arena(level, seated);
            let judge = Judge::new(&chart, RATE, a);
            let list = judge.obstacles().list();
            assert!(!list.is_empty(), "{tag}: no obstacles");
            for o in list {
                match o.kind {
                    Kind::Beam => beams += 1,
                    Kind::Slug { .. } => slugs += 1,
                    _ => walls += 1,
                }
            }
            let p = run(&chart, Bot::PERFECT, a);
            let s = &p.score;
            assert_eq!(dodges(&p), vec![Judgement::MinePassed; list.len()], "{tag}");
            assert_eq!((s.obstacles_passed as usize, s.obstacles_hit), (list.len(), 0), "{tag}");
            assert!(p.failed_at.is_none() && s.perfect_run(), "{tag}: {s:?}");
            assert_eq!(s.score, max_score_for(&judge, d), "{tag}");
            assert_eq!((s.grade(), s.health), (Grade::SPlus, HEALTH_MAX), "{tag}");
            if d == Difficulty::Hard {
                let back = Replay::from_bytes(&p.replay.to_bytes()).expect("replay decodes");
                let (r, out) = back.play_back(&chart).expect("replay plays back");
                assert_eq!((r.score, r.obstacles_passed, out.len()), (s.score, s.obstacles_passed, p.outcomes.len()), "{tag}: replay");
            }

            let q = run(&chart, still, a);
            let hit = dodges(&q);
            assert_eq!(hit, vec![Judgement::MineHit; list.len()], "{tag}: standing still");
            assert_eq!(notes(&q), notes(&p), "{tag}: standing still changed a shot");
            assert!(!q.score.full_combo() && q.score.max_combo < s.max_combo, "{tag}");
            match q.failed_at {
                Some(_) => failed.push(tag),
                None => {
                    assert_eq!(q.score.obstacles_hit as usize, list.len(), "{tag}");
                    assert!(q.score.score < s.score - u64::from(s.obstacles_passed) * 100, "{tag}: a hit costs the multiplier");
                }
            }
        }
    }
    println!("met {walls} walls, {beams} beams, {slugs} slugs; standing still fails {} runs: {failed:?}", failed.len());
    assert!(walls > 0 && beams > 0 && slugs > 0);
    assert!(failed.iter().all(|t| !t.contains(" Low ")), "{failed:?}");
}

/// Imperfect players on Hard and Expert, where health is tight, with
/// health on, at each of `levels`. Obstacles draw their own noise, so
/// every shot is judged as with obstacles off, but for one thing: a shot
/// wide of every target can bring down a slug instead of counting as a
/// stray. A passed obstacle gives no health and a hit takes some, so a
/// run with obstacles never lasts longer than the same run without
/// (unless a stray was saved so). Returns the share of obstacles passed
/// and how many strays a slug took; prints the songs cleared with
/// obstacles off and at each level.
fn never_help(name: &str, bot: Bot, levels: &[Level]) -> (f64, usize) {
    let mut table = String::new();
    let (mut passed, mut met, mut strays_taken, mut lost_clears) = (0usize, 0usize, 0, 0);
    for d in [Difficulty::Hard, Difficulty::Expert] {
        let mut cleared = vec![0; levels.len() + 1];
        for (id, chart) in every_chart().filter(|(_, c)| c.difficulty == d) {
            let off = run(&chart, bot, arena(Level::Off, false));
            cleared[0] += usize::from(off.failed_at.is_none());
            for (k, &level) in levels.iter().enumerate() {
                let tag = format!("{name} {id} {d:?} {level:?}");
                let p = run(&chart, bot, arena(level, false));
                assert_eq!(notes(&p), notes_beside(&off, &p), "{tag}: obstacles changed a shot");
                let saved = notes(&off).len() - notes(&p).len();
                strays_taken += saved;
                // A stray costs a little health on Hard and Expert; a
                // slug it brings down costs none.
                if let Some(f) = failed_frame(&off).filter(|_| saved == 0) {
                    assert!(failed_frame(&p).is_some_and(|g| g <= f), "{tag}: lasted longer with obstacles");
                }
                cleared[k + 1] += usize::from(p.failed_at.is_none());
                lost_clears += usize::from(p.failed_at.is_some() && off.failed_at.is_none());
                // Judged whole, as No-Fail would: the judge does not see the score.
                let all = dodges(&p);
                passed += all.iter().filter(|&&j| j == Judgement::MinePassed).count();
                met += all.len();
            }
        }
        table += &format!("  {d:?}: cleared off {cleared:?} at {levels:?}\n");
    }
    let share = passed as f64 / met as f64;
    println!("{name}: passed {passed} of {met} obstacles ({:.0}%), {strays_taken} strays brought down a slug, {lost_clears} clears lost\n{table}", share * 100.0);
    (share, strays_taken)
}

/// Passing obstacles is the rule for a good player, not luck: nearly all,
/// at LOW (the default) and FULL.
#[test]
fn obstacles_never_help_and_a_good_player_passes_nearly_all() {
    let (share, _) = never_help("good", Bot::GOOD, &[Level::Low, Level::Full]);
    assert!(share >= 0.9, "good: passed only {:.0}%", share * 100.0);
}

/// A novice passes most, and its wild shots sometimes bring a slug down.
#[test]
fn obstacles_never_help_a_novice_whose_wild_shots_meet_slugs() {
    let (share, strays) = never_help("novice", Bot::NOVICE, &[Level::Low]);
    assert!(share >= 0.6, "novice: passed only {:.0}%", share * 100.0);
    assert!(strays > 0, "no stray met a slug: the exception above is untested");
}

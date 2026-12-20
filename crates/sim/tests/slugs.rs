//! Slugs shot down on purpose (GAME_DESIGN §2, Volleys): "shoot it at any
//! moment of the flight, with either hand, or move the head". Until now
//! the bots only leaned out of a slug's way, and a slug came down only
//! when a stray shot happened to meet it. Here the bots aim at them in a
//! quiet moment of the flight, as the charter promises one, and still
//! lean in case the shot goes wide.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand};
use pulsefire_core::judge::{Arena, Judge, Judgement, Outcome, Part};
use pulsefire_core::obstacle::Level;
use pulsefire_core::replay::Replay;
use pulsefire_core::score::{max_score_for, Grade};
use pulsefire_sim::{play_run, Bot, Playthrough, RunRules};

const RATE: u32 = 48_000;

/// Every song's charts that have slugs, as the game plays them.
fn charts_with_slugs() -> impl Iterator<Item = (&'static str, Chart)> {
    CATALOGUE.iter().filter(|s| !s.tutorial).flat_map(|spec| {
        let song = Song::generate(*spec);
        [Difficulty::Normal, Difficulty::Hard, Difficulty::Expert].map(move |d| (spec.id, pulsefire_game::authored::chart(&song, d).chart))
    })
}

/// FULL, where slugs are most, standing or seated, leaning towards the
/// right hand as the app's `arena_of` does.
fn arena(seated: bool) -> Arena {
    Arena { obstacles: Level::Full, seated, lean: Some(Hand::Right), ..Arena::default() }
}

fn run(chart: &Chart, bot: Bot, arena: Arena, rules: RunRules) -> Playthrough {
    play_run(chart, bot, RATE, 90, 6, arena, rules)
}

/// Each obstacle's outcome by its beat, and the hand that shot it down.
fn obstacles(p: &Playthrough) -> Vec<(i64, Judgement, Option<Hand>)> {
    p.outcomes.iter().filter(|o| o.part == Part::Obstacle).map(|o| (o.target_frame, o.judgement, o.hand)).collect()
}

fn notes(p: &Playthrough) -> Vec<&Outcome> {
    p.outcomes.iter().filter(|o| o.part != Part::Obstacle).collect()
}

/// A perfect player who shoots every slug and never moves: each slug is
/// brought down by a shot, with no stray, and each wall and beam hits it.
/// Every note is judged as when it dodges. One who shoots and also leans
/// passes everything and keeps S+, but may score a little under the
/// chart's maximum (see below). Its run replays to the same result.
#[test]
fn a_perfect_shot_brings_down_every_slug_and_scores_as_a_dodge() {
    let shooter = Bot { slug_shoot: 1.0, ..Bot::PERFECT };
    let still_shooter = Bot { dodge_miss: 1.0, ..shooter };
    let (mut slugs, mut by_hand, mut worth_less, mut lost) = (0, [0; 2], 0, 0);
    for (id, chart) in charts_with_slugs() {
        let d = chart.difficulty;
        let seated = d == Difficulty::Normal;
        let tag = format!("{id} {d:?} seated {seated}");
        let a = arena(seated);
        let judge = Judge::new(&chart, RATE, a);
        let list = judge.obstacles().list();
        let dodger = run(&chart, Bot::PERFECT, a, RunRules::NO_FAIL);

        let p = run(&chart, shooter, a, RunRules::NO_FAIL);
        assert_eq!(notes(&p), notes(&dodger), "{tag}: a shot at a slug changed a note");
        // Points are 100 times the multiplier when the outcome comes in,
        // and a shot comes in before the slug's beat: while the combo is
        // still climbing a tier, the shot is worth less than the dodge.
        let max = max_score_for(&judge, d);
        assert_eq!(p.score.obstacles_passed as usize, list.len(), "{tag}");
        assert!(p.score.score <= max && max - p.score.score <= 100 * 8 * list.len() as u64, "{tag}: {} of {max}", p.score.score);
        assert_eq!(p.score.grade(), Grade::SPlus, "{tag}");
        (worth_less, lost) = (worth_less + usize::from(p.score.score < max), lost + max - p.score.score);
        let out = obstacles(&p);
        for (o, &(frame, j, hand)) in list.iter().zip(&out) {
            assert_eq!((frame, j, hand.is_some()), (o.frame, Judgement::MinePassed, o.is_slug()), "{tag}: shot down only slugs, and all of them");
        }
        if d == Difficulty::Hard {
            let back = Replay::from_bytes(&p.replay.to_bytes()).expect("replay decodes");
            let (r, again) = back.play_back(&chart).expect("replay plays back");
            assert_eq!((r.score, r.obstacles_passed, again.len()), (p.score.score, p.score.obstacles_passed, p.outcomes.len()), "{tag}: replay");
        }

        let q = run(&chart, still_shooter, a, RunRules::NO_FAIL);
        assert_eq!(notes(&q), notes(&dodger), "{tag}: standing still changed a note");
        for (o, &(_, j, hand)) in list.iter().zip(&obstacles(&q)) {
            let want = if o.is_slug() { Judgement::MinePassed } else { Judgement::MineHit };
            assert_eq!((j, hand.is_some()), (want, o.is_slug()), "{tag}: standing still");
            if let Some(h) = hand {
                by_hand[h as usize] += 1;
            }
        }
        slugs += list.iter().filter(|o| o.is_slug()).count();
    }
    println!("perfect: shot down {slugs} slugs, {} left hand and {} right; shooting scored {lost} under the maximum in {worth_less} charts", by_hand[Hand::Left as usize], by_hand[Hand::Right as usize]);
    assert!(slugs > 0, "no chart has slugs");
    assert!(by_hand.iter().all(|&n| n > 0), "both hands should shoot a slug when the other is holding: {by_hand:?}");
}

/// Imperfect players, health on, at FULL standing on Hard and Expert:
/// with the same shots at the notes, shooting at slugs only adds what it
/// should. Each slug the dodger passed stays passed, a slug it was hit by
/// may now come down, walls and beams are met the same, and every note is
/// judged the same. The only new notes are strays: shots at a slug that
/// went wide, or a wild shot that used to bring the slug down. Returns the share of slugs brought down by a shot, the
/// strays and the songs cleared without and with shooting.
fn shooting_only_adds(name: &str, bot: Bot) -> (f64, usize, usize, usize) {
    let shooter = Bot { slug_shoot: 1.0, ..bot };
    let (mut slugs, mut shot, mut wide, mut cleared, mut cleared_shooting) = (0, 0, 0, 0, 0);
    for (id, chart) in charts_with_slugs().filter(|(_, c)| c.difficulty >= Difficulty::Hard) {
        let tag = format!("{name} {id} {:?}", chart.difficulty);
        let a = arena(false);
        let off = run(&chart, bot, a, RunRules::FAIL_ON);
        let p = run(&chart, shooter, a, RunRules::FAIL_ON);
        let (before, after) = (obstacles(&off), obstacles(&p));
        assert_eq!(before.len(), after.len(), "{tag}");
        for (&(frame, was, was_hand), &(at, now, hand)) in before.iter().zip(&after) {
            assert_eq!(frame, at, "{tag}");
            let slug = Judge::new(&chart, RATE, a).obstacles().list().iter().any(|o| o.frame == frame && o.is_slug());
            if !slug {
                assert_eq!((was, was_hand), (now, hand), "{tag}: a wall or beam at {frame} changed");
                continue;
            }
            // A slug a stray brought down may now fall to the aimed shot
            // first, with the other hand, and the stray stays a stray.
            slugs += 1;
            shot += usize::from(hand.is_some());
            assert!(was == now || now == Judgement::MinePassed, "{tag}: shooting at a slug at {frame} made it hit");
            assert!(was_hand.is_none() || hand.is_some(), "{tag}: a slug at {frame} no longer shot down");
        }
        let mut extra: Vec<&Outcome> = notes(&p);
        for o in notes(&off) {
            let k = extra.iter().position(|x| *x == o).unwrap_or_else(|| panic!("{tag}: a note changed: {o:?}"));
            extra.remove(k);
        }
        assert!(extra.iter().all(|o| o.judgement == Judgement::Stray), "{tag}: {extra:?}");
        wide += extra.len();
        cleared += usize::from(off.failed_at.is_none());
        cleared_shooting += usize::from(p.failed_at.is_none());
    }
    let share = shot as f64 / slugs.max(1) as f64;
    println!("{name}: shot down {shot} of {slugs} slugs ({:.0}%), {wide} went wide; cleared {cleared} runs dodging, {cleared_shooting} also shooting", share * 100.0);
    (share, wide, cleared, cleared_shooting)
}

/// A good player's shots nearly always find a slug, as its aim error is a
/// quarter of the slug's radius.
#[test]
fn a_good_player_brings_down_nearly_every_slug_it_shoots_at() {
    let (share, _, _, _) = shooting_only_adds("good", Bot::GOOD);
    assert!(share >= 0.9, "good: shot down only {:.0}%", share * 100.0);
}

/// A novice misses some, and each miss is a stray; it still brings most
/// down.
#[test]
fn a_novices_shots_at_slugs_sometimes_go_wide() {
    let (share, wide, _, _) = shooting_only_adds("novice", Bot::NOVICE);
    assert!(share >= 0.5, "novice: shot down only {:.0}%", share * 100.0);
    assert!(wide > 0, "no novice shot at a slug went wide: the stray case is untested");
}

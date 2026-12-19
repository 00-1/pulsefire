//! Left-handed players and MIRROR (GAME_DESIGN §7): bots play every chart of
//! the setlist as 1 HAND for the left hand and as MIRROR, which the app's
//! bot gate (right hand, unmirrored) never reaches.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::{Chart, Difficulty, Hand, NoteKind};
use pulsefire_core::judge::{Arena, Judge};
use pulsefire_core::score::{max_score_for, Grade};
use pulsefire_sim::{bot_inputs, play_in, Bot};

const RATE: u32 = 48_000;

fn every_chart() -> impl Iterator<Item = (&'static str, Chart)> {
    CATALOGUE.iter().flat_map(|spec| {
        let song = Song::generate(*spec);
        Difficulty::ALL.map(move |d| (spec.id, song.chart(d)))
    })
}

/// A left-hander's 1 HAND chart is the right-hander's in a mirror, note for
/// note: the same targets kept, the same reaches, the same shapes. Neither
/// hand gets an easier or a fuller chart.
#[test]
fn left_hand_one_hand_is_the_right_hand_chart_mirrored() {
    for (id, chart) in every_chart() {
        let left = chart.one_handed(Hand::Left);
        let right = chart.mirrored().one_handed(Hand::Right);
        assert_eq!(left.mirrored().notes, right.notes, "{id} {:?}", chart.difficulty);
        assert!(left.notes.iter().all(|n| matches!(n.kind, NoteKind::Left | NoteKind::Mine)), "{id} {:?}", chart.difficulty);
    }
}

/// The perfect bot clears every left-hand 1 HAND chart with only its left
/// hand, standing and seated (with the Easy lean toward that hand), and
/// every MIRROR chart, at full score.
#[test]
fn perfect_bot_clears_left_hand_and_mirror_on_every_chart() {
    let arenas = [Arena::default(), Arena { seated: true, lean: Some(Hand::Left), ..Arena::default() }];
    for (id, chart) in every_chart() {
        let d = chart.difficulty;
        for (tag, played, arena) in [("1 HAND left", chart.one_handed(Hand::Left), arenas[0]), ("1 HAND left seated", chart.one_handed(Hand::Left), arenas[1]), ("MIRROR", chart.mirrored(), arenas[0])] {
            let judge = Judge::new(&played, RATE, arena);
            if tag.starts_with("1 HAND") {
                let inputs = bot_inputs(&judge, Bot::PERFECT);
                assert!(!inputs.is_empty() && inputs.iter().all(|i| i.hand == Hand::Left), "{tag} {id} {d:?}: a shot from the right hand");
            }
            let p = play_in(&played, Bot::PERFECT, RATE, 90, 0, arena);
            let s = &p.score;
            assert!(s.perfect_run(), "{tag} {id} {d:?}: {s:?}");
            assert_eq!((s.stray, s.mine_hit, s.ticks_dropped, s.holds_broken), (0, 0, 0, 0), "{tag} {id} {d:?}");
            assert_eq!(s.score, max_score_for(&judge, d), "{tag} {id} {d:?}");
            assert_eq!(s.grade(), Grade::SPlus, "{tag} {id} {d:?}");
        }
    }
}

/// An ordinary player does as well left-handed as right-handed, and as well
/// mirrored as not: over the setlist, per difficulty, accuracy within half
/// a point and misses within a tenth of each other. The bot's own aim noise
/// is not mirrored, so this is not exact: a wide shot at a burst's head, for
/// one, also changes how many of its pips are judged.
#[test]
fn a_good_player_scores_alike_with_either_hand_and_mirrored() {
    let mut sums = [[(0.0f64, 0u32, 0u32); 4]; 4];
    for (_, chart) in every_chart() {
        let d = chart.difficulty as usize;
        for (k, played) in [chart.one_handed(Hand::Right), chart.one_handed(Hand::Left), chart.clone(), chart.mirrored()].into_iter().enumerate() {
            let s = play_in(&played, Bot::GOOD, RATE, 90, 6, Arena::default()).score;
            let (acc, n) = s.accuracy_parts();
            let e = &mut sums[k][d];
            *e = (e.0 + acc, e.1 + n, e.2 + s.miss);
        }
    }
    for d in Difficulty::ALL {
        let row = |k: usize| {
            let (w, n, miss) = sums[k][d as usize];
            (100.0 * w / f64::from(n.max(1)), miss, n)
        };
        let [rh, lh, plain, mirror] = [0, 1, 2, 3].map(row);
        println!("{d:?}: 1 HAND right {rh:.2?}, left {lh:.2?}; plain {plain:.2?}, MIRROR {mirror:.2?}");
        for (tag, a, b) in [("1 HAND left vs right", lh, rh), ("MIRROR vs plain", mirror, plain)] {
            assert!((a.0 - b.0).abs() <= 0.5, "{tag} {d:?}: accuracy {a:?} vs {b:?}");
            let slack = 3 + b.1 / 10;
            assert!(a.1.abs_diff(b.1) <= slack, "{tag} {d:?}: misses {a:?} vs {b:?}");
        }
    }
}

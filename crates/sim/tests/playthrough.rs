use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::chart::Difficulty;
use pulsefire_core::judge::{Arena, Judge, Judgement, Part};
use pulsefire_core::replay::Replay;
use pulsefire_core::score::max_score_for;
use pulsefire_core::score::Grade;
use pulsefire_sim::{play, Bot};

#[test]
fn perfect_bot_gets_s_plus_everywhere() {
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        for d in Difficulty::ALL {
            let chart = song.chart(d);
            let p = play(&chart, Bot::PERFECT, 48_000, 90, 0);
            let judge = Judge::new(&chart, 48_000, Arena::default());
            let perfect = judge.perfect_outcomes();
            let real = perfect.iter().filter(|o| !matches!(o.part, Part::Tick(_))).count() as u32;
            assert_eq!(p.score.perfect, real, "{} {:?}: {:?}", spec.id, d, p.score);
            assert_eq!(p.score.ticks_dropped + p.score.holds_broken, 0, "{} {:?}", spec.id, d);
            assert_eq!(p.score.score, max_score_for(&judge, d), "{} {:?}", spec.id, d);
            assert_eq!(p.score.grade(), Grade::SPlus, "{} {:?}", spec.id, d);
            assert_eq!(p.score.stray, 0);
        }
    }
}

#[test]
fn judgement_is_independent_of_sync_rate_and_delivery_delay() {
    // Same trigger edges delivered at 72/90/120 Hz and up to 30 ms
    // late must judge identically: scoring uses edge time, not poll time.
    // No misses, so combo order cannot differ between delivery schedules.
    // Centre on the Hard Perfect boundary. Bounded jitter stays within Great.
    let bot = Bot { sigma_ms: 6.0, bias_ms: 32.0, aim_sigma: 0.04, skip: 0.0, decoy_hit: 0.0, dodge_miss: 0.0, slug_shoot: 0.0, seed: 9 };
    let chart = Song::generate(CATALOGUE[3]).chart(Difficulty::Hard);
    let reference = play(&chart, bot, 48_000, 90, 0);
    assert_eq!(reference.score.miss, 0);
    assert!(reference.score.perfect > 0);
    assert!(reference.score.great > 0, "jitter should produce some non-perfect hits");
    for (hz, delay) in [(72, 0), (90, 11), (120, 8), (90, 30)] {
        let p = play(&chart, bot, 48_000, hz, delay);
        let mut a: Vec<_> = reference.outcomes.iter().filter(|o| o.judgement != Judgement::Miss).map(|o| (o.note_id, o.judgement, o.error)).collect();
        let mut b: Vec<_> = p.outcomes.iter().filter(|o| o.judgement != Judgement::Miss).map(|o| (o.note_id, o.judgement, o.error)).collect();
        a.sort_by_key(|x| (x.0, x.2));
        b.sort_by_key(|x| (x.0, x.2));
        assert_eq!(a, b, "{hz} Hz, {delay} ms");
        assert_eq!(p.score.score, reference.score.score, "{hz} Hz, {delay} ms");
    }
}

#[test]
fn skill_orders_results() {
    let chart = Song::generate(CATALOGUE[1]).chart(Difficulty::Normal);
    let good = play(&chart, Bot::GOOD, 48_000, 90, 6).score;
    let novice = play(&chart, Bot::NOVICE, 48_000, 90, 6).score;
    assert!(good.accuracy() > novice.accuracy());
    assert!(good.score > novice.score);
    assert!(good.grade() >= Grade::B, "{:?}", good.grade());
    // Novice hits late-biased-negative: the offset hint should say "early".
    let (mean, _) = novice.timing_stats_ms(48_000).unwrap();
    assert!(mean < -5.0, "{mean}");
}

#[test]
fn full_outcome_sequence_with_misses_is_independent_of_polling() {
    // With misses and strays in play, the ordered outcome sequence (and so
    // combo and score) must not depend on sync rate or delivery delay up to
    // the late-arrival allowance (50 ms, including one sync period).
    for spec in [CATALOGUE[1], CATALOGUE[5]] {
        let chart = Song::generate(spec).chart(Difficulty::Expert);
        let reference = play(&chart, Bot::NOVICE, 48_000, 90, 0);
        assert!(reference.score.miss > 0 && reference.score.perfect > 0);
        let seq = |p: &pulsefire_sim::Playthrough| p.outcomes.iter().map(|o| (o.note_id, o.judgement, o.error, o.frame)).collect::<Vec<_>>();
        for (hz, delay) in [(72, 0), (72, 36), (90, 20), (120, 41)] {
            let p = play(&chart, Bot::NOVICE, 48_000, hz, delay);
            assert_eq!(seq(&p), seq(&reference), "{} at {hz} Hz, {delay} ms", spec.id);
            assert_eq!((p.score.score, p.score.max_combo), (reference.score.score, reference.score.max_combo));
        }
    }
}

#[test]
fn replays_reproduce_live_play_bit_for_bit() {
    // Record live play at an uneven sync cadence with delivery delay, write
    // the .pfr bytes, read them back and replay: identical outcome sequence
    // and identical score state, down to float bits.
    for (spec, d, bot) in [(CATALOGUE[0], Difficulty::Normal, Bot::GOOD), (CATALOGUE[4], Difficulty::Hard, Bot::NOVICE), (CATALOGUE[7], Difficulty::Expert, Bot::GOOD)] {
        let chart = Song::generate(spec).chart(d);
        let live = play(&chart, bot, 48_000, 72, 23);
        let bytes = live.replay.to_bytes();
        let back = Replay::from_bytes(&bytes).unwrap();
        assert_eq!(back, live.replay);
        let (score, outcomes) = back.play_back(&chart).unwrap();
        assert_eq!(outcomes, live.outcomes, "{} {:?}", spec.id, d);
        let key = |s: &pulsefire_core::ScoreState| {
            (s.score, s.combo, s.max_combo, s.perfect, s.great, s.good, s.miss, s.ticks_held, s.holds_broken, s.health.to_bits(), s.accuracy().to_bits())
        };
        assert_eq!(key(&score), key(&live.score), "{} {:?}", spec.id, d);
    }
}

#[test]
fn autoplay_is_flawless_on_every_chart_and_arena() {
    use pulsefire_core::chart::Hand;
    let arenas = [Arena::default(), Arena { seated: true, speed_pct: 80, lean: Some(Hand::Right), ..Arena::default() }, Arena { speed_pct: 130, lean: Some(Hand::Left), ..Arena::default() }];
    for spec in CATALOGUE {
        let song = Song::generate(spec);
        for d in Difficulty::ALL {
            let chart = song.chart(d);
            for arena in arenas {
                let r = pulsefire_core::autoplay::replay(&chart, 48_000, arena);
                let (score, _) = r.play_back(&chart).expect("same chart");
                let judge = Judge::new(&chart, 48_000, arena);
                assert!(score.perfect_run(), "{} {:?} {:?}: {:?}", spec.id, d, arena.seated, score);
                assert_eq!((score.stray, score.mine_hit, score.ticks_dropped, score.holds_broken), (0, 0, 0, 0), "{} {:?}", spec.id, d);
                assert_eq!(score.score, max_score_for(&judge, d), "{} {:?}", spec.id, d);
            }
        }
    }
}

/// Every song has walls and beams on every difficulty, and a player who gets
/// out of their way still has every target in front of them.
#[test]
fn every_chart_has_obstacles_to_dodge_or_duck() {
    use pulsefire_core::judge::{Arena, Judge, Part};
    use pulsefire_core::obstacle::{Kind, Level};
    for spec in pulsefire_audio::song::CATALOGUE.iter().filter(|s| s.id != "first-light") {
        let song = pulsefire_audio::song::Song::generate(*spec);
        for d in pulsefire_core::chart::Difficulty::ALL {
            let chart = song.chart(d);
            for seated in [false, true] {
                let n = |level| Judge::new(&chart, 48_000, Arena { seated, obstacles: level, ..Arena::default() });
                let (low, full) = (n(Level::Low), n(Level::Full));
                let l = full.obstacles().list();
                let of = |k| l.iter().filter(|o| o.kind == k).count();
                println!("{:16} {:7} seated {seated:5}: low {:2} full {:2} (left {}, right {}, beam {})", spec.id, d.name(), low.obstacles().list().len(), l.len(), of(Kind::WallLeft), of(Kind::WallRight), of(Kind::Beam));
                assert!(l.len() >= 3 && low.obstacles().list().len() >= 2, "{} {d:?} seated {seated}: {}", spec.id, l.len());
                assert!(!seated || of(Kind::Beam) == 0);
                assert!(l.iter().all(|o| o.frame < full.last_frame()));
                // Seen for longer than any target, at any NOTE SPEED; never on a twin or a hold's end.
                let twin = |f: i64| full.targets().iter().any(|t| matches!(t.role, pulsefire_core::judge::Role::TwinHalf { .. }) && (t.frame - f).abs() < 4_800);
                for o in l {
                    let seen = pulsefire_core::obstacle::VIEW_M / o.speed;
                    assert!(seen >= d.approach_secs() / 0.8, "{} {d:?}: in view for {seen} s", spec.id);
                    assert!(!twin(o.frame) && full.holds().iter().all(|h| (h.end - o.frame).abs() >= 4_800), "{} {d:?}", spec.id);
                }
                assert_eq!(full.perfect_outcomes().iter().filter(|o| o.part == Part::Obstacle).count(), l.len());
            }
        }
    }
}

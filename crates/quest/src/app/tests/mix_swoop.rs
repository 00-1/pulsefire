//! MIX swoops in the bars before its boss, as a song's drops do: the app
//! gives the attempt its drop, and only MIX gets one.
use super::*;
use pulsefire_core::chart::NoteKind;
use pulsefire_core::judge::Role;
use tutorial::Stage;

/// Arrival frames of the targets of `play` drawn off their judged line as
/// they come into view.
fn swooping(play: &game::Play) -> Vec<i64> {
    let calm = |tg: &pulsefire_core::judge::Target| tg.kind == NoteKind::Mine || matches!(tg.role, Role::HoldHead { .. });
    let off = |tg: &pulsefire_core::judge::Target| {
        let f = tg.arrive - play.judge.lead_frames(tg);
        let (seen, line) = (play.seen_at(tg, f), play.judge.position(tg, f));
        (seen[0] - line.x).hypot(seen[2] - line.z) > 0.05
    };
    play.judge.targets().iter().filter(|tg| !calm(tg) && off(tg)).map(|tg| tg.arrive).collect()
}

#[test]
fn only_the_mix_swoops_and_reduce_motion_keeps_it_straight() {
    let idle = pulsefire_core::score::ScoreState::new(Difficulty::Easy, true);
    for first in [false, true] {
        let mut t = if first { Tutorial::first(true) } else { Tutorial::new(true) };
        while t.stage() != Stage::Mix {
            let play = super::super::lesson(&t, 40, RATE, Arena::default());
            assert!(play.drops().is_empty(), "{:?}", t.stage());
            assert!(swooping(&play).is_empty(), "{:?}", t.stage());
            t.finish(&idle, 0.0);
        }
        let mut mix = super::super::lesson(&t, 40, RATE, Arena::default());
        let [drop] = mix.drops() else { panic!("one drop in MIX") };
        let ticks = t.swoop(40).unwrap();
        assert_eq!(drop.bars as u64, (ticks.end - ticks.start) / tutorial::BAR);
        let (from, to) = (drop.from, drop.to);
        // From the drop's end on, the boss throws them: off their lines too,
        // but its own way (boss.rs).
        let arrivals: Vec<i64> = swooping(&mix).into_iter().filter(|f| *f < to).collect();
        assert!(arrivals.len() >= 3, "first={first}: {arrivals:?}");
        // Any plain bars before the drop come straight.
        assert!(arrivals.iter().all(|f| *f >= from), "{arrivals:?} before {from}");
        let straight = mix.judge.targets().iter().filter(|tg| tg.arrive < from).count();
        assert!(first || straight >= 5, "the full MIX opens with plain bars");
        mix.view.reduce_motion = true;
        assert!(swooping(&mix).is_empty(), "Reduce Motion keeps every target on its line");
    }
}

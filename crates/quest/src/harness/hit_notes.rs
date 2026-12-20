//! Perfects that ring on the beat (`game::hit_body`), with a real mixer.

use super::*;
use crate::game::hit_body::Tally;
use pulsefire_core::chart::Difficulty;

fn start(diff: Difficulty, style: BotStyle, latency_ms: i64) -> Driver {
    start_with(false, diff, style, latency_ms)
}

fn start_with(no_fail: bool, diff: Difficulty, style: BotStyle, latency_ms: i64) -> Driver {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.style = style;
    d.idle(5);
    d.press(Act::Play);
    if no_fail {
        d.press(Act::NoFail);
    }
    d.press(Act::Diff(diff));
    d.press(Act::Start);
    // Mid-song, as a device adds it: the app maps every frame by its anchor.
    d.latency = latency_ms * i64::from(RATE) / 1000;
    d
}

/// The first `secs` of a chart: what became of its hits, the Perfects the
/// judge counted and the Perfect cues the host was sent.
fn play(diff: Difficulty, style: BotStyle, latency_ms: i64, secs: usize) -> (Tally, u32, usize) {
    let mut d = start(diff, style, latency_ms);
    d.bot_until(90 * secs, |_| false);
    let score = &d.app.running().expect("still playing").0.score;
    (d.app.hits.tally, score.perfect, d.host.perfects)
}

fn human(aim_ahead_ms: f32, seed: u64) -> BotStyle {
    BotStyle { aim_ahead_ms, ..BotStyle::human(seed) }
}

#[test]
fn a_hand_already_on_its_targets_rings_every_perfect_on_the_beat() {
    let perfect = BotStyle { aim_ahead_ms: 80.0, ..BotStyle::default() };
    let (t, judged, cues) = play(Difficulty::Easy, perfect, 30, 60);
    println!("{} of {judged} Perfects, {cues} cues", t.line());
    assert!(t.on_beat > 20);
    assert_eq!(t.cut, 0);
    assert!(t.on_beat >= 19 * t.late, "{t:?}");
}

#[test]
fn a_hand_that_arrives_with_the_shot_sounds_it_when_judged() {
    let (t, judged, cues) = play(Difficulty::Easy, BotStyle::default(), 30, 60);
    println!("{} of {judged} Perfects, {cues} cues", t.line());
    assert!(t.late > 20 && cues >= t.late as usize);
}

/// How the guess does for players who aim early, late and badly. Where a
/// person's hand is before the shot is a guess too: 60 to 120 ms ahead.
#[test]
fn a_steady_player_rarely_hears_a_note_cut() {
    let sloppy = BotStyle { jitter_ms: 30.0, jitter_max_ms: 90.0, aim_deg: 1.5, ..human(120.0, 3) };
    let runs = [("steady 60", human(60.0, 1), Difficulty::Hard), ("steady 120", human(120.0, 2), Difficulty::Hard), ("sloppy 120", sloppy, Difficulty::Normal)]
        .map(|(name, style, diff)| (name, diff, std::thread::spawn(move || play(diff, style, 30, 45))));
    for (name, diff, run) in runs {
        let (t, judged, _) = run.join().unwrap();
        println!("{name:>10} {diff:?}: {} of {judged} Perfects", t.line());
        assert!(t.on_beat > 30 && t.on_beat > 9 * t.late, "{name}: {t:?}");
        let share = if name.starts_with("steady") { 20 } else { 4 };
        assert!(t.cut * share < t.on_beat, "{name}: {t:?}");
    }
}

/// The switch for an A/B on the headset: every Perfect has its cue again.
#[test]
fn switched_off_every_perfect_sounds_when_judged() {
    let mut d = start(Difficulty::Easy, human(120.0, 1), 30);
    d.host.on_beat = false;
    d.bot_until(90 * 25, |_| false);
    assert_eq!(d.app.hits.tally, Tally::default());
    assert!(d.host.perfects >= d.app.running().unwrap().0.score.perfect as usize);
}

/// A hand that only follows its targets is not about to hit them. One note
/// gives it away, then they pass in silence until it shoots again.
#[test]
fn a_hand_that_rests_on_its_targets_rings_one_note_at_most() {
    let mut d = start(Difficulty::Easy, BotStyle { aim_ahead_ms: 80.0, ..BotStyle::default() }, 30);
    d.bot_until(90 * 40, |d| d.app.hits.tally.on_beat >= 5);
    assert!(d.app.hits.tally.on_beat >= 5);
    d.fires = false;
    let cut = d.app.hits.tally.cut;
    let missed = |d: &Driver| d.app.running().map_or(0, |r| r.0.score.miss);
    let before = missed(&d);
    d.bot_until(90 * 20, |d| missed(d) >= before + 6);
    assert_eq!(missed(&d), before + 6, "the run goes on");
    assert_eq!(d.app.hits.tally.cut, cut + 1);
    // The first hit sounds as it is judged, the rest on the beat again.
    d.fires = true;
    let before = d.app.hits.tally;
    d.bot_until(90 * 20, |d| d.app.hits.tally.on_beat >= before.on_beat + 5);
    let after = d.app.hits.tally;
    assert_eq!(after.on_beat, before.on_beat + 5);
    assert!(after.late <= before.late + 2 && after.cut == before.cut, "{before:?} {after:?}");
}

/// One hand only follows its targets. The other plays, and hears it.
#[test]
fn an_idle_hand_does_not_silence_the_one_that_plays() {
    for hand in [0, 1] {
        // Half the targets go unshot, which would end the run early.
        let mut d = start_with(true, Difficulty::Hard, BotStyle { aim_ahead_ms: 80.0, ..BotStyle::default() }, 30);
        d.hovers = Some(hand);
        d.bot_until(90 * 45, |_| false);
        let t = d.app.hits.tally;
        println!("hand {hand} idle: {}", t.line());
        assert!(t.on_beat > 20 && t.on_beat >= 9 * t.late, "{t:?}");
        // A neutral target near both hands may be either's: where they move
        // together, the one that plays is taken for its shooter now and then.
        assert!(t.cut <= 3, "{t:?}");
    }
}

/// A shot too late for a Perfect is still a shot: the hand is not idle.
#[test]
fn a_late_hit_does_not_silence_the_next() {
    let late = BotStyle { jitter_ms: 40.0, jitter_max_ms: 75.0, aim_ahead_ms: 120.0, seed: 4, ..BotStyle::default() };
    let (t, judged, _) = play(Difficulty::Expert, late, 30, 45);
    println!("{} of {judged} Perfects", t.line());
    assert!(t.cut > 5, "some are late: {t:?}");
    assert!(t.on_beat >= 19 * t.late, "{t:?}");
}

/// Shot early, its Perfect waits for the beat. A pause in between must not
/// swallow it.
#[test]
fn a_pause_before_the_beat_sounds_the_perfect_at_once() {
    let early = BotStyle { jitter_ms: 60.0, jitter_max_ms: 20.0, aim_ahead_ms: 120.0, seed: 1, ..BotStyle::default() };
    let mut d = start(Difficulty::Easy, early, 0);
    d.bot_until(90 * 40, |d| d.app.hits.waiting() > 0);
    let (waiting, before) = (d.app.hits.waiting(), d.host.perfects);
    assert!(waiting > 0);
    d.app.pause(&mut d.host);
    d.idle(3);
    assert_eq!((d.app.hits.waiting(), d.host.perfects), (0, before + waiting));
}

#[test]
fn a_pause_takes_the_notes_to_come_back() {
    let mut d = start(Difficulty::Easy, human(120.0, 1), 30);
    let filed = |d: &Driver| (0..pulsefire_audio::body::SLOTS).any(|i| d.host.deck.mixer.controls().bodies().state(i).waiting());
    d.bot_until(90 * 25, filed);
    assert!(filed(&d));
    d.app.pause(&mut d.host);
    d.idle(2);
    assert!(!filed(&d));
    // They come back with the song, and still ring.
    d.press(Act::Resume);
    let before = d.app.hits.tally.on_beat;
    d.bot_until(90 * 10, |d| d.app.hits.tally.on_beat > before + 3);
    assert!(d.app.hits.tally.on_beat > before + 3);
}

/// WATCH knows every shot beforehand, even with no hands to aim.
#[test]
fn a_replay_rings_its_perfects_on_the_beat() {
    let mut d = Driver::new(Profile { tutorial_done: true, calibrated: true, ..Profile::default() });
    d.idle(5);
    d.press(Act::Play);
    d.press(Act::Autoplay);
    d.latency = 1_440;
    d.idle(90 * 30);
    let t = d.app.hits.tally;
    println!("{}", t.line());
    assert!(t.on_beat > 15);
    assert_eq!((t.late, t.cut), (0, 0));
}

/// A twin is one chord: both halves on the beat, no second sound.
#[test]
fn a_twin_rings_once_on_the_beat() {
    use pulsefire_core::judge::{Judgement, Part, Role};
    let mut d = start(Difficulty::Hard, BotStyle { aim_ahead_ms: 80.0, ..BotStyle::default() }, 30);
    let first = d.app.running().unwrap().0.judge.targets().iter().find(|t| matches!(t.role, Role::TwinHalf { .. })).expect("a twin").frame;
    d.bot_until(90 * 120, |d| d.app.running().is_none_or(|(_, _, f)| f >= first - 24_000));
    let (before, tally) = (d.host.hits, d.app.hits.tally);
    let mut twins = 0;
    let mut hits = 0;
    while twins == 0 {
        d.bot_step();
        for o in d.app.running().unwrap().0.outcomes() {
            twins += u32::from(o.part == Part::TwinHalf);
            hits += u32::from(o.part != Part::TwinHalf && o.judgement == Judgement::Perfect && !matches!(o.part, Part::Tick(_)));
        }
    }
    d.bot_until(9, |_| false);
    assert_eq!(d.app.hits.tally.on_beat - tally.on_beat, hits);
    assert_eq!((d.app.hits.tally.late, d.app.hits.tally.cut), (tally.late, tally.cut));
    assert_eq!(d.host.hits, before, "a sound beside the chord");
}

/// Only the sound moves: a run scores the same with the switch on and off.
#[test]
fn the_switch_changes_no_judgement() {
    let [on, off] = [true, false].map(|on_beat| {
        std::thread::spawn(move || {
            let mut d = start(Difficulty::Hard, human(120.0, 5), 30);
            d.host.on_beat = on_beat;
            let mut outcomes = Vec::new();
            for _ in 0..90 * 40 {
                d.bot_step();
                outcomes.extend_from_slice(d.app.running().expect("still playing").0.outcomes());
            }
            (outcomes, d.app.running().unwrap().0.score.score)
        })
    });
    let (on, off) = (on.join().unwrap(), off.join().unwrap());
    assert!(on.0.len() > 50);
    assert_eq!(on, off);
}

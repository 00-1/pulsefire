//! Charts that place their own obstacles (`obstacle <tick> left|right|beam`).

use pulsefire_core::chart::{Chart, ChartError, Difficulty, Note, NoteKind};
use pulsefire_core::geom::Vec3;
use pulsefire_core::judge::{Arena, Input, Judge, Judgement, Outcome, Part};
use pulsefire_core::obstacle::{Kind, Level, Obstacle, LEAN_SEATED_M};
use pulsefire_core::replay::Replay;
use pulsefire_core::tempo::TempoMap;

const RATE: u32 = 48_000;
const BEAT: u64 = 480;

/// A tap every second beat for 40 bars at 120 bpm, in column `col` and row
/// `row`, with `obstacles` placed by hand.
fn chart(col: u8, row: f32, obstacles: &[(u64, Kind)]) -> Chart {
    Chart {
        song: "t".into(),
        title: "t".into(),
        difficulty: Difficulty::Hard,
        seed: 7,
        tempo: TempoMap::constant(120_000),
        lead: None,
        windows_ms: None,
        radius: None,
        notes: (0..80).map(|k| Note::tap(k, u64::from(k) * 2 * BEAT, NoteKind::Any, col, row)).collect(),
        obstacles: obstacles.to_vec(),
    }
}

fn played(c: &Chart, level: Level, seated: bool) -> Vec<Obstacle> {
    let mut list = Judge::new(c, RATE, Arena { obstacles: level, seated, ..Arena::default() }).obstacles().list().to_vec();
    list.retain(|o| !o.is_slug()); // those come between a chart's own
    list
}

fn frame(tick: u64) -> i64 {
    // 120 bpm: a beat is half a second.
    (tick / BEAT) as i64 * i64::from(RATE) / 2
}

/// Plays every obstacle with the head at `at(obstacle)`, 90 times a second.
fn run(c: &Chart, at: impl Fn(&Obstacle) -> Vec3) -> (Vec<Outcome>, Vec<Input>, Arena) {
    // Rules 34: the last without slugs.
    let a = Arena { obstacles: Level::Full, rules: 34, ..Arena::default() };
    let mut j = Judge::new(c, RATE, a);
    let mut inputs = Vec::new();
    for o in j.obstacles().list() {
        for k in -20..20 {
            inputs.push(Input::head(o.frame + k * 533, a.head + at(o)));
        }
    }
    let mut out = Vec::new();
    for i in &inputs {
        j.update_inputs(std::slice::from_ref(i), i.frame, &mut out);
    }
    j.update_inputs(&[], j.last_frame() + i64::from(RATE), &mut out);
    out.retain(|o| o.part == Part::Obstacle);
    (out, inputs, a)
}

const THREE: [(u64, Kind); 3] = [(16 * BEAT, Kind::WallLeft), (34 * BEAT, Kind::Beam), (52 * BEAT, Kind::WallRight)];

#[test]
fn obstacle_lines_round_trip_and_only_they_change_the_text() {
    let plain = chart(3, 2.0, &[]);
    assert!(!plain.to_text().contains("obstacle"), "charts without them keep their text and hash");
    let c = chart(3, 2.0, &THREE);
    let text = c.to_text();
    assert!(text.ends_with("obstacle 7680 left\nobstacle 16320 beam\nobstacle 24960 right\n"), "{text}");
    let back = Chart::parse(&text).unwrap();
    assert_eq!(back.obstacles, THREE);
    assert_eq!(back.hash(), c.hash());
    assert_ne!(c.hash(), plain.hash());
    // Anywhere in the file, comments allowed.
    let moved = text.replacen("tap 0 ", "obstacle 7680 left # lean right\ntap 0 ", 1).replacen("obstacle 7680 left\n", "", 1);
    assert_eq!(Chart::parse(&moved).unwrap().hash(), c.hash());
}

#[test]
fn obstacle_lines_must_be_on_a_beat_in_order_and_well_formed() {
    let text = chart(3, 2.0, &[]).to_text();
    let with = |lines: &str| Chart::parse(&format!("{text}{lines}"));
    assert_eq!(with("obstacle 7681 left\n").unwrap_err(), ChartError::ObstacleTick { tick: 7681 });
    assert_eq!(with("obstacle 9600 left\nobstacle 7680 beam\n").unwrap_err(), ChartError::ObstacleTick { tick: 7680 });
    assert_eq!(with("obstacle 7680 left\nobstacle 7680 beam\n").unwrap_err(), ChartError::ObstacleTick { tick: 7680 });
    assert!(matches!(with("obstacle 7680 up\n"), Err(ChartError::Syntax { msg: "obstacle kind", .. })));
    assert!(matches!(with("obstacle 7680\n"), Err(ChartError::Syntax { msg: "obstacle kind", .. })));
    assert!(matches!(with("obstacle x left\n"), Err(ChartError::Syntax { msg: "obstacle tick", .. })));
    assert!(matches!(with("obstacle 7680 left now\n"), Err(ChartError::Syntax { .. })));
    // Past the tick range.
    let far = (1u64 << 32) + BEAT;
    assert_eq!(with(&format!("obstacle {far} beam\n")).unwrap_err(), ChartError::ObstacleTick { tick: far });
}

#[test]
fn placed_ones_replace_the_worked_out_ones() {
    let auto = played(&chart(3, 2.0, &[]), Level::Full, false);
    let c = chart(3, 2.0, &THREE);
    let l = played(&c, Level::Full, false);
    assert_eq!(l.iter().map(|o| (o.frame, o.kind)).collect::<Vec<_>>(), THREE.map(|(t, k)| (frame(t), k)));
    assert_ne!(l.len(), auto.len(), "the chart's own, not the auto plan's");
    assert!(played(&c, Level::Off, false).is_empty(), "OFF still means none");
}

#[test]
fn low_keeps_every_second_one_at_the_shortest_spacing() {
    // Hard: 16 beats apart at the least, 32 at LOW.
    let every: Vec<(u64, Kind)> = (1..9).map(|k| (k * 16 * BEAT, if k % 2 == 0 { Kind::WallLeft } else { Kind::WallRight })).collect();
    let c = chart(3, 2.0, &every);
    assert_eq!(played(&c, Level::Full, false).len(), 8);
    let low: Vec<i64> = played(&c, Level::Low, false).iter().map(|o| o.frame).collect();
    assert_eq!(low, [1, 3, 5, 7].map(|k| frame(k * 16 * BEAT)));
}

#[test]
fn seated_players_get_a_wall_for_a_beam() {
    let l = played(&chart(3, 2.0, &THREE), Level::Full, true);
    assert_eq!(l.len(), 3);
    assert!(l.iter().all(|o| o.kind != Kind::Beam && o.clear == LEAN_SEATED_M), "{l:?}");
    assert_eq!((l[0].kind, l[2].kind), (Kind::WallLeft, Kind::WallRight));
    assert!(l[1].kind != Kind::WallLeft, "not the same side twice when the other fits");
}

#[test]
fn the_comfort_and_sight_rules_still_hold() {
    // Too early (first two bars), too close to the one before, in the last
    // bar: left out.
    let c = chart(3, 2.0, &[(4 * BEAT, Kind::Beam), (16 * BEAT, Kind::Beam), (20 * BEAT, Kind::WallLeft), (156 * BEAT, Kind::WallRight)]);
    let l = played(&c, Level::Full, false);
    assert_eq!(l.iter().map(|o| o.frame).collect::<Vec<_>>(), [frame(16 * BEAT)]);
    // Targets low in the left column: a wall on the left would hide them.
    let hidden = chart(0, 1.0, &[(16 * BEAT, Kind::WallLeft), (40 * BEAT, Kind::WallRight)]);
    let l = played(&hidden, Level::Full, false);
    assert_eq!(l.iter().map(|o| (o.frame, o.kind)).collect::<Vec<_>>(), [(frame(40 * BEAT), Kind::WallRight)]);
}

#[test]
fn mirror_swaps_the_walls() {
    let m = chart(3, 2.0, &THREE).mirrored();
    assert_eq!(m.obstacles, [(16 * BEAT, Kind::WallRight), (34 * BEAT, Kind::Beam), (52 * BEAT, Kind::WallLeft)]);
    assert_eq!(m.mirrored().obstacles, THREE);
}

#[test]
fn heads_pass_or_hit_them_and_replays_agree() {
    let c = chart(3, 2.0, &THREE);
    let (out, inputs, a) = run(&c, |o| o.way_out());
    assert_eq!(out.len(), 3);
    assert!(out.iter().all(|o| o.judgement == Judgement::MinePassed), "{out:?}");
    for wrong in [|_: &Obstacle| Vec3::ZERO, |o: &Obstacle| o.way_out() * -1.0, |o: &Obstacle| o.way_out() * 0.6] {
        let (out, ..) = run(&c, wrong);
        assert!(out.len() == 3 && out.iter().all(|o| o.judgement == Judgement::MineHit), "{out:?}");
    }
    let mut r = Replay::new(&c, RATE, &a, true);
    r.record(&inputs);
    let back = Replay::from_bytes(&r.to_bytes()).unwrap();
    let (score, mut again) = back.play_back(&c).unwrap();
    again.retain(|o| o.part == Part::Obstacle);
    assert_eq!(again, out);
    assert_eq!((score.obstacles_passed, score.obstacles_hit), (3, 0));
}

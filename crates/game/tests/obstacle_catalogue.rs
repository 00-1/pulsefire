//! Walls and beams on every song of the catalogue (GAME_DESIGN §2,
//! Obstacles), judged from simulated head paths shaped like a person's:
//! a lean that eases out and back, short of the edge, back too soon, in at
//! the last moment, or the wrong way. The core tests use made-up charts.
//! These use the real ones, so a charter or tempo change that leaves a song
//! without obstacles, crowds them, or lets a dodge cost a shot fails here.

use pulsefire_audio::song::{Song, CATALOGUE};
use pulsefire_core::autoplay;
use pulsefire_core::chart::{Chart, Difficulty, Hand, NoteKind};
use pulsefire_core::geom::{v3, Ray, Vec3};
use pulsefire_core::judge::{Arena, Form, Input, InputKind, Judge, Judgement, Outcome, Part};
use pulsefire_core::obstacle::{spacing_beats, Kind, Level, Obstacle, EDGE_M, EVEN_PACE_RULES, LEAN_SEATED_M, STEADY_RULES, VIEW_M, M_PER_BEAT, VARIETY_RULES};
use pulsefire_core::tempo::PPQ;
use pulsefire_game::practice::{self, PracticeSection};
use pulsefire_game::authored;

const RATE: u32 = 48_000;
/// Head samples per second (the headset's display rate).
const HZ: i64 = 90;

/// How far along the way out the head is, 0 to 1, at `secs` before the
/// obstacle's beat (negative: after it).
type Path = fn(f32) -> f32;

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// Eases out from 1 s before, is there 0.25 s before, stays to 0.1 s after,
/// then eases back over 0.3 s.
fn lean(s: f32) -> f32 {
    ease((1.0 - s) / 0.75).min(ease((s + 0.4) / 0.3))
}

/// Out in good time, but back in the middle 0.1 s before the beat, just
/// before the judged window opens.
fn back_too_soon(s: f32) -> f32 {
    ease((1.0 - s) / 0.5).min(ease((s - 0.1) / 0.3))
}

/// Starts late and is only out 30 ms before the beat, inside the window.
fn last_moment(s: f32) -> f32 {
    ease((0.6 - s) / 0.57).min(ease((s + 0.4) / 0.3))
}

/// Head samples for every obstacle: `reach` metres along its way out at the
/// top of `path`, `sign` -1 for the wrong way.
fn heads(j: &Judge, path: Path, reach: impl Fn(&Obstacle) -> f32, sign: f32) -> Vec<Input> {
    let step = i64::from(RATE) / HZ;
    let mut out = Vec::new();
    for o in j.obstacles().list() {
        let dir = o.way_out().norm() * sign;
        let first = o.frame - i64::from(RATE) * 6 / 5;
        let mut f = first - first.rem_euclid(step);
        while f <= o.frame + i64::from(RATE) / 2 {
            let s = (o.frame - f) as f32 / RATE as f32;
            out.push(Input::head(f, j.arena.head + dir * (reach(o) * path(s))));
            f += step;
        }
    }
    out
}

/// Judges `inputs` one frame at a time, as the replayer does, to the end.
fn play(j: &mut Judge, mut inputs: Vec<Input>) -> Vec<Outcome> {
    Judge::sort_batch(&mut inputs);
    let mut out = Vec::new();
    for batch in inputs.chunk_by(|a, b| a.frame == b.frame) {
        j.update_inputs(batch, batch[0].frame, &mut out);
    }
    let end = j.last_frame().max(j.obstacles().list().last().map_or(0, |o| o.frame)) + i64::from(RATE);
    j.update_inputs(&[], end, &mut out);
    out
}

fn dodges(out: &[Outcome]) -> Vec<Judgement> {
    out.iter().filter(|o| o.part == Part::Obstacle).map(|o| o.judgement).collect()
}

/// Every chart of the catalogue as the game picks it (an embedded
/// authored chart where one fits, so its placed obstacles and slugs are
/// tested too), with its song's name for messages.
fn charts() -> Vec<(String, Chart)> {
    CATALOGUE
        .iter()
        .flat_map(|spec| {
            let song = Song::generate(*spec);
            Difficulty::ALL.into_iter().map(move |d| (format!("{} {d:?}", spec.id), authored::chart(&song, d).chart))
        })
        .collect()
}

/// OBSTACLES LOW (the default, `profile.rs`) and FULL: each plans its own
/// walls and beams, so each must keep the rules.
const LEVELS: [Level; 2] = [Level::Low, Level::Full];

/// One way a player meets a chart: the chart the run plays (MIRROR and
/// 1 HAND replace it) and the settings that move its targets.
struct Way {
    what: String,
    /// The way alone, without the song or the lean: "MIRROR", "NOTE SPEED 80".
    how: String,
    chart: Chart,
    speed_pct: u16,
    lean: Option<Hand>,
}

impl Way {
    fn arena(&self, level: Level, seated: bool) -> Arena {
        Arena { obstacles: level, seated, speed_pct: self.speed_pct, lean: self.lean, ..Arena::default() }
    }
}

/// Every chart of the catalogue played as it is, mirrored, with 1 HAND on
/// either side and at both ends of NOTE SPEED (`profile.rs`: x0.80 to
/// x1.30). Each re-plans its walls and beams around targets that are
/// somewhere else or arrive at another pace. Easy is played as the game
/// plays it: the run always leans its targets towards the dominant hand
/// (`quest/src/app.rs`, `lean`), so every Easy way comes with the lean to
/// either side, never without one.
fn ways() -> Vec<Way> {
    let mut out = Vec::new();
    for (name, c) in charts() {
        let leans = if c.difficulty == Difficulty::Easy { vec![Some(Hand::Left), Some(Hand::Right)] } else { vec![None] };
        for lean in leans {
            let tag = lean.map_or(String::new(), |h| format!(" lean {h:?}"));
            let way = |how: &str, chart: Chart, speed_pct| Way { what: format!("{name} {how}{tag}"), how: how.to_string(), chart, speed_pct, lean };
            out.push(way("as charted", c.clone(), 100));
            out.push(way("MIRROR", c.mirrored(), 100));
            for hand in [Hand::Left, Hand::Right] {
                out.push(way(&format!("1 HAND {hand:?}"), c.one_handed(hand), 100));
            }
            for speed in [80, 130] {
                out.push(way(&format!("NOTE SPEED {speed}"), c.clone(), speed));
            }
        }
    }
    out
}

#[test]
fn every_chart_gets_obstacles_on_the_beat_and_spaced_out() {
    let beat = u64::from(PPQ);
    for (name, c) in charts() {
        let first = c.tempo.tick_to_frame(c.notes[0].tick + 8 * beat, RATE);
        let end = c.notes.iter().map(|n| n.end_tick()).max().unwrap();
        let last = c.tempo.tick_to_frame(end - 4 * beat, RATE);
        for seated in [false, true] {
            let mut count = [0; 2];
            for (k, level) in [Level::Low, Level::Full].into_iter().enumerate() {
                let j = Judge::new(&c, RATE, Arena { obstacles: level, seated, ..Arena::default() });
                let mut list = j.obstacles().list().to_vec();
                list.retain(|o| !o.is_slug());
                count[k] = list.len();
                // Ticks of each beat, to find them again from their frames.
                let ticks: Vec<u64> = list
                    .iter()
                    .map(|o| (0..=end / beat).map(|b| b * beat).find(|&t| c.tempo.tick_to_frame(t, RATE) == o.frame).unwrap_or_else(|| panic!("{name}: off the beat at {}", o.frame)))
                    .collect();
                let gap = spacing_beats(c.difficulty, level) * beat;
                assert!(ticks.windows(2).all(|w| w[1] - w[0] >= gap), "{name} {level:?} seated {seated}: {ticks:?}");
                assert!(list.iter().all(|o| o.frame >= first && o.frame <= last), "{name}: in the first two bars or the last one");
                if seated {
                    assert!(list.iter().all(|o| o.kind != Kind::Beam && o.clear == LEAN_SEATED_M), "{name}: seated players lean");
                }
            }
            // Fewer on LOW, and never none: a song with a long empty
            // stretch still has room for a few.
            assert!(count[0] >= 2 && count[0] < count[1] && count[1] >= 4, "{name} seated {seated}: {count:?}");
        }
    }
}

/// In every [`ways`]: MIRROR, 1 HAND and the Easy lean move the shots, so
/// a dodge must stay free of them there too. NOTE SPEED is left out: it
/// changes neither the plan (`each_way_changes_some_plan_but_note_speed_none`)
/// nor when or where a shot is judged, only how targets fly in, which the
/// in-sight test follows.
#[test]
fn a_person_shaped_dodge_passes_every_obstacle_and_costs_no_shot() {
    for w in ways().into_iter().filter(|w| w.speed_pct == 100) {
        for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            dodge_passes(&w.chart, w.arena(level, seated), &format!("{} {level:?} seated {seated}", w.what));
        }
    }
}

/// A person-shaped dodge, eased or in at the last moment, passes every
/// obstacle of the run, and played beside the bot's shots costs none.
fn dodge_passes(c: &Chart, arena: Arena, name: &str) {
    let fresh = || Judge::new(c, RATE, arena);
    let j = fresh();
    let n = j.obstacles().list().len();
    let mut inputs = autoplay::inputs(&j);
    let shots = inputs.len();
    inputs.extend(heads(&j, lean, |o| o.clear + 0.03, 1.0));
    assert!(inputs.len() > shots, "{name}: no head samples");
    let out = play(&mut fresh(), inputs);
    assert_eq!(dodges(&out), vec![Judgement::MinePassed; n], "{name}");
    let lost: Vec<_> = out.iter().filter(|o| o.part != Part::Obstacle && matches!(o.judgement, Judgement::Miss | Judgement::MineHit)).collect();
    assert!(lost.is_empty(), "{name}: a dodge cost {lost:?}");
    // In at the last moment, still inside the window.
    let out = play(&mut fresh(), heads(&j, last_moment, |o| o.clear + 0.03, 1.0));
    assert_eq!(dodges(&out), vec![Judgement::MinePassed; n], "{name}: last moment");
}

#[test]
fn short_early_or_wrong_way_dodges_hit_every_obstacle() {
    // Every song once, its hardest chart: the paths do not depend on notes.
    for (name, c) in charts().into_iter().filter(|(_, c)| c.difficulty == Difficulty::Expert) {
        dodges_that_fail_hit(&c, &name);
    }
}

/// Short, back too soon, the wrong way and standing still hit every
/// obstacle of `c`'s runs, at each level and seat.
fn dodges_that_fail_hit(c: &Chart, name: &str) {
    for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
        let arena = Arena { obstacles: level, seated, ..Arena::default() };
        let j = Judge::new(c, RATE, arena);
        let n = j.obstacles().list().len();
        let cases: [(&str, Path, f32, f32); 3] = [("two centimetres short", lean, -0.02, 1.0), ("back too soon", back_too_soon, 0.06, 1.0), ("the wrong way", lean, 0.06, -1.0)];
        for (what, path, spare, sign) in cases {
            let out = play(&mut Judge::new(c, RATE, arena), heads(&j, path, |o| o.clear + spare, sign));
            let want: Vec<_> = j.obstacles().list().iter().map(|o| if o.is_slug() && sign < 0.0 { Judgement::MinePassed } else { Judgement::MineHit }).collect();
            assert_eq!((dodges(&out), want.len()), (want, n), "{name} {level:?} seated {seated}: {what}");
        }
        // Standing still, head tracked.
        let still = play(&mut Judge::new(c, RATE, arena), heads(&j, lean, |_| 0.0, 1.0));
        assert_eq!(dodges(&still), vec![Judgement::MineHit; n], "{name} {level:?} seated {seated}: still");
    }
}

#[test]
fn a_seated_lean_is_not_enough_standing() {
    let spec = CATALOGUE.last().unwrap();
    let c = Song::generate(*spec).chart(Difficulty::Hard);
    let standing = Arena { obstacles: Level::Full, ..Arena::default() };
    let j = Judge::new(&c, RATE, standing);
    let walls = j.obstacles().list().iter().filter(|o| o.kind != Kind::Beam && !o.is_slug()).count();
    assert!(walls > 0);
    let out = play(&mut Judge::new(&c, RATE, standing), heads(&j, lean, |_| LEAN_SEATED_M + 0.03, 1.0));
    let hit = j.obstacles().list().iter().zip(dodges(&out)).filter(|(o, d)| o.kind != Kind::Beam && !o.is_slug() && *d == Judgement::MineHit).count();
    assert_eq!(hit, walls, "{}", spec.id);
}

/// Whether a head at `o`'s way out sees `to` (from the head, metres) past
/// it while it is `ahead` metres in front, with the target's own size: the
/// drawn edge, which is kinder than the judged one, never covers it.
fn in_sight(o: &Obstacle, to: Vec3, ahead: f32) -> bool {
    if ahead < 0.4 {
        return true; // its blocks have shrunk away
    }
    let at = o.way_out();
    let k = ahead / (-to.z).max(1.0);
    let (x, y, size) = (at.x + (to.x - at.x) * k, at.y + (to.y - at.y) * k, 0.2 * k);
    let edge = o.clear - EDGE_M;
    match o.kind {
        Kind::WallLeft => x - size >= edge,
        Kind::WallRight => x + size <= -edge,
        Kind::Beam => y + size <= -edge,
        Kind::Slug { .. } => unreachable!("`slugs_keep_clear_of_targets`"),
    }
}

/// The planner checks each target at its lock point and each hold at its
/// whole path. Players see them where they are: a shard still crossing
/// from its splitter, a hold cursor moving along its path. Follow those
/// real places every 5 ms through the time GAME_DESIGN §2 promises: the
/// last 0.12 s before a target is due, the whole hold up to the beat.
/// In every [`ways`] a run can move or pace them.
#[test]
fn targets_shards_and_hold_cursors_stay_in_sight_where_they_really_are() {
    let (mut shards, mut cursors) = (0, 0);
    for w in ways() {
        for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            let (s, c) = in_sight_everywhere(&Judge::new(&w.chart, RATE, w.arena(level, seated)), &format!("{} {level:?} seated {seated}", w.what));
            (shards, cursors) = (shards + s, cursors + c);
        }
    }
    // Shards still crossing in the last 0.12 s, and holds, both occur.
    assert!(shards > 0 && cursors > 0, "{shards} shards, {cursors} holds");
}

/// RIDE SPEED's steps. A wall or beam is drawn on the land, which this
/// slows (`View::land_pace` in `quest/src/game.rs`): nearer than it is
/// judged, on the same frames. Nearer leaves more open past its edge to a
/// head that has moved, but every step is checked, down to 50% under the
/// LAB's lowest RIDE knob (0.25).
const RIDES: [f32; 4] = [1.0, 0.75, 0.5, 0.25];

/// Follows every target and hold cursor near each wall or beam of `j`'s
/// run, as above. Returns how many shards still crossing and holds it met.
fn in_sight_everywhere(j: &Judge, name: &str) -> (usize, usize) {
    let ms = |m: i64| m * i64::from(RATE) / 1000;
    let (mut shards, mut cursors) = (0, 0);
    let head = j.arena.head;
    for o in j.obstacles().list().iter().filter(|o| !o.is_slug()) {
        let early = o.frame - ms(550);
        let check = |what: &str, frames: std::ops::RangeInclusive<i64>, at: &dyn Fn(i64) -> Vec3| {
            for f in frames.step_by(ms(5) as usize) {
                for ride in RIDES {
                    assert!(in_sight(o, at(f) - head, ride * o.distance(f, RATE)), "{name}: {what} behind {:?} at {f}, ride {ride}", o.kind);
                }
            }
        };
        for t in j.targets().iter().filter(|t| (early..=o.frame).contains(&t.frame)) {
            shards += usize::from(matches!(t.form, Form::Shard { .. }) && t.frame - t.arrive < ms(270));
            check(&format!("target {}.{}", t.id, t.sub), t.frame - ms(120)..=t.frame, &|f| j.position(t, f));
        }
        for h in j.holds().iter().filter(|h| h.end >= early && h.start <= o.frame) {
            cursors += 1;
            let from = h.start.max(early) - ms(120);
            check(&format!("hold {}", h.id), from..=h.end.min(o.frame), &|f| j.hold_cursor(h, f.max(h.start)));
        }
    }
    (shards, cursors)
}

/// The same kind twice running, under `rules`.
fn repeats(c: &Chart, seated: bool, rules: u16) -> usize {
    let j = Judge::new(c, RATE, Arena { obstacles: Level::Full, seated, rules, ..Arena::default() });
    j.obstacles().list().windows(2).filter(|w| w[0].kind == w[1].kind).count()
}

#[test]
fn the_same_kind_comes_twice_running_less_often_than_before() {
    let (mut old, mut new) = (0, 0);
    for (name, c) in charts() {
        for seated in [false, true] {
            let (was, now) = (repeats(&c, seated, VARIETY_RULES - 1), repeats(&c, seated, VARIETY_RULES));
            assert!(now <= was, "{name} seated {seated}: {was} repeats before, {now} now");
            (old, new) = (old + was, new + now);
        }
    }
    // About half of them go; older replays still meet the old ones.
    assert!(new * 3 <= old * 2, "{old} repeats before, {new} now");
}

#[test]
fn the_lean_paths_are_what_they_say() {
    // Out and back in the middle, as the cases above rely on.
    assert_eq!((lean(1.2), lean(0.25), lean(-0.1), lean(-0.5)), (0.0, 1.0, 1.0, 0.0));
    assert!(back_too_soon(0.4) == 1.0 && back_too_soon(0.1) == 0.0 && back_too_soon(0.0) == 0.0);
    assert!(last_moment(0.1) < 1.0 && last_moment(0.03) == 1.0 && last_moment(-0.02) == 1.0);
}

/// Slugs come on every difficulty but Easy, and on Normal from the seventh
/// song of the setlist, between walls, away from every
/// target in view, and one shot in a quiet moment of the flight brings each
/// down without costing a note or a combo.
#[test]
fn slugs_keep_clear_of_targets_and_one_spare_shot_stops_each() {
    let ms = |m: i64| m * i64::from(RATE) / 1000;
    for (name, c) in charts() {
        for (level, seated) in [(Level::Low, false), (Level::Full, false), (Level::Full, true)] {
            let arena = Arena { obstacles: level, seated, ..Arena::default() };
            let j = Judge::new(&c, RATE, arena);
            let list = j.obstacles().list();
            let slugs: Vec<&Obstacle> = list.iter().filter(|o| o.is_slug()).collect();
            println!("{name} {level:?} seated {seated}: {} slugs of {}", slugs.len(), list.len());
            let place = CATALOGUE.iter().position(|s| s.id == c.song).unwrap();
            if c.difficulty == Difficulty::Easy || c.difficulty == Difficulty::Normal && (1..7).contains(&place) {
                assert!(slugs.is_empty(), "{name}");
                continue;
            }
            assert!(!slugs.is_empty(), "{name} {level:?} seated {seated}: none");
            assert!(!list.windows(2).any(|w| w[0].is_slug() && w[1].is_slug()), "{name}: two in a row");
            let mut inputs = autoplay::inputs(&j);
            for o in &slugs {
                let i = list.iter().position(|w| w == *o).unwrap();
                let fired = o.fired(RATE);
                assert!(fired > list[i - 1].frame, "{name}: fired before the last one has passed");
                assert!(o.frame - fired >= ms(1390), "{name}: too fast to answer");
                for t in j.targets().iter().filter(|t| t.frame >= fired && t.frame <= o.frame + ms(300)) {
                    let at = o.slug_at(o.frame - ms(100), RATE).unwrap().norm();
                    let apart = at.dot(t.bearing).clamp(-1.0, 1.0).acos().to_degrees();
                    assert!(apart > 8.9, "{name}: {apart} degrees from target {}", t.id);
                }
                // A hand that holds nothing, at a moment with no target due.
                let shot = (fired + ms(250)..o.frame - ms(150)).step_by(ms(10) as usize).find_map(|f| {
                    let due = j.targets().iter().any(|t| t.kind != NoteKind::Mine && (t.frame - f).abs() < ms(195));
                    let free = |h: Hand| !inputs.iter().any(|e| e.hand == h && e.kind == InputKind::Aim && (e.frame - f).abs() < ms(200));
                    (!due).then(|| [Hand::Right, Hand::Left].into_iter().find(|&h| free(h)).map(|h| (f, h))).flatten()
                });
                let (frame, hand) = shot.unwrap_or_else(|| panic!("{name} {level:?} seated {seated}: no spare shot at {}", o.frame));
                // From the hip, not from the head.
                let origin = arena.head + v3(if hand == Hand::Left { -0.2 } else { 0.2 }, -0.4, -0.3);
                let dir = arena.head + o.slug_at(frame, RATE).unwrap() - origin;
                inputs.push(Input { frame, hand, kind: InputKind::Press, ray: Ray { origin, dir } });
            }
            let out = play(&mut Judge::new(&c, RATE, arena), inputs);
            let shot = out.iter().filter(|o| o.part == Part::Obstacle && o.hand.is_some()).count();
            assert_eq!(shot, slugs.len(), "{name} {level:?} seated {seated}");
            assert!(!out.iter().any(|o| matches!(o.judgement, Judgement::Miss | Judgement::Stray | Judgement::MineHit)), "{name} {level:?} seated {seated}");
        }
    }
}

/// [`ways`] is worth its time only if the ways really differ. MIRROR,
/// 1 HAND and the Easy lean move targets, so each plans other walls or
/// beams, or other beats, somewhere in the catalogue. NOTE SPEED changes
/// only how fast targets fly in, not where they lock or how fast the land
/// brings the obstacles: every chart keeps its plan, and the in-sight test
/// above is what checks the flight.
#[test]
fn each_way_changes_some_plan_but_note_speed_none() {
    let plan = |c: &Chart, a: Arena| Judge::new(c, RATE, a).obstacles().list().iter().map(|o| (o.frame, o.kind, o.speed.to_bits(), o.clear.to_bits())).collect::<Vec<_>>();
    let differs = |a: &Way, b: &Way, lean: Option<Hand>| {
        [false, true].into_iter().any(|seated| plan(&a.chart, a.arena(Level::Full, seated)) != plan(&b.chart, Arena { lean, ..b.arena(Level::Full, seated) }))
    };
    let all = ways();
    let mut changed: Vec<String> = Vec::new();
    for w in &all {
        let base = all.iter().find(|b| b.chart.song == w.chart.song && b.chart.difficulty == w.chart.difficulty && b.lean == w.lean && b.how == "as charted").unwrap();
        if differs(w, base, base.lean) && !changed.contains(&w.how) {
            changed.push(w.how.clone());
        }
        // The lean itself: the same chart as it would play without one.
        if let Some(hand) = w.lean.filter(|_| w.how == "as charted") {
            let how = format!("lean {hand:?}");
            if differs(w, w, None) && !changed.contains(&how) {
                changed.push(how);
            }
        }
    }
    changed.sort_unstable();
    assert_eq!(changed, ["1 HAND Left", "1 HAND Right", "MIRROR", "lean Left", "lean Right"]);
    // Easy is only ever met leaning, and the other difficulties never are.
    assert!(all.iter().all(|w| w.lean.is_some() == (w.chart.difficulty == Difficulty::Easy)));
}

/// Charts may place their own walls and beams (`obstacle` lines). Every
/// chart of the catalogue with one asked for on every downbeat, the kinds
/// in turn, then played as the game would play it: as charted, MIRROR and
/// 1 HAND on either side (which keep the lines and move the targets), on
/// Easy always leaning, at LOW and FULL, standing and seated. The run keeps
/// only lines that fit: each is one that was asked for (MIRROR swaps the
/// walls, a seated player gets a wall for a beam), spaced as the setting
/// says, out of the first two bars and the last one; each is passed by a
/// person-shaped dodge that costs no shot, and hides no target.
#[test]
fn placed_obstacles_keep_their_rules_under_mirror_one_hand_and_low() {
    let beat = u64::from(PPQ);
    let turn = [Kind::WallLeft, Kind::Beam, Kind::WallRight];
    let (mut kept, mut moved) = ([0usize; 2], 0);
    for (name, c) in charts() {
        let end = c.notes.iter().map(|n| n.end_tick()).max().unwrap();
        let mut placed = c.clone();
        placed.obstacles = (0..=end / (4 * beat)).map(|bar| (bar * 4 * beat, turn[bar as usize % 3])).collect();
        placed.validate().unwrap();
        let leans = if c.difficulty == Difficulty::Easy { vec![Some(Hand::Left), Some(Hand::Right)] } else { vec![None] };
        let plays = [("as charted", placed.clone()), ("MIRROR", placed.mirrored()), ("1 HAND Left", placed.one_handed(Hand::Left)), ("1 HAND Right", placed.one_handed(Hand::Right))];
        let (first, last) = (c.notes[0].tick + 8 * beat, end.saturating_sub(4 * beat));
        for lean in leans {
            for (how, p) in &plays {
                assert_eq!(p.obstacles.len(), placed.obstacles.len(), "{name} {how}: the lines come through");
                for (k, level) in [Level::Low, Level::Full].into_iter().enumerate() {
                    for seated in [false, true] {
                        let arena = Arena { obstacles: level, seated, lean, ..Arena::default() };
                        let what = format!("{name} {how} lean {lean:?} {level:?} seated {seated}");
                        let j = Judge::new(p, RATE, arena);
                        let walls: Vec<&Obstacle> = j.obstacles().list().iter().filter(|o| !o.is_slug()).collect();
                        let ticks: Vec<u64> = walls
                            .iter()
                            .map(|o| {
                                let &(t, asked) = p.obstacles.iter().find(|(t, _)| p.tempo.tick_to_frame(*t, RATE) == o.frame).unwrap_or_else(|| panic!("{what}: none asked for at {}", o.frame));
                                assert!(o.kind == asked || seated && asked == Kind::Beam && o.kind != Kind::Beam, "{what}: {:?} for {asked:?}", o.kind);
                                assert!(!seated || o.clear == LEAN_SEATED_M, "{what}: seated players lean");
                                t
                            })
                            .collect();
                        let gap = spacing_beats(c.difficulty, level) * beat;
                        assert!(ticks.windows(2).all(|w| w[1] - w[0] >= gap), "{what}: {ticks:?}");
                        assert!(ticks.iter().all(|t| (first..=last).contains(t)), "{what}: in the first two bars or the last one");
                        assert!(walls.len() >= 2, "{what}: only {}", walls.len());
                        kept[k] += walls.len();
                        // Where 1 HAND moved the targets, other lines fit.
                        if how.starts_with("1 HAND") {
                            let base = Judge::new(&placed, RATE, arena);
                            moved += usize::from(base.obstacles().list() != j.obstacles().list());
                        }
                        dodge_passes(p, arena, &what);
                        in_sight_everywhere(&j, &what);
                    }
                }
            }
        }
    }
    assert!(kept[0] < kept[1], "LOW keeps fewer: {kept:?}");
    assert!(moved > 0, "1 HAND changes which lines fit somewhere");
}

/// Walls and beams ride in with the land (rules 39, GAME_DESIGN §2): each
/// covers `M_PER_BEAT` in the beat before it passes, so it stands still on
/// the ground. Under rules 38 the swung songs brought them at the slow
/// first eighth's pace (0.75x): they slid back over the land and came into
/// view a third early, and one passing on Second Wind's tempo step came at
/// the new tempo over the old land. Older runs still meet them so, and no
/// other song changes.
#[test]
fn walls_and_beams_ride_in_at_the_pace_of_the_land() {
    let beat_m = |c: &Chart, o: &Obstacle| {
        let beat = (c.tempo.beat_at_seconds(o.frame as f64 / f64::from(RATE))).round() as u64;
        o.distance(c.tempo.tick_to_frame((beat - 1) * u64::from(PPQ), RATE), RATE)
    };
    let mut slid: Vec<String> = Vec::new();
    for (name, c) in charts() {
        for seated in [false, true] {
            let now = Arena { obstacles: Level::Full, seated, ..Arena::default() };
            let walls = |a: Arena| Judge::new(&c, RATE, a).obstacles().list().iter().filter(|o| !o.is_slug()).copied().collect::<Vec<_>>();
            for o in walls(now) {
                assert!((beat_m(&c, &o) - M_PER_BEAT).abs() < 0.01, "{name} seated {seated}: {} m in its last beat", beat_m(&c, &o));
            }
            let song = c.song.clone();
            if walls(Arena { rules: EVEN_PACE_RULES - 1, ..now }).iter().any(|o| (beat_m(&c, o) - M_PER_BEAT).abs() > 0.01) && !slid.contains(&song) {
                slid.push(song);
            }
        }
    }
    slid.sort_unstable();
    assert_eq!(slid, ["moth-parade", "second-wind", "tin-carousel"]);
}

/// Walls and beams stand still on the land all the way in, not only in
/// their last beat: at every frame in view, one is `M_PER_BEAT` ahead for
/// each of the land's even beats (`TempoMap::even_beat_at_seconds`, which
/// the ride draws by) still to go. A wall keeps one pace, so this holds
/// only while no tempo step falls in its approach (rules 40,
/// `obstacle::steady_approach`). Under rules 39 one wall on Second Wind
/// Hard under 1 HAND, seated, passed seven beats after its step and slid
/// about a metre while far out. Checked on every song, way (MIRROR, 1
/// HAND, the Easy lean, NOTE SPEED), seat and level, whole and as ENDLESS
/// drops. Placed lines are held to it too (`authored::check`).
#[test]
fn walls_and_beams_stand_still_on_the_land() {
    let sets = ways().into_iter().chain(endless_drops().into_iter().map(|(w, _)| w));
    let (mut runs, mut walls, mut slid) = (0, 0, Vec::new());
    for w in sets {
        let c = &w.chart;
        let beats = |f: i64| c.tempo.even_beat_at_seconds(f as f64 / f64::from(RATE));
        let worst = |a: Arena| {
            let j = Judge::new(c, RATE, a);
            let list: Vec<Obstacle> = j.obstacles().list().iter().filter(|o| !o.is_slug()).copied().collect();
            let off = |o: &Obstacle, k: u32| {
                let f = o.frame - (VIEW_M * k as f32 / 24.0 / o.speed * RATE as f32).round() as i64;
                (o.distance(f, RATE) - M_PER_BEAT * (beats(o.frame) - beats(f)) as f32).abs()
            };
            (list.len(), list.iter().flat_map(|o| (0..=24).map(move |k| (o.kind, k, off(o, k)))).fold((None, 0, 0.0f32), |m, x| if x.2 > m.2 { (Some(x.0), x.1, x.2) } else { m }))
        };
        for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            let a = w.arena(level, seated);
            let (n, (kind, k, off)) = worst(a);
            assert!(off < 0.02, "{} {level:?} seated {seated}: {kind:?} {off} m off the land {k} m out", w.what);
            (runs, walls) = (runs + 1, walls + n);
            if worst(Arena { rules: STEADY_RULES - 1, ..a }).1 .2 >= 0.02 {
                slid.push(format!("{} {level:?} seated {seated}", w.what));
            }
        }
    }
    assert!(runs > 1000 && walls > 10_000, "{runs} runs, {walls} walls and beams");
    assert_eq!(slid, ["second-wind Hard 1 HAND Left Full seated true", "second-wind Hard 1 HAND Right Full seated true"]);
}

/// ENDLESS plays one DROP at a time and plans its walls and beams on that
/// drop's notes alone (`quest/src/app.rs`: "keeps its drop-local plan"),
/// so they fall on other beats than in the whole song, which the tests
/// above check. Each of [`ways`] cut to each of its song's drops, as
/// `menu/endless.rs` picks them: FADE leaves the chart as it is.
/// Each comes with its drop.
fn endless_drops() -> Vec<(Way, PracticeSection)> {
    ways()
        .into_iter()
        .flat_map(|w| {
            let drops: Vec<_> = practice::sections(&w.chart.song).into_iter().filter(|s| s.label.starts_with("DROP")).collect();
            drops.into_iter().map(move |s| {
                let way = Way {
                    what: format!("{} ENDLESS {}", w.what, s.label),
                    how: w.how.clone(),
                    chart: practice::section_chart(&w.chart, &s),
                    speed_pct: w.speed_pct,
                    lean: w.lean,
                };
                (way, s)
            })
        })
        .collect()
}

/// An ENDLESS drop's walls and beams stay on its beats, spaced out, clear
/// of its first two bars and its last one, and inside the drop, where the
/// run ends (`EndlessDrop` cuts it one beat after the drop). And the
/// drops do get some: at FULL standing, most of them.
#[test]
fn endless_drops_get_walls_and_beams_on_their_beats_inside_the_drop() {
    let beat = u64::from(PPQ);
    let (mut drops, mut with) = (0, 0);
    for (w, drop) in endless_drops().into_iter().filter(|(w, _)| w.how == "as charted" && w.lean != Some(Hand::Left)) {
        let c = &w.chart;
        let (Some(first), Some(end)) = (c.notes.first().map(|n| n.tick), c.notes.iter().map(|n| n.end_tick()).max()) else {
            panic!("{}: a drop without notes", w.what)
        };
        assert!(first >= drop.start_tick() && end < drop.end_tick(), "{}: notes outside the drop", w.what);
        for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            let j = Judge::new(c, RATE, w.arena(level, seated));
            let list: Vec<_> = j.obstacles().list().iter().filter(|o| !o.is_slug()).copied().collect();
            let ticks: Vec<u64> = list
                .iter()
                .map(|o| (first / beat..=end / beat).map(|b| b * beat).find(|&t| c.tempo.tick_to_frame(t, RATE) == o.frame).unwrap_or_else(|| panic!("{} {level:?}: off the beat or outside the drop at {}", w.what, o.frame)))
                .collect();
            let gap = spacing_beats(c.difficulty, level) * beat;
            assert!(ticks.windows(2).all(|t| t[1] - t[0] >= gap), "{} {level:?} seated {seated}: {ticks:?}", w.what);
            assert!(ticks.iter().all(|&t| t >= first + 8 * beat && t + 4 * beat <= end), "{} {level:?} seated {seated}: in the first two bars or the last one: {ticks:?}", w.what);
            if (level, seated) == (Level::Full, false) {
                drops += 1;
                with += usize::from(!list.is_empty());
            }
        }
    }
    assert!(drops > 0 && with * 2 > drops, "{with} of {drops} drops have walls or beams");
}

/// ENDLESS: a person-shaped dodge passes every wall, beam and slug of
/// every drop without costing a shot, in every way it is played.
#[test]
fn a_person_shaped_dodge_passes_every_endless_drop_obstacle() {
    for (w, _) in endless_drops().into_iter().filter(|(w, _)| w.speed_pct == 100) {
        for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            // Some dense drops have none (the count test above).
            if !Judge::new(&w.chart, RATE, w.arena(level, seated)).obstacles().list().is_empty() {
                dodge_passes(&w.chart, w.arena(level, seated), &format!("{} {level:?} seated {seated}", w.what));
            }
        }
    }
}

/// ENDLESS: short, early, wrong-way and still heads hit every obstacle of
/// each Expert drop, where ENDLESS spends most of its run.
#[test]
fn short_early_or_wrong_way_dodges_hit_every_endless_drop_obstacle() {
    for (w, _) in endless_drops().into_iter().filter(|(w, _)| w.how == "as charted" && w.chart.difficulty == Difficulty::Expert) {
        dodges_that_fail_hit(&w.chart, &w.what);
    }
}

/// ENDLESS: targets, shards and hold cursors stay in sight past each
/// drop's walls and beams, under every way and NOTE SPEED.
#[test]
fn endless_drop_targets_stay_in_sight_past_their_walls_and_beams() {
    for (w, _) in endless_drops() {
        for (level, seated) in LEVELS.into_iter().flat_map(|l| [(l, false), (l, true)]) {
            in_sight_everywhere(&Judge::new(&w.chart, RATE, w.arena(level, seated)), &format!("{} {level:?} seated {seated}", w.what));
        }
    }
}

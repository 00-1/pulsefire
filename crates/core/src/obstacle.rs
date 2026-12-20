//! Obstacles (GAME_DESIGN §2): walls to lean away from, beams to duck
//! under and slugs to shoot down or dodge (`slug`). They ride in with the land and pass the player on a beat. They are
//! not notes: a run's obstacles are worked out from its chart and arena, so
//! charts, their hashes and the notes' timing stay as they are, and a replay
//! finds the same ones again.
//!
//! The head decides, on the song clock: a player who was clear at any moment
//! of a short window round the beat has passed.

use crate::chart::{Chart, Difficulty};
use crate::geom::{ray_sphere, spherical, v3, Ray, Vec3};
use crate::judge::{Arena, Hold, Role, Target};
use crate::tempo::{TempoMap, PPQ};

mod slug;
pub use slug::{NORMAL_WITHOUT_SLUGS, SLUG_CLEAR_M, SLUG_M, SLUG_RADIUS_M};

/// OBSTACLES setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Level {
    #[default]
    Off,
    /// Half as many.
    Low,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Fills the left side: lean right.
    WallLeft,
    /// Fills the right side: lean left.
    WallRight,
    /// Overhead: duck.
    Beam,
    /// Flies at the head along this bearing, degrees: shoot it or move aside.
    Slug { az: i8, el: i8 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Obstacle {
    pub kind: Kind,
    /// Song frame at which it reaches the head: always on a beat.
    pub frame: i64,
    /// Metres per second.
    pub speed: f32,
    /// How far the head must move from where it rests, metres (the game
    /// sends head samples relative to that place).
    pub clear: f32,
}

/// Lean standing and seated, and drop of the head under a beam, metres.
/// Seated players get walls instead of beams.
pub const LEAN_M: f32 = 0.18;
pub const LEAN_SEATED_M: f32 = 0.12;
pub const DUCK_M: f32 = 0.18;
/// The drawn edge is this much kinder than the judged one, so a head that
/// looks clear is clear: half a head beside a wall, its crown under a beam.
pub const EDGE_M: f32 = 0.10;
/// Metres the land rides per beat (`terrain::RIDE_M_PER_BEAT`).
pub const M_PER_BEAT: f32 = 3.0;
/// Distance at which one comes into view.
pub const VIEW_M: f32 = 24.0;
/// The head may be clear from this long before the beat to this long after.
pub const BEFORE_MS: u32 = 80;
pub const AFTER_MS: u32 = 20;
/// Targets due this long before an obstacle's beat or later are in plain
/// sight for a player who has moved, from `SEEN_MS` before they are due.
const CLEAR_BEFORE_MS: i64 = 550;
const SEEN_MS: i64 = 120;
/// Rules from which the planner looks up to three beats ahead for another
/// kind rather than repeat the last one.
pub const VARIETY_RULES: u16 = 34;
/// Rules from which an obstacle rides in at its beat's average pace (one
/// `M_PER_BEAT` per beat), like the land. Before, it took the tempo at its
/// tick, which in a swung song is the slow first eighth: 0.75x, so walls
/// and beams slid back over the ground and came into view early.
pub const EVEN_PACE_RULES: u16 = 39;
/// Rules from which no wall or beam rides in across a tempo step
/// ([`steady_approach`]). Before, one could pass in the eight beats after
/// Second Wind's step (Hard under 1 HAND, seated): at the new pace over
/// land still at the old one, it slid along the ground by up to a metre.
pub const STEADY_RULES: u16 = 40;

/// Whether the land keeps one pace for the whole approach of one passing on
/// `tick` (`VIEW_M`, `M_PER_BEAT` a beat): it rides in at its own beat's
/// [`pace`] all the way, so it stands still on the ground only then.
pub fn steady_approach(tick: u64, tempo: &TempoMap, rules: u16) -> bool {
    let beat = u64::from(PPQ);
    let now = pace(tick, tempo, rules);
    // Each earlier beat of the approach, by its end.
    (1..(VIEW_M / M_PER_BEAT).ceil() as u64).filter_map(|k| tick.checked_sub(k * beat)).all(|end| (pace(end, tempo, rules) - now).abs() <= now * 1e-4)
}

/// Metres per second at which one passing on `tick` rides in under `rules`.
pub fn pace(tick: u64, tempo: &TempoMap, rules: u16) -> f32 {
    if rules < EVEN_PACE_RULES {
        return M_PER_BEAT * tempo.bpm_at(tick) as f32 / 60.0;
    }
    // The beat that brings it in, or the first one for one on beat 0.
    let from = tick.saturating_sub(u64::from(PPQ));
    let beat = tempo.tick_to_seconds(from + u64::from(PPQ)) - tempo.tick_to_seconds(from);
    (f64::from(M_PER_BEAT) / beat) as f32
}

impl Obstacle {
    /// One that passes on `tick`, at the pace of the land there.
    pub fn at(kind: Kind, tick: u64, tempo: &TempoMap, rate: u32, seated: bool) -> Obstacle {
        Obstacle::under(kind, tick, tempo, rate, seated, crate::judge::RULES)
    }
    /// [`Obstacle::at`] as a run under `rules` meets it.
    fn under(kind: Kind, tick: u64, tempo: &TempoMap, rate: u32, seated: bool, rules: u16) -> Obstacle {
        Obstacle {
            kind,
            frame: tempo.tick_to_frame(tick, rate),
            speed: pace(tick, tempo, rules),
            clear: match (kind, seated) {
                (Kind::Beam, _) => DUCK_M,
                (Kind::Slug { .. }, false) => SLUG_CLEAR_M,
                (_, true) => LEAN_SEATED_M,
                _ => LEAN_M,
            },
        }
    }
    pub fn is_slug(&self) -> bool {
        matches!(self.kind, Kind::Slug { .. })
    }
    /// Whether a head at `at` (metres from its place at the start) touches it.
    pub fn blocks(&self, at: Vec3) -> bool {
        match self.kind {
            Kind::WallLeft => at.x < self.clear,
            Kind::WallRight => at.x > -self.clear,
            Kind::Beam => at.y > -self.clear,
            Kind::Slug { .. } => self.margin(at) < 0.0,
        }
    }
    /// Metres a head at `at` is past the judged edge on the open side:
    /// below zero exactly while it touches (`blocks`).
    pub fn margin(&self, at: Vec3) -> f32 {
        match self.kind {
            Kind::WallLeft => at.x - self.clear,
            Kind::WallRight => -at.x - self.clear,
            Kind::Beam => -at.y - self.clear,
            Kind::Slug { .. } => crate::geom::length(at.x, at.y) - self.clear,
        }
    }
    /// Metres in front of the head at song frame `frame` (negative: behind).
    /// Saturates: the clock turns a garbage stamp into `i64::MIN`, and a wall
    /// must then stay far ahead, not wrap round to behind (or into view).
    pub fn distance(&self, frame: i64, rate: u32) -> f32 {
        self.frame.saturating_sub(frame) as f32 / rate as f32 * self.speed
    }
    /// Where a player goes to pass it, with 6 cm to spare.
    pub fn way_out(&self) -> Vec3 {
        let m = self.clear + 0.06;
        match self.kind {
            Kind::WallLeft => v3(m, 0.0, 0.0),
            Kind::WallRight => v3(-m, 0.0, 0.0),
            Kind::Beam => v3(0.0, -m, 0.0),
            // Away from the side it comes from.
            Kind::Slug { az, .. } => v3(if az > 0 { -m } else { m }, 0.0, 0.0),
        }
    }
    /// Whether a head that has moved out of the way sees a target at these
    /// angles past it, `strike` metres out, with the obstacle `ahead` metres
    /// in front: not behind the wall, not above the beam's edge.
    fn leaves_open(&self, az: f32, el: f32, ahead: f32, strike: f32) -> bool {
        if ahead < 0.4 {
            return true; // gone from view
        }
        let (at, to) = (self.way_out(), spherical(az, el, strike, 0.0));
        // Where the line of sight crosses the obstacle, and the target's size there.
        let k = ahead / (-to.z).max(1.0);
        let (x, y, size) = (at.x + (to.x - at.x) * k, at.y + (to.y - at.y) * k, 0.2 * k);
        let edge = self.clear - EDGE_M;
        match self.kind {
            Kind::WallLeft => x - size >= edge,
            Kind::WallRight => x + size <= -edge,
            Kind::Beam => y + size <= -edge,
            Kind::Slug { .. } => true, // `slug::plan` keeps it off the targets
        }
    }
}

/// Beats from one obstacle to the next at the least.
pub fn spacing_beats(d: Difficulty, level: Level) -> u64 {
    let full = match d {
        Difficulty::Easy => 32,
        Difficulty::Normal => 24,
        Difficulty::Hard => 16,
        Difficulty::Expert => 12,
    };
    if level == Level::Low { 2 * full } else { full }
}

/// The run's obstacles in song order. Each comes on a beat, the downbeat if
/// possible, where every target near it stays on its open side. A chart
/// that places its own gets those instead ([`authored`]).
pub(crate) fn plan(chart: &Chart, targets: &[Target], holds: &[Hold], rate: u32, arena: &Arena) -> Vec<Obstacle> {
    let mut out: Vec<Obstacle> = Vec::new();
    let (Some(first), Some(last)) = (chart.notes.first(), chart.notes.iter().map(|n| n.end_tick()).max()) else { return out };
    let (seated, level) = (arena.seated, arena.obstacles);
    if level == Level::Off {
        return out;
    }
    let beat = u64::from(PPQ);
    let gap = spacing_beats(chart.difficulty, level) * beat;
    let place = Place { chart, targets, holds, rate, strike: arena.strike, seated, rules: arena.rules };
    // The first one leaves the player two bars of targets; none comes in the
    // last bar, so the run never ends with one still on its way.
    let (from, to) = (first.tick + 8 * beat, last.saturating_sub(4 * beat));
    if !chart.obstacles.is_empty() {
        return slug::between(authored(chart, &place, from..=to, gap), &place, arena.rules);
    }
    let mut tick = from.next_multiple_of(4 * beat);
    let mut waited = 0;
    while tick <= to {
        // Off the downbeat only after a bar of waiting.
        let found = (tick % (4 * beat) == 0 || waited >= 4)
            .then(|| place.at(tick, kinds(chart.seed as u32, out.len() as u32, out.last().map(|o| o.kind), seated)))
            .flatten()
            .map(|o| (tick, o));
        // The same side again only if no other kind fits in the next three
        // beats (rules 34 on): a lean the same way over and over stops
        // reading as a dodge.
        let found = match (found, out.last()) {
            (Some((_, o)), Some(l)) if o.kind == l.kind && arena.rules >= VARIETY_RULES => {
                let other: Vec<Kind> = kinds(chart.seed as u32, out.len() as u32, None, seated).into_iter().filter(|&k| k != l.kind).collect();
                (1..=3).map(|b| tick + b * beat).filter(|&t| t <= to).find_map(|t| place.at(t, other.clone()).map(|o| (t, o))).or(found)
            }
            _ => found,
        };
        if let Some((at, o)) = found {
            out.push(o);
            tick = (at + gap).next_multiple_of(4 * beat);
            waited = 0;
        } else {
            tick += beat;
            waited += 1;
        }
    }
    slug::between(out, &place, arena.rules)
}

/// A chart's own obstacles (`obstacle` lines), kept by the same rules as
/// worked-out ones: inside `span`, at least `gap` after the last one kept
/// (so OBSTACLES LOW keeps about every second one), and never hiding a
/// target. A seated player gets a wall that fits in place of a beam.
fn authored(chart: &Chart, place: &Place, span: std::ops::RangeInclusive<u64>, gap: u64) -> Vec<Obstacle> {
    let mut out: Vec<Obstacle> = Vec::new();
    let mut kept: Option<u64> = None;
    for &(tick, kind) in chart.obstacles.iter().filter(|(t, _)| span.contains(t)) {
        if kept.is_some_and(|k| tick < k + gap) {
            continue;
        }
        let try_kinds = match (kind, place.seated) {
            (Kind::Beam, true) => kinds(chart.seed as u32, out.len() as u32, out.last().map(|o| o.kind), true),
            _ => vec![kind],
        };
        if let Some(o) = place.at(tick, try_kinds) {
            out.push(o);
            kept = Some(tick);
        }
    }
    out
}

/// What decides whether an obstacle fits on a beat.
struct Place<'a> {
    chart: &'a Chart,
    targets: &'a [Target],
    holds: &'a [Hold],
    rate: u32,
    strike: f32,
    seated: bool,
    rules: u16,
}

impl Place<'_> {
    /// The first of `kinds` that can pass on `tick`, if any.
    fn at(&self, tick: u64, kinds: Vec<Kind>) -> Option<Obstacle> {
        let (chart, rate) = (self.chart, self.rate);
        let frame = chart.tempo.tick_to_frame(tick, rate);
        let ms = |m: i64| m * i64::from(rate) / 1000;
        // Twins take both hands and the end of a hold its timing: neither
        // shares its beat with a dodge.
        let half = ((60.0 / chart.tempo.bpm_at(tick)) as f32 * rate as f32 / 2.0) as i64;
        let on_beat = |f: i64| (f - frame).abs() < half;
        if self.targets.iter().any(|t| matches!(t.role, Role::TwinHalf { .. }) && on_beat(t.frame)) || self.holds.iter().any(|h| on_beat(h.end)) {
            return None;
        }
        if self.rules >= STEADY_RULES && !steady_approach(tick, &chart.tempo, self.rules) {
            return None;
        }
        let early = frame - ms(CLEAR_BEFORE_MS);
        let fits = |o: &Obstacle| {
            let open = |due: i64, az, el| o.leaves_open(az, el, o.distance(due - ms(SEEN_MS), rate), self.strike);
            self.targets.iter().filter(|t| t.frame >= early && t.frame <= frame).all(|t| open(t.frame, t.az, t.el))
                && self.holds.iter().filter(|h| h.end >= early && h.start <= frame).all(|h| h.path.iter().all(|&(az, el)| open(h.start.max(early), az, el)))
        };
        kinds.into_iter().map(|kind| Obstacle::under(kind, tick, &chart.tempo, rate, self.seated, self.rules)).find(fits)
    }
}

/// What to try for obstacle `n`, best first: not the last one again if
/// anything else fits. Seated: walls only.
fn kinds(seed: u32, n: u32, last: Option<Kind>, seated: bool) -> Vec<Kind> {
    let h = (seed ^ n.wrapping_mul(0x9E37_79B9)).wrapping_mul(0x85EB_CA6B) >> 16;
    let mut v = vec![Kind::WallLeft, Kind::WallRight, Kind::Beam];
    v.rotate_left(h as usize % 3);
    if seated {
        v.retain(|&k| k != Kind::Beam);
    }
    if let Some(i) = v.iter().position(|&k| Some(k) == last) {
        let k = v.remove(i);
        v.push(k);
    }
    v
}

/// Follows the head past a run's obstacles. The judge has one for the score;
/// the game keeps a second for feedback that does not wait for late input.
#[derive(Clone, Debug, Default)]
pub struct Tracker {
    list: Vec<Obstacle>,
    next: usize,
    /// Head samples in the current window, and whether one of them was clear.
    seen: bool,
    clear: bool,
    before: i64,
    after: i64,
}

impl Tracker {
    pub(crate) fn new(list: Vec<Obstacle>, rate: u32) -> Tracker {
        let ms = |m: u32| i64::from(m) * i64::from(rate) / 1000;
        Tracker { list, next: 0, seen: false, clear: false, before: ms(BEFORE_MS), after: ms(AFTER_MS) }
    }
    pub fn list(&self) -> &[Obstacle] {
        &self.list
    }
    /// First undecided index in `list`, or its length at the end.
    pub fn next_index(&self) -> usize {
        self.next
    }
    /// The next one to be decided.
    pub fn current(&self) -> Option<&Obstacle> {
        self.list.get(self.next)
    }
    /// Where a simulated player's head is at `frame`, from its place at the
    /// start: moving out of the way in the second before one passes.
    pub fn dodge(&self, frame: i64, rate: u32) -> Vec3 {
        let Some(o) = self.current() else { return Vec3::ZERO };
        let secs = o.frame.saturating_sub(frame) as f32 / rate as f32;
        o.way_out() * if secs < -0.03 { 0.0 } else { ((1.0 - secs) * 2.0).clamp(0.0, 1.0) }
    }
    /// Whether a head sample at `frame` counts for the current obstacle.
    pub fn wants(&self, frame: i64) -> bool {
        self.current().is_some_and(|o| (o.frame - self.before..=o.frame + self.after).contains(&frame))
    }
    /// The head at song frame `frame`, relative to its place at the start.
    pub fn sample(&mut self, frame: i64, at: Vec3) {
        if self.wants(frame) {
            self.seen = true;
            self.clear |= !self.list[self.next].blocks(at);
        }
    }
    /// Has a tracked pose cleared this crossing? None until the first
    /// sample in the window. Once clear, returning early cannot undo it.
    pub fn tracked_clear(&self) -> Option<bool> {
        self.seen.then_some(self.clear)
    }
    /// A shot along `ray` at `frame`: the slug it brings down, if one is in
    /// the air, and where. It then counts as passed.
    pub(crate) fn shoot(&mut self, frame: i64, ray: Ray, head: Vec3, scale: f32, rate: u32) -> Option<(Obstacle, Vec3)> {
        let o = *self.current()?;
        if frame > o.frame - self.before {
            return None;
        }
        let pos = head + o.slug_at(frame, rate)?;
        ray_sphere(ray, pos, SLUG_RADIUS_M * scale)?;
        self.next += 1;
        (self.seen, self.clear) = (false, false);
        Some((o, pos))
    }
    /// Last frame that can still change the current obstacle.
    pub fn closes(&self) -> Option<i64> {
        self.current().map(|o| o.frame + self.after)
    }
    /// Decide the current obstacle: it and whether it was hit. An untracked
    /// head never hits one.
    pub fn close(&mut self) -> Option<(Obstacle, bool)> {
        let o = *self.current()?;
        let hit = self.seen && !self.clear;
        self.next += 1;
        (self.seen, self.clear) = (false, false);
        Some((o, hit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Hand, Note, NoteKind};
    use crate::judge::{Input, InputKind, Judge, Judgement, Outcome, Part};
    use crate::replay::{Replay, ReplayError};
    use crate::score::ScoreState;

    const RATE: u32 = 48_000;

    /// A tap every second beat for 40 bars, in column `col` and row `row`.
    fn chart(difficulty: Difficulty, col: u8, row: f32) -> Chart {
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty,
            seed: 7,
            tempo: TempoMap::constant(120_000),
            lead: None,
            windows_ms: None,
            radius: None,
            notes: (0..80).map(|k| Note::tap(k, u64::from(k) * 960, NoteKind::Any, col, row)).collect(),
            obstacles: Vec::new(),
        }
    }

    fn arena(level: Level, seated: bool) -> Arena {
        Arena { obstacles: level, seated, ..Arena::default() }
    }

    fn head(frame: i64, arena: &Arena, at: Vec3) -> Input {
        Input::head(frame, arena.head + at)
    }

    /// Plays every obstacle with the head at `at(obstacle)`, 90 times a second.
    fn run(j: &mut Judge, at: impl Fn(&Obstacle) -> Vec3) -> (Vec<Outcome>, Vec<Input>) {
        let (list, a) = (j.obstacles().list().to_vec(), j.arena);
        let mut inputs = Vec::new();
        for o in &list {
            for k in -20..20 {
                inputs.push(head(o.frame + k * 533, &a, at(o)));
            }
        }
        let mut out = Vec::new();
        for i in &inputs {
            j.update_inputs(std::slice::from_ref(i), i.frame, &mut out);
        }
        j.update_inputs(&[], j.last_frame() + i64::from(RATE), &mut out);
        out.retain(|o| o.part == Part::Obstacle);
        (out, inputs)
    }

    #[test]
    fn they_ride_in_at_the_pace_of_their_beat_even_when_swung() {
        use crate::tempo::TempoChange;
        let beat = u64::from(PPQ);
        // 2:1 eighths at 120 BPM, as a swung song's map.
        let swung = TempoMap::new(&(0..64).map(|i| TempoChange { tick: i * beat / 2, bpm_milli: if i % 2 == 0 { 90_000 } else { 180_000 } }).collect::<Vec<_>>()).unwrap();
        for tick in [0, beat, 8 * beat, 20 * beat] {
            assert!((pace(tick, &swung, crate::judge::RULES) - 6.0).abs() < 1e-4, "{tick}");
            assert!((pace(tick, &swung, EVEN_PACE_RULES - 1) - 4.5).abs() < 1e-4, "older runs keep the first eighth's pace");
        }
        let straight = TempoMap::constant(120_000);
        assert_eq!(pace(8 * beat, &straight, crate::judge::RULES), pace(8 * beat, &straight, EVEN_PACE_RULES - 1));
        // Across a tempo change, the beat that brings it in.
        let step = TempoMap::new(&[TempoChange { tick: 0, bpm_milli: 120_000 }, TempoChange { tick: 8 * beat, bpm_milli: 180_000 }]).unwrap();
        assert!((pace(8 * beat, &step, crate::judge::RULES) - 6.0).abs() < 1e-4);
        assert!((pace(9 * beat, &step, crate::judge::RULES) - 9.0).abs() < 1e-4);
        // An approach of eight beats: steady on the step and from eight
        // beats after it on, not in between. A swung map is steady.
        let steady = |b: u64| steady_approach(b * beat, &step, crate::judge::RULES);
        assert!(steady(8) && steady(16) && steady(30) && (9..16).all(|b| !steady(b)));
        assert!((0..30).all(|b| steady_approach(b * beat, &swung, crate::judge::RULES)));
    }

    #[test]
    fn levels_and_difficulties_set_how_many_there_are() {
        let n = |d, l| Judge::new(&chart(d, 3, 2.0), RATE, arena(l, false)).obstacles().list().len();
        for d in Difficulty::ALL {
            assert_eq!(n(d, Level::Off), 0);
            assert!(n(d, Level::Low) >= 1 && n(d, Level::Low) < n(d, Level::Full), "{d:?}");
        }
        assert!(n(Difficulty::Easy, Level::Full) < n(Difficulty::Expert, Level::Full));
    }

    #[test]
    fn they_come_on_beats_and_never_hide_a_target() {
        // Left column, low: only a wall on the right or a beam fits.
        let j = Judge::new(&chart(Difficulty::Expert, 0, 1.0), RATE, arena(Level::Full, false));
        let l = j.obstacles().list();
        assert!(l.iter().all(|o| o.frame % 24_000 == 0 && o.kind != Kind::WallLeft), "{l:?}");
        assert!(l.iter().any(|o| o.kind == Kind::Beam) && l.iter().any(|o| o.kind == Kind::WallRight));
        // High on the right: only a wall on the left.
        let j = Judge::new(&chart(Difficulty::Expert, 6, 4.0), RATE, arena(Level::Full, false));
        assert!(!j.obstacles().list().is_empty() && j.obstacles().list().iter().all(|o| o.kind == Kind::WallLeft || o.is_slug()));
    }

    #[test]
    fn seated_players_never_duck_and_lean_less() {
        let j = Judge::new(&chart(Difficulty::Expert, 3, 1.0), RATE, arena(Level::Full, true));
        let l = j.obstacles().list();
        assert!(l.len() > 4 && l.iter().all(|o| o.kind != Kind::Beam && o.clear == LEAN_SEATED_M));
        let walls: Vec<_> = l.iter().filter(|o| !o.is_slug()).collect();
        assert!(walls.windows(2).all(|w| w[0].kind != w[1].kind), "sides take turns");
    }

    #[test]
    fn moving_out_of_the_way_passes_and_standing_still_does_not() {
        let c = chart(Difficulty::Hard, 3, 2.0);
        for seated in [false, true] {
            let mut j = Judge::new(&c, RATE, arena(Level::Full, seated));
            let n = j.obstacles().list().len();
            let (out, _) = run(&mut j, |o| o.way_out());
            assert!(n > 3 && out.len() == n && out.iter().all(|o| o.judgement == Judgement::MinePassed));
            let mut j = Judge::new(&c, RATE, arena(Level::Full, seated));
            let (out, _) = run(&mut j, |_| Vec3::ZERO);
            assert!(out.len() == n && out.iter().all(|o| o.judgement == Judgement::MineHit));
            // The wrong way is no better.
            let mut j = Judge::new(&c, RATE, arena(Level::Full, seated));
            let (out, _) = run(&mut j, |o| o.way_out() * -1.0);
            // (A slug can be dodged to either side.)
            assert!(out.iter().zip(j.obstacles().list()).all(|(o, w)| w.is_slug() || o.judgement == Judgement::MineHit));
        }
    }

    #[test]
    fn tracked_clearance_persists_only_for_the_current_window() {
        let beam = Obstacle { kind: Kind::Beam, frame: 48_000, speed: 6.0, clear: DUCK_M };
        let mut t = Tracker::new(vec![beam, Obstacle { frame: 144_000, ..beam }], RATE);
        t.sample(0, beam.way_out());
        assert_eq!(t.tracked_clear(), None);
        t.sample(47_000, Vec3::ZERO);
        assert_eq!(t.tracked_clear(), Some(false));
        t.sample(48_000, beam.way_out());
        t.sample(48_500, Vec3::ZERO);
        assert_eq!(t.tracked_clear(), Some(true));
        assert_eq!(t.close(), Some((beam, false)));
        assert_eq!(t.tracked_clear(), None);
    }

    #[test]
    fn a_clear_moment_in_the_window_is_enough_and_one_outside_is_not() {
        let o = Obstacle { kind: Kind::Beam, frame: 48_000, speed: 6.0, clear: DUCK_M };
        let hit = |clear_at: i64| {
            let mut t = Tracker::new(vec![o], RATE);
            for k in -20..20 {
                let f = o.frame + k * 480;
                t.sample(f, if f == clear_at { o.way_out() } else { Vec3::ZERO });
            }
            t.close().unwrap().1
        };
        assert!(!hit(48_000) && !hit(48_000 - 80 * 48) && !hit(48_000 + 20 * 48));
        assert!(hit(48_000 - 90 * 48) && hit(48_000 + 30 * 48));
        // No tracked head: nothing to hit.
        assert_eq!(Tracker::new(vec![o], RATE).close(), Some((o, false)));
    }

    #[test]
    fn a_hit_costs_the_combo_and_life_and_a_pass_gives_points() {
        let at = |judgement| Outcome { note_id: None, judgement, error: 0, hand: None, frame: 0, target_frame: 0, pos: Vec3::ZERO, part: Part::Obstacle, bullseye: false };
        let mut s = ScoreState::new(Difficulty::Normal, false);
        (s.combo, s.streak) = (12, 12);
        s.apply(&at(Judgement::MinePassed));
        assert_eq!((s.combo, s.score, s.obstacles_passed, s.full_combo()), (12, 200, 1, true));
        let life = s.health;
        s.apply(&at(Judgement::MineHit));
        assert_eq!((s.combo, s.streak, s.obstacles_hit, s.mine_hit, s.full_combo()), (0, 0, 1, 0, false));
        assert!(s.health < life && s.accuracy() == 1.0);
    }

    #[test]
    fn replays_meet_the_same_obstacles_the_same_way() {
        let c = chart(Difficulty::Hard, 3, 2.0);
        let a = arena(Level::Low, false);
        let mut j = Judge::new(&c, RATE, a);
        // Hits every second one.
        let mid = j.obstacles().list()[0].frame;
        let (out, inputs) = run(&mut j, |o| if o.frame == mid { Vec3::ZERO } else { o.way_out() });
        let mut r = Replay::new(&c, RATE, &a, true);
        r.record(&inputs);
        let back = Replay::from_bytes(&r.to_bytes()).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.arena().obstacles, Level::Low);
        let (score, mut again) = back.play_back(&c).unwrap();
        again.retain(|o| o.part == Part::Obstacle);
        assert_eq!(again, out);
        assert_eq!((score.obstacles_hit, score.obstacles_passed as usize), (1, out.len() - 1));
        // A run without them still writes a file older builds read.
        assert_eq!(Replay::new(&c, RATE, &arena(Level::Off, false), true).to_bytes()[4], 5);
        assert_eq!(r.to_bytes()[4], 7);
        // Files that older builds wrote cannot hold head records or the flag.
        let mut b = r.to_bytes();
        b[4] = 6;
        assert!(matches!(Replay::from_bytes(&b), Err(ReplayError::BadFlags(_))));
    }

    #[test]
    fn saved_dodge_markers_must_answer_the_current_wall() {
        let c = chart(Difficulty::Normal, 3, 2.0);
        let a = arena(Level::Full, false);
        let j = Judge::new(&c, RATE, a);
        let wait = j.dodge_sync(j.last_frame(), false).unwrap();
        let ready = Input { kind: InputKind::DodgeReady, ..wait };
        let track = |events: &[Input]| {
            let mut r = Replay::new(&c, RATE, &a, true);
            r.record(events);
            Replay::from_bytes(&r.to_bytes()).unwrap()
        };
        let mut late = track(&[]);
        late.record_pause(wait.frame + i64::from(RATE));
        let sync = late.inputs[0];
        for (events, bad) in [
            (vec![ready], 0),
            (vec![wait, wait], 1),
            (vec![wait, ready, wait, ready], 2),
            (vec![wait, Input { frame: wait.frame + 1, ..ready }], 1),
            (vec![sync, wait, ready], 1),
            (vec![wait, sync], 0),
        ] {
            let mut r = track(&events);
            assert_eq!(r.verify_best(&c, 0), Err(ReplayError::BadRecord(bad)));
            assert_eq!(r.verify_saved(&c, None), Err(ReplayError::BadRecord(bad)));
        }

        let interrupted = track(&[wait]);
        assert!(interrupted.play_back(&c).is_ok());

        // A pause may separate the two markers. File order beats timestamps.
        let mut r = track(&[wait, sync, ready]);
        let (score, out) = r.play_back(&c).unwrap();
        assert_eq!(out.iter().filter(|o| o.part == Part::Obstacle).count(), j.obstacles().list().len());
        assert_eq!(r.verify_best(&c, score.score).unwrap(), out);
    }

    #[test]
    fn only_the_dodge_waits_for_a_late_display_and_the_replay_keeps_its_order() {
        // One wall and a tap on the same beat. A press at +80 ms
        // advances beyond the normal +70 ms obstacle deadline.
        let mut c = chart(Difficulty::Normal, 3, 2.0);
        c.notes.truncate(8);
        let a = arena(Level::Full, false);
        let mut j = Judge::new(&c, RATE, a);
        let wall = *j.obstacles().current().unwrap();
        let shot = wall.frame + 80 * 48;
        let t = *j.targets().iter().find(|t| t.frame == wall.frame).unwrap();
        let dir = j.position(&t, shot) - a.head;
        let press = Input { frame: shot, hand: Hand::Right, kind: InputKind::Press, ray: crate::geom::Ray { origin: a.head, dir } };
        let blocked = head(wall.frame - 60 * 48, &a, Vec3::ZERO);
        let last = head(j.obstacles().closes().unwrap(), &a, wall.way_out());
        let mut out = Vec::new();
        let mut recording = Replay::new(&c, RATE, &a, true);
        assert_eq!(j.dodge_sync(shot, true), None);
        let wait = j.dodge_sync(shot, false).unwrap();
        let batch = [blocked, wait, press];
        j.update_inputs(&batch, shot, &mut out);
        recording.record(&batch);
        assert!(out.iter().any(|o| o.note_id == Some(t.id) && o.judgement == Judgement::Good));
        assert!(out.iter().all(|o| o.part != Part::Obstacle));
        assert_eq!(j.dodge_sync(shot, false), None);
        j.update_inputs(&[], wall.frame + 150 * 48, &mut out);
        assert!(out.iter().all(|o| o.part != Part::Obstacle));
        let ready = j.dodge_sync(wall.frame + 170 * 48, true).unwrap();
        let batch = [last, ready];
        if let Some(sync) = j.catch_up(&batch) {
            recording.record(&[sync]);
        }
        recording.record(&batch);
        j.update_inputs(&batch, wall.frame + 170 * 48, &mut out);
        assert_eq!(out.last().unwrap().judgement, Judgement::MinePassed);
        j.update_inputs(&[], j.last_frame() + i64::from(RATE), &mut out);
        let mut bytes = recording.to_bytes();
        assert_eq!(bytes[4], 8);
        let replay = Replay::from_bytes(&bytes).unwrap();
        assert_eq!(replay.play_back(&c).unwrap().1, out);
        bytes[4] = 7;
        assert!(matches!(Replay::from_bytes(&bytes), Err(ReplayError::BadRecord(_))));

        // The same legacy file must still charge the hit at the press.
        let mut old = Judge::new(&c, RATE, Arena { rules: 17, ..a });
        assert_eq!(old.dodge_sync(shot, false), None);
        out.clear();
        old.update_inputs(&[blocked, press], shot, &mut out);
        old.update_inputs(&[last], wall.frame + 170 * 48, &mut out);
        assert!(out.iter().any(|o| o.part == Part::Obstacle && o.judgement == Judgement::MineHit));
    }

    #[test]
    fn a_backdated_press_after_a_delayed_collision_cannot_move_before_it_in_watch() {
        let mut c = chart(Difficulty::Normal, 3, 2.0);
        c.notes.truncate(8);
        let a = arena(Level::Full, false);
        let mut j = Judge::new(&c, RATE, a);
        let wall = *j.obstacles().current().unwrap();
        let t = *j.targets().iter().find(|t| t.frame == wall.frame).unwrap();
        let at = |ms: i64| wall.frame + ms * 48;
        let mut recording = Replay::new(&c, RATE, &a, true);
        let mut out = Vec::new();
        let mut poll = |j: &mut Judge, batch: &[Input], now| {
            if let Some(sync) = j.catch_up(batch) {
                recording.record(&[sync]);
            }
            recording.record(batch);
            j.update_inputs(batch, now, &mut out);
        };
        // The right release has taken both judges past the ordinary
        // deadline. The display is still 110 ms behind the trigger clock.
        let release = Input { hand: Hand::Right, kind: InputKind::Release, ..Input::head(at(100), a.head) };
        let wait = j.dodge_sync(at(100), false).unwrap();
        poll(&mut j, &[head(at(-10), &a, Vec3::ZERO), wait, release], at(100));
        let ready = j.dodge_sync(at(140), true).unwrap();
        poll(&mut j, &[ready], at(140));
        let dir = j.position(&t, at(40)) - a.head;
        let press = Input { frame: at(40), hand: Hand::Left, kind: InputKind::Press, ray: crate::geom::Ray { origin: a.head, dir } };
        poll(&mut j, &[press], at(150));
        let end = j.last_frame() + i64::from(RATE);
        poll(&mut j, &[], end);
        let keep = |v: &[Outcome]| v.iter()
            .filter(|o| o.part == Part::Obstacle || o.note_id == Some(t.id))
            .map(|o| o.judgement)
            .collect::<Vec<_>>();
        assert_eq!(keep(&out), [Judgement::MineHit, Judgement::Great]);
        let mut saved = Replay::from_bytes(&recording.to_bytes()).unwrap();
        assert_eq!(keep(&saved.play_back(&c).unwrap().1), keep(&out));
        saved.header.rules = 18;
        assert_eq!(keep(&saved.play_back(&c).unwrap().1), [Judgement::Great, Judgement::MineHit]);
    }

    #[test]
    fn head_samples_do_not_hurry_notes_along() {
        let c = chart(Difficulty::Hard, 3, 2.0);
        let mut j = Judge::new(&c, RATE, arena(Level::Full, false));
        let o = j.obstacles().list()[0];
        let t = *j.targets().iter().find(|t| t.frame == o.frame).unwrap();
        let aim = j.position(&t, t.frame) - j.arena.head;
        let mut out = Vec::new();
        let batch = [head(o.frame, &j.arena, Vec3::ZERO), Input { frame: t.frame, hand: Hand::Left, kind: InputKind::Press, ray: crate::geom::Ray { origin: j.arena.head, dir: aim } }];
        j.update_inputs(&batch, o.frame + 2_400, &mut out);
        assert!(out.iter().any(|x| x.note_id == Some(t.id) && x.judgement == Judgement::Perfect));
    }
}

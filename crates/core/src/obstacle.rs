//! Obstacles (GAME_DESIGN §2): walls to lean away from and beams to duck
//! under. They ride in with the land and pass the player on a beat. They are
//! not notes: a run's obstacles are worked out from its chart and arena, so
//! charts, their hashes and the notes' timing stay as they are, and a replay
//! finds the same ones again. An authored chart may place them by hand
//! instead (`obstacle` lines, [`Placed`]).
//!
//! The head decides, on the song clock: a player who was clear at any moment
//! of a short window round the beat has passed.

use crate::chart::{Chart, Difficulty};
use crate::geom::{spherical, v3, Vec3};
use crate::judge::{Arena, Hold, Role, Target};
use crate::tempo::{TempoMap, PPQ};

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
}

impl Kind {
    /// Its name in a chart's `obstacle` line.
    pub fn name(self) -> &'static str {
        match self {
            Kind::WallLeft => "wall-left",
            Kind::WallRight => "wall-right",
            Kind::Beam => "beam",
        }
    }
    pub fn from_name(s: &str) -> Option<Kind> {
        [Kind::WallLeft, Kind::WallRight, Kind::Beam].into_iter().find(|k| k.name() == s)
    }
}

/// An obstacle placed by hand in a chart (`obstacle <tick> <kind>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed {
    pub tick: u64,
    pub kind: Kind,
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

impl Obstacle {
    /// One that passes on `tick`, at the pace of the land there.
    pub fn at(kind: Kind, tick: u64, tempo: &TempoMap, rate: u32, seated: bool) -> Obstacle {
        Obstacle {
            kind,
            frame: tempo.tick_to_frame(tick, rate),
            speed: M_PER_BEAT * tempo.bpm_at(tick) as f32 / 60.0,
            clear: match (kind, seated) {
                (Kind::Beam, _) => DUCK_M,
                (_, true) => LEAN_SEATED_M,
                _ => LEAN_M,
            },
        }
    }
    /// Whether a head at `at` (metres from its place at the start) touches it.
    pub fn blocks(&self, at: Vec3) -> bool {
        match self.kind {
            Kind::WallLeft => at.x < self.clear,
            Kind::WallRight => at.x > -self.clear,
            Kind::Beam => at.y > -self.clear,
        }
    }
    /// Metres in front of the head at song frame `frame` (negative: behind).
    pub fn distance(&self, frame: i64, rate: u32) -> f32 {
        (self.frame - frame) as f32 / rate as f32 * self.speed
    }
    /// Where a player goes to pass it, with 6 cm to spare.
    pub fn way_out(&self) -> Vec3 {
        let m = self.clear + 0.06;
        match self.kind {
            Kind::WallLeft => v3(m, 0.0, 0.0),
            Kind::WallRight => v3(-m, 0.0, 0.0),
            Kind::Beam => v3(0.0, -m, 0.0),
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
/// possible, where every target near it stays on its open side. A chart with
/// authored ones gets those instead ([`authored`]).
pub(crate) fn plan(chart: &Chart, targets: &[Target], holds: &[Hold], rate: u32, arena: &Arena) -> Vec<Obstacle> {
    let mut out: Vec<Obstacle> = Vec::new();
    let (Some(first), Some(last)) = (chart.notes.first(), chart.notes.iter().map(|n| n.end_tick()).max()) else { return out };
    let (seated, level) = (arena.seated, arena.obstacles);
    if level == Level::Off {
        return out;
    }
    let beat = u64::from(PPQ);
    let allowed = |o: &Obstacle, tick: u64| allowed(o, tick, chart, targets, holds, rate, arena.strike);
    // The first one leaves the player two bars of targets; none comes in the
    // last bar, so the run never ends with one still on its way.
    let (from, to) = (first.tick + 8 * beat, last.saturating_sub(4 * beat));
    if !chart.obstacles.is_empty() {
        return authored(chart, level, seated, from..=to, |kind, tick| {
            Some(Obstacle::at(kind, tick, &chart.tempo, rate, seated)).filter(|o| allowed(o, tick))
        });
    }
    let gap = spacing_beats(chart.difficulty, level) * beat;
    let mut tick = from.next_multiple_of(4 * beat);
    let mut waited = 0;
    while tick <= to {
        // Off the downbeat only after a bar of waiting.
        let found = (tick % (4 * beat) == 0 || waited >= 4).then(|| {
            kinds(chart.seed as u32, out.len() as u32, out.last().map(|o| o.kind), seated)
                .into_iter()
                .map(|kind| Obstacle::at(kind, tick, &chart.tempo, rate, seated))
                .find(|o| allowed(o, tick))
        });
        if let Some(o) = found.flatten() {
            out.push(o);
            tick = (tick + gap).next_multiple_of(4 * beat);
            waited = 0;
        } else {
            tick += beat;
            waited += 1;
        }
    }
    out
}

/// Whether `o`, passing on `tick`, leaves every target and hold near it in
/// sight, and shares its beat with no twin and no end of a hold: twins take
/// both hands and the end of a hold its timing.
fn allowed(o: &Obstacle, tick: u64, chart: &Chart, targets: &[Target], holds: &[Hold], rate: u32, strike: f32) -> bool {
    let ms = |m: i64| m * i64::from(rate) / 1000;
    let early = o.frame - ms(CLEAR_BEFORE_MS);
    let open = |due: i64, az, el| o.leaves_open(az, el, o.distance(due - ms(SEEN_MS), rate), strike);
    let half = ((60.0 / chart.tempo.bpm_at(tick)) as f32 * rate as f32 / 2.0) as i64;
    let on_beat = |f: i64| (f - o.frame).abs() < half;
    let busy = targets.iter().any(|t| matches!(t.role, Role::TwinHalf { .. }) && on_beat(t.frame)) || holds.iter().any(|h| on_beat(h.end));
    !busy
        && targets.iter().filter(|t| t.frame >= early && t.frame <= o.frame).all(|t| open(t.frame, t.az, t.el))
        && holds.iter().filter(|h| h.end >= early && h.start <= o.frame).all(|h| h.path.iter().all(|&(az, el)| open(h.start.max(early), az, el)))
}

/// A chart's authored obstacles as this run meets them. LOW keeps every
/// other one. Seated, a beam becomes a wall. The rules for planned ones still
/// hold: one that falls in the first two bars or the last one, or that
/// `make` refuses (it would hide a target or share a twin's beat), is left
/// out, and `authored::check` refuses a chart that loses one standing.
fn authored(
    chart: &Chart,
    level: Level,
    seated: bool,
    span: std::ops::RangeInclusive<u64>,
    make: impl Fn(Kind, u64) -> Option<Obstacle>,
) -> Vec<Obstacle> {
    let mut out: Vec<Obstacle> = Vec::new();
    for (i, p) in chart.obstacles.iter().enumerate() {
        if (level == Level::Low && i % 2 == 1) || !span.contains(&p.tick) {
            continue;
        }
        let try_kinds = match p.kind {
            Kind::Beam if seated => kinds(chart.seed as u32, i as u32, out.last().map(|o| o.kind), true),
            k => vec![k],
        };
        out.extend(try_kinds.into_iter().find_map(|k| make(k, p.tick)));
    }
    out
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
        let secs = (o.frame - frame) as f32 / rate as f32;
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
    use crate::chart::{ChartError, Hand, Note, NoteKind};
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
        assert!(!j.obstacles().list().is_empty() && j.obstacles().list().iter().all(|o| o.kind == Kind::WallLeft));
    }

    #[test]
    fn seated_players_never_duck_and_lean_less() {
        let j = Judge::new(&chart(Difficulty::Expert, 3, 1.0), RATE, arena(Level::Full, true));
        let l = j.obstacles().list();
        assert!(l.len() > 4 && l.iter().all(|o| o.kind != Kind::Beam && o.clear == LEAN_SEATED_M));
        assert!(l.windows(2).all(|w| w[0].kind != w[1].kind), "sides take turns");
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
            assert!(out.iter().all(|o| o.judgement == Judgement::MineHit));
        }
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
        let at = |judgement| Outcome { note_id: None, judgement, error: 0, hand: None, frame: 0, target_frame: 0, pos: Vec3::ZERO, part: Part::Obstacle };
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

    /// `chart(d, col, row)` with obstacles authored on these beats.
    fn authored_chart(col: u8, list: &[(u64, Kind)]) -> Chart {
        let mut c = chart(Difficulty::Hard, col, 2.0);
        c.obstacles = list.iter().map(|&(beat, kind)| Placed { tick: beat * u64::from(PPQ), kind }).collect();
        c.validate().unwrap();
        c
    }

    #[test]
    fn authored_obstacles_replace_the_planned_ones() {
        use Kind::*;
        // Beat 4 is in the first two bars and beat 156 in the last one.
        let c = authored_chart(3, &[(4, Beam), (18, WallLeft), (32, WallRight), (48, Beam), (64, WallLeft), (156, WallRight)]);
        let list = |level, seated| {
            let j = Judge::new(&c, RATE, arena(level, seated));
            j.obstacles().list().iter().map(|o| (o.frame / i64::from(RATE / 2), o.kind, o.clear)).collect::<Vec<_>>()
        };
        // 120 bpm: a beat is half a second. Off the downbeat is fine by hand.
        assert_eq!(list(Level::Full, false), [(18, WallLeft, LEAN_M), (32, WallRight, LEAN_M), (48, Beam, DUCK_M), (64, WallLeft, LEAN_M)]);
        assert_eq!(list(Level::Low, false), [(32, WallRight, LEAN_M), (64, WallLeft, LEAN_M)], "every other one");
        assert!(list(Level::Off, false).is_empty());
        let seated = list(Level::Full, true);
        assert_eq!(seated.iter().map(|o| o.0).collect::<Vec<_>>(), [18, 32, 48, 64]);
        assert!(seated.iter().all(|&(_, k, clear)| k != Beam && clear == LEAN_SEATED_M), "{seated:?}");
        // Played like planned ones: moving passes, standing still does not.
        for seated in [false, true] {
            let mut j = Judge::new(&c, RATE, arena(Level::Full, seated));
            let (out, _) = run(&mut j, |o| o.way_out());
            assert!(out.len() == 4 && out.iter().all(|o| o.judgement == Judgement::MinePassed));
            let mut j = Judge::new(&c, RATE, arena(Level::Full, seated));
            let (out, _) = run(&mut j, |_| Vec3::ZERO);
            assert!(out.len() == 4 && out.iter().all(|o| o.judgement == Judgement::MineHit));
        }
    }

    #[test]
    fn an_authored_obstacle_that_would_hide_a_target_is_left_out() {
        // Targets on the far left: a wall on that side would cover them.
        let c = authored_chart(0, &[(16, Kind::WallLeft), (32, Kind::WallRight)]);
        let j = Judge::new(&c, RATE, arena(Level::Full, false));
        assert_eq!(j.obstacles().list().iter().map(|o| o.kind).collect::<Vec<_>>(), [Kind::WallRight]);
    }

    #[test]
    fn authored_obstacles_survive_text_and_mirror() {
        let c = authored_chart(3, &[(16, Kind::WallLeft), (32, Kind::Beam)]);
        let text = c.to_text();
        assert!(text.ends_with("obstacle 7680 wall-left\nobstacle 15360 beam\n"), "{text}");
        assert_eq!(Chart::parse(&text).unwrap().obstacles, c.obstacles);
        assert_ne!(c.hash(), chart(Difficulty::Hard, 3, 2.0).hash());
        assert!(!chart(Difficulty::Hard, 3, 2.0).to_text().contains("obstacle"), "charts without them keep their text and hash");
        let m = c.mirrored();
        assert_eq!(m.obstacles.iter().map(|o| o.kind).collect::<Vec<_>>(), [Kind::WallRight, Kind::Beam]);
        assert_eq!(m.mirrored().obstacles, c.obstacles);
    }

    #[test]
    fn authored_obstacle_lines_are_checked() {
        let base = chart(Difficulty::Hard, 3, 2.0).to_text();
        let err = |line: &str| Chart::parse(&format!("{base}{line}\n")).err();
        assert_eq!(err("obstacle 7680 beam"), None);
        assert_eq!(err("obstacle 7700 beam"), Some(ChartError::ObstacleTick(7700)), "off the beat");
        assert_eq!(err("obstacle 7680 beam\nobstacle 7680 wall-left"), Some(ChartError::ObstacleTick(7680)), "same beat twice");
        assert_eq!(err("obstacle 9600 beam\nobstacle 7680 wall-left"), Some(ChartError::ObstacleTick(7680)), "out of order");
        assert!(matches!(err("obstacle 7680 wall"), Some(ChartError::Syntax { msg: "obstacle kind", .. })));
        assert!(matches!(err("obstacle 7680 beam now"), Some(ChartError::Syntax { .. })));
    }
}

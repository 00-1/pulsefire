//! Shot resolution against the chart, in song frames.
//!
//! Rules (docs/ARCHITECTURE.md "Resolution"):
//! * shots are processed in (frame, hand) order, before expiring notes;
//! * a shot may claim an unconsumed note whose hit time is within the Good
//!   window, whose kind accepts the hand, and whose target sphere (evaluated at
//!   the shot's frame) the aim ray intersects;
//! * among eligible targets the lowest (aim-assist tier, |error|, note id,
//!   twin half or pip number) wins. Tier 1 is a target reached only through
//!   the assisted volume (rules 3+, assist on), so one hit without assist
//!   always comes first;
//! * each target is consumed once. A shot that matched no target brings
//!   down a slug it meets, else sets off a mine it meets, else is a stray;
//! * a note is missed once its Good window has closed. The miss is emitted
//!   either when a later edge is processed, or once `now` is `late_grace`
//!   past the window, whichever comes first. Assuming edges arrive in frame
//!   order with delay <= `late_grace`, outcomes are therefore emitted in
//!   event-time order (a shot at its edge frame, a miss at its window close)
//!   and any polling schedule gives the identical sequence, combo and score.
//!   Hits are never delayed; only miss reporting waits.
//!
//! Shapes (GAME_DESIGN §2): a chart note expands into one or more targets.
//! * Twin: a left-only and a right-only half. The first half hit emits a
//!   [`Part::TwinHalf`] (feedback only); the second emits the Twin as one
//!   [`Part::Note`] at the worse grade, or a Miss if the halves are more than
//!   [`TWIN_GAP_MS`] apart or the window closes first.
//! * Burst: the head and each pip are separate targets ([`Part::Pip`]), pips
//!   with [`pip_radius_scale`] hit volumes.
//! * Hold: the head is a normal target. Once hit, the hand's trigger must
//!   stay down and its ray within the tube around the moving cursor. Each
//!   eighth-note tick emits [`Part::Tick`] (Perfect = held, Miss = dropped).
//!   Releasing earlier than one eighth before the end, or leaving the tube
//!   for more than [`TUBE_GRACE_MS`], emits [`Part::Break`] and drops the
//!   remaining ticks. Time outside the tube in the hold's first
//!   [`HOLD_ONSET_MS`] does not count (the hand reacts to the cursor moving). Ticks and breaks are emitted in event-time order with
//!   misses, using the same late-arrival rule.

use crate::obstacle;
use crate::chart::{cell_angles, Chart, Difficulty, Hand, NoteKind, Shape, HOLD_TICK};
use crate::geom::{ray_sphere, spherical, Ray, Vec3};

/// Allowance for late input delivery (delayed action sync), ms.
pub const LATE_GRACE_MS: u32 = 50;
/// Mines drift 15% slower than notes.
pub const MINE_SPEED: f32 = 0.85;
/// Both halves of a Twin must be hit within this many ms of each other.
pub const TWIN_GAP_MS: u32 = 60;
/// Burst pip hit volumes relative to the difficulty radius on Hard and
/// Expert (aim precision is part of those charts).
pub const PIP_RADIUS_SCALE: f32 = 0.8;
/// Easy and Normal give burst pips more aim tolerance. The slow reactor
/// recorded up to 14 total Normal misses per song at 0.8. That baseline
/// predates separate note and pip counts.
pub const PIP_RADIUS_SCALE_EASY: f32 = 0.9;

/// Judgement rules version, recorded in replays (`.pfr` v5+). Bump it with
/// any judge change that can turn the same inputs into different outcomes,
/// and either keep the older behaviour selectable through [`Arena::rules`]
/// (old bests stay watchable) or raise [`RULES_MIN`] past it (replays
/// recorded under it are refused, like a changed chart).
///
/// * 1: burst pips at [`PIP_RADIUS_SCALE`] on every difficulty (before
///   1648801, 18 Dec).
/// * 2: Easy/Normal pips at [`PIP_RADIUS_SCALE_EASY`].
/// * 3: with aim assist, a shot inside a target's unassisted volume takes
///   it ahead of targets it only reaches through the assisted volume (before,
///   timing alone ranked them, so a late shot dead on one note could take an
///   adjacent note 1/16 later). Without assist outcomes equal rules 2.
/// * 4: repeated audio timestamp spikes no longer reset live shot timing.
///   Recorded shot frames still judge as in rules 3.
/// * 5: require three fresh timestamps after a rejected sample before
///   leaving the callback clock. Recorded shot frames judge as in rules 4.
/// * 6: generated Easy holds accept either hand. Chart hashes guard
///   changed charts. Identical charts still judge as in rules 5.
/// * 7: hold live inputs while confirming a presentation timestamp step.
///   Recorded shot frames still judge as in rules 6.
/// * 8: allow regripping active holds during the resume count-in.
///   Recorded inputs still judge as in rules 7.
/// * 9: a missed regrip releases at re-entry regardless of poll delay.
///   Recorded inputs still judge as in rules 8.
/// * 10: section practice uses the full song's dodges. Whole songs
///   and their replays still judge as in rules 9.
/// * 11: generated burst paths steer toward the next shot. Chart hashes
///   guard the new pip positions. Identical charts still judge as in rules 10.
/// * 12: ignore count-in aim on delayed displays after regripping.
///   Recorded inputs still judge as in rules 11.
/// * 13: settle buffered polls and expiries before recording a section
///   practice best. Whole-song outcomes and replay points are unchanged.
/// * 14: interpolate moving custom pulls on controller timestamps.
///   Recorded shot frames still judge as in rules 13.
/// * 15: recover sustained small presentation clock shifts sooner.
///   Recorded song frames still judge as in rules 14.
/// * 16: use sync time for rejected PULL timestamps and for practice
///   without XR clock conversion. Recorded edges still judge as in rules 15.
/// * 17: keep the first traversal's head samples on a pause rewind.
///   Recorded inputs still judge as in rules 16.
/// * 18: a late display can hold an obstacle open for its remaining
///   head samples. Shots and holds keep their original audio times.
/// * 19: settle a deferred dodge at Ready if a previous input already
///   crossed its deadline, before taking any more backdated edges.
/// * 20: guard live shot timing against presentation position regressions.
///   Recorded song frames still judge as in rules 19.
/// * 21: corroborate brief presentation gaps with advancing callbacks.
///   Recorded song frames still judge as in rules 20.
/// * 22: measure a dodge from where the head rests between obstacles, not
///   from its place at the start. Recorded head samples still judge as in 21.
/// * 23: center confirmed clock jumps and hold suspect callback shots.
///   Recorded song frames still judge as in rules 22.
/// * 24: recover missing shot poses at the observing sync before display.
///   Recorded rays still judge as in rules 23.
/// * 25: recalibrate callback timing on timestamp recovery.
///   Recorded song frames still judge as in rules 24.
/// * 26: require valid position and orientation for live shots.
///   Recorded rays still judge as in rules 25.
/// * 27: time moving manual PULL releases on controller samples.
///   Recorded song frames still judge as in rules 26.
/// * 28: generated splitter exits follow the next shot. Recorded rays
///   still judge as in rules 27 on charts with matching hashes.
/// * 29: hold shots across presentation jumps straddling the clock cutoff.
///   Recorded song frames still judge as in rules 28.
/// * 30: preserve earlier buffered hold aim on a backward audio correction.
///   Recorded aim still judges as in rules 29.
/// * 31: retain held aim when the bead crosses the pause point before
///   trigger re-entry. Recorded aim still judges as in rules 30.
/// * 32: hold shots when a suspect stamp is revised within the same step,
///   and relearn the callback delay after a confirmed presentation shift.
///   Recorded song frames still judge as in rules 31.
/// * 33: a shot through the middle of a target pays extra. Older runs
///   replay without it.
/// * 34: worked-out obstacles avoid the same kind twice running: if only
///   the last kind fits, the planner looks up to three beats further for
///   another (`obstacle::VARIETY_RULES`). Older runs meet the old ones.
/// * 35: slugs to shoot or dodge between obstacles (`obstacle::slug`).
///   Older runs meet only their walls and beams.
/// * 36: A or X spends an Overdrive charge for four bars of double points.
///   Older runs have no such press, so they score as before.
/// * 37: no slugs on Normal in the first songs of the setlist
///   (`obstacle::NORMAL_WITHOUT_SLUGS`). Older runs meet them there.
/// * 38: a shielded target's weak spot on Easy and Normal is larger than
///   those charts' pips ([`guard_radius_scale`]). Older runs keep 0.85.
/// * 39: walls and beams ride in at their beat's average pace, like the
///   land (`obstacle::EVEN_PACE_RULES`); in swung songs they were at 0.75x.
///   Older runs meet the old pace.
/// * 40: no wall or beam rides in across a tempo step
///   (`obstacle::STEADY_RULES`): one doing so slid over the land, which
///   keeps each beat's own pace. Only Second Wind steps; one wall left its
///   Hard plan under 1 HAND, seated. Older runs meet it.
/// * 41: Normal starts with more life and loses less of it for a miss
///   (`score::health_start`). Older runs fail where they did.
pub const RULES: u16 = 41;
/// Oldest rules with Normal's gentler life bar.
pub const GENTLE_NORMAL_RULES: u16 = 41;
/// Oldest rules with Overdrive, and how long it lasts.
pub const OVERDRIVE_RULES: u16 = 36;
pub const OVERDRIVE_BEATS: u64 = 16;
/// Oldest rules that pay for a bullseye.
const BULLSEYE_RULES: u16 = 33;
/// A ray this close to a target's centre is a bullseye, in hit radii.
pub const BULLSEYE: f32 = 0.4;
/// Oldest rules with slugs.
pub(crate) const SLUG_RULES: u16 = 35;
/// Oldest rules that keep them out of the first Normal songs.
pub(crate) const SLUG_RAMP_RULES: u16 = 37;
pub(crate) const DODGE_SYNC_RULES: u16 = 18;
/// Newest rules a v1-v4 replay (no rules field) can have been recorded
/// under: those formats predate rules 3.
pub const RULES_LEGACY_MAX: u16 = 2;
/// Oldest rules version this judge can still reproduce.
pub const RULES_MIN: u16 = 1;

/// Burst pip hit volume relative to the difficulty radius, under `rules`.
pub fn pip_radius_scale(d: Difficulty, rules: u16) -> f32 {
    match d {
        Difficulty::Easy | Difficulty::Normal if rules >= 2 => PIP_RADIUS_SCALE_EASY,
        _ => PIP_RADIUS_SCALE,
    }
}
/// Hold tube radius, metres (never smaller than the hit radius).
pub const TUBE_RADIUS: f32 = 0.30;
/// Aim assist (GAME_DESIGN §2/§7 Accessibility, [`Arena::assist`]): note,
/// pip and hold-tube hit volumes grow by this factor. Mines keep theirs
/// (a bigger mine would punish the player assist is meant to help), and
/// nothing is drawn bigger.
pub const ASSIST_RADIUS_SCALE: f32 = 2.0;
/// Time the ray may leave the hold tube before the hold breaks, ms.
pub const TUBE_GRACE_MS: u32 = 150;
/// Opening of a hold during which leaving the tube is not counted toward
/// [`TUBE_GRACE_MS`], ms: a player starts following the cursor a reaction
/// time after it starts moving, then catches up (fast short holds broke on a
/// 150 ms reaction; see `bot_gate.rs`). Not moving at all still breaks, at
/// `HOLD_ONSET_MS + TUBE_GRACE_MS`.
pub const HOLD_ONSET_MS: u32 = 200;

fn ms_to_frames(ms: u32, rate: u32) -> i64 {
    i64::from(ms) * i64::from(rate) / 1000
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Windows {
    pub perfect: i64,
    pub great: i64,
    pub good: i64,
    /// Extra frames before a note is declared missed (late input delivery).
    pub late_grace: i64,
}

impl Windows {
    pub fn from_ms(perfect: u32, great: u32, good: u32, grace: u32, rate: u32) -> Self {
        let f = |ms: u32| ms_to_frames(ms, rate);
        Windows { perfect: f(perfect), great: f(great), good: f(good), late_grace: f(grace) }
    }
    pub fn for_difficulty(d: Difficulty, rate: u32) -> Self {
        // docs/GAME_DESIGN.md §3
        let (p, gr, go) = match d {
            Difficulty::Easy => (45, 85, 130),
            Difficulty::Normal => (38, 72, 110),
            Difficulty::Hard => (32, 60, 95),
            Difficulty::Expert => (26, 50, 80),
        };
        Self::from_ms(p, gr, go, LATE_GRACE_MS, rate)
    }
    pub fn classify(&self, err: i64) -> Option<Judgement> {
        let a = err.abs();
        if a <= self.perfect {
            Some(Judgement::Perfect)
        } else if a <= self.great {
            Some(Judgement::Great)
        } else if a <= self.good {
            Some(Judgement::Good)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Judgement {
    Perfect,
    Great,
    Good,
    Miss,
    /// Shot a mine.
    MineHit,
    /// A mine dissolved unshot (counts toward nothing).
    MinePassed,
    /// Shot that claimed nothing.
    Stray,
}

impl Judgement {
    fn rank(self) -> u8 {
        match self {
            Judgement::Perfect => 0,
            Judgement::Great => 1,
            Judgement::Good => 2,
            _ => 3,
        }
    }
}

/// What an outcome refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    /// A whole note: tap, hold head, burst head, a completed Twin, a mine or a stray.
    Note,
    /// First half of a Twin (feedback only; the Twin is scored as one Note).
    TwinHalf,
    /// Burst pip `k` (1-based).
    Pip(u8),
    /// Hold tick `k` (1-based): Perfect = held, Miss = dropped.
    Tick(u16),
    /// A hold broke (released early or left the tube). Judgement is Miss.
    Break,
    /// A wall, beam or slug (`obstacle`): MineHit = hit, MinePassed =
    /// passed. A slug that was shot down names the hand.
    Obstacle,
    /// A or X was pressed to spend a charge ([`crate::score`] decides
    /// whether there was one), from `frame` to `target_frame`.
    Overdrive,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outcome {
    /// None for strays and obstacles.
    pub note_id: Option<u32>,
    pub judgement: Judgement,
    /// Signed timing error of the graded shot (positive = late). A
    /// completed Twin uses its worse half. Zero for expiries and strays.
    pub error: i64,
    pub hand: Option<Hand>,
    /// Song frame at which the outcome happened.
    pub frame: i64,
    /// Scheduled frame of the scored part. Use this for pace, section,
    /// boss and pitch. A Twin can resolve on the other hand's shot and
    /// an expiry resolves at window close. Breaks and strays use `frame`.
    pub target_frame: i64,
    /// Where it happened (target position, or along the ray for strays).
    pub pos: Vec3,
    pub part: Part,
    /// The shot went through the middle ([`BULLSEYE`]) of a whole note; both
    /// halves of a Twin must. Worth extra points, never accuracy.
    pub bullseye: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// Corrected song frame of the trigger edge.
    pub frame: i64,
    pub hand: Hand,
    pub ray: Ray,
}

/// One input record. Presses are shots; releases and aim samples matter
/// only while a hold is active on that hand. `Sync` (replays only) marks
/// the song frame the live judge had reached (`frame - late_grace`) when
/// the run paused, or before a batch holding a late input
/// (`Judge::catch_up`), so those inputs meet the same settled notes, ticks
/// and breaks on playback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InputKind {
    Release = 0,
    Aim = 1,
    Press = 2,
    Sync = 3,
    /// Where the head is (the ray's origin) as an obstacle goes by.
    Head = 4,
    /// Display still inside a dodge window at its scoring deadline.
    /// Both markers use the inclusive end of that window as their key.
    DodgeWait = 5,
    /// All displayed head samples through that end have been delivered.
    DodgeReady = 6,
    /// A or X pressed to spend a charge, at the live judge's frame like a Sync.
    Overdrive = 7,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    /// Corrected song frame (edge time for press/release, sample time for aim).
    pub frame: i64,
    pub hand: Hand,
    pub kind: InputKind,
    pub ray: Ray,
}

impl Input {
    /// A head sample at `pos` (stage space).
    pub fn head(frame: i64, pos: Vec3) -> Input {
        Input { frame, hand: Hand::Left, kind: InputKind::Head, ray: Ray { origin: pos, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } } }
    }
}

impl From<Shot> for Input {
    fn from(s: Shot) -> Input {
        Input { frame: s.frame, hand: s.hand, kind: InputKind::Press, ray: s.ray }
    }
}

/// Hit radius of a shielded target's weak spot, over the difficulty's, on
/// Hard and Expert: a quarter of the way from their pips to a tap.
pub const GUARD_RADIUS_SCALE: f32 = 0.85;
/// The same on Easy and Normal, a quarter of the way from their larger
/// pips to a tap. At 0.85 it was the smallest target in a Normal chart, and
/// a good player missed it seven times as often as a tap.
pub const GUARD_RADIUS_SCALE_EASY: f32 = 0.925;
/// Oldest rules with [`GUARD_RADIUS_SCALE_EASY`].
const GUARD_EASY_RULES: u16 = 38;

/// A shielded target's weak spot under `rules`, over the difficulty's
/// radius: never as small as that chart's pips, never as large as a tap.
pub fn guard_radius_scale(d: Difficulty, rules: u16) -> f32 {
    match d {
        Difficulty::Easy | Difficulty::Normal if rules >= GUARD_EASY_RULES => GUARD_RADIUS_SCALE_EASY,
        _ => GUARD_RADIUS_SCALE,
    }
}
/// Share of its beat a shard takes to cross to its place: it has stopped
/// before its window opens.
pub const SHARD_FLIGHT: f32 = 0.55;

/// Role of a target within its chart note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Note,
    TwinHalf { partner: usize },
    Pip(u8),
    HoldHead { hold: usize },
}

/// What sort of enemy a target belongs to. The timing rules are the role's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    Plain,
    /// One hit of an armoured one; `left` more follow it.
    Armour { left: u8 },
    /// Breaks into two [`Form::Shard`]s.
    Splitter,
    /// `first` is the one to shoot first.
    Shard { first: bool },
    /// The weak spot of a shielded one, its shield on `side`.
    Guard { side: Hand },
}

#[derive(Clone, Copy, Debug)]
pub struct Target {
    /// Chart note id.
    pub id: u32,
    /// Index within the note (twin half, pip number); tie-breaker.
    pub sub: u8,
    pub frame: i64,
    pub kind: NoteKind,
    /// Unit bearing from the player's head.
    pub bearing: Vec3,
    pub az: f32,
    pub el: f32,
    pub role: Role,
    pub form: Form,
    /// When it reaches the strike shell: its own frame, or its note's for
    /// later hits on an armoured one and for shards.
    pub arrive: i64,
    /// Bearing it arrives on. A shard then crosses to its own.
    pub from: Vec3,
    /// Hit radius relative to the judge's radius.
    pub radius_scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetState {
    Pending,
    Done(Judgement),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldState {
    /// Head not yet resolved.
    Waiting,
    /// Head hit by `hand`; `released` once let go inside the final eighth.
    Active { hand: Hand, released: bool },
    /// All ticks judged.
    Done,
    /// Head missed or hold broken; remaining ticks were dropped.
    Broken,
}

#[derive(Clone, Debug)]
pub struct Hold {
    pub id: u32,
    /// Index of the head target.
    pub target: usize,
    pub start: i64,
    pub end: i64,
    /// Releasing before this frame breaks the hold.
    pub release_ok: i64,
    /// Tick frames (eighth notes after the head, up to the end).
    pub ticks: Vec<i64>,
    /// Path as (yaw, pitch) degrees; at least one point.
    pub path: Vec<(f32, f32)>,
    pub state: HoldState,
    pub next_tick: usize,
    /// First aim sample outside the tube in the current excursion.
    pub out_since: Option<i64>,
}

/// Geometry of the arena relative to the player (GAME_DESIGN §2).
#[derive(Clone, Copy, Debug)]
pub struct Arena {
    /// Player head centre in stage space.
    pub head: Vec3,
    /// Strike shell radius: distance of lock points from the head, metres.
    pub strike: f32,
    /// Spawn shell radius, metres.
    pub spawn: f32,
    /// Seated comfort mode compresses the lock-point grid.
    pub seated: bool,
    /// Note speed setting, percent (GAME_DESIGN §2: x0.8-1.3). Approach
    /// time is the chart's lead divided by this; 100 = unchanged.
    pub speed_pct: u16,
    /// Judgement rules version ([`RULES`] for live play; a replay's own).
    pub rules: u16,
    /// Aim assist: [`ASSIST_RADIUS_SCALE`] hit volumes for everything but
    /// mines. Recorded in replays (`FLAG_ASSIST`); the run is flagged.
    pub assist: bool,
    /// Easy lane bias (GAME_DESIGN §7 Input): on Easy charts every lock
    /// point and hold path turns [`EASY_LEAN_DEG`] toward this hand's side,
    /// so a one-handed beginner reaches less across the body. Recorded in
    /// replays (`FLAG_LEAN_LEFT`/`FLAG_LEAN_RIGHT`); other difficulties and
    /// `None` keep the chart's own angles.
    pub lean: Option<Hand>,
    /// Walls and beams to dodge (OBSTACLES setting). Recorded in replays
    /// (`FLAG_OBSTACLES_LOW`/`FLAG_OBSTACLES_FULL`).
    pub obstacles: obstacle::Level,
}

/// Easy lane bias, degrees of yaw (half a 12-degree grid column).
pub const EASY_LEAN_DEG: f32 = 6.0;

/// Yaw added to every lock point of a `d` chart with `lean` (Easy only).
pub fn lean_deg(d: Difficulty, lean: Option<Hand>) -> f32 {
    match (d, lean) {
        (Difficulty::Easy, Some(Hand::Left)) => -EASY_LEAN_DEG,
        (Difficulty::Easy, Some(Hand::Right)) => EASY_LEAN_DEG,
        _ => 0.0,
    }
}

/// Clamp range for [`Arena::speed_pct`].
pub const SPEED_PCT_MIN: u16 = 50;
pub const SPEED_PCT_MAX: u16 = 200;

impl Default for Arena {
    fn default() -> Self {
        Arena { head: Vec3 { x: 0.0, y: 1.6, z: 0.0 }, strike: 7.0, spawn: 24.0, seated: false, speed_pct: 100, rules: RULES, assist: false, lean: None, obstacles: obstacle::Level::Off }
    }
}

pub struct Judge {
    targets: Vec<Target>,
    state: Vec<TargetState>,
    /// (frame, error, bullseye) of each hit target (twin pairing).
    hit: Vec<(i64, i64, bool)>,
    holds: Vec<Hold>,
    /// Active hold per hand.
    active: [Option<usize>; 2],
    /// All targets before this index are resolved.
    head: usize,
    pub windows: Windows,
    pub radius: f32,
    pub arena: Arena,
    approach: i64,
    rate: u32,
    twin_gap: i64,
    tube_grace: i64,
    hold_onset: i64,
    inputs: Vec<Input>,
    /// Furthest frame `advance` has settled to (hold ticks, breaks and
    /// expiries before it are decided).
    settled: i64,
    /// Furthest frame a per-input replayer reaches from the inputs judged so
    /// far (each input's frame; a Sync's `frame - late_grace`).
    replayed: i64,
    obstacles: obstacle::Tracker,
    waiting_for_head: bool,
    tempo: crate::TempoMap,
}

impl Judge {
    pub fn new(chart: &Chart, rate: u32, arena: Arena) -> Self {
        let d = chart.difficulty;
        let frame = |tick: u64| chart.tempo.tick_to_frame(tick, rate);
        let lean = lean_deg(d, arena.lean);
        let angles = |col: f32, row: f32| {
            let (az, el) = cell_angles(col, row, arena.seated);
            (az + lean, el)
        };
        let mk = |id, sub, tick, kind, (col, row): (f32, f32), role, radius_scale| {
            let (az, el) = angles(col, row);
            let bearing = spherical(az, el, 1.0, 0.0).norm();
            let frame = frame(tick);
            Target { id, sub, frame, kind, bearing, az, el, role, form: Form::Plain, arrive: frame, from: bearing, radius_scale }
        };
        let mut targets: Vec<Target> = Vec::with_capacity(chart.notes.len());
        let mut holds = Vec::new();
        for n in &chart.notes {
            let cell = (f32::from(n.col), n.row);
            match n.shape {
                Shape::Tap => targets.push(mk(n.id, 0, n.tick, n.kind, cell, Role::Note, 1.0)),
                Shape::Guard { side } => {
                    targets.push(Target { form: Form::Guard { side }, ..mk(n.id, 0, n.tick, n.kind, cell, Role::Note, guard_radius_scale(d, arena.rules)) });
                }
                Shape::Armour { n: more, step } => {
                    let arrive = frame(n.tick);
                    for k in 0..=more {
                        let role = if k == 0 { Role::Note } else { Role::Pip(k) };
                        let hit = mk(n.id, k, n.tick + u64::from(k) * step, n.kind, cell, role, 1.0);
                        targets.push(Target { form: Form::Armour { left: more - k }, arrive, ..hit });
                    }
                }
                Shape::Split { step, .. } => {
                    let head = Target { form: Form::Splitter, ..mk(n.id, 0, n.tick, n.kind, cell, Role::Note, 1.0) };
                    targets.push(head);
                    for k in 1..=2 {
                        let shard = mk(n.id, k, n.tick + u64::from(k) * step, n.kind, n.pip_cell(k), Role::Pip(k), pip_radius_scale(d, arena.rules));
                        targets.push(Target { form: Form::Shard { first: k == 1 }, arrive: head.frame, from: head.bearing, ..shard });
                    }
                }
                Shape::Twin { col2, row2 } => {
                    // Partners are fixed up after sorting.
                    targets.push(mk(n.id, 0, n.tick, NoteKind::Left, cell, Role::TwinHalf { partner: 0 }, 1.0));
                    targets.push(mk(n.id, 1, n.tick, NoteKind::Right, (f32::from(col2), row2), Role::TwinHalf { partner: 0 }, 1.0));
                }
                Shape::Burst { n: pips, step, .. } => {
                    targets.push(mk(n.id, 0, n.tick, n.kind, cell, Role::Note, 1.0));
                    for k in 1..=pips {
                        targets.push(mk(n.id, k, n.tick + u64::from(k) * step, n.kind, n.pip_cell(k), Role::Pip(k), pip_radius_scale(d, arena.rules)));
                    }
                }
                Shape::Hold { dur, path, len } => {
                    targets.push(mk(n.id, 0, n.tick, n.kind, cell, Role::HoldHead { hold: holds.len() }, 1.0));
                    let end_tick = n.tick + dur;
                    let ticks = (1..=dur / HOLD_TICK).map(|k| frame(n.tick + k * HOLD_TICK)).collect();
                    holds.push(Hold {
                        id: n.id,
                        target: 0,
                        start: frame(n.tick),
                        end: frame(end_tick),
                        release_ok: if dur > HOLD_TICK { frame(end_tick - HOLD_TICK) } else { frame(n.tick) },
                        ticks,
                        path: path[..usize::from(len.max(1))].iter().map(|&(c, r)| angles(c, r)).collect(),
                        state: HoldState::Waiting,
                        next_tick: 0,
                        out_since: None,
                    });
                }
            }
        }
        // Stable: chart order (tick, then id order in file) breaks frame ties.
        targets.sort_by_key(|t| t.frame);
        let mut first_half: Vec<(u32, usize)> = Vec::new();
        for i in 0..targets.len() {
            let role = targets[i].role;
            match role {
                Role::HoldHead { hold } => holds[hold].target = i,
                Role::TwinHalf { .. } => match first_half.iter().position(|&(id, _)| id == targets[i].id) {
                    Some(k) => {
                        let (_, j) = first_half.swap_remove(k);
                        targets[i].role = Role::TwinHalf { partner: j };
                        targets[j].role = Role::TwinHalf { partner: i };
                    }
                    None => first_half.push((targets[i].id, i)),
                },
                _ => {}
            }
        }
        let n = targets.len();
        let obstacles = obstacle::Tracker::new(obstacle::plan(chart, &targets, &holds, rate, &arena), rate);
        Judge {
            targets,
            state: vec![TargetState::Pending; n],
            hit: vec![(0, 0, false); n],
            holds,
            active: [None, None],
            head: 0,
            windows: chart.windows_ms.map_or(Windows::for_difficulty(d, rate), |(p, g, o)| Windows::from_ms(p, g, o, LATE_GRACE_MS, rate)),
            radius: chart.radius.unwrap_or(d.target_radius()),
            arena,
            approach: {
                let speed = f64::from(arena.speed_pct.clamp(SPEED_PCT_MIN, SPEED_PCT_MAX)) / 100.0;
                (f64::from(chart.lead.unwrap_or(d.approach_secs())) / speed * f64::from(rate)) as i64
            },
            rate,
            twin_gap: ms_to_frames(TWIN_GAP_MS, rate),
            tube_grace: ms_to_frames(TUBE_GRACE_MS, rate),
            hold_onset: ms_to_frames(HOLD_ONSET_MS, rate),
            inputs: Vec::with_capacity(32),
            settled: i64::MIN,
            replayed: i64::MIN,
            obstacles,
            waiting_for_head: false,
            tempo: chart.tempo.clone(),
        }
    }

    /// The run's walls and beams, and which one is next.
    /// Replace the planned obstacles with `list` (in song order) before the
    /// run starts: a lesson places its own. Not kept in replays.
    pub fn set_obstacles(&mut self, list: Vec<obstacle::Obstacle>) {
        self.obstacles = obstacle::Tracker::new(list, self.rate);
        self.waiting_for_head = false;
    }
    pub fn obstacles(&self) -> &obstacle::Tracker {
        &self.obstacles
    }

    /// Live play calls this after draining head samples through
    /// `now - late_grace`. Normally the display has already crossed the
    /// window by then. On a lagging display, record both transitions so
    /// a replay never needs to infer the live offsets or display lead.
    /// A marker sorts after the last legal head sample, and never moves
    /// judgement past the frame an empty poll would settle.
    pub fn dodge_sync(&self, now: i64, display_done: bool) -> Option<Input> {
        let frame = self.obstacles.closes()?;
        if self.arena.rules < DODGE_SYNC_RULES || now.saturating_sub(self.windows.late_grace) < frame {
            return None;
        }
        let kind = match (self.waiting_for_head, display_done) {
            (false, false) => InputKind::DodgeWait,
            (true, true) => InputKind::DodgeReady,
            _ => return None,
        };
        Some(Input { kind, ..Input::head(frame, Vec3::ZERO) })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }
    pub fn targets(&self) -> &[Target] {
        &self.targets
    }
    pub fn state(&self, i: usize) -> TargetState {
        self.state[i]
    }
    pub fn holds(&self) -> &[Hold] {
        &self.holds
    }
    /// Index of the hold currently active on `hand`.
    pub fn active_hold(&self, hand: Hand) -> Option<usize> {
        self.active[hand as usize]
    }
    pub fn approach_frames(&self) -> i64 {
        self.approach
    }
    /// Drawn hold tube radius (also the judged one without assist).
    pub fn tube_radius(&self) -> f32 {
        TUBE_RADIUS.max(self.radius)
    }
    /// Radius the ray must stay within to keep a hold.
    pub fn tube_hit_radius(&self) -> f32 {
        self.tube_radius() * self.assist_scale()
    }
    /// Hit radius of target `t` (pip scale and aim assist included).
    pub fn hit_radius(&self, t: &Target) -> f32 {
        let assist = if t.kind == NoteKind::Mine { 1.0 } else { self.assist_scale() };
        self.radius * t.radius_scale * assist
    }
    /// Aim assist widens the target, so it gives these up.
    fn pays_bullseyes(&self) -> bool {
        self.arena.rules >= BULLSEYE_RULES && !self.arena.assist
    }
    fn assist_scale(&self) -> f32 {
        if self.arena.assist {
            ASSIST_RADIUS_SCALE
        } else {
            1.0
        }
    }
    pub fn finished(&self) -> bool {
        self.head >= self.targets.len() && self.active.iter().all(Option::is_none)
    }
    /// Frame after which nothing further can be judged.
    pub fn last_frame(&self) -> i64 {
        let t = self.targets.last().map_or(0, |t| t.frame);
        self.holds.iter().map(|h| h.end).fold(t, i64::max)
    }
    /// Frames before its note time at which a target spawns.
    pub fn lead_frames(&self, t: &Target) -> i64 {
        if t.kind == NoteKind::Mine {
            (self.approach as f32 / MINE_SPEED) as i64
        } else {
            self.approach
        }
    }

    /// Index range of targets that may be visible at `frame` (unresolved
    /// prefix trimmed; callers check `state` and `lead_frames`).
    pub fn visible_range(&self, frame: i64) -> core::ops::Range<usize> {
        let lead = (self.approach as f32 / MINE_SPEED) as i64;
        let end = self.head + self.targets[self.head..].partition_point(|t| t.frame - lead <= frame);
        self.head..end
    }

    /// Target centre at song frame `frame`: travels in a straight radial
    /// line from the spawn shell, reaching its lock point on the strike shell
    /// exactly at note time, then holds there. A shard comes in with its
    /// splitter and crosses to its own place after that one's beat.
    pub fn position(&self, t: &Target, frame: i64) -> Vec3 {
        let a = &self.arena;
        if t.arrive < t.frame && t.from != t.bearing && frame > t.arrive {
            let k = 1.0 - (frame.saturating_sub(t.arrive) as f32 / (SHARD_FLIGHT * (t.frame - t.arrive) as f32)).min(1.0);
            return a.head + (t.bearing + (t.from - t.bearing) * (k * k)).norm() * a.strike;
        }
        let ahead = (t.arrive.saturating_sub(frame) as f32 / self.lead_frames(t).max(1) as f32).max(0.0); // 1 at spawn, 0 at note time
        let dist = a.strike + (a.spawn - a.strike) * ahead;
        a.head + t.from * dist
    }

    /// Point on a hold's path at fraction `u` (0 = head, 1 = end), on the strike shell.
    pub fn hold_point(&self, h: &Hold, u: f32) -> Vec3 {
        let (az, el) = if h.path.len() == 1 {
            h.path[0]
        } else {
            let x = u.clamp(0.0, 1.0) * (h.path.len() - 1) as f32;
            let i = (x as usize).min(h.path.len() - 2);
            let f = x - i as f32;
            let (a, b) = (h.path[i], h.path[i + 1]);
            (a.0 + (b.0 - a.0) * f, a.1 + (b.1 - a.1) * f)
        };
        self.arena.head + spherical(az, el, 1.0, 0.0).norm() * self.arena.strike
    }

    /// Where the hold cursor (the point the ray must follow) is at `frame`.
    pub fn hold_cursor(&self, h: &Hold, frame: i64) -> Vec3 {
        let span = (h.end - h.start).max(1);
        self.hold_point(h, frame.saturating_sub(h.start) as f32 / span as f32)
    }

    /// The outcome sequence of a flawless run (every note Perfect, every
    /// tick held), in event order. Used for the chart's maximum score.
    pub fn perfect_outcomes(&self) -> Vec<Outcome> {
        let mut v = Vec::new();
        for t in &self.targets {
            let part = match t.role {
                _ if t.kind == NoteKind::Mine => continue,
                Role::TwinHalf { .. } if t.sub == 1 => continue,
                Role::Pip(k) => Part::Pip(k),
                _ => Part::Note,
            };
            let pos = self.position(t, t.frame);
            v.push(Outcome { note_id: Some(t.id), judgement: Judgement::Perfect, error: 0, hand: None, frame: t.frame, target_frame: t.frame, pos, part, bullseye: part == Part::Note && self.pays_bullseyes() });
        }
        for h in &self.holds {
            for (k, &f) in h.ticks.iter().enumerate() {
                let pos = self.hold_cursor(h, f);
                v.push(Outcome { note_id: Some(h.id), judgement: Judgement::Perfect, error: 0, hand: None, frame: f, target_frame: f, pos, part: Part::Tick(k as u16 + 1), bullseye: false });
            }
        }
        for o in self.obstacles.list() {
            v.push(Outcome { note_id: None, judgement: Judgement::MinePassed, error: 0, hand: None, frame: o.frame, target_frame: o.frame, pos: self.arena.head, part: Part::Obstacle, bullseye: false });
        }
        v.sort_by_key(|o| o.frame);
        v
    }

    /// Resolve a batch of shots (e.g. all edges from one input sync), then
    /// expire anything overdue at `now`. Outcomes are appended to `out`.
    pub fn update(&mut self, shots: &[Shot], now: i64, out: &mut Vec<Outcome>) {
        let mut inputs = core::mem::take(&mut self.inputs);
        inputs.clear();
        inputs.extend(shots.iter().map(|&s| Input::from(s)));
        self.process(&mut inputs, now, out);
        self.inputs = inputs;
    }

    /// Like [`update`](Self::update) with presses, releases and aim samples.
    pub fn update_inputs(&mut self, batch: &[Input], now: i64, out: &mut Vec<Outcome>) {
        let mut inputs = core::mem::take(&mut self.inputs);
        inputs.clear();
        inputs.extend_from_slice(batch);
        self.process(&mut inputs, now, out);
        self.inputs = inputs;
    }

    /// The order a batch is judged in (stable). Replays record each batch
    /// in this order so a per-input replayer judges it the same way.
    pub fn sort_batch(batch: &mut [Input]) {
        batch.sort_by_key(|e| (e.frame, e.hand, e.kind));
    }

    /// Furthest frame judged so far (see `settled`).
    pub fn settled(&self) -> i64 {
        self.settled
    }

    /// Call before judging `batch` live and recording it in a replay.
    /// When an input in it is older than the frame live judgement has
    /// already settled to (a release edge or buffered input delivered after
    /// a later aim sample or poll), a replayer that only sees input frames
    /// would decide hold ticks and breaks in between differently. Returns a
    /// Sync record that settles a replayer exactly that far: record it just
    /// before the batch. `None` when no input is late or the replay already
    /// settles that far (one Sync covers a whole rewound count-in).
    pub fn catch_up(&mut self, batch: &[Input]) -> Option<Input> {
        let late = batch.iter().any(|e| e.frame < self.settled);
        if !late || self.replayed >= self.settled {
            return None;
        }
        self.replayed = self.settled;
        let g = self.windows.late_grace;
        let ray = Ray { origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 }, dir: Vec3 { x: 0.0, y: 0.0, z: -1.0 } };
        Some(Input { frame: self.settled.saturating_add(g), hand: Hand::Left, kind: InputKind::Sync, ray })
    }

    fn process(&mut self, inputs: &mut [Input], now: i64, out: &mut Vec<Outcome>) {
        Self::sort_batch(inputs);
        for &e in inputs.iter() {
            // Everything that happened before this input is settled first
            // (a pause sync settles as far as live play had: `late_grace` back).
            let settle = if matches!(e.kind, InputKind::Sync | InputKind::Overdrive) { e.frame.saturating_sub(self.windows.late_grace) } else { e.frame };
            self.replayed = self.replayed.max(settle);
            self.advance(settle, out);
            match e.kind {
                InputKind::Press => {
                    // A press implies the previous release (possibly unsynced).
                    self.release(e.hand, e.frame, out);
                    self.resolve(Shot { frame: e.frame, hand: e.hand, ray: e.ray }, out);
                }
                InputKind::Release => self.release(e.hand, e.frame, out),
                InputKind::Aim => self.aim(e.hand, e.frame, e.ray),
                InputKind::Sync => {}
                InputKind::Overdrive => out.push(self.overdrive(e)),
                InputKind::Head => self.obstacles.sample(e.frame, e.ray.origin - self.arena.head),
                InputKind::DodgeWait | InputKind::DodgeReady => {
                    if self.arena.rules >= DODGE_SYNC_RULES && self.obstacles.closes() == Some(e.frame) {
                        self.waiting_for_head = e.kind == InputKind::DodgeWait;
                        // A press, release or catch-up Sync may already
                        // have advanced past this deadline while we waited.
                        // Settle it here on both timelines. Otherwise a
                        // backdated edge can overtake it only on playback.
                        if self.arena.rules >= 19 && !self.waiting_for_head && self.settled > e.frame + self.windows.late_grace {
                            self.pass_obstacle(out);
                        }
                    }
                }
            }
        }
        // Without a later input, wait `late_grace` for delayed deliveries.
        self.advance(now.saturating_sub(self.windows.late_grace), out);
    }

    /// From the press to the end of the beat it falls in, and then
    /// [`OVERDRIVE_BEATS`] more.
    fn overdrive(&self, e: Input) -> Outcome {
        let beat = self.tempo.beat_at_seconds(e.frame.max(0) as f64 / f64::from(self.rate)).ceil() as u64;
        let end = self.tempo.tick_to_frame((beat + OVERDRIVE_BEATS) * u64::from(crate::tempo::PPQ), self.rate);
        Outcome { note_id: None, judgement: Judgement::MinePassed, error: 0, hand: Some(e.hand), frame: e.frame, target_frame: end, pos: self.arena.head, part: Part::Overdrive, bullseye: false }
    }

    fn release(&mut self, hand: Hand, frame: i64, out: &mut Vec<Outcome>) {
        let Some(h) = self.active[hand as usize] else { return };
        if let HoldState::Active { released: false, .. } = self.holds[h].state {
            if frame < self.holds[h].release_ok {
                self.break_hold(h, frame, out);
            } else {
                self.holds[h].state = HoldState::Active { hand, released: true };
                self.holds[h].out_since = None;
            }
        }
    }

    fn aim(&mut self, hand: Hand, frame: i64, ray: Ray) {
        let Some(h) = self.active[hand as usize] else { return };
        if self.holds[h].state != (HoldState::Active { hand, released: false }) {
            return;
        }
        let inside = ray_sphere(ray, self.hold_cursor(&self.holds[h], frame), self.tube_hit_radius()).is_some();
        let onset_end = self.holds[h].start + self.hold_onset;
        let hold = &mut self.holds[h];
        if inside {
            hold.out_since = None;
        } else if hold.out_since.is_none() {
            // The excursion is timed from the end of the onset at the earliest.
            hold.out_since = Some(frame.max(onset_end));
        }
    }

    fn tick_outcome(&self, h: usize, k: usize, held: bool) -> Outcome {
        let hold = &self.holds[h];
        let frame = hold.ticks[k];
        let hand = match hold.state {
            HoldState::Active { hand, .. } => Some(hand),
            _ => None,
        };
        Outcome {
            note_id: Some(hold.id),
            judgement: if held { Judgement::Perfect } else { Judgement::Miss },
            error: 0,
            hand,
            frame,
            target_frame: frame,
            pos: self.hold_cursor(hold, frame),
            part: Part::Tick(k as u16 + 1),
            bullseye: false,
        }
    }

    /// Emit a Break (if `frame` is Some) and drop the remaining ticks.
    fn drop_hold(&mut self, h: usize, brk: Option<i64>, out: &mut Vec<Outcome>) {
        if let Some(frame) = brk {
            let hold = &self.holds[h];
            let hand = match hold.state {
                HoldState::Active { hand, .. } => Some(hand),
                _ => None,
            };
            out.push(Outcome {
                note_id: Some(hold.id),
                judgement: Judgement::Miss,
                error: 0,
                hand,
                frame,
                target_frame: frame,
                pos: self.hold_cursor(hold, frame),
                part: Part::Break,
                bullseye: false,
            });
        }
        for k in self.holds[h].next_tick..self.holds[h].ticks.len() {
            out.push(self.tick_outcome(h, k, false));
        }
        let hold = &mut self.holds[h];
        hold.next_tick = hold.ticks.len();
        if let HoldState::Active { hand, .. } = hold.state {
            self.active[hand as usize] = None;
        }
        hold.state = HoldState::Broken;
    }

    fn break_hold(&mut self, h: usize, frame: i64, out: &mut Vec<Outcome>) {
        self.drop_hold(h, Some(frame), out);
    }

    fn emit_tick(&mut self, h: usize, out: &mut Vec<Outcome>) {
        let k = self.holds[h].next_tick;
        out.push(self.tick_outcome(h, k, true));
        let hold = &mut self.holds[h];
        hold.next_tick += 1;
        if hold.next_tick == hold.ticks.len() {
            if let HoldState::Active { hand, .. } = hold.state {
                self.active[hand as usize] = None;
            }
            hold.state = HoldState::Done;
        }
    }

    /// Next timed event of an active hold: (frame, is_break).
    fn hold_event(&self, h: usize) -> Option<(i64, bool)> {
        let hold = &self.holds[h];
        let HoldState::Active { released, .. } = hold.state else { return None };
        let tick = hold.ticks.get(hold.next_tick).map(|&f| (f, false));
        let brk = if released { None } else { hold.out_since.map(|f| (f + self.tube_grace, true)) };
        match (tick, brk) {
            // A break at the same frame as a tick wins (the excursion was too long).
            (Some(t), Some(b)) => Some(if b.0 <= t.0 { b } else { t }),
            (t, b) => t.or(b),
        }
    }

    fn activate(&mut self, h: usize, hand: Hand, frame: i64, out: &mut Vec<Outcome>) {
        if self.holds[h].ticks.is_empty() {
            self.holds[h].state = HoldState::Done;
            return;
        }
        self.holds[h].state = HoldState::Active { hand, released: false };
        self.holds[h].out_since = None;
        self.active[hand as usize] = Some(h);
        // A late head hit catches up ticks it was holding through.
        while self.holds[h].next_tick < self.holds[h].ticks.len() && self.holds[h].ticks[self.holds[h].next_tick] < frame {
            self.emit_tick(h, out);
        }
    }

    fn resolve(&mut self, s: Shot, out: &mut Vec<Outcome>) {
        let w = self.windows;
        // Rank: (assist tier, |timing error|, id, sub). Tier 1 = reached only
        // through the assisted volume (rules 3+); never set without assist.
        let tiered = self.arena.assist && self.arena.rules >= 3;
        let mut best: Option<(u8, i64, u32, u8, usize)> = None;
        let mut mine: Option<(f32, usize)> = None;
        for i in self.head..self.targets.len() {
            let t = self.targets[i];
            if t.frame - self.lead_frames(&t).max(w.good) > s.frame {
                if t.kind != NoteKind::Mine && t.frame - (self.approach as f32 / MINE_SPEED) as i64 > s.frame {
                    break;
                }
                continue;
            }
            if self.state[i] != TargetState::Pending || !t.kind.accepts(s.hand) {
                continue;
            }
            let err = s.frame - t.frame;
            let Some(dist) = ray_sphere(s.ray, self.position(&t, s.frame), self.hit_radius(&t)) else { continue };
            if t.kind == NoteKind::Mine {
                // Visible and not yet past: shooting it is a penalty.
                if err >= -self.lead_frames(&t) && err <= w.good && mine.map_or(true, |(d, _)| dist < d) {
                    mine = Some((dist, i));
                }
                continue;
            }
            if err.abs() > w.good {
                continue;
            }
            let tier = u8::from(tiered && ray_sphere(s.ray, self.position(&t, s.frame), self.radius * t.radius_scale).is_none());
            let key = (tier, err.abs(), t.id, t.sub, i);
            if best.map_or(true, |b| (key.0, key.1, key.2, key.3) < (b.0, b.1, b.2, b.3)) {
                best = Some(key);
            }
        }
        if let Some((_, _, _, _, i)) = best {
            let t = self.targets[i];
            let err = s.frame - t.frame;
            let j = w.classify(err).expect("within good window");
            self.state[i] = TargetState::Done(j);
            let pos = self.position(&t, s.frame);
            let bullseye = self.pays_bullseyes() && ray_sphere(s.ray, pos, self.hit_radius(&t) * BULLSEYE).is_some();
            self.hit[i] = (s.frame, err, bullseye);
            let o = Outcome { note_id: Some(t.id), judgement: j, error: err, hand: Some(s.hand), frame: s.frame, target_frame: t.frame, pos, part: Part::Note, bullseye };
            match t.role {
                Role::Note => out.push(o),
                Role::Pip(k) => out.push(Outcome { part: Part::Pip(k), bullseye: false, ..o }),
                Role::HoldHead { hold } => {
                    out.push(o);
                    self.activate(hold, s.hand, s.frame, out);
                }
                Role::TwinHalf { partner } => match self.state[partner] {
                    TargetState::Pending => out.push(Outcome { part: Part::TwinHalf, bullseye: false, ..o }),
                    TargetState::Done(pj) => {
                        let (pf, perr, both) = self.hit[partner];
                        if (s.frame - pf).abs() <= self.twin_gap && pj.rank() < 3 {
                            let (j, error) = if (pj.rank(), perr.abs()) > (j.rank(), err.abs()) { (pj, perr) } else { (j, err) };
                            out.push(Outcome { judgement: j, error, bullseye: bullseye && both, ..o });
                        } else {
                            out.push(Outcome { judgement: Judgement::Miss, error: 0, bullseye: false, ..o });
                        }
                    }
                },
            }
            return;
        }
        // Only a shot that met no target can bring down a slug. While the
        // display is late, its answer belongs to the head samples.
        if !self.waiting_for_head {
            if let Some((o, pos)) = self.obstacles.shoot(s.frame, s.ray, self.arena.head, self.assist_scale(), self.rate) {
                out.push(Outcome { note_id: None, judgement: Judgement::MinePassed, error: 0, hand: Some(s.hand), frame: s.frame, target_frame: o.frame, pos, part: Part::Obstacle, bullseye: false });
                return;
            }
        }
        if let Some((_, i)) = mine {
            let t = self.targets[i];
            self.state[i] = TargetState::Done(Judgement::MineHit);
            out.push(Outcome {
                note_id: Some(t.id),
                judgement: Judgement::MineHit,
                error: s.frame - t.frame,
                hand: Some(s.hand),
                frame: s.frame,
                target_frame: t.frame,
                pos: self.position(&t, s.frame),
                part: Part::Note,
                bullseye: false,
            });
            return;
        }
        out.push(Outcome {
            note_id: None,
            judgement: Judgement::Stray,
            error: 0,
            hand: Some(s.hand),
            frame: s.frame,
            target_frame: s.frame,
            pos: s.ray.origin + s.ray.dir.norm() * self.arena.strike,
            part: Part::Note,
            bullseye: false,
        });
    }

    /// Settle every timed event strictly before `limit` in frame order:
    /// window closes (misses) and active-hold ticks and breaks. Outcomes
    /// carry their event frame, not the poll time.
    fn advance(&mut self, limit: i64, out: &mut Vec<Outcome>) {
        self.settled = self.settled.max(limit);
        loop {
            while self.head < self.targets.len() && self.state[self.head] != TargetState::Pending {
                self.head += 1;
            }
            let close = (self.head < self.targets.len()).then(|| self.targets[self.head].frame + self.windows.good);
            let hold = [Hand::Left, Hand::Right]
                .iter()
                .filter_map(|&hd| self.active[hd as usize])
                .filter_map(|h| self.hold_event(h).map(|(f, b)| (f, b, h)))
                .min_by_key(|&(f, b, h)| (f, !b, h));
            // Normally head samples trail by at most late_grace. A late
            // display can defer just the obstacle, never a note or hold.
            if let Some(f) = self.obstacles.closes().map(|f| f + self.windows.late_grace) {
                if !self.waiting_for_head && f < limit && close.map_or(true, |c| f < c) && hold.map_or(true, |(h, _, _)| f < h) {
                    self.pass_obstacle(out);
                    continue;
                }
            }
            match (close, hold) {
                (Some(c), hold) if c < limit && hold.map_or(true, |(f, _, _)| c <= f) => self.expire_head(c, out),
                (_, Some((f, brk, h))) if f < limit => {
                    if brk {
                        self.break_hold(h, f, out);
                    } else {
                        self.emit_tick(h, out);
                    }
                }
                _ => break,
            }
        }
    }

    fn pass_obstacle(&mut self, out: &mut Vec<Outcome>) {
        let Some((o, hit)) = self.obstacles.close() else { return };
        let judgement = if hit { Judgement::MineHit } else { Judgement::MinePassed };
        out.push(Outcome { note_id: None, judgement, error: 0, hand: None, frame: o.frame, target_frame: o.frame, pos: self.arena.head, part: Part::Obstacle, bullseye: false });
    }

    /// The first pending target's window closed at `closed`.
    fn expire_head(&mut self, closed: i64, out: &mut Vec<Outcome>) {
        let i = self.head;
        let t = self.targets[i];
        let j = if t.kind == NoteKind::Mine { Judgement::MinePassed } else { Judgement::Miss };
        self.state[i] = TargetState::Done(j);
        let o = Outcome { note_id: Some(t.id), judgement: j, error: 0, hand: None, frame: closed, target_frame: t.frame, pos: self.position(&t, closed), part: Part::Note, bullseye: false };
        match t.role {
            Role::Note => out.push(o),
            Role::Pip(k) => out.push(Outcome { part: Part::Pip(k), ..o }),
            Role::HoldHead { hold } => {
                out.push(o);
                self.drop_hold(hold, None, out);
            }
            Role::TwinHalf { partner } => {
                // One Miss for the Twin whether or not the other half was hit.
                if self.state[partner] == TargetState::Pending {
                    self.state[partner] = TargetState::Done(Judgement::Miss);
                }
                out.push(o);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::Note;
    use crate::tempo::TempoMap;

    const RATE: u32 = 48_000;

    fn chart(notes: &[(u32, u64, NoteKind, u8)]) -> Chart {
        Chart {
            song: "t".into(),
            title: "t".into(),
            difficulty: Difficulty::Normal,
            seed: 0,
            tempo: TempoMap::constant(120_000), // 1 beat = 24000 frames
            lead: None,
            windows_ms: None,
            radius: None,
            notes: notes.iter().map(|&(id, tick, kind, col)| Note::tap(id, tick, kind, col, 2.0)).collect(),
            obstacles: Vec::new(),
        }
    }

    fn aim(j: &Judge, i: usize, frame: i64, hand: Hand) -> Shot {
        let t = j.targets()[i];
        let origin = j.arena.head;
        Shot { frame, hand, ray: Ray { origin, dir: j.position(&t, frame) - origin } }
    }

    #[test]
    fn timing_grades_and_signed_error() {
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 960, NoteKind::Any, 5), (3, 1440, NoteKind::Any, 1)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let ms = |m: i64| m * 48;
        // Normal: Perfect 38, Great 72, Good 110 ms.
        let shots = [aim(&j, 0, 24_000 + ms(10), Hand::Right), aim(&j, 1, 48_000 - ms(60), Hand::Left), aim(&j, 2, 72_000 + ms(100), Hand::Left)];
        j.update(&shots, 0, &mut out);
        let got: Vec<_> = out.iter().map(|o| (o.note_id, o.judgement, o.error)).collect();
        assert_eq!(got, vec![
            (Some(1), Judgement::Perfect, ms(10)),
            (Some(2), Judgement::Great, -ms(60)),
            (Some(3), Judgement::Good, ms(100)),
        ]);
        assert!(j.finished());
    }

    /// Dead centre, then `off` hit radii to the side of target `i`.
    fn off_centre(j: &Judge, i: usize, hand: Hand, off: f32) -> Shot {
        let t = j.targets()[i];
        let s = aim(j, i, t.frame, hand);
        let side = s.ray.dir.cross(Vec3 { x: 0.0, y: 1.0, z: 0.0 }).norm() * (j.hit_radius(&t) * off);
        Shot { ray: Ray { origin: s.ray.origin + side, ..s.ray }, ..s }
    }

    #[test]
    fn a_shot_through_the_middle_is_a_bullseye() {
        let c = chart(&[(1, 480, NoteKind::Any, 3)]);
        let hit = |off: f32, arena: Arena| {
            let mut j = Judge::new(&c, RATE, arena);
            let mut out = Vec::new();
            j.update(&[off_centre(&j, 0, Hand::Right, off)], 0, &mut out);
            assert_eq!(out[0].judgement, Judgement::Perfect, "{off}");
            out[0].bullseye
        };
        let now = Arena::default();
        assert!(hit(0.0, now) && hit(BULLSEYE - 0.02, now) && !hit(BULLSEYE + 0.02, now) && !hit(0.95, now));
        assert!(!hit(0.0, Arena { assist: true, ..now }), "not with aim assist");
        assert!(!hit(0.0, Arena { rules: BULLSEYE_RULES - 1, ..now }), "older runs replay as they were scored");
    }

    #[test]
    fn a_twin_needs_both_halves_and_pips_have_no_bullseye() {
        for (right, want) in [(0.0, true), (0.8, false)] {
            let mut j = Judge::new(&twin(), RATE, Arena::default());
            let mut out = Vec::new();
            let half = |j: &Judge, hand: Hand| (0..2).find(|&i| j.targets()[i].kind.accepts(hand)).unwrap();
            let shots = [off_centre(&j, half(&j, Hand::Left), Hand::Left, 0.0), off_centre(&j, half(&j, Hand::Right), Hand::Right, right)];
            j.update(&shots, 0, &mut out);
            assert_eq!(out.iter().map(|o| (o.part, o.bullseye)).collect::<Vec<_>>(), [(Part::TwinHalf, false), (Part::Note, want)]);
        }
        let mut j = Judge::new(&burst(), RATE, Arena::default());
        let mut out = Vec::new();
        let shots: Vec<Shot> = (0..j.targets().len()).map(|i| off_centre(&j, i, Hand::Left, 0.0)).collect();
        j.update(&shots, 0, &mut out);
        assert!(out.iter().all(|o| o.judgement == Judgement::Perfect && o.bullseye == (o.part == Part::Note)), "{out:?}");
    }

    #[test]
    fn misses_expire_only_after_grace_and_late_shot_still_counts() {
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 960, NoteKind::Any, 3)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let w = j.windows;
        // Input sync delayed: poll at a time past the Good window but within grace.
        let late = aim(&j, 0, 24_000 + w.good, Hand::Right);
        j.update(&[late], 24_000 + w.good + w.late_grace, &mut out);
        assert_eq!(out[0].judgement, Judgement::Good);
        out.clear();
        j.update(&[], 48_000 + w.good + w.late_grace, &mut out);
        assert!(out.is_empty(), "not expired at the boundary");
        j.update(&[], 48_000 + w.good + w.late_grace + 1, &mut out);
        assert_eq!(out[0].judgement, Judgement::Miss);
        assert_eq!(out[0].note_id, Some(2));
    }

    #[test]
    fn hand_colours_and_aim_are_enforced() {
        let c = chart(&[(1, 480, NoteKind::Left, 3)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let wrong_hand = aim(&j, 0, 24_000, Hand::Right);
        let mut wide = aim(&j, 0, 24_000, Hand::Left);
        wide.ray.dir = Vec3 { x: 1.0, y: 0.0, z: -1.0 };
        j.update(&[wrong_hand, wide], 0, &mut out);
        assert!(out.iter().all(|o| o.judgement == Judgement::Stray));
        out.clear();
        j.update(&[aim(&j, 0, 24_100, Hand::Left)], 0, &mut out);
        assert_eq!(out[0].judgement, Judgement::Perfect);
    }

    #[test]
    fn simultaneous_notes_two_hands_each_consumed_once() {
        // Two notes at the same tick, same bearing: two shots claim both, a third is stray.
        let c = chart(&[(5, 480, NoteKind::Any, 3), (4, 480, NoteKind::Any, 3)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        let s = aim(&j, 0, 24_000, Hand::Right);
        let l = Shot { hand: Hand::Left, ..s };
        j.update(&[s, l, s], 0, &mut out);
        // Left processed first (same frame, hand order), lowest id wins ties.
        assert_eq!(out[0].hand, Some(Hand::Left));
        assert_eq!(out[0].note_id, Some(4));
        assert_eq!(out[1].note_id, Some(5));
        assert_eq!(out[2].judgement, Judgement::Stray);
    }

    #[test]
    fn closest_in_time_wins_among_overlapping() {
        // Two notes a sixteenth apart (6000 frames = 125 ms) on the same bearing.
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 600, NoteKind::Any, 3)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        j.radius = 50.0; // make both geometrically eligible
        let mut out = Vec::new();
        j.update(&[aim(&j, 1, 24_000 + 3_500, Hand::Right)], 0, &mut out);
        assert_eq!(out[0].note_id, Some(2));
        assert_eq!(out[0].error, -2_500);
    }

    #[test]
    fn outcome_order_is_independent_of_polling() {
        // Note 1 is missed, note 2 is hit 50 ms late. One coarse poll spanning
        // both deadlines must give the same ordered outcomes as fine polls.
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 600, NoteKind::Any, 5)]);
        let run = |polls: &[i64]| {
            let mut j = Judge::new(&c, RATE, Arena::default());
            let shot = aim(&j, 1, 30_000 + 2_400, Hand::Left); // 50 ms late: Great
            let mut out = Vec::new();
            // Deliver the shot at the first poll at or after its frame + 40 ms.
            let mut sent = false;
            for &now in polls {
                let deliver = !sent && now >= shot.frame + 1_920;
                sent |= deliver;
                j.update(if deliver { std::slice::from_ref(&shot) } else { &[] }, now, &mut out);
            }
            out.iter().map(|o| (o.note_id, o.judgement, o.frame)).collect::<Vec<_>>()
        };
        let fine: Vec<i64> = (0..200).map(|i| i * 533).collect();
        let coarse = [0, 40_000, 100_000];
        let a = run(&fine);
        assert_eq!(a, run(&coarse));
        assert_eq!(a[0].1, Judgement::Miss, "{a:?}");
        assert_eq!(a[1].1, Judgement::Great);
    }

    #[test]
    fn mines() {
        let c = chart(&[(1, 480, NoteKind::Mine, 3), (2, 960, NoteKind::Mine, 6)]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        // Shooting a mine well before its time still counts against you.
        j.update(&[aim(&j, 0, 10_000, Hand::Right)], 10_000, &mut out);
        assert_eq!(out[0].judgement, Judgement::MineHit);
        j.update(&[], 200_000, &mut out);
        assert_eq!(out[1].judgement, Judgement::MinePassed);
        assert!(j.finished());
    }

    #[test]
    fn aim_assist_doubles_note_volumes_but_not_mines() {
        // A tap (col 3) and a mine (col 6), each shot 1.5 hit radii above
        // centre: a stray and an unshot mine without assist; with assist
        // the tap is Perfect and the mine still unhit.
        let c = chart(&[(1, 480, NoteKind::Any, 3), (2, 960, NoteKind::Mine, 6)]);
        let off = |j: &Judge, i: usize, frame: i64| {
            let mut s = aim(j, i, frame, Hand::Right);
            s.ray.dir = j.position(&j.targets()[i], frame) + Vec3 { x: 0.0, y: 1.5 * j.radius, z: 0.0 } - s.ray.origin;
            s
        };
        for assist in [false, true] {
            let mut j = Judge::new(&c, RATE, Arena { assist, ..Arena::default() });
            let mut out = Vec::new();
            let shots = [off(&j, 0, 24_000), off(&j, 1, 48_000)];
            j.update(&shots, 200_000, &mut out);
            let n = |k: Judgement| out.iter().filter(|o| o.judgement == k).count();
            let got = [Judgement::Perfect, Judgement::Miss, Judgement::Stray, Judgement::MineHit, Judgement::MinePassed].map(n);
            let want = if assist { [1, 0, 1, 0, 1] } else { [0, 1, 2, 0, 1] };
            assert_eq!(got, want, "assist {assist}: {out:?}");
            assert_eq!(j.radius, chart(&[]).difficulty.target_radius(), "drawn size unchanged");
        }
        // Aimed at the mine's centre it still counts with assist.
        let mut j = Judge::new(&c, RATE, Arena { assist: true, ..Arena::default() });
        let mut out = Vec::new();
        j.update(&[aim(&j, 1, 48_000, Hand::Right)], 48_000, &mut out);
        assert!(out.iter().any(|o| o.judgement == Judgement::MineHit), "{out:?}");
    }

    #[test]
    fn assisted_shot_on_a_note_is_not_taken_by_a_neighbour_closer_in_time() {
        // Normal, standing: note 2 sits half a row (6 deg, 0.73 m at 7 m)
        // above note 1, inside note 1's assisted reach (2 x 0.42 m) but not
        // its plain one, as fractional rows, burst pips and seated cells
        // (8 deg columns) can. Note 1 is shot dead centre 70 ms late; note 2
        // is due 1/16 (125 ms) after note 1, so 55 ms early at the shot.
        let mut c = chart(&[(1, 480, NoteKind::Any, 3), (2, 600, NoteKind::Any, 3)]);
        c.notes[1].row = 2.5;
        let frame = 24_000 + 3_360; // 70 ms late on note 1
        let run = |rules: u16| {
            let mut j = Judge::new(&c, RATE, Arena { assist: true, rules, ..Arena::default() });
            assert!(ray_sphere(aim(&j, 0, frame, Hand::Right).ray, j.position(&j.targets()[1], frame), j.hit_radius(&j.targets()[1])).is_some(), "setup: note 2 reachable");
            let mut out = Vec::new();
            j.update(&[aim(&j, 0, frame, Hand::Right)], 200_000, &mut out);
            out.iter().map(|o| (o.note_id, o.judgement)).collect::<Vec<_>>()
        };
        // Rules 2 (kept for old replays): timing alone, note 2 is taken early
        // and note 1 misses.
        let old = run(2);
        assert_eq!(old[0], (Some(2), Judgement::Great), "{old:?}");
        assert!(old.contains(&(Some(1), Judgement::Miss)), "{old:?}");
        // Rules 3: the note the shot is on wins; note 2 is left to expire.
        let new = run(3);
        assert_eq!(new[0].0, Some(1), "{new:?}");
        assert!(new.contains(&(Some(2), Judgement::Miss)), "{new:?}");
        // A shot inside neither unassisted volume still ranks by timing.
        let mut j = Judge::new(&c, RATE, Arena { assist: true, ..Arena::default() });
        let (p1, p2) = (j.position(&j.targets()[0], frame), j.position(&j.targets()[1], frame));
        let mid = p1 + (p2 - p1) * 0.5 + Vec3 { x: 0.5, y: 0.0, z: 0.0 }; // ~0.64 m from both
        let s = Shot { frame, hand: Hand::Right, ray: Ray { origin: j.arena.head, dir: mid - j.arena.head } };
        for (i, p) in [(0, p1), (1, p2)] {
            let t = j.targets()[i];
            assert!(ray_sphere(s.ray, p, j.radius * t.radius_scale).is_none() && ray_sphere(s.ray, p, j.hit_radius(&t)).is_some(), "setup: assisted reach only");
        }
        let mut out = Vec::new();
        j.update(&[s], frame, &mut out);
        assert_eq!(out[0].note_id, Some(2), "{out:?}");
        // Without assist, rules 2 and 3 judge identically.
        for rules in [2, 3] {
            let mut j = Judge::new(&c, RATE, Arena { rules, ..Arena::default() });
            let mut out = Vec::new();
            j.update(&[aim(&j, 0, frame, Hand::Right)], 200_000, &mut out);
            assert_eq!(out[0].note_id, Some(1), "rules {rules}: {out:?}");
        }
    }

    #[test]
    fn easy_lane_bias_turns_easy_targets_toward_the_dominant_side_only() {
        let mut c = chart(&[(1, 480, NoteKind::Any, 3), (2, 960, NoteKind::Any, 1)]);
        let azs = |c: &Chart, lean| Judge::new(c, RATE, Arena { lean, ..Arena::default() }).targets().iter().map(|t| t.az).collect::<Vec<_>>();
        // Normal: the lean is ignored.
        assert_eq!(azs(&c, Some(Hand::Right)), azs(&c, None));
        c.difficulty = Difficulty::Easy;
        assert_eq!(azs(&c, None), vec![0.0, -24.0]);
        assert_eq!(azs(&c, Some(Hand::Right)), vec![EASY_LEAN_DEG, -24.0 + EASY_LEAN_DEG]);
        assert_eq!(azs(&c, Some(Hand::Left)), vec![-EASY_LEAN_DEG, -24.0 - EASY_LEAN_DEG]);
        // A shot at the leaned lock point hits it.
        let mut j = Judge::new(&c, RATE, Arena { lean: Some(Hand::Left), ..Arena::default() });
        let mut out = Vec::new();
        j.update(&[aim(&j, 0, 24_000, Hand::Left)], 24_000, &mut out);
        assert_eq!(out[0].judgement, Judgement::Perfect);
    }

    #[test]
    fn same_edge_scores_identically_regardless_of_poll_time() {
        // The architecture's first question: a delayed render/poll must not
        // change the judgement of a given edge.
        let c = chart(&[(1, 480, NoteKind::Any, 4)]);
        let mut results = Vec::new();
        for poll_delay in [0i64, 500, 2_000, 2_879] {
            let mut j = Judge::new(&c, RATE, Arena::default());
            let mut out = Vec::new();
            let s = aim(&j, 0, 24_000 + 900, Hand::Left);
            j.update(&[s], s.frame + poll_delay, &mut out);
            results.push((out[0].judgement, out[0].error));
        }
        assert!(results.windows(2).all(|w| w[0] == w[1]), "{results:?}");
    }

    // ---- Shapes ----------------------------------------------------------

    use crate::chart::Shape;

    fn shaped(notes: Vec<Note>) -> Chart {
        Chart { notes, ..chart(&[]) }
    }

    fn idx(j: &Judge, id: u32, sub: u8) -> usize {
        j.targets().iter().position(|t| t.id == id && t.sub == sub).unwrap()
    }

    fn input(j: &Judge, i: usize, frame: i64, hand: Hand, kind: InputKind) -> Input {
        let s = aim(j, i, frame, hand);
        Input { frame, hand, kind, ray: s.ray }
    }

    fn cursor_aim(j: &Judge, h: usize, frame: i64, hand: Hand) -> Input {
        let origin = j.arena.head;
        let dir = j.hold_cursor(&j.holds()[h], frame) - origin;
        Input { frame, hand, kind: InputKind::Aim, ray: Ray { origin, dir } }
    }

    /// Deliver inputs at the first poll at or after their frame + `delay`.
    fn drive(c: &Chart, inputs: &[Input], polls: impl Iterator<Item = i64>, delay: i64) -> Vec<(Option<u32>, Judgement, Part, i64)> {
        let mut j = Judge::new(c, RATE, Arena::default());
        let mut out = Vec::new();
        let mut next = 0;
        for now in polls {
            let start = next;
            while next < inputs.len() && inputs[next].frame + delay <= now {
                next += 1;
            }
            j.update_inputs(&inputs[start..next], now, &mut out);
        }
        assert!(j.finished());
        out.iter().map(|o| (o.note_id, o.judgement, o.part, o.frame)).collect()
    }

    fn polls(step: i64) -> impl Iterator<Item = i64> {
        (0..).map(move |k| k * step).take_while(|&f| f < 200_000)
    }

    fn twin() -> Chart {
        shaped(vec![Note { shape: Shape::Twin { col2: 5, row2: 2.0 }, ..Note::tap(7, 480, NoteKind::Any, 1, 2.0) }])
    }

    #[test]
    fn armour_stays_put_and_takes_every_hit_on_its_beat() {
        let c = shaped(vec![Note { shape: Shape::Armour { n: 2, step: 240 }, ..Note::tap(1, 960, NoteKind::Any, 2, 2.0) }]);
        let mut j = Judge::new(&c, RATE, Arena::default());
        let t: Vec<Target> = j.targets().to_vec();
        assert_eq!(t.iter().map(|t| t.form).collect::<Vec<_>>(), [2, 1, 0].map(|left| Form::Armour { left }));
        for f in [t[0].frame - 9000, t[0].frame, t[1].frame, t[2].frame] {
            assert!(t.iter().all(|x| j.position(x, f) == j.position(&t[0], f)), "one enemy");
        }
        let mut out = Vec::new();
        // The same aim three times, the second 10 ms late.
        for (i, late) in [(0, 0), (1, 480), (2, 0)] {
            let s = Shot { frame: t[i].frame + late, ..aim(&j, i, t[i].frame, Hand::Left) };
            j.update(&[s], s.frame, &mut out);
        }
        assert_eq!(out.iter().map(|o| (o.part, o.judgement, o.error)).collect::<Vec<_>>(), [(Part::Note, Judgement::Perfect, 0), (Part::Pip(1), Judgement::Perfect, 480), (Part::Pip(2), Judgement::Perfect, 0)]);
        assert!(j.finished());
    }

    #[test]
    fn a_splitters_two_part_after_its_beat_and_wait_in_place() {
        let c = shaped(vec![Note { shape: Shape::Split { step: 240, dir: (1.0, 0.0) }, ..Note::tap(1, 960, NoteKind::Any, 3, 2.0) }]);
        let j = Judge::new(&c, RATE, Arena::default());
        let [head, a, b] = [0, 1, 2].map(|i| j.targets()[i]);
        assert_eq!((head.form, a.form, b.form), (Form::Splitter, Form::Shard { first: true }, Form::Shard { first: false }));
        for f in [head.frame - 20_000, head.frame] {
            assert_eq!((j.position(&a, f), j.position(&b, f)), (j.position(&head, f), j.position(&head, f)), "together until the beat");
        }
        let (x, y) = (j.position(&a, a.frame), j.position(&b, b.frame));
        assert!(x.x > 1.0 && y.x < -1.0, "{x:?} {y:?}");
        for t in [a, b] {
            let open = t.frame - j.windows.good;
            assert!((j.position(&t, open) - j.position(&t, t.frame)).len() < 1e-4, "still before its window opens");
            let mut last = j.position(&t, head.frame);
            for f in (head.frame..t.frame).step_by(533) {
                let p = j.position(&t, f);
                assert!((p - last).len() < 0.35 && ((p - j.arena.head).len() - j.arena.strike).abs() < 1e-3, "no jump, and on the strike shell");
                last = p;
            }
        }
    }

    #[test]
    fn a_shield_leaves_a_smaller_spot_on_the_cell() {
        let c = shaped(vec![Note { shape: Shape::Guard { side: Hand::Right }, ..Note::tap(1, 960, NoteKind::Any, 3, 2.0) }]);
        let run = |off: f32| {
            let mut j = Judge::new(&c, RATE, Arena::default());
            let t = j.targets()[0];
            let mut s = aim(&j, 0, t.frame, Hand::Left);
            let at = j.position(&t, t.frame) + Vec3 { x: off * j.radius, y: 0.0, z: 0.0 };
            s.ray.dir = at - s.ray.origin;
            let mut out = Vec::new();
            j.update(&[s], t.frame, &mut out);
            out[0].judgement
        };
        assert_eq!((run(0.0), run(-0.8), run(0.95)), (Judgement::Perfect, Judgement::Perfect, Judgement::Stray));
    }

    /// A weak spot is never the smallest thing in a chart: larger than that
    /// difficulty's pips, smaller than a tap. On Normal a shot 0.9 radii out
    /// hits it now, and still strays in a replay of older rules.
    #[test]
    fn a_weak_spot_is_larger_than_the_charts_pips() {
        for d in Difficulty::ALL {
            let (guard, pip) = (guard_radius_scale(d, RULES), pip_radius_scale(d, RULES));
            assert!(pip < guard && guard < 1.0, "{d:?}: pip {pip}, guard {guard}");
        }
        assert_eq!(guard_radius_scale(Difficulty::Hard, RULES), GUARD_RADIUS_SCALE, "Hard and Expert as before");
        let c = shaped(vec![Note { shape: Shape::Guard { side: Hand::Left }, ..Note::tap(1, 960, NoteKind::Any, 3, 2.0) }]);
        let shot = |rules: u16, off: f32| {
            let mut j = Judge::new(&c, RATE, Arena { rules, ..Arena::default() });
            let t = j.targets()[0];
            let mut s = aim(&j, 0, t.frame, Hand::Right);
            s.ray.dir = j.position(&t, t.frame) + Vec3 { x: off * j.radius, y: 0.0, z: 0.0 } - s.ray.origin;
            let mut out = Vec::new();
            j.update(&[s], t.frame, &mut out);
            out[0].judgement
        };
        assert_eq!(shot(RULES, 0.9), Judgement::Perfect);
        assert_eq!(shot(RULES, -0.9), Judgement::Perfect);
        assert_eq!(shot(GUARD_EASY_RULES - 1, 0.9), Judgement::Stray);
        assert_eq!(shot(RULES, 0.95), Judgement::Stray);
    }

    #[test]
    fn twin_needs_both_hands_within_gap_and_scores_worse_grade() {
        let c = twin();
        let j = Judge::new(&c, RATE, Arena::default());
        let (l, r) = (idx(&j, 7, 0), idx(&j, 7, 1));
        assert_eq!(j.targets()[l].kind, NoteKind::Left);
        assert_eq!(j.targets()[r].kind, NoteKind::Right);
        let ms = |m: i64| m * 48;
        // Right hand on the left half is a stray; then a proper pair, 50 ms apart.
        let ins = [
            input(&j, l, 24_000 - ms(5), Hand::Right, InputKind::Press),
            input(&j, l, 24_000, Hand::Left, InputKind::Press),
            input(&j, r, 24_000 + ms(50), Hand::Right, InputKind::Press),
        ];
        let mut j2 = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        j2.update_inputs(&ins, 100_000, &mut out);
        let got: Vec<_> = out.iter().map(|o| (o.judgement, o.part, o.error)).collect();
        assert_eq!(got, vec![
            (Judgement::Stray, Part::Note, 0),
            (Judgement::Perfect, Part::TwinHalf, 0),
            (Judgement::Great, Part::Note, ms(50)),
        ]);
        assert!(j2.finished());

        // Halves 70 ms apart: one Miss for the Twin.
        let ins = [input(&j, l, 24_000 - ms(35), Hand::Left, InputKind::Press), input(&j, r, 24_000 + ms(35), Hand::Right, InputKind::Press)];
        let seq = drive(&c, &ins, polls(533), 0);
        assert_eq!(seq.iter().map(|x| (x.1, x.2)).collect::<Vec<_>>(), vec![(Judgement::Perfect, Part::TwinHalf), (Judgement::Miss, Part::Note)]);

        // Only one half hit: a single Miss when the window closes.
        let ins = [input(&j, r, 24_000, Hand::Right, InputKind::Press)];
        let seq = drive(&c, &ins, polls(533), 0);
        assert_eq!(seq.len(), 2);
        assert_eq!((seq[1].1, seq[1].2, seq[1].3), (Judgement::Miss, Part::Note, 24_000 + j.windows.good));
    }

    fn burst() -> Chart {
        // c2, 3 pips a sixteenth (6000 frames) apart moving right.
        shaped(vec![Note { shape: Shape::Burst { n: 3, step: 120, dir: (1.0, 0.0) }, ..Note::tap(3, 480, NoteKind::Any, 2, 2.0) }])
    }

    #[test]
    fn burst_head_and_pips_are_separate_notes_with_smaller_volumes() {
        let c = burst();
        let j = Judge::new(&c, RATE, Arena::default());
        assert_eq!(j.targets().len(), 4);
        assert_eq!(j.targets()[3].frame, 24_000 + 18_000);
        assert_eq!(j.targets()[2].role, Role::Pip(2));
        let mut ins: Vec<Input> = (0..4).map(|k| input(&j, k, j.targets()[k].frame, Hand::Right, InputKind::Press)).collect();
        // Pip 2 aimed 0.95 hit radii off-centre: inside a head volume, outside
        // a pip's (0.9x on Easy/Normal, 0.8x on Hard/Expert).
        let off = Vec3 { x: 0.0, y: 0.95 * j.radius, z: 0.0 };
        let p2 = j.position(&j.targets()[2], j.targets()[2].frame);
        ins[2].ray.dir = p2 + off - ins[2].ray.origin;
        let seq = drive(&c, &ins, polls(400), 0);
        let parts: Vec<_> = seq.iter().map(|x| (x.1, x.2)).collect();
        assert_eq!(parts, vec![
            (Judgement::Perfect, Part::Note),
            (Judgement::Perfect, Part::Pip(1)),
            (Judgement::Stray, Part::Note),
            (Judgement::Miss, Part::Pip(2)),
            (Judgement::Perfect, Part::Pip(3)),
        ]);
    }

    fn hold() -> Chart {
        // d2 -> f2, dur 960 ticks = 2 beats: ticks at 36k, 48k, 60k, 72k.
        let mut path = [(0.0, 0.0); crate::chart::MAX_PATH];
        path[0] = (3.0, 2.0);
        path[1] = (5.0, 2.0);
        shaped(vec![
            Note { shape: Shape::Hold { dur: 960, path, len: 2 }, ..Note::tap(1, 480, NoteKind::Right, 3, 2.0) },
            Note::tap(2, 2400, NoteKind::Left, 1, 2.0),
        ])
    }

    /// Press the head, follow the cursor with aim samples every `step` frames
    /// until `release`, optionally looking away during `away`.
    fn hold_inputs(j: &Judge, release: i64, away: core::ops::Range<i64>, step: i64) -> Vec<Input> {
        let mut v = vec![input(j, 0, 24_000, Hand::Right, InputKind::Press)];
        let mut f = 24_000 + step;
        while f < release {
            let mut a = cursor_aim(j, 0, f, Hand::Right);
            if away.contains(&f) {
                a.ray.dir = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
            }
            v.push(a);
            f += step;
        }
        v.push(Input { kind: InputKind::Release, ..cursor_aim(j, 0, release, Hand::Right) });
        let last = idx(j, 2, 0);
        v.push(input(j, last, 120_000, Hand::Left, InputKind::Press));
        v
    }

    fn kinds(seq: &[(Option<u32>, Judgement, Part, i64)]) -> Vec<(Judgement, Part)> {
        seq.iter().map(|x| (x.1, x.2)).collect()
    }

    #[test]
    fn hold_full_early_release_tube_break_and_missed_head() {
        use Judgement::{Miss, Perfect};
        let c = hold();
        let j = Judge::new(&c, RATE, Arena::default());
        let h = &j.holds()[0];
        assert_eq!(h.ticks, vec![36_000, 48_000, 60_000, 72_000]);
        assert_eq!((h.start, h.end, h.release_ok), (24_000, 72_000, 60_000));
        let tail = (Perfect, Part::Note);
        let t = |k| Part::Tick(k);

        // Held to the end (released inside the final eighth is fine too).
        for release in [72_500, 65_000] {
            let seq = drive(&c, &hold_inputs(&j, release, 0..0, 533), polls(533), 0);
            assert_eq!(kinds(&seq), vec![(Perfect, Part::Note), (Perfect, t(1)), (Perfect, t(2)), (Perfect, t(3)), (Perfect, t(4)), tail]);
        }

        // Released early: break at the release frame, remaining ticks dropped.
        let seq = drive(&c, &hold_inputs(&j, 50_000, 0..0, 533), polls(533), 0);
        assert_eq!(kinds(&seq), vec![(Perfect, Part::Note), (Perfect, t(1)), (Perfect, t(2)), (Miss, Part::Break), (Miss, t(3)), (Miss, t(4)), tail]);
        assert_eq!(seq[3].3, 50_000);

        // Out of the tube from ~40k: break 150 ms (7200 frames) after the first
        // outside sample, before tick 2.
        let ins = hold_inputs(&j, 72_500, 40_000..60_000, 500);
        let first_out = ins.iter().find(|e| e.kind == InputKind::Aim && e.frame >= 40_000).unwrap().frame;
        let seq = drive(&c, &ins, polls(533), 0);
        assert_eq!(kinds(&seq), vec![(Perfect, Part::Note), (Perfect, t(1)), (Miss, Part::Break), (Miss, t(2)), (Miss, t(3)), (Miss, t(4)), tail]);
        assert_eq!(seq[2].3, first_out + 7_200);

        // At the hold's start, time outside the tube counts only after the
        // 200 ms onset (9600 frames from 24k): 330 ms away with 146 ms of it
        // after the onset is forgiven; staying away breaks at 24k + onset + grace.
        let seq = drive(&c, &hold_inputs(&j, 72_500, 24_000..40_000, 500), polls(533), 0);
        assert_eq!(seq.len(), 6);
        assert!(seq.iter().all(|x| x.1 == Perfect), "{seq:?}");
        for step in [400, 500, 533] {
            let seq = drive(&c, &hold_inputs(&j, 72_500, 24_000..60_000, step), polls(533), 0);
            // Tick 1 (36k) falls inside the grace, so it is still held.
            assert_eq!(kinds(&seq), vec![(Perfect, Part::Note), (Perfect, t(1)), (Miss, Part::Break), (Miss, t(2)), (Miss, t(3)), (Miss, t(4)), tail]);
            assert_eq!(seq[2].3, 24_000 + 9_600 + 7_200, "step {step}");
        }

        // A brief excursion (< 150 ms) is forgiven.
        let seq = drive(&c, &hold_inputs(&j, 72_500, 40_000..45_000, 500), polls(533), 0);
        assert_eq!(seq.len(), 6);
        assert!(seq.iter().all(|x| x.1 == Perfect));

        // Head never shot: Miss, then all ticks dropped.
        let last = idx(&j, 2, 0);
        let seq = drive(&c, &[input(&j, last, 120_000, Hand::Left, InputKind::Press)], polls(533), 0);
        assert_eq!(kinds(&seq), vec![(Miss, Part::Note), (Miss, t(1)), (Miss, t(2)), (Miss, t(3)), (Miss, t(4)), tail]);
    }

    /// Judge one live batch the way hosts do: sorted, with a catch-up Sync
    /// recorded before it when it holds a late input.
    fn live_batch(j: &mut Judge, rec: &mut crate::replay::Replay, mut b: Vec<Input>, now: i64, out: &mut Vec<Outcome>) {
        Judge::sort_batch(&mut b);
        if let Some(s) = j.catch_up(&b) {
            rec.record(&[s]);
        }
        rec.record(&b);
        j.update_inputs(&b, now, out);
    }

    #[test]
    fn late_release_edge_replays_like_live_with_a_catch_up_sync() {
        use crate::replay::Replay;
        use Judgement::{Miss, Perfect};
        let c = hold();
        let geo = Judge::new(&c, RATE, Arena::default());
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut rec = Replay::new(&c, RATE, &Arena::default(), false);
        let mut live = Vec::new();
        let g = j.windows.late_grace;
        live_batch(&mut j, &mut rec, vec![input(&geo, 0, 24_000, Hand::Right, InputKind::Press)], 24_533, &mut live);
        let mut f = 24_533;
        while f < 47_400 {
            live_batch(&mut j, &mut rec, vec![cursor_aim(&geo, 0, f, Hand::Right)], f + 533, &mut live);
            f += 533;
        }
        // A poll with no input settles past tick 2 (48k): live credits it.
        live_batch(&mut j, &mut rec, vec![], 48_000 + g + 500, &mut live);
        assert_eq!(j.settled(), 48_500);
        // The release edge (47.9k, before tick 2) arrives one poll later.
        let rel = Input { kind: InputKind::Release, ..cursor_aim(&geo, 0, 47_900, Hand::Right) };
        live_batch(&mut j, &mut rec, vec![rel], 48_000 + g + 1_033, &mut live);
        // Later polls bring no late input: no more Syncs.
        live_batch(&mut j, &mut rec, vec![input(&geo, idx(&geo, 2, 0), 120_000, Hand::Left, InputKind::Press)], 120_533, &mut live);
        j.update_inputs(&[], 200_000, &mut live);
        let t = |k| Part::Tick(k);
        let got: Vec<_> = live.iter().map(|o| (o.judgement, o.part)).collect();
        assert_eq!(got[..3], [(Perfect, Part::Note), (Perfect, t(1)), (Perfect, t(2))], "{got:?}");
        assert!(got.contains(&(Miss, Part::Break)), "{got:?}");
        let syncs: Vec<_> = rec.inputs.iter().filter(|e| e.kind == InputKind::Sync).map(|e| e.frame).collect();
        assert_eq!(syncs, vec![48_500 + g], "one Sync, settling to where live play was");

        let back = Replay::from_bytes(&rec.to_bytes()).unwrap();
        let (_, out) = back.play_back(&c).unwrap();
        assert_eq!(out, live, "playback matches live");
        // Without the Sync, playback breaks the hold before tick 2.
        let mut nosync = back.clone();
        nosync.inputs.retain(|e| e.kind != InputKind::Sync);
        let (_, out2) = nosync.play_back(&c).unwrap();
        assert_ne!(out2, live);
        assert!(out2.iter().any(|o| o.part == t(2) && o.judgement == Miss), "{out2:?}");
    }

    #[test]
    fn catch_up_is_quiet_for_in_order_batches() {
        let c = hold();
        let geo = Judge::new(&c, RATE, Arena::default());
        let mut j = Judge::new(&c, RATE, Arena::default());
        let mut out = Vec::new();
        for ins in hold_inputs(&geo, 72_500, 40_000..45_000, 533) {
            assert_eq!(j.catch_up(&[ins]), None);
            j.update_inputs(&[ins], ins.frame + 533, &mut out);
        }
        // Unsorted within a batch: still in order once sorted, and on time.
        let mut b = vec![cursor_aim(&geo, 0, 30_000, Hand::Right), input(&geo, 0, 24_000, Hand::Right, InputKind::Press)];
        Judge::sort_batch(&mut b);
        assert_eq!(b[0].kind, InputKind::Press);
    }

    #[test]
    fn shape_outcomes_are_independent_of_polling() {
        // Hold break, twin and burst in one chart; the full ordered outcome
        // sequence must not depend on sync cadence or delivery delay.
        let mut notes = hold().notes;
        notes.truncate(1);
        let mut b = burst().notes[0];
        b.id = 2;
        b.tick = 1200; // pips at 1320..1560, between hold ticks
        let mut t = twin().notes[0];
        t.id = 3;
        t.tick = 1680;
        notes.extend([b, t]);
        let c = shaped(notes);
        let j = Judge::new(&c, RATE, Arena::default());
        let mut ins = hold_inputs(&j, 72_500, 50_000..70_000, 750);
        ins.pop(); // no note 2 tap in this chart
        for k in 0..4 {
            let i = idx(&j, 2, k);
            if k != 2 {
                ins.push(input(&j, i, j.targets()[i].frame + 300, Hand::Left, InputKind::Press));
            }
        }
        ins.push(input(&j, idx(&j, 3, 0), 84_000 - 1_000, Hand::Left, InputKind::Press));
        ins.sort_by_key(|e| e.frame);
        let reference = drive(&c, &ins, polls(533), 0);
        assert!(reference.iter().any(|x| x.2 == Part::Break));
        assert!(reference.iter().any(|x| x.2 == Part::Pip(2) && x.1 == Judgement::Miss));
        for (step, delay) in [(400, 0), (667, 600), (533, 2_000), (800, 2_399)] {
            assert_eq!(drive(&c, &ins, polls(step), delay), reference, "{step} {delay}");
        }
    }

    #[test]
    fn perfect_outcomes_match_max_score() {
        let mut notes = hold().notes;
        let mut b = burst().notes[0];
        b.id = 5;
        b.tick = 3000;
        let mut t = twin().notes[0];
        t.id = 6;
        t.tick = 4000;
        notes.extend([b, t]);
        let c = shaped(notes);
        let j = Judge::new(&c, RATE, Arena::default());
        let p = j.perfect_outcomes();
        // hold head + 4 ticks, tap, burst head + 3 pips, twin.
        assert_eq!(p.len(), 1 + 4 + 1 + 4 + 1);
        assert!(p.windows(2).all(|w| w[0].frame <= w[1].frame));
        let max = crate::score::max_score_for(&j, Difficulty::Normal);
        assert_eq!(max, 4 * 450 + 4 * 20 + 3 * 100);
    }
}

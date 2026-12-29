//! Player profile: settings, calibration, best results and tutorial state.
//!
//! Stored as line-based text (`pulsefire-profile 1`) rather than JSON so the
//! crate needs no dependencies and the file stays diff-able. Writes are
//! atomic: temp file, fsync, rename. Recovery backs up the original before
//! repairing syntax errors or starting fresh (GAME_DESIGN §7 "Saving").

use crate::icon::Icon;
use pulsefire_core::obstacle::Level;
use pulsefire_core::calibration::AudioRoute;
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::score::Grade;
use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};

pub const PROFILE_VERSION: u32 = 1;

/// Line kinds this build reads. Others (from newer builds) are kept
/// verbatim in [`Profile::extra`] and written back on save.
const KNOWN_LINES: [&str; 17] = ["hints", "set", "untaught", "tutorial", "calibrated", "seen", "route", "offsets", "best", "practice", "medal", "mission", "tour", "daily", "drawn", "career", "weekly"];

/// A tunable setting, its range and step. Used by the settings screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    InputOffset,
    VisualOffset,
    Haptics,
    MusicVolume,
    SfxVolume,
    ApproachSpeed,
    Brightness,
    DominantHand,
    OneHand,
    Seated,
    ShowMs,
    ReduceMotion,
    PerfHud,
    TracerColour,
    /// Display refresh request (Hz).
    RefreshRate,
    /// Hand colour set (index into [`HAND_COLOURS`]).
    HandColours,
    /// Arena palette (index into [`ARENAS`]); locked choices fall back to SONG.
    Arena,
    /// Target shell style (index into [`SHELLS`]).
    Shell,
    /// Gun model (index into [`BLASTERS`]), chosen in REWARDS only.
    Blaster,
    /// Gain of hit/hold-tick/milestone sounds (%); 0 is OFF. Replaces the
    /// older HIT SOUNDS toggle (`hit_sounds 0` loads as 0 %).
    HitVolume,
    /// The sound of the song's world (`audio::ambience`), under the music volume.
    WorldVolume,
    /// Light a row of the ground on every beat (GAME_DESIGN §7 Comfort).
    FloorGrid,
    /// Aim assist (GAME_DESIGN §2/§7 Accessibility): doubled note hit
    /// volumes; runs are flagged like No-Fail.
    Assist,
    /// Face the arena where the player looks when a song starts
    /// (GAME_DESIGN §7 Comfort): the host recentres before the run.
    RecentreOnStart,
    /// Button that fires (GAME_DESIGN §7 Input), index into [`FIRE_BUTTONS`]:
    /// trigger, grip, or either.
    FireButton,
    /// How far the trigger (or grip) is pulled when it fires, index into
    /// [`FIRE_POINTS`]; 0 leaves it to the headset's runtime.
    FirePoint,
    /// Blaster tilt against the controller, degrees (positive = up), for
    /// wrists that rest above or below the runtime's aim direction.
    AimAngle,
    /// Judgement overlay (GAME_DESIGN §10 debug): judged hit volumes as
    /// rings and the timing windows as a timeline strip. Drawing only.
    JudgeOverlay,
    /// Walls and beams to dodge, index into [`OBSTACLES`].
    Obstacles,
    LargeMenu,
    /// Speed of the land in a song, % of the music's (GAME_DESIGN §7
    /// Comfort). Drawing only: targets and obstacles keep their times.
    RideSpeed,
}

/// OBSTACLES choices, in setting order.
pub const OBSTACLES: [(&str, Level); 3] = [("OFF", Level::Off), ("LOW", Level::Low), ("FULL", Level::Full)];

/// FIRE choices, in setting order (0 = trigger, the default).
pub const FIRE_BUTTONS: [&str; 3] = ["TRIGGER", "GRIP", "BOTH"];

/// PULL choices, in percent of the full pull; 0 = the runtime decides.
pub const FIRE_POINTS: [i32; 5] = [0, 20, 35, 50, 70];

impl Key {
    pub(crate) fn clamp_value(self, value: i32) -> i32 {
        let (lo, hi, _, _) = self.range();
        value.clamp(lo, hi)
    }

    pub const ALL: [Key; 31] = [
        Key::InputOffset,
        Key::VisualOffset,
        Key::Haptics,
        Key::MusicVolume,
        Key::SfxVolume,
        Key::HitVolume,
        Key::WorldVolume,
        Key::ApproachSpeed,
        Key::Brightness,
        Key::ShowMs,
        Key::DominantHand,
        Key::OneHand,
        Key::FireButton,
        Key::FirePoint,
        Key::AimAngle,
        Key::Seated,
        Key::ReduceMotion,
        Key::RideSpeed,
        Key::FloorGrid,
        Key::RecentreOnStart,
        Key::PerfHud,
        Key::JudgeOverlay,
        Key::TracerColour,
        Key::RefreshRate,
        Key::HandColours,
        Key::Assist,
        Key::Arena,
        Key::Shell,
        Key::Blaster,
        Key::Obstacles,
        Key::LargeMenu,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Key::InputOffset => "input_offset_ms",
            Key::VisualOffset => "visual_offset_ms",
            Key::Haptics => "haptics_pct",
            Key::MusicVolume => "music_pct",
            Key::SfxVolume => "sfx_pct",
            Key::ApproachSpeed => "approach_pct",
            Key::Brightness => "brightness_pct",
            Key::DominantHand => "dominant_hand",
            Key::OneHand => "one_hand",
            Key::Seated => "seated",
            Key::ShowMs => "show_ms",
            Key::ReduceMotion => "reduce_motion",
            Key::PerfHud => "perf_hud",
            Key::TracerColour => "tracer_colour",
            Key::RefreshRate => "refresh_hz",
            Key::HandColours => "hand_colours",
            Key::Arena => "arena",
            Key::Shell => "shell",
            Key::Blaster => "blaster",
            Key::HitVolume => "hit_pct",
            Key::WorldVolume => "world_pct",
            Key::FloorGrid => "floor_grid",
            Key::Assist => "aim_assist",
            Key::RecentreOnStart => "recentre_on_start",
            Key::FireButton => "fire_button",
            Key::FirePoint => "fire_point",
            Key::AimAngle => "aim_angle_deg",
            Key::JudgeOverlay => "judge_overlay",
            Key::Obstacles => "obstacles",
            Key::LargeMenu => "large_menu",
            Key::RideSpeed => "ride_speed",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Key::InputOffset => "INPUT OFFSET",
            Key::VisualOffset => "VISUAL OFFSET",
            Key::Haptics => "HAPTICS",
            Key::MusicVolume => "MUSIC",
            Key::SfxVolume => "SFX",
            Key::ApproachSpeed => "NOTE SPEED",
            Key::Brightness => "BRIGHTNESS",
            Key::DominantHand => "DOMINANT HAND",
            Key::OneHand => "1 HAND",
            Key::Seated => "SEATED",
            Key::ShowMs => "EARLY/LATE",
            Key::ReduceMotion => "REDUCE MOTION",
            Key::PerfHud => "PERFORMANCE HUD",
            Key::TracerColour => "TRACER",
            Key::RefreshRate => "REFRESH",
            Key::HandColours => "HAND COLOURS",
            Key::Arena => "ARENA",
            Key::Shell => "SHELL",
            Key::Blaster => "BLASTER",
            Key::HitVolume => "HITS",
            Key::WorldVolume => "WORLD",
            Key::FloorGrid => "BEAT LINES",
            Key::Assist => "AIM ASSIST",
            Key::RecentreOnStart => "AUTO RECENTRE",
            Key::FireButton => "FIRE",
            Key::FirePoint => "PULL",
            Key::AimAngle => "AIM ANGLE",
            Key::JudgeOverlay => "JUDGE OVERLAY",
            Key::Obstacles => "OBSTACLES",
            Key::LargeMenu => "LARGE MENU",
            Key::RideSpeed => "RIDE SPEED",
        }
    }
    /// Leads the row in SETTINGS; no two rows share one.
    pub fn icon(self) -> Icon {
        match self {
            Key::InputOffset => Icon::Press,
            Key::VisualOffset => Icon::Eye,
            Key::Haptics => Icon::Buzz,
            Key::MusicVolume => Icon::Songs,
            Key::SfxVolume => Icon::Speaker,
            Key::ApproachSpeed => Icon::Speed,
            Key::Brightness => Icon::Sun,
            Key::DominantHand => Icon::Mirror,
            Key::OneHand => Icon::OneHand,
            Key::Seated => Icon::Chair,
            Key::ShowMs => Icon::EarlyLate,
            Key::ReduceMotion => Icon::Calm,
            Key::PerfHud => Icon::Graph,
            Key::TracerColour => Icon::Tracer,
            Key::RefreshRate => Icon::Display,
            Key::HandColours => Icon::Duo,
            Key::Arena => Icon::Arena,
            Key::Shell => Icon::Gem,
            Key::Blaster => Icon::Gun,
            Key::HitVolume => Icon::Hit,
            Key::WorldVolume => Icon::Wind,
            Key::FloorGrid => Icon::Grid,
            Key::Assist => Icon::Magnet,
            Key::RecentreOnStart => Icon::Recentre,
            Key::FireButton => Icon::Trigger,
            Key::FirePoint => Icon::Pull,
            Key::AimAngle => Icon::Angle,
            Key::JudgeOverlay => Icon::Rings,
            Key::Obstacles => Icon::Wall,
            Key::LargeMenu => Icon::Zoom,
            Key::RideSpeed => Icon::Ride,
        }
    }
    /// (min, max, step, default). Booleans are 0/1; the hand is 0 left, 1 right.
    pub fn range(self) -> (i32, i32, i32, i32) {
        match self {
            // Bluetooth sound is commonly 150-250 ms late: a big input offset and
            // an equally negative visual one.
            Key::InputOffset => (-150, 250, 1, 0),
            Key::VisualOffset => (-250, 150, 1, 0),
            Key::Haptics => (0, 100, 10, 70),
            Key::MusicVolume | Key::SfxVolume => (0, 100, 10, 80),
            Key::ApproachSpeed => (80, 130, 5, 100),
            Key::RideSpeed => (50, 100, 25, 100),
            Key::Brightness => (70, 130, 10, 100),
            Key::DominantHand => (0, 1, 1, 1),
            Key::LargeMenu | Key::OneHand | Key::Seated | Key::ReduceMotion | Key::PerfHud | Key::Assist | Key::RecentreOnStart | Key::JudgeOverlay => (0, 1, 1, 0),
            Key::ShowMs => (0, 1, 1, 1),
            Key::TracerColour => (0, TRACER_COLOURS.len() as i32 - 1, 1, 0),
            // 90 Hz default; 120 Hz trades GPU headroom for ~2.8 ms less frame latency.
            Key::RefreshRate => (90, 120, 30, 90),
            Key::HandColours => (0, HAND_COLOURS.len() as i32 - 1, 1, 0),
            Key::Arena => (0, ARENAS.len() as i32 - 1, 1, 0),
            Key::Shell => (0, SHELLS.len() as i32 - 1, 1, 0),
            Key::Blaster => (0, BLASTERS.len() as i32 - 1, 1, 0),
            Key::HitVolume | Key::WorldVolume => (0, 100, 10, 100),
            Key::FloorGrid => (0, 1, 1, 1),
            Key::AimAngle => (-30, 30, 1, 0),
            // LOW: new players meet a few, and FULL is theirs to choose.
            Key::Obstacles => (0, OBSTACLES.len() as i32 - 1, 1, 1),
            Key::FirePoint => (0, FIRE_POINTS.len() as i32 - 1, 1, 0),
            Key::FireButton => (0, FIRE_BUTTONS.len() as i32 - 1, 1, 0),
        }
    }
    /// `v` clamped to the range and rounded to the nearest step from the
    /// minimum (halves round up), e.g. a hand-edited `refresh_hz 100` -> 90
    /// and `haptics 75` -> 80.
    pub fn snap(self, v: i32) -> i32 {
        let (lo, hi, step, _) = self.range();
        let v = v.clamp(lo, hi);
        let n = (v - lo + step / 2) / step;
        (lo + n * step).min(hi)
    }
    pub fn is_toggle(self) -> bool {
        let (lo, hi, _, _) = self.range();
        lo == 0 && hi == 1
    }
    fn from_name(s: &str) -> Option<Key> {
        Key::ALL.into_iter().find(|k| k.name() == s)
    }
}

/// Left/right hand colour sets (GAME_DESIGN §7 Accessibility). Targets also
/// carry a shape cue (side notch), so MONO stays playable.
pub const HAND_COLOURS: [(&str, [f32; 3], [f32; 3]); 4] = [
    ("DEFAULT", [0.10, 0.85, 1.00], [1.00, 0.62, 0.12]),
    // Deuteranopia/protanopia: blue vs orange-yellow.
    ("BLU/YEL", [0.28, 0.56, 1.00], [1.00, 0.80, 0.10]),
    // Tritanopia: magenta vs green.
    ("MAG/GRN", [1.00, 0.36, 0.90], [0.20, 0.95, 0.40]),
    ("MONO", [0.92, 0.92, 0.92], [0.92, 0.92, 0.92]),
];

/// Tracer colours, unlocked at total-star milestones (GAME_DESIGN §7).
/// The last four are earned otherwise ([`TRACER_MEDAL`], [`TRACER_TOUR`],
/// [`TRACER_STREAKS`]).
pub const TRACER_COLOURS: [(&str, [f32; 3], u32); 8] = [
    ("HAND", [1.0, 1.0, 1.0], 0),
    ("ICE", [0.55, 0.95, 1.0], 5),
    ("GOLD", [1.0, 0.82, 0.30], 10),
    ("VIOLET", [0.78, 0.45, 1.0], 20),
    ("ROSE", [1.0, 0.45, 0.62], u32::MAX),
    ("MINT", [0.45, 1.0, 0.72], u32::MAX),
    ("COBALT", [0.28, 0.45, 1.0], u32::MAX),
    ("LIME", [0.72, 1.0, 0.25], u32::MAX),
];
/// Index of the tracer colour that [`TRACER_MEDAL_COUNT`] medals unlock.
pub const TRACER_MEDAL: usize = 4;
pub const TRACER_MEDAL_COUNT: u32 = 10;
/// Index of the tracer colour that clearing a whole tour unlocks.
pub const TRACER_TOUR: usize = 5;
/// Index of the tracer colour that a DAILY streak of
/// [`TRACER_STREAK_DAYS`] days unlocks for good.
pub const TRACER_STREAK: usize = 6;
pub const TRACER_STREAK_DAYS: u32 = 7;
/// Tracer colours that a DAILY streak opens for good: index and days in a
/// row. The second keeps a streak paying off long after COBALT.
pub const TRACER_STREAKS: [(usize, u32); 2] = [(TRACER_STREAK, TRACER_STREAK_DAYS), (7, 30)];

/// Arena palettes (GAME_DESIGN §7 cosmetic unlocks): name and total stars
/// needed. SONG is each song's own palette; PURE is per song and opens with
/// a full combo on that song ([`ARENA_PURE`]); the colours live in
/// `catalogue::arena_palette`.
pub const ARENAS: [(&str, u32); 8] =
    [("SONG", 0), ("DUSK", 30), ("AURORA", 45), ("MIDNIGHT", 60), ("PURE", 0), ("REEF", u32::MAX), ("ORCHID", u32::MAX), ("VOID", u32::MAX)];
pub const ARENA_PURE: usize = 4;
/// Arenas earned with missions (`missions`): index and how many it takes,
/// of three for each chart.
pub const ARENA_MISSIONS: [(usize, u32); 3] = [(5, 24), (6, 72), (7, 120)];

/// Target shell styles (GAME_DESIGN §7 cosmetic unlocks): name and total
/// stars needed. Drawing only: hit volumes never change.
/// DIAMOND and CROWN are earned in ENDLESS ([`SHELL_ENDLESS_RUNS`]), the
/// ones between with missions ([`SHELL_MISSIONS`]).
pub const SHELLS: [(&str, u32); 8] =
    [("PLAIN", 0), ("HALO", 15), ("PRISM", 25), ("DIAMOND", u32::MAX), ("ORBIT", u32::MAX), ("TOTEM", u32::MAX), ("ATOM", u32::MAX), ("CROWN", u32::MAX)];
/// Shells earned with missions, between and after the arenas
/// ([`ARENA_MISSIONS`]): ATOM takes every mission there is.
pub const SHELL_MISSIONS: [(usize, u32); 3] = [(4, 48), (5, 96), (6, 144)];
/// Index of the shell that clearing [`SHELL_ENDLESS_DROPS`] drops in one
/// ENDLESS run unlocks, whatever it started on.
pub const SHELL_ENDLESS: usize = 3;
pub const SHELL_ENDLESS_DROPS: u32 = 10;
/// Shells that drops cleared in one ENDLESS run open: index and drops, in
/// order. CROWN asks for more than a steady player's 15 or 16 from Normal,
/// so a long run keeps paying off after DIAMOND.
pub const SHELL_ENDLESS_RUNS: [(usize, u32); 2] = [(SHELL_ENDLESS, SHELL_ENDLESS_DROPS), (7, 20)];

/// Gun models (GAME_DESIGN §7 cosmetic unlocks): name and total stars
/// needed. Most open past the last arena: the setlist holds 144 stars. The
/// models are in `quest/src/blaster.rs`. Drawing only: they all aim alike.
pub const BLASTERS: [(&str, u32); 8] =
    [("PULSE", 0), ("DRUM", 12), ("RAIL", 35), ("CAGE", 75), ("FANG", 100), ("DRAGON", 130), ("HELIX", u32::MAX), ("LAUREL", u32::MAX)];
/// Index of the blaster a whole tour on [`BLASTER_TOUR_LEAST`] or harder
/// opens, without aim assist: a goal for strong players after MINT.
pub const BLASTER_TOUR: usize = 6;
pub const BLASTER_TOUR_LEAST: Difficulty = Difficulty::Hard;
/// Index of the blaster that [`BLASTER_MEDAL_COUNT`] modifier medals open:
/// a second medal goal after ROSE's [`TRACER_MEDAL_COUNT`], of 192.
pub const BLASTER_MEDAL: usize = 7;
pub const BLASTER_MEDAL_COUNT: u32 = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    values: [i32; Key::ALL.len()],
}

impl Default for Settings {
    fn default() -> Self {
        let mut values = [0; Key::ALL.len()];
        for (i, k) in Key::ALL.iter().enumerate() {
            values[i] = k.range().3;
        }
        Settings { values }
    }
}

impl Settings {
    fn idx(k: Key) -> usize {
        Key::ALL.iter().position(|&x| x == k).expect("key listed")
    }
    pub fn get(&self, k: Key) -> i32 {
        self.values[Self::idx(k)]
    }
    /// Sets a clamped value; returns the stored value.
    pub fn set(&mut self, k: Key, v: i32) -> i32 {
        let v = k.clamp_value(v);
        self.values[Self::idx(k)] = v;
        v
    }
    pub fn step(&mut self, k: Key, dir: i32) -> i32 {
        let (_, _, step, _) = k.range();
        if k.is_toggle() {
            return self.set(k, 1 - self.get(k));
        }
        self.set(k, self.get(k) + dir.signum() * step)
    }
    pub fn flag(&self, k: Key) -> bool {
        self.get(k) != 0
    }
    pub fn dominant_hand(&self) -> Hand {
        if self.get(Key::DominantHand) == 0 {
            Hand::Left
        } else {
            Hand::Right
        }
    }
    pub fn obstacles(&self) -> Level {
        OBSTACLES[self.get(Key::Obstacles) as usize].1
    }
    /// Value as shown in the settings screen.
    pub fn display(&self, k: Key) -> String {
        let v = self.get(k);
        match k {
            Key::InputOffset | Key::VisualOffset => format!("{v:+} MS"),
            Key::AimAngle if v == 0 => "0".into(),
            Key::AimAngle => format!("{v:+}"),
            Key::HitVolume | Key::WorldVolume if v == 0 => "OFF".into(),
            Key::Haptics | Key::MusicVolume | Key::SfxVolume | Key::HitVolume | Key::WorldVolume | Key::Brightness | Key::RideSpeed => format!("{v}%"),
            Key::ApproachSpeed => format!("X{}.{:02}", v / 100, v % 100),
            Key::DominantHand => (if v == 0 { "LEFT" } else { "RIGHT" }).into(),
            Key::TracerColour => TRACER_COLOURS[v as usize].0.into(),
            Key::RefreshRate => format!("{v} HZ"),
            Key::HandColours => HAND_COLOURS[v as usize].0.into(),
            Key::Arena => ARENAS[v as usize].0.into(),
            Key::Shell => SHELLS[v as usize].0.into(),
            Key::Blaster => BLASTERS[v as usize].0.into(),
            Key::FireButton => FIRE_BUTTONS[v as usize].into(),
            Key::Obstacles => OBSTACLES[v as usize].0.into(),
            Key::FirePoint if v == 0 => "AUTO".into(),
            Key::FirePoint => format!("{}%", FIRE_POINTS[v as usize]),
            _ => (if v != 0 { "ON" } else { "OFF" }).into(),
        }
    }
}

/// Best result for one (song, difficulty).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub difficulty: Difficulty,
    pub chart_hash: u64,
    pub score: u64,
    /// Accuracy in 0.01 % units (10000 = 100 %).
    pub acc_bp: u32,
    pub grade: Grade,
    pub full_combo: bool,
    /// Best result was set with No-Fail.
    pub no_fail: bool,
    pub plays: u32,
    pub stars: u8,
    /// Best result was set with aim assist (stored last on the `best`
    /// line; older lines read as unassisted).
    pub assist: bool,
}

impl Record {
    /// Set with No-Fail or aim assist: ranks below a plain clear.
    pub fn flagged(&self) -> bool {
        self.no_fail || self.assist
    }

    /// The same best result, however often the chart was played since.
    fn same_best(&self, other: &Record) -> bool {
        *self == Record { plays: self.plays, ..*other }
    }

    /// Folds another result for the same chart into this best (a finished
    /// run, or a duplicate `best` row in a hand-edited file); true when
    /// `new` takes over the score. Plays are the caller's to count.
    pub fn fold(&mut self, new: &Record) -> bool {
        // Stars and FC are monotonic: the best of every attempt counts.
        self.stars = self.stars.max(new.stars);
        self.full_combo |= new.full_combo;
        // Within either class, finishing beats failing even on fewer points.
        // Across classes a flagged run cannot displace a plain record, and
        // a plain failure can only improve on another failure.
        let (cleared, old_cleared) = (new.grade != Grade::F, self.grade != Grade::F);
        let same_class = new.flagged() == self.flagged();
        let better = if same_class {
            (cleared, new.score) > (old_cleared, self.score)
        } else {
            !new.flagged() && (cleared || (!old_cleared && new.score > self.score))
        };
        // Between two clears, best grade and accuracy are kept
        // separately from best score (GAME_DESIGN §7), whichever run
        // scored more: a higher score at a lower grade (x8 streak of
        // Goods) must not lower the grade or re-lock Expert, and a
        // better grade at a lower score must still raise it. The same
        // holds between two flagged (NF or assisted) clears.
        let keep = cleared && old_cleared && same_class;
        if better {
            self.chart_hash = new.chart_hash;
            self.score = new.score;
            self.no_fail = new.no_fail;
            self.assist = new.assist;
        }
        if keep {
            self.acc_bp = self.acc_bp.max(new.acc_bp);
            self.grade = self.grade.max(new.grade);
        } else if better {
            self.acc_bp = new.acc_bp;
            self.grade = new.grade;
        }
        better
    }
}

/// Only an improvement earns gold, but either change needs saving.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PracticeUpdate {
    Unchanged,
    ClaimedLength,
    Improved,
}

/// Best pass of one section practice loop (GAME_DESIGN §10), full tempo
/// only. Shown dim on song select; gives no stars, unlocks or records.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PracticeBest {
    pub song: String,
    pub difficulty: Difficulty,
    /// First bar of the section (stable when labels renumber).
    pub start_bar: u32,
    /// Section length in bars; with `start_bar` the key, so a changed
    /// section layout does not hand an old best to a different section.
    /// 0 on lines written before the length was stored: such a best
    /// matches its start bar at any length and takes the length of the
    /// next pass recorded there.
    pub bars: u32,
    /// Best pass accuracy in 0.01 % units.
    pub acc_bp: u32,
    /// Some pass was a full combo.
    pub full_combo: bool,
}

/// One day's DAILY (`menu::daily`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Daily {
    /// Local days since 1970.
    pub day: u32,
    pub song: String,
    pub modifier: Modifier,
    /// Preserve a newer build's pick without offering it as an ordinary clear.
    pub unknown_modifier: Option<u32>,
    pub done: bool,
    /// Days completed in a row (`day` included once `done`).
    pub streak: u32,
    /// Longest streak so far (last on the line; older lines start from
    /// their current streak).
    pub best: u32,
}

/// One week's WEEKLY (`menu::weekly`): a tour with a modifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Weekly {
    /// Monday-based weeks since 1970 (`menu::weekly::week_of`).
    pub week: u32,
    /// The tour's song ids, as in `TourBest::songs` (no 1 HAND prefix).
    pub songs: String,
    /// A newer build's modifier is kept as its bit and never offered.
    pub modifier: Modifier,
    pub unknown_modifier: Option<u32>,
    pub done: bool,
    /// Weeks completed in a row (`week` included once `done`).
    pub streak: u32,
    pub best: u32,
}

/// `TourBest::songs` of ENDLESS bests (`menu::endless`): not a song id.
pub const ENDLESS_KEY: &str = "endless";
/// The same for runs with 1 HAND.
pub const ENDLESS_ONE_HAND_KEY: &str = "endless-1hand";

/// In front of the song ids of a tour played with 1 HAND. No comma, so
/// [`Profile::tour_cleared`] still counts the songs.
pub const TOUR_ONE_HAND_PREFIX: &str = "1hand:";

/// Best run of a tour (`menu::tour`) on one difficulty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TourBest {
    /// Its song ids joined by commas: a changed setlist is another tour.
    /// After [`TOUR_ONE_HAND_PREFIX`] for one hand.
    pub songs: String,
    pub difficulty: Difficulty,
    /// Songs cleared before the tour ended.
    pub cleared: u32,
    /// Sum of the song scores.
    pub score: u64,
    /// Played with aim assist.
    pub assist: bool,
}

impl TourBest {
    /// A best of ENDLESS, not of a tour.
    pub fn endless(&self) -> bool {
        self.songs == ENDLESS_KEY || self.songs == ENDLESS_ONE_HAND_KEY
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Profile {
    pub settings: Settings,
    /// Song id -> records, kept sorted for a stable file.
    pub records: Vec<(String, Record)>,
    pub tutorial_done: bool,
    /// Lessons the short first tutorial left for later
    /// (`tutorial::later_bits`): each is played before the first chart
    /// that needs it.
    pub untaught: u8,
    /// First song hints seen, low bits HOLD, BOTH, WAIT.
    pub hints: u64,
    /// Lessons a newer build left for later that this build does not have
    /// (bits past `tutorial::LATER`, wider than `untaught` too). This build
    /// cannot teach them, so they neither start a lesson nor are cleared;
    /// they are written back with ours so the newer build still teaches them.
    pub untaught_newer: u64,
    /// Both calibration steps accepted at least once.
    pub calibrated: bool,
    /// Song ids whose unlock was already announced.
    pub seen_unlocks: Vec<String>,
    /// Audio output the live `InputOffset`/`VisualOffset` settings belong to
    /// (None until the host first reports a route).
    pub route: Option<AudioRoute>,
    /// Stored (input, visual) offsets in ms for the other routes. The entry
    /// for `route` itself may be stale: the live settings win.
    pub route_offsets: Vec<(AudioRoute, i32, i32)>,
    /// `route` has no offsets of its own yet (NEW AUDIO): the (input,
    /// visual) offsets it inherited. Leaving the route with these unchanged
    /// must not record them as its own; live ones that differ were set for it.
    pub route_guess: Option<(i32, i32)>,
    /// Section practice bests, kept sorted for a stable file.
    pub practice: Vec<PracticeBest>,
    /// Modifier medals: (song id, difficulty, `Modifier::medal_bit` set).
    /// Older builds keep these lines as unknown ones.
    pub medals: Vec<(String, Difficulty, u8)>,
    /// Missions done: (song id, difficulty, bits in `missions::goals` order).
    pub missions: Vec<(String, Difficulty, u8)>,
    /// Tour bests, kept sorted for a stable file.
    pub tours: Vec<TourBest>,
    /// The latest DAILY pick and streak (`menu::daily`).
    pub daily: Option<Daily>,
    /// Earlier songs in this DAILY rotation. The current pick lives in daily.
    pub drawn: std::collections::BTreeSet<String>,
    /// The latest WEEKLY pick and streak (`menu::weekly`). Older builds
    /// keep the line as an unknown one.
    pub weekly: Option<Weekly>,
    pub career: Career,
    /// Lines this build does not understand (a newer build's line kinds and
    /// settings, offsets for unknown audio routes), kept verbatim and
    /// written back after the known lines so a round trip through an older
    /// build loses nothing.
    pub extra: Vec<String>,
    /// Appended fields keyed by row identity, independent of save order.
    pub tails: std::collections::BTreeMap<String, String>,
    /// Settings a newer build stored beyond this build's range (a 7th
    /// arena, a third choice where we have two): key -> the value as
    /// stored. Written back in place of our clamped value while the setting
    /// keeps that clamped value, so going back to the newer build finds its
    /// choice. Not the offsets: those follow the audio route.
    pub beyond: std::collections::BTreeMap<Key, i32>,
    /// Grade labels a newer build wrote on a `best` row that this build
    /// does not have ("SS", "A+"): `best <song> <difficulty>` -> the record
    /// as read and the label. The record plays at the nearest grade we have
    /// (`grade_near`); the label is written back while the best result is
    /// unchanged (plays may grow), so going back to the newer build finds its grade.
    pub grades: std::collections::BTreeMap<String, (Record, String)>,
    /// On/off fields a newer build stored above 1 (an FC tier, an assist
    /// level, a second tutorial pass), and a `best` row's stars above 3 (a
    /// newer star tier, playing as 3): row key -> our row as it read at
    /// load, and each such field's index and stored value. The flag plays
    /// as set; the stored values are written back while the row reads the
    /// same (a best's plays may grow), so going back to the newer build
    /// finds its level instead of a plain 1 or, worse, a 0.
    pub flags: std::collections::BTreeMap<String, (String, Vec<(usize, String)>)>,
    /// Medal and mission bits a newer build stored above our byte (a 9th
    /// modifier or mission): `medal <song> <difficulty>` -> those bits.
    /// The low byte plays as ours on the same row, so a newer row never
    /// hides the medals we know; these are written back on that row.
    pub newer_bits: std::collections::BTreeMap<String, u32>,
}

/// An on/off field: 0 is off and 1 is on. A newer build's higher level
/// also means on (an assist level must never pass as a clean run), and is
/// kept in `held` with its index. Anything else reads as off, as it always did.
fn flag(f: &[&str], i: usize, held: &mut Vec<(usize, String)>) -> bool {
    match f[i].parse::<u32>() {
        Ok(0) | Err(_) => false,
        Ok(1) => true,
        Ok(_) => {
            held.push((i, f[i].to_string()));
            true
        }
    }
}

/// True while `now` is the row `ours` was at load, a best's play count aside.
fn same_row(ours: &str, now: &str) -> bool {
    let best = now.starts_with("best ");
    ours.split(' ').count() == now.split(' ').count() && ours.split(' ').zip(now.split(' ')).enumerate().all(|(i, (a, b))| a == b || (best && i == 9))
}

// Number of fields we write and length of the identifying prefix.
// Practice also needs the section length, stored after the result.
fn layout(kind: &str) -> (usize, usize) {
    match kind {
        "set" => (3, 2),
        "seen" | "route" | "drawn" => (2, 2),
        "offsets" => (4, 2),
        "guess" => (3, 1),
        "best" => (12, 3),
        "practice" => (7, 4),
        "medal" | "mission" => (4, 3),
        "tour" => (6, 3),
        "daily" => (7, 4),
        "weekly" => (7, 2),
        "career" => (4, 1),
        _ => (2, 1), // header, tutorial, calibrated
    }
}

fn practice_key(song: &str, diff: &str, start: u32, bars: u32) -> String {
    format!("practice {song} {diff} {start} {bars}")
}

fn row_key(f: &[&str]) -> String {
    // Numeric keys may have leading zeroes in a hand-edited file.
    let number = |s: &str| s.parse::<u32>().expect("validated profile number");
    if let ["daily", day, song, bit, ..] = f {
        return format!("daily {} {song} {}", number(day), number(bit));
    }
    if let ["weekly", week, ..] = f {
        return format!("weekly {}", number(week));
    }
    if let ["practice", song, diff, start, _, _, bars, ..] = f {
        return practice_key(song, diff, number(start), number(bars));
    }
    f[..layout(f[0]).1].join(" ")
}

/// Lifetime totals over finished songs (plays are counted by the records).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Career {
    /// Targets hit, any grade.
    pub hits: u64,
    /// Longest combo of a full-tempo run without No-Fail or assist.
    pub combo: u32,
    /// Seconds spent in runs, finished or not (last on the line; 0 on
    /// older ones).
    pub secs: u64,
}

impl Career {
    pub fn add(&mut self, hits: u64, combo: u32) {
        self.hits = self.hits.saturating_add(hits);
        self.combo = self.combo.max(combo);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ProfileError {
    BadHeader,
    UnsupportedVersion(u32),
    Syntax { line: usize },
}

fn grade_from(s: &str) -> Option<Grade> {
    [Grade::F, Grade::D, Grade::C, Grade::B, Grade::A, Grade::S, Grade::SPlus].into_iter().find(|g| g.label() == s)
}

/// What a newer build's unknown grade label plays as: the grade at this
/// accuracy, the thresholds of `ScoreState::grade`. Its stars, score and
/// the Expert unlock (Hard at C or better) stay. A row with no stars was
/// never cleared (every clear earns one, `stars_for`): that is a fail, F,
/// whatever its accuracy, or it would count as a clear here.
fn grade_near(acc_bp: u32, full_combo: bool, stars: u8) -> Grade {
    match acc_bp {
        _ if stars == 0 => Grade::F,
        9_800.. if full_combo => Grade::SPlus,
        9_500.. => Grade::S,
        9_000.. => Grade::A,
        8_000.. => Grade::B,
        7_000.. => Grade::C,
        _ => Grade::D,
    }
}

/// A label a newer build could have added: short, letters first, then
/// letters, digits, `+` or `-`. Anything else on a `best` row is damage.
fn grade_label(s: &str) -> bool {
    s.len() <= 3 && s.starts_with(|c: char| c.is_ascii_uppercase()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '-')
}

fn best_key(song: &str, d: Difficulty) -> String {
    format!("best {song} {}", d.name())
}

/// Set `bits` in the row of one chart; returns the ones that are new.
fn add_bits(rows: &mut Vec<(String, Difficulty, u8)>, song: &str, d: Difficulty, bits: u8) -> u8 {
    match rows.iter_mut().find(|m| m.0 == song && m.1 == d) {
        Some(m) => {
            let new = bits & !m.2;
            m.2 |= bits;
            new
        }
        None => {
            rows.push((song.to_string(), d, bits));
            bits
        }
    }
}

impl Profile {
    pub fn record(&self, song: &str, d: Difficulty) -> Option<&Record> {
        self.records.iter().find(|(s, r)| s == song && r.difficulty == d).map(|(_, r)| r)
    }
    pub fn record_mut(&mut self, song: &str, d: Difficulty) -> Option<&mut Record> {
        self.records.iter_mut().find(|(s, r)| s == song && r.difficulty == d).map(|(_, r)| r)
    }
    pub fn insert(&mut self, song: &str, r: Record) {
        if let Some(x) = self.record_mut(song, r.difficulty) {
            *x = r;
            return;
        }
        self.records.push((song.to_string(), r));
        self.records.sort_by(|a, b| (&a.0, a.1.difficulty).cmp(&(&b.0, b.1.difficulty)));
    }
    fn practice_index(&self, song: &str, d: Difficulty, start_bar: u32, bars: u32) -> Option<usize> {
        let at = |b: &PracticeBest| b.song == song && b.difficulty == d && b.start_bar == start_bar;
        // An exact length wins over a legacy entry without one.
        self.practice.iter().position(|b| at(b) && b.bars == bars).or_else(|| self.practice.iter().position(|b| at(b) && b.bars == 0))
    }
    /// Best pass of the `bars`-bar section starting at `start_bar`: (accuracy bp, FC).
    pub fn practice_best(&self, song: &str, d: Difficulty, start_bar: u32, bars: u32) -> Option<(u32, bool)> {
        self.practice_index(song, d, start_bar, bars).map(|i| (self.practice[i].acc_bp, self.practice[i].full_combo))
    }
    /// Merge a finished pass; true when the best accuracy or FC improved.
    pub fn record_practice(&mut self, song: &str, d: Difficulty, start_bar: u32, bars: u32, acc_bp: u32, full_combo: bool) -> bool {
        self.finish_practice(song, d, start_bar, bars, acc_bp, full_combo) == PracticeUpdate::Improved
    }

    /// Report a legacy length claim even when the old score stands.
    pub fn finish_practice(&mut self, song: &str, d: Difficulty, start_bar: u32, bars: u32, acc_bp: u32, full_combo: bool) -> PracticeUpdate {
        let index = self.practice_index(song, d, start_bar, bars);
        if bars != 0 && index.is_some_and(|i| self.practice[i].bars == 0) && !self.tails.is_empty() {
            if let Some(tail) = self.tails.remove(&practice_key(song, d.name(), start_bar, 0)) {
                self.tails.insert(practice_key(song, d.name(), start_bar, bars), tail);
            }
        }
        self.merge_practice(index, song, d, (start_bar, bars), acc_bp, full_combo)
    }

    fn merge_practice(&mut self, index: Option<usize>, song: &str, d: Difficulty, (start_bar, bars): (u32, u32), acc_bp: u32, full_combo: bool) -> PracticeUpdate {
        let acc_bp = acc_bp.min(10_000);
        match index {
            Some(i) => {
                let b = &mut self.practice[i];
                let better = acc_bp > b.acc_bp || (full_combo && !b.full_combo);
                b.acc_bp = b.acc_bp.max(acc_bp);
                b.full_combo |= full_combo;
                // A legacy best (no length) belongs to this section from now on.
                let claimed = b.bars != bars;
                if claimed {
                    b.bars = bars;
                    self.sort_practice();
                }
                if better { PracticeUpdate::Improved } else if claimed { PracticeUpdate::ClaimedLength } else { PracticeUpdate::Unchanged }
            }
            None => {
                self.practice.push(PracticeBest { song: song.to_string(), difficulty: d, start_bar, bars, acc_bp, full_combo });
                self.sort_practice();
                PracticeUpdate::Improved
            }
        }
    }
    pub fn tour_best(&self, songs: &str, d: Difficulty) -> Option<&TourBest> {
        self.tours.iter().find(|t| t.songs == songs && t.difficulty == d)
    }
    /// Keep `t` if it beats the stored best: more songs cleared, then more
    /// points. An assisted run never replaces a plain one; a plain run
    /// replaces an assisted one that cleared no more songs.
    pub fn record_tour(&mut self, t: TourBest) -> bool {
        match self.tours.iter_mut().find(|o| o.songs == t.songs && o.difficulty == t.difficulty) {
            Some(o) => {
                let better = match (o.assist, t.assist) {
                    (false, true) => false,
                    // A plain ENDLESS run that earns the shell counts even
                    // behind a longer assisted one.
                    (true, false) => t.cleared >= o.cleared || (t.endless() && t.cleared >= SHELL_ENDLESS_DROPS),
                    _ => (t.cleared, t.score) > (o.cleared, o.score),
                };
                if better {
                    *o = t;
                }
                better
            }
            None => {
                self.tours.push(t);
                self.tours.sort_by(|a, b| (&a.songs, a.difficulty).cmp(&(&b.songs, b.difficulty)));
                true
            }
        }
    }
    fn sort_practice(&mut self) {
        self.practice.sort_by(|a, b| (&a.song, a.difficulty, a.start_bar, a.bars).cmp(&(&b.song, b.difficulty, b.start_bar, b.bars)));
    }
    pub fn route_offsets(&self, r: AudioRoute) -> Option<(i32, i32)> {
        self.route_offsets.iter().find(|e| e.0 == r).map(|e| (e.1, e.2))
    }
    /// Remember the live offsets as those of the current route.
    pub fn store_route_offsets(&mut self) {
        let Some(r) = self.route else { return };
        let v = (r, self.settings.get(Key::InputOffset), self.settings.get(Key::VisualOffset));
        match self.route_offsets.iter_mut().find(|e| e.0 == r) {
            Some(e) => *e = v,
            None => self.route_offsets.push(v),
        }
    }
    pub fn total_stars(&self) -> u32 {
        self.records.iter().map(|(_, r)| u32::from(r.stars)).sum()
    }
    /// Medal bits (`Modifier::medal_bit`) earned on one chart.
    pub fn medals(&self, song: &str, d: Difficulty) -> u8 {
        self.medals.iter().find(|m| m.0 == song && m.1 == d).map_or(0, |m| m.2)
    }

    /// Most drops cleared in one ENDLESS run without aim assist.
    pub fn endless_drops(&self) -> u32 {
        self.tours.iter().filter(|t| t.endless() && !t.assist).map(|t| t.cleared).max().unwrap_or(0)
    }
    /// A tour was cleared to its last song, on any difficulty, without assist.
    pub fn tour_cleared(&self) -> bool {
        self.tour_cleared_on(Difficulty::Easy)
    }
    /// A tour was cleared to its last song on `least` or harder, without assist.
    pub fn tour_cleared_on(&self, least: Difficulty) -> bool {
        self.tours.iter().any(|t| !t.endless() && !t.assist && t.difficulty >= least && t.cleared as usize == t.songs.split(',').count())
    }

    /// Modifier medals earned over every song and difficulty.
    pub fn total_medals(&self) -> u32 {
        let known = Modifier::MEDALS.iter().fold(0, |b, m| b | m.medal_bit());
        self.medals.iter().map(|m| (m.2 & known).count_ones()).sum()
    }

    /// Add medal bits; returns the ones that are new. Bits this build does
    /// not know are kept.
    pub fn add_medals(&mut self, song: &str, d: Difficulty, bits: u8) -> u8 {
        if bits == 0 {
            return 0;
        }
        add_bits(&mut self.medals, song, d, bits)
    }

    /// Missions done on one chart, in `missions::goals` order.
    pub fn missions(&self, song: &str, d: Difficulty) -> u8 {
        self.missions.iter().find(|m| m.0 == song && m.1 == d).map_or(0, |m| m.2)
    }

    /// Missions done over every song and difficulty.
    pub fn total_missions(&self) -> u32 {
        let known = (1u8 << crate::missions::PER_CHART) - 1;
        self.missions.iter().map(|m| (m.2 & known).count_ones()).sum()
    }

    /// Add missions; returns the bits that are new.
    pub fn add_missions(&mut self, song: &str, d: Difficulty, bits: u8) -> u8 {
        if bits == 0 {
            return 0;
        }
        add_bits(&mut self.missions, song, d, bits)
    }

    pub fn song_stars(&self, song: &str) -> u32 {
        self.records.iter().filter(|(s, _)| s == song).map(|(_, r)| u32::from(r.stars)).sum()
    }

    pub fn to_text(&self) -> String {
        let mut s = self.rows();
        if !self.tails.is_empty() || !self.beyond.is_empty() || !self.flags.is_empty() {
            let rows = std::mem::take(&mut s);
            for row in rows.lines() {
                let fields: Vec<_> = row.split_whitespace().collect();
                let key = row_key(&fields);
                match (self.held(&fields), self.flags.get(&key)) {
                    (Some((k, v)), _) => {
                        let _ = write!(s, "set {} {v}", k.name());
                    }
                    (None, Some((ours, theirs))) if same_row(ours, row) => {
                        let mut fields = fields;
                        for (i, v) in theirs {
                            fields[*i] = v;
                        }
                        s.push_str(&fields.join(" "));
                    }
                    _ => s.push_str(row),
                }
                if let Some(tail) = self.tails.get(&key) {
                    s.push(' ');
                    s.push_str(tail);
                }
                s.push('\n');
            }
        }
        for l in &self.extra {
            let _ = writeln!(s, "{l}");
        }
        s
    }

    /// The known rows as this build writes them, before trailing fields,
    /// held settings and held flags are put back.
    fn rows(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "pulsefire-profile {PROFILE_VERSION}");
        for k in Key::ALL {
            let _ = writeln!(s, "set {} {}", k.name(), self.settings.get(k));
        }
        let _ = writeln!(s, "tutorial {}", u8::from(self.tutorial_done));
        // Written at 0 too when a newer build appended a field to it.
        if self.hints != 0 || self.tails.contains_key("hints") {
            let _ = writeln!(s, "hints {}", self.hints);
        }
        let untaught = u64::from(self.untaught) | self.untaught_newer;
        if untaught != 0 || self.tails.contains_key("untaught") {
            let _ = writeln!(s, "untaught {untaught}");
        }
        let _ = writeln!(s, "calibrated {}", u8::from(self.calibrated));
        for id in &self.seen_unlocks {
            let _ = writeln!(s, "seen {id}");
        }
        if let Some(r) = self.route {
            let _ = writeln!(s, "route {}", r.key());
        }
        for (r, i, v) in &self.route_offsets {
            let _ = writeln!(s, "offsets {} {i} {v}", r.key());
        }
        if let Some((i, v)) = self.route_guess {
            let _ = writeln!(s, "guess {i} {v}");
        }
        for (id, r) in &self.records {
            let _ = writeln!(
                s,
                "best {} {} {:016x} {} {} {} {} {} {} {} {}",
                id,
                r.difficulty.name(),
                r.chart_hash,
                r.score,
                r.acc_bp,
                self.grades.get(&best_key(id, r.difficulty)).filter(|(read, _)| read.same_best(r)).map_or(r.grade.label(), |(_, label)| label.as_str()),
                u8::from(r.full_combo),
                u8::from(r.no_fail),
                r.plays,
                r.stars,
                u8::from(r.assist)
            );
        }
        for b in &self.practice {
            // The length goes last: an older build reading a trailing field ignores it.
            let _ = writeln!(s, "practice {} {} {} {} {} {}", b.song, b.difficulty.name(), b.start_bar, b.acc_bp, u8::from(b.full_combo), b.bars);
        }
        for (kind, rows) in [("medal", &self.medals), ("mission", &self.missions)] {
            for (id, d, bits) in rows {
                let key = format!("{kind} {id} {}", d.name());
                let newer = self.newer_bits.get(&key).copied().unwrap_or(0);
                let _ = writeln!(s, "{key} {}", u32::from(*bits) | newer);
            }
        }
        for t in &self.tours {
            let _ = writeln!(s, "tour {} {} {} {} {}", t.songs, t.difficulty.name(), t.cleared, t.score, u8::from(t.assist));
        }
        if let Some(d) = &self.daily {
            let _ = writeln!(s, "daily {} {} {} {} {} {}", d.day, d.song, d.unknown_modifier.unwrap_or_else(|| u32::from(d.modifier.medal_bit())), u8::from(d.done), d.streak, d.best);
        }
        for id in &self.drawn {
            let _ = writeln!(s, "drawn {id}");
        }
        if let Some(w) = &self.weekly {
            let bit = w.unknown_modifier.unwrap_or_else(|| u32::from(w.modifier.medal_bit()));
            let _ = writeln!(s, "weekly {} {} {bit} {} {} {}", w.week, w.songs, u8::from(w.done), w.streak, w.best);
        }
        if self.career != Career::default() || self.tails.contains_key("career") {
            let _ = writeln!(s, "career {} {} {}", self.career.hits, self.career.combo, self.career.secs);
        }
        s
    }

    /// A `set` row whose value is the clamp of a newer build's: that
    /// setting and the newer value to write instead.
    fn held(&self, fields: &[&str]) -> Option<(Key, i32)> {
        let ["set", name, v] = fields else { return None };
        let k = Key::from_name(name)?;
        let theirs = *self.beyond.get(&k)?;
        (v.parse() == Ok(k.snap(theirs))).then_some((k, theirs))
    }

    /// Parses a profile. Forward compatible within a version: unknown line
    /// kinds, settings, route offsets and rows for unfamiliar difficulties are kept
    /// in `extra`; known kinds accept extra trailing fields (a newer build
    /// appends, never reorders); out-of-range values are clamped (a
    /// setting keeps its stored value for the next save: `beyond`) and
    /// off-step values snap to the nearest step. A leading byte-order mark
    /// (a desktop editor's) is skipped: it is not damage.
    pub fn parse(text: &str) -> Result<Profile, ProfileError> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l.trim())).filter(|(_, l)| !l.is_empty());
        let (_, head) = lines.next().ok_or(ProfileError::BadHeader)?;
        let mut h = head.split_whitespace();
        if h.next() != Some("pulsefire-profile") {
            return Err(ProfileError::BadHeader);
        }
        let ver: u32 = h.next().and_then(|v| v.parse().ok()).ok_or(ProfileError::BadHeader)?;
        if ver != PROFILE_VERSION {
            return Err(ProfileError::UnsupportedVersion(ver));
        }
        let mut p = Profile::default();
        let tail = h.collect::<Vec<_>>().join(" ");
        if !tail.is_empty() {
            p.tails.insert("pulsefire-profile".into(), tail);
        }
        for (ln, l) in lines {
            let extras = p.extra.len();
            // False for a duplicate row that changed nothing: its trailing
            // fields must not replace those of the row that stands.
            let mut stands = true;
            // A newer build's levels in this row's on/off fields.
            let mut held = Vec::new();
            let err = || ProfileError::Syntax { line: ln };
            let f: Vec<&str> = l.split_whitespace().collect();
            let mut width = layout(f[0]).0;
            match f.as_slice() {
                ["set", name, v, ..] => {
                    let value = || v.parse::<i32>().map_err(|_| err());
                    match Key::from_name(name) {
                        // Hand-edited values snap to the screen's steps.
                        Some(k) => {
                            let v = value()?;
                            p.settings.set(k, k.snap(v));
                            // A later row for the same key decides alone.
                            p.beyond.remove(&k);
                            if k.clamp_value(v) != v && !matches!(k, Key::InputOffset | Key::VisualOffset) {
                                p.beyond.insert(k, v);
                            }
                        }
                        // Older builds' on/off toggle: OFF carries over as 0 %.
                        // It is never written back, so neither are its fields.
                        None if *name == "hit_sounds" => {
                            stands = false;
                            if value()? == 0 {
                                p.settings.set(Key::HitVolume, 0);
                                p.beyond.remove(&Key::HitVolume);
                            }
                        }
                        None => p.extra.push(l.to_string()),
                    }
                }
                ["tutorial", _, ..] => p.tutorial_done = flag(&f, 1, &mut held),
                // Damaged: as if taught. TUTORIAL has every lesson.
                ["hints", v, ..] => p.hints = v.parse().unwrap_or(0),
                ["untaught", v, ..] => {
                    let bits: u64 = v.parse().unwrap_or(0);
                    let ours = crate::tutorial::later_bits(crate::tutorial::LATER);
                    p.untaught = (bits & u64::from(ours)) as u8;
                    p.untaught_newer = bits & !u64::from(ours);
                }
                ["calibrated", _, ..] => p.calibrated = flag(&f, 1, &mut held),
                ["seen", id, ..] => {
                    stands = !p.seen_unlocks.iter().any(|s| s == id);
                    if stands {
                        p.seen_unlocks.push((*id).to_string());
                    }
                }
                // An unknown live route is dropped: the host reports the route on start.
                ["route", r, ..] => {
                    p.route = AudioRoute::from_key(r);
                    stands = p.route.is_some();
                }
                ["offsets", r, i, v, ..] => {
                    let clamp = |k: Key, x: &str| x.parse::<i32>().ok().map(|x| k.clamp_value(x));
                    match AudioRoute::from_key(r) {
                        Some(r) => {
                            let i = clamp(Key::InputOffset, i).ok_or_else(err)?;
                            let v = clamp(Key::VisualOffset, v).ok_or_else(err)?;
                            stands = !p.route_offsets.iter().any(|e| e.0 == r);
                            if stands {
                                p.route_offsets.push((r, i, v));
                            }
                        }
                        None => p.extra.push(l.to_string()),
                    }
                }
                // Damaged: menu::routes falls back to the live offsets.
                ["guess", fields @ ..] => {
                    // An impossible guess would make even untouched live offsets
                    // look like a manual edit and suppress NEW AUDIO next time.
                    let valid = |k: Key, s: &str| s.parse::<i32>().ok().filter(|&v| k.clamp_value(v) == v);
                    let guess = match fields {
                        [i, v, ..] => valid(Key::InputOffset, i).zip(valid(Key::VisualOffset, v)),
                        _ => None,
                    };
                    // Ignore a damaged duplicate without losing the baseline
                    // used to distinguish inherited offsets from manual edits.
                    let Some(pair) = guess else { continue };
                    p.route_guess = Some(pair);
                    p.tails.remove("guess");
                }
                // A new difficulty has its own independent records. Keep them
                // out of totals without treating the entire slot as corrupt.
                ["best", _, diff, _, _, _, _, _, _, _, _, ..]
                | ["practice" | "tour", _, diff, _, _, _, ..]
                | ["medal" | "mission", _, diff, _, ..] if Difficulty::from_name(diff).is_none() => p.extra.push(l.to_string()),
                ["best", id, diff, hash, score, acc, grade, _, _, plays, stars, rest @ ..] => {
                    // A pre-assist row can already have extensions. Only
                    // consume a boolean here, preserving the entire suffix.
                    if !matches!(rest.first(), Some(&"0" | &"1")) {
                        width -= 1;
                    }
                    let theirs = (grade_from(grade).is_none() && grade_label(grade)).then_some(*grade);
                    let (full_combo, no_fail) = (flag(&f, 7, &mut held), flag(&f, 8, &mut held));
                    let r = (|| {
                        let acc_bp = acc.parse::<u32>().ok()?.min(10_000);
                        // A newer build's star tier above our 3 plays as 3
                        // and is held like a level, so our save keeps it.
                        let level = stars.parse::<u32>().ok()?;
                        if level > 3 {
                            held.push((10, stars.to_string()));
                        }
                        let stars = level.min(3) as u8;
                        Some(Record {
                            difficulty: Difficulty::from_name(diff)?,
                            chart_hash: u64::from_str_radix(hash, 16).ok()?,
                            score: score.parse().ok()?,
                            acc_bp,
                            grade: grade_from(grade).or_else(|| theirs.map(|_| grade_near(acc_bp, full_combo, stars)))?,
                            full_combo,
                            no_fail,
                            plays: plays.parse().ok()?,
                            stars,
                            assist: rest.first() == Some(&"1"),
                        })
                    })()
                    .ok_or_else(err)?;
                    // A second row for one chart (a hand edit) folds in as
                    // another run would: stars and FC never drop, and the
                    // row holding the better score keeps its fields.
                    match p.record_mut(id, r.difficulty) {
                        Some(old) => {
                            let plays = old.plays.max(r.plays);
                            stands = old.fold(&r);
                            old.plays = plays;
                            if stands {
                                p.tails.remove(&row_key(&f));
                            }
                        }
                        None => p.insert(id, r),
                    }
                    // A newer build's grade stands with its row. The record
                    // as it is now: a later row that changes it ends it.
                    let key = best_key(id, r.difficulty);
                    match (theirs, p.record(id, r.difficulty)) {
                        (Some(label), Some(now)) if stands => drop(p.grades.insert(key, (*now, label.to_string()))),
                        _ if stands => drop(p.grades.remove(&key)),
                        _ => {}
                    }
                }
                ["practice", id, diff, bar, acc, _, rest @ ..] => {
                    let d = Difficulty::from_name(diff).ok_or_else(err)?;
                    let bar: u32 = bar.parse().map_err(|_| err())?;
                    let acc: u32 = acc.parse().map_err(|_| err())?;
                    // No length: written before it was stored (see `PracticeBest::bars`).
                    let bars: u32 = match rest.first() {
                        Some(b) => b.parse().map_err(|_| err())?,
                        None => 0,
                    };
                    // Only a played pass can claim a lengthless best. Loading
                    // a different stored length must never claim it by row order.
                    let index = p.practice.iter().position(|b| b.song == *id && b.difficulty == d && b.start_bar == bar && b.bars == bars);
                    // A duplicate stands only when it beats the row before it,
                    // and then the loser's fields go with the loser.
                    stands = p.merge_practice(index, id, d, (bar, bars), acc, flag(&f, 5, &mut held)) == PracticeUpdate::Improved;
                    if stands {
                        p.tails.remove(&row_key(&f));
                    }
                }
                [kind @ ("medal" | "mission"), id, diff, bits, ..] => {
                    let d = Difficulty::from_name(diff).ok_or_else(err)?;
                    let bits: u32 = bits.parse().map_err(|_| err())?;
                    // A duplicate's bits join the first row, which keeps its fields.
                    let rows = if *kind == "mission" { &p.missions } else { &p.medals };
                    // A zero row is never written, so its fields go with it.
                    stands = bits != 0 && !rows.iter().any(|m| m.0 == *id && m.1 == d);
                    // A newer build's bits above our byte are kept beside
                    // the row; the bits we know still count as ours.
                    let (low, high) = ((bits & 0xff) as u8, bits & !0xff);
                    let rows = if *kind == "mission" { &mut p.missions } else { &mut p.medals };
                    if bits != 0 {
                        add_bits(rows, id, d, low);
                    }
                    if high != 0 {
                        *p.newer_bits.entry(format!("{kind} {id} {}", d.name())).or_default() |= high;
                    }
                }
                ["tour", songs, diff, cleared, score, _, ..] => {
                    // A duplicate stands only when it beats the row before it,
                    // and then the loser's fields go with the loser.
                    stands = p.record_tour(TourBest {
                        songs: (*songs).to_string(),
                        difficulty: Difficulty::from_name(diff).ok_or_else(err)?,
                        cleared: cleared.parse().map_err(|_| err())?,
                        score: score.parse().map_err(|_| err())?,
                        assist: flag(&f, 5, &mut held),
                    });
                    if stands {
                        p.tails.remove(&row_key(&f));
                    }
                }
                ["drawn", id, ..] => {
                    stands = p.drawn.insert((*id).to_string());
                }
                ["daily", day, song, modifier, _, streak, rest @ ..] => {
                    let streak: u32 = streak.parse().map_err(|_| err())?;
                    let best = rest.first().map_or(Ok(streak), |b| b.parse()).map_err(|_| err())?;
                    // Wider than today's bits: a newer modifier must not
                    // make the whole slot look corrupt.
                    let bit: u32 = modifier.parse().map_err(|_| err())?;
                    let known = Modifier::ALL.into_iter().find(|m| u32::from(m.medal_bit()) == bit);
                    p.daily = Some(Daily {
                        day: day.parse().map_err(|_| err())?,
                        song: (*song).to_string(),
                        modifier: known.unwrap_or_default(),
                        unknown_modifier: known.is_none().then_some(bit),
                        done: flag(&f, 4, &mut held),
                        streak,
                        best: streak.max(best),
                    });
                }
                ["weekly", week, songs, modifier, _, streak, best, ..] => {
                    let streak: u32 = streak.parse().map_err(|_| err())?;
                    let best: u32 = best.parse().map_err(|_| err())?;
                    let bit: u32 = modifier.parse().map_err(|_| err())?;
                    let known = Modifier::ALL.into_iter().find(|m| u32::from(m.medal_bit()) == bit);
                    p.weekly = Some(Weekly {
                        week: week.parse().map_err(|_| err())?,
                        songs: (*songs).to_string(),
                        modifier: known.unwrap_or_default(),
                        unknown_modifier: known.is_none().then_some(bit),
                        done: flag(&f, 4, &mut held),
                        streak,
                        best: streak.max(best),
                    });
                }
                ["career", hits, combo, rest @ ..] => {
                    let secs = rest.first().map_or(Ok(0), |s| s.parse()).map_err(|_| err())?;
                    p.career = Career { hits: hits.parse().map_err(|_| err())?, combo: combo.parse().map_err(|_| err())?, secs };
                }
                // A line kind from a newer build is kept for the next save; a
                // known kind with too few fields is an error.
                [kind, ..] if !KNOWN_LINES.contains(kind) => p.extra.push(l.to_string()),
                _ => return Err(err()),
            }
            // A later row of a kind held once, or for the same setting,
            // replaces the earlier one: so it does its trailing fields.
            if p.extra.len() == extras {
                match f[0] {
                    "hints" | "tutorial" | "untaught" | "calibrated" | "route" | "daily" | "weekly" | "career" => {
                        p.tails.retain(|k, _| k.split(' ').next() != Some(f[0]));
                        p.flags.retain(|k, _| k.split(' ').next() != Some(f[0]));
                    }
                    "set" => drop(p.tails.remove(&row_key(&f))),
                    _ => {}
                }
                // Held levels go with the row that stands, like its fields.
                if stands {
                    let key = row_key(&f);
                    p.flags.remove(&key);
                    if !held.is_empty() {
                        p.flags.insert(key, (String::new(), held));
                    }
                }
            }
            if stands && p.extra.len() == extras && f.len() > width {
                p.tails.insert(row_key(&f), f[width..].join(" "));
            }
        }
        // A losing duplicate can still raise stars or FC: then our grade is
        // written. One that only raised the plays keeps theirs, as read now.
        // Ours is also written after a merge whose grade is not the one the label reads as
        // (an FC from the other row): the next load must find the same.
        let records = &p.records;
        p.grades.retain(|k, (read, _)| match records.iter().find(|(id, r)| best_key(id, r.difficulty) == *k) {
            Some((_, r)) if r.same_best(read) && r.grade == grade_near(r.acc_bp, r.full_combo, r.stars) => {
                *read = *r;
                true
            }
            _ => false,
        });
        // Each held row as this build writes it now: the levels go back
        // only while it still reads so.
        if !p.flags.is_empty() {
            for row in p.rows().lines() {
                if let Some(e) = p.flags.get_mut(&row_key(&row.split(' ').collect::<Vec<_>>())) {
                    e.0 = row.to_string();
                }
            }
            // A row we key differently (a lengthless practice) writes ours.
            p.flags.retain(|_, e| !e.0.is_empty());
        }
        Ok(p)
    }
}

/// Where the profile lives and what happened when loading it.
#[derive(Debug)]
pub enum LoadNote {
    Loaded,
    Created,
    /// The old file was unreadable and was moved to this path.
    Recovered(PathBuf, String),
    /// The file was left where it is and this session must not save over it
    /// ([`LoadNote::saves_allowed`]): it is from a newer build (a downgrade
    /// must not wipe it), it could not be read (an I/O error is not
    /// corruption), or it could not be moved aside.
    Kept(String),
}

impl LoadNote {
    /// False when saving would overwrite a profile that was not loaded.
    pub fn saves_allowed(&self) -> bool {
        !matches!(self, LoadNote::Kept(_))
    }
}

/// Reserve the destination before renaming so even a full set of backups
/// cannot cause us to replace an earlier player's data.
fn recover(path: &Path, reason: String, repair: Option<(&[u8], &str)>) -> LoadNote {
    use std::fs;
    // The same bytes backed up before: that backup stands for this one too.
    let original = match repair {
        Some((original, _)) => Some(std::borrow::Cow::Borrowed(original)),
        None => fs::read(path).ok().map(std::borrow::Cow::Owned),
    };
    if let Some(bad) = original.and_then(|o| backups::same(path, &o)) {
        let replaced = match repair {
            Some((_, clean)) => write_atomic(path, clean.as_bytes()).map_err(|e| format!("{reason}; repair failed: {e}")),
            None => fs::remove_file(path).map_err(|e| format!("{reason}; remove failed: {e}")),
        };
        return match replaced {
            Ok(()) => LoadNote::Recovered(bad, reason),
            Err(why) => LoadNote::Kept(why),
        };
    }
    for bad in backups::names(path) {
        match fs::File::create_new(&bad) {
            Ok(mut backup) => {
                if let Some((original, clean)) = repair {
                    // A slot may never be selected for saving. Keep the original
                    // in place until both the backup and replacement are synced.
                    let result = backup.write_all(original).and_then(|()| backup.sync_all());
                    drop(backup);
                    if let Err(e) = result.and_then(|()| write_atomic(path, clean.as_bytes())) {
                        let _ = fs::remove_file(&bad);
                        return LoadNote::Kept(format!("{reason}; repair failed: {e}"));
                    }
                    return LoadNote::Recovered(bad, reason);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return LoadNote::Kept(format!("{reason}; reserve {} failed: {e}", bad.display())),
        }
        return match fs::rename(path, &bad) {
            Ok(()) => LoadNote::Recovered(bad, reason),
            Err(e) => {
                let _ = fs::remove_file(&bad);
                LoadNote::Kept(format!("{reason}; move to {} failed: {e}", bad.display()))
            }
        };
    }
    LoadNote::Kept(format!("{reason}; no free backup name"))
}

pub fn load(path: &Path) -> (Profile, LoadNote) {
    let note = match std::fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => LoadNote::Created,
        Err(e) => LoadNote::Kept(format!("read failed: {e}")),
        Ok(bytes) => match std::str::from_utf8(&bytes) {
            Ok(text) => match Profile::parse(text) {
                // A save cut off mid-row: its last row may still parse, as
                // a smaller number ("set music_pct 4" for 40), so it goes.
                Ok(_) | Err(ProfileError::Syntax { .. }) if cut_row(text).is_some() => {
                    let clean = repaired(whole_rows(text));
                    match Profile::parse(&clean) {
                        Ok(p) => return (p, recover(path, "cut off mid-row".into(), Some((text.as_bytes(), &clean)))),
                        Err(e) => LoadNote::Kept(format!("{e:?}")),
                    }
                }
                Ok(p) => return (p, LoadNote::Loaded),
                Err(ProfileError::UnsupportedVersion(v)) => LoadNote::Kept(format!("unsupported profile version {v}")),
                Err(e @ ProfileError::Syntax { .. }) => {
                    let clean = repaired(text);
                    match Profile::parse(&clean) {
                        Ok(p) => return (p, recover(path, format!("{e:?}"), Some((text.as_bytes(), &clean)))),
                        Err(_) => LoadNote::Kept(format!("{e:?}")),
                    }
                }
                Err(e) => recover(path, format!("{e:?}"), None),
            },
            Err(e) => {
                // A future format may have a binary body. Only recover if
                // the first complete, nonblank line identifies this format.
                let prefix = std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap();
                let header = prefix.split_inclusive('\n').find(|line| !line.trim().is_empty());
                if header.is_some_and(|h| h.ends_with('\n') && Profile::parse(h).is_ok()) {
                    // A damaged byte costs its own row, not the whole profile.
                    let clean = repaired(whole_rows(&text_lines(&bytes)));
                    match Profile::parse(&clean) {
                        Ok(p) => return (p, recover(path, e.to_string(), Some((&bytes, &clean)))),
                        Err(_) => recover(path, e.to_string(), None),
                    }
                } else {
                    LoadNote::Kept(e.to_string())
                }
            }
        },
    };
    (Profile::default(), note)
}

/// A damaged file without its damaged rows: the header and every row that
/// parses on its own, as written. Only the error path pays for validating
/// rows one by one; the survivors are then parsed together in file order
/// for merges and migrations.
fn repaired(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut header = true;
    for line in text.split_inclusive('\n') {
        if header || Profile::parse(&format!("pulsefire-profile {PROFILE_VERSION}\n{line}")).is_ok() {
            header &= line.trim().is_empty();
            clean.push_str(line);
        }
    }
    clean
}

/// Where the last whole row of `text` ends, when a row comes after it
/// without its line break: the game ends every save with one, so that row
/// was cut off (a power cut on a file system that ignores fsync). None
/// when the text is whole, or when the cut part is the header.
fn cut_row(text: &str) -> Option<usize> {
    let end = text.rfind('\n')? + 1;
    (!text[end..].trim().is_empty() && !text[..end].trim().is_empty()).then_some(end)
}

/// `text` without a row cut off at its end.
fn whole_rows(text: &str) -> &str {
    &text[..cut_row(text).unwrap_or(text.len())]
}

/// The lines of `bytes` that are text, in file order: the rows a damaged
/// byte leaves whole.
fn text_lines(bytes: &[u8]) -> String {
    bytes.split_inclusive(|&b| b == b'\n').filter_map(|line| std::str::from_utf8(line).ok()).collect()
}

/// Atomic save: write `<path>.tmp`, fsync, rename over `path`.
pub fn save(path: &Path, p: &Profile) -> std::io::Result<()> {
    write_atomic(path, p.to_text().as_bytes())
}

/// Write `bytes` to `<path>.tmp`, fsync, rename over `path` (creating
/// parent directories). A crash leaves either the old file or the new one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    let written = f.write_all(bytes).and_then(|()| f.sync_all());
    drop(f);
    written.and_then(|()| std::fs::rename(&tmp, path)).inspect_err(|_| {
        // A partial replay can take the last free blocks needed by a
        // profile save. Only unlink after create succeeded.
        let _ = std::fs::remove_file(&tmp);
    })?;
    // The new name itself can still be in memory only. The file is whole
    // either way, so a folder that cannot be synced is no failure.
    if let Some(dir) = path.parent() {
        let _ = std::fs::File::open(dir).and_then(|d| d.sync_all());
    }
    Ok(())
}

/// File name of the best-run replay for a chart, relative to the data dir.
pub fn replay_file(song_id: &str, d: Difficulty) -> String {
    let d = match d {
        Difficulty::Easy => "easy",
        Difficulty::Normal => "normal",
        Difficulty::Hard => "hard",
        Difficulty::Expert => "expert",
    };
    format!("replays/{song_id}-{d}.pfr")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(d: Difficulty, stars: u8) -> Record {
        Record {
            difficulty: d,
            chart_hash: 0xdead_beef_0123_4567,
            score: 123_456,
            acc_bp: 9_512,
            grade: Grade::S,
            full_combo: true,
            no_fail: false,
            plays: 3,
            stars,
            assist: false,
        }
    }

    #[test]
    fn settings_clamp_step_and_toggle() {
        let mut s = Settings::default();
        assert_eq!(s.get(Key::Haptics), 70);
        assert_eq!(s.set(Key::InputOffset, 999), 250);
        assert_eq!(s.step(Key::InputOffset, -1), 249);
        assert_eq!(s.step(Key::Seated, 1), 1);
        assert_eq!(s.step(Key::Seated, 1), 0);
        assert_eq!(s.step(Key::Haptics, 1), 80);
        assert_eq!(s.display(Key::ApproachSpeed), "X1.00");
        assert_eq!(s.display(Key::InputOffset), "+249 MS");
        assert_eq!(s.dominant_hand(), Hand::Right);
        assert_eq!(s.get(Key::RefreshRate), 90);
        assert_eq!(s.step(Key::RefreshRate, 1), 120);
        assert_eq!(s.step(Key::RefreshRate, 1), 120);
        assert_eq!(s.display(Key::RefreshRate), "120 HZ");
        assert_eq!(s.step(Key::RefreshRate, -1), 90);
        assert_eq!(s.display(Key::FireButton), "TRIGGER", "trigger fires by default");
        assert_eq!(s.step(Key::FireButton, 1), 1);
        assert_eq!(s.display(Key::FireButton), "GRIP");
        assert_eq!(s.step(Key::FireButton, 1), 2);
        assert_eq!(s.display(Key::FireButton), "BOTH");
        assert_eq!(s.step(Key::FireButton, 1), 2, "BOTH is the last choice");
        assert_eq!(s.display(Key::FirePoint), "AUTO", "the runtime's own point by default");
        assert_eq!(s.step(Key::FirePoint, 1), 1);
        assert_eq!(s.display(Key::FirePoint), "20%");
    }

    #[test]
    fn hand_edited_settings_snap_to_their_step_on_load() {
        for (k, v, want) in [
            (Key::RefreshRate, 100, 90),
            (Key::RefreshRate, 105, 120),
            (Key::RefreshRate, 500, 120),
            (Key::Haptics, 75, 80),
            (Key::Haptics, 74, 70),
            (Key::Haptics, -5, 0),
            (Key::ApproachSpeed, 82, 80),
            (Key::ApproachSpeed, 83, 85),
            (Key::ApproachSpeed, 129, 130),
            (Key::InputOffset, -23, -23),
            (Key::Seated, 7, 1),
        ] {
            assert_eq!(k.snap(v), want, "{k:?} {v}");
            let p = Profile::parse(&format!("pulsefire-profile 1\nset {} {v}\n", k.name())).unwrap();
            assert_eq!(p.settings.get(k), want, "{k:?} {v} loaded");
        }
        // Every default sits on a step.
        for k in Key::ALL {
            let d = k.range().3;
            assert_eq!(k.snap(d), d, "{k:?}");
        }
    }

    #[test]
    fn round_trip_and_sorted_records() {
        let mut p = Profile::default();
        p.settings.set(Key::InputOffset, -23);
        p.tutorial_done = true;
        p.calibrated = true;
        p.seen_unlocks.push("lantern-drift".into());
        p.route = Some(AudioRoute::Bluetooth);
        p.route_offsets = vec![(AudioRoute::BuiltIn, 12, -4), (AudioRoute::Bluetooth, 140, 0)];
        p.insert("glasswork", rec(Difficulty::Hard, 3));
        p.insert("ember-relay", rec(Difficulty::Normal, 2));
        p.insert("glasswork", rec(Difficulty::Easy, 1));
        p.insert("undertow", Record { assist: true, stars: 1, ..rec(Difficulty::Normal, 1) });
        assert_eq!((p.add_medals("glasswork", Difficulty::Hard, 5), p.add_medals("glasswork", Difficulty::Hard, 6)), (5, 2));
        assert_eq!((p.medals("glasswork", Difficulty::Hard), p.medals("glasswork", Difficulty::Easy)), (7, 0));
        assert_eq!((p.add_missions("glasswork", Difficulty::Hard, 0), p.add_missions("glasswork", Difficulty::Hard, 5)), (0, 5));
        let text = p.to_text();
        let q = Profile::parse(&text).unwrap();
        assert_eq!(q, p);
        assert!(q.record("undertow", Difficulty::Normal).unwrap().assist);
        // A `best` line from before the assist field reads as unassisted.
        let old = text.lines().find(|l| l.starts_with("best undertow")).unwrap().strip_suffix(" 1").unwrap().to_string();
        let o = Profile::parse(&format!("pulsefire-profile {PROFILE_VERSION}\n{old}\n")).unwrap();
        assert!(!o.record("undertow", Difficulty::Normal).unwrap().assist);
        assert_eq!(q.records[0].0, "ember-relay");
        assert_eq!(q.total_stars(), 7);
        assert_eq!(q.song_stars("glasswork"), 4);
    }

    #[test]
    fn truncated_rotation_is_not_an_empty_history() {
        let old = "pulsefire-profile 1\ndaily 20801 glasswork 0 1 4\n";
        for row in ["drawn", "daily 20802 glasswork 0 0", "daily 20802 glasswork 0 0 0 x"] {
            assert_eq!(Profile::parse(&format!("{old}{row}")), Err(ProfileError::Syntax { line: 3 }));
        }
    }

    #[test]
    fn daily_round_trips() {
        let mut p = Profile::default();
        for modifier in Modifier::ALL {
            p.daily = Some(Daily { day: 20_805, song: "glasswork".into(), modifier, unknown_modifier: None, done: modifier == Modifier::Fade, streak: 7, best: 9 });
            assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
        }
        // Written before the best streak was stored.
        let old = Profile::parse("pulsefire-profile 1\ndaily 20805 glasswork 0 1 4\n").unwrap();
        assert_eq!(old.daily.unwrap().best, 4);
        assert!(Profile::parse("pulsefire-profile 1\ndaily x glasswork 0 0 1\n").is_err());
    }

    #[test]
    fn weekly_round_trips_and_keeps_a_newer_modifier_and_fields() {
        let mut p = Profile::default();
        for modifier in Modifier::ALL {
            p.weekly = Some(Weekly { week: 2_971, songs: "glasswork,ember-relay".into(), modifier, unknown_modifier: None, done: modifier == Modifier::Fade, streak: 3, best: 5 });
            assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
        }
        let newer = "pulsefire-profile 1\nweekly 2971 a,b 64 2 1 1 goal\n";
        let p = Profile::parse(newer).unwrap();
        let w = p.weekly.as_ref().unwrap();
        assert_eq!((w.unknown_modifier, w.done, w.streak), (Some(64), true, 1));
        assert!(p.to_text().ends_with("weekly 2971 a,b 64 2 1 1 goal\n"), "{}", p.to_text());
        assert!(Profile::parse("pulsefire-profile 1\nweekly x a 2 0 1 1\n").is_err());
        assert!(Profile::parse("pulsefire-profile 1\nweekly 5 a 2 0 1\n").is_err());
        assert!(Profile::default().to_text().lines().all(|l| !l.starts_with("weekly")));
    }

    #[test]
    fn career_adds_up_and_round_trips() {
        let mut p = Profile::default();
        assert!(!p.to_text().contains("career"));
        p.career.add(200, 90);
        p.career.add(50, 40);
        p.career.secs = 75;
        assert_eq!(p.career, Career { hits: 250, combo: 90, secs: 75 });
        let old = Profile::parse("pulsefire-profile 1\ncareer 5 6\n").unwrap();
        assert_eq!(old.career, Career { hits: 5, combo: 6, secs: 0 });
        assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
        assert!(Profile::parse("pulsefire-profile 1\ncareer 5\n").is_err());
    }

    #[test]
    fn tour_bests_rank_by_songs_then_score_and_round_trip() {
        let t = |cleared, score, assist| TourBest { songs: "a,b,c".into(), difficulty: Difficulty::Hard, cleared, score, assist };
        let mut p = Profile::default();
        assert!(p.record_tour(t(2, 500, true)));
        assert!(!p.record_tour(t(1, 900, false)), "fewer songs");
        assert!(p.record_tour(t(2, 400, false)), "a plain run replaces an assisted one");
        assert!(!p.record_tour(t(3, 900, true)), "an assisted run never replaces a plain one");
        assert!(p.record_tour(t(2, 401, false)) && p.record_tour(t(3, 100, false)));
        assert!(!p.record_tour(t(3, 100, false)), "a tie is no new best");
        assert!(p.record_tour(TourBest { difficulty: Difficulty::Easy, ..t(1, 5, true) }));
        assert_eq!(p.tour_best("a,b,c", Difficulty::Hard), Some(&t(3, 100, false)));
        assert_eq!(p.tour_best("a,b,d", Difficulty::Hard), None);
        assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
        assert!(Profile::parse("pulsefire-profile 1\ntour a hard x 1 0\n").is_err());
    }

    #[test]
    fn practice_bests_merge_and_round_trip() {
        let mut p = Profile::default();
        assert!(p.record_practice("undertow", Difficulty::Hard, 24, 8, 9100, false), "first pass");
        assert!(!p.record_practice("undertow", Difficulty::Hard, 24, 8, 8800, false), "worse pass");
        assert!(p.record_practice("undertow", Difficulty::Hard, 24, 8, 8800, true), "first FC");
        assert_eq!(p.practice_best("undertow", Difficulty::Hard, 24, 8), Some((9100, true)), "best accuracy and any FC");
        assert!(p.record_practice("undertow", Difficulty::Hard, 24, 8, 9900, false));
        assert!(p.record_practice("glasswork", Difficulty::Easy, 8, 16, 12_000, true));
        assert_eq!(p.practice_best("glasswork", Difficulty::Easy, 8, 16), Some((10_000, true)), "clamped");
        assert_eq!(p.practice_best("undertow", Difficulty::Expert, 24, 8), None, "per difficulty");
        assert_eq!(p.practice_best("undertow", Difficulty::Hard, 8, 8), None, "per section");
        assert_eq!(p.practice_best("undertow", Difficulty::Hard, 24, 16), None, "per section length");
        assert_eq!(p.practice[0].song, "glasswork", "sorted");
        assert_eq!(p.total_stars(), 0, "no stars");
        let q = Profile::parse(&p.to_text()).unwrap();
        assert_eq!(q, p);
        assert_eq!(q.practice_best("undertow", Difficulty::Hard, 24, 8), Some((9900, true)));
        assert_eq!(Profile::parse("pulsefire-profile 1\npractice x hard y 1 0"), Err(ProfileError::Syntax { line: 2 }));
        assert_eq!(Profile::parse("pulsefire-profile 1\npractice x hard 4 1 0 z"), Err(ProfileError::Syntax { line: 2 }));
        // A line without the length (written before it was stored) matches its
        // start bar at any length, then takes the length of the next pass.
        let mut q = Profile::parse("pulsefire-profile 1\npractice undertow hard 24 9000 0\n").unwrap();
        assert_eq!(q.practice_best("undertow", Difficulty::Hard, 24, 12), Some((9000, false)));
        assert!(!q.record_practice("undertow", Difficulty::Hard, 24, 12, 8000, false));
        assert_eq!(q.practice[0].bars, 12);
        assert_eq!(q.practice_best("undertow", Difficulty::Hard, 24, 8), None, "now keyed by its length");
        assert_eq!(q.practice.len(), 1);
    }

    #[test]
    fn rejects_garbage_and_ignores_unknown_settings() {
        assert_eq!(Profile::parse(""), Err(ProfileError::BadHeader));
        assert_eq!(Profile::parse("pulsefire-profile 7"), Err(ProfileError::UnsupportedVersion(7)));
        assert_eq!(Profile::parse("pulsefire-profile 1\nbest x"), Err(ProfileError::Syntax { line: 2 }));
        let p = Profile::parse("pulsefire-profile 1\nset future_knob 5\nset haptics_pct 400\n").unwrap();
        assert_eq!(p.settings.get(Key::Haptics), 100);
        // The retired HIT SOUNDS toggle: OFF becomes HITS 0 %, ON keeps 100 %.
        let p = Profile::parse("pulsefire-profile 1\nset hit_sounds 0\n").unwrap();
        assert_eq!((p.settings.get(Key::HitVolume), p.settings.display(Key::HitVolume).as_str(), p.extra.len()), (0, "OFF", 0));
        let p = Profile::parse("pulsefire-profile 1\nset hit_sounds 1\n").unwrap();
        assert_eq!((p.settings.get(Key::HitVolume), p.extra.len()), (100, 0));
        let p = Profile::parse("pulsefire-profile 1\nroute laser\noffsets laser 1 2\noffsets wired 999 -3\n").unwrap();
        assert_eq!((p.route, p.route_offsets(AudioRoute::Wired)), (None, Some((250, -3))));
        assert_eq!(p.route_offsets.len(), 1);
        assert_eq!(Profile::parse("pulsefire-profile 1\noffsets wired x 0"), Err(ProfileError::Syntax { line: 2 }));
        // Line kinds from a newer build are skipped, not a corrupt profile.
        let p = Profile::parse("pulsefire-profile 1\ntutorial 1\nghost-trail glasswork 3 7\n").unwrap();
        assert!(p.tutorial_done);
        assert_eq!(Profile::parse("pulsefire-profile 1\ntutorial"), Err(ProfileError::Syntax { line: 2 }), "known kind, wrong shape");
    }

    /// A profile written by a newer build of the same version: its new line
    /// kinds, settings and routes survive a load and save here, and known
    /// kinds that gained trailing fields still load.
    #[test]
    fn newer_medals_and_modifiers_do_not_cost_the_profile() {
        let text = "pulsefire-profile 1\ncalibrated 1\nmedal glasswork hard 2\nmedal glasswork hard 258\nmission glasswork hard 258\nmission glasswork hard 3\nmission glasswork master 1\ndaily 20806 glasswork 512 1 7 9\n";
        let p = Profile::parse(text).unwrap();
        assert!(p.calibrated);
        assert_eq!((p.medals("glasswork", Difficulty::Hard), p.missions("glasswork", Difficulty::Hard)), (2, 3));
        assert_eq!(p.daily.as_ref().map(|d| (d.unknown_modifier, d.streak, d.best)), Some((Some(512), 7, 9)));
        let saved = p.to_text();
        // Duplicates join on one row, the newer build's 9th bit included.
        for row in ["medal glasswork hard 258\n", "mission glasswork hard 259\n", "mission glasswork master 1\n", "daily 20806 glasswork 512 1 7 9\n"] {
            assert_eq!(saved.matches(row).count(), 1, "{row}{saved}");
        }
        assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved);
        assert!(Profile::parse("pulsefire-profile 1\nmedal glasswork hard x\n").is_err());
    }

    #[test]
    fn a_damaged_guess_leaves_an_earlier_one_alone() {
        for bad in ["guess x", "guess 20", "guess 20 99999", "guess"] {
            let p = Profile::parse(&format!("pulsefire-profile 1\nguess 20 5\n{bad}\n")).unwrap();
            assert_eq!(p.route_guess, Some((20, 5)), "{bad}");
        }
    }

    #[test]
    fn newer_build_lines_survive_a_round_trip() {
        let newer = "pulsefire-profile 1\n\
            set music_pct 60 future\n\
            set future_knob 5\n\
            tutorial 1 extra\n\
            ghost-trail glasswork 3 7\n\
            offsets laser 1 2\n\
            offsets wired 10 -3 99\n\
            best glasswork hard 00000000deadbeef 900000 9612 S 1 0 4 3 newfield 7\n\
            practice glasswork hard 16 9500 1 8 2.5\n";
        let p = Profile::parse(newer).unwrap();
        assert_eq!(p.settings.get(Key::MusicVolume), 60);
        assert!(p.tutorial_done);
        assert_eq!(p.route_offsets(AudioRoute::Wired), Some((10, -3)));
        let r = p.record("glasswork", Difficulty::Hard).unwrap();
        assert_eq!((r.score, r.acc_bp, r.stars, r.plays), (900_000, 9612, 3, 4));
        assert_eq!(p.practice_best("glasswork", Difficulty::Hard, 16, 8), Some((9500, true)));
        assert_eq!(p.extra, ["set future_knob 5", "ghost-trail glasswork 3 7", "offsets laser 1 2"]);
        // Saved here, loaded again: the same profile, unknown lines once each.
        let text = p.to_text();
        assert!(text.contains("S 1 0 4 3 0 newfield 7\n"), "{text}");
        assert!(text.ends_with("set future_knob 5\nghost-trail glasswork 3 7\noffsets laser 1 2\n"), "{text}");
        let q = Profile::parse(&text).unwrap();
        assert_eq!(q, p);
        assert_eq!(Profile::parse(&q.to_text()).unwrap().extra.len(), 3, "no duplication over saves");
        // Too few fields on a known kind is still corruption.
        assert_eq!(Profile::parse("pulsefire-profile 1\nbest glasswork hard 0 1 2 S 1 0 4"), Err(ProfileError::Syntax { line: 2 }));
    }

    #[test]
    fn only_known_profile_fields_require_integers() {
        for line in ["set theme neon", "offsets laser auto -2.5", "set seed 4294967295"] {
            let p = Profile::parse(&format!("pulsefire-profile 1\ntutorial 1\n{line}\n")).unwrap();
            assert!(p.tutorial_done);
            assert_eq!(p.extra, [line]);
            assert_eq!(Profile::parse(&p.to_text()).unwrap(), p);
        }
        for line in ["set music_pct loud", "set hit_sounds off", "offsets wired auto 0"] {
            assert_eq!(Profile::parse(&format!("pulsefire-profile 1\n{line}")), Err(ProfileError::Syntax { line: 2 }));
        }
    }

    #[test]
    fn failed_commit_releases_staging_space() {
        let path = std::env::temp_dir().join(format!("pulsefire-rename-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        // A directory blocks the final rename after a successful sync.
        assert!(write_atomic(&path, b"replay").is_err());
        assert!(path.is_dir());
        assert!(!path.with_extension("tmp").exists());
        std::fs::remove_dir(path).unwrap();
    }

    #[test]
    fn atomic_save_load_and_corrupt_recovery() {
        let dir = std::env::temp_dir().join(format!("pulsefire-profile-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("profile.txt");
        let (p, note) = load(&path);
        assert!(matches!(note, LoadNote::Created));
        assert_eq!(p, Profile::default());
        let mut p = p;
        p.insert("glasswork", rec(Difficulty::Expert, 3));
        save(&path, &p).unwrap();
        assert!(!path.with_extension("tmp").exists());
        let (q, note) = load(&path);
        assert!(matches!(note, LoadNote::Loaded));
        assert_eq!(q, p);
        std::fs::write(&path, "not a profile").unwrap();
        let (r, note) = load(&path);
        assert_eq!(r, Profile::default());
        assert!(matches!(note, LoadNote::Recovered(ref b, _) if b.exists()));
        assert!(note.saves_allowed());
        assert!(!path.exists());
        // A second corrupt file gets its own backup; the first survives.
        std::fs::write(&path, "also not a profile").unwrap();
        let (_, note) = load(&path);
        assert!(matches!(note, LoadNote::Recovered(ref b, _) if *b == path.with_extension("bad1")));
        assert_eq!(std::fs::read_to_string(path.with_extension("bad")).unwrap(), "not a profile");
        // A profile from a newer build is kept in place and not saved over.
        std::fs::write(&path, "pulsefire-profile 999\nset music_pct 50\n").unwrap();
        let (r, note) = load(&path);
        assert_eq!(r, Profile::default());
        assert!(matches!(note, LoadNote::Kept(_)) && !note.saves_allowed());
        assert!(path.exists());
        // A path that cannot be read as a file (a directory) is kept, not moved.
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir_all(&path).unwrap();
        let (_, note) = load(&path);
        assert!(!note.saves_allowed() && path.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A profile edited on a desktop and saved "UTF-8 with BOM" (or with CRLF
    /// line ends) is the same profile, not a bad header: loading must not
    /// move it aside and start the player over, nor repair a damaged row
    /// into a fresh slot. The next save writes it plain.
    #[test]
    fn a_byte_order_mark_is_not_a_damaged_header() {
        let mut p = Profile::default();
        p.tutorial_done = true;
        p.insert("glasswork", rec(Difficulty::Hard, 3));
        p.career = Career { hits: 40, combo: 12, secs: 90 };
        let plain = p.to_text();
        for text in [format!("\u{feff}{plain}"), format!("\u{feff}{}", plain.replace('\n', "\r\n")), format!("\u{feff}\n\n{plain}")] {
            assert_eq!(Profile::parse(&text), Ok(p.clone()), "{text:?}");
        }
        // Only at the very start: a mark inside a row is still that row's text.
        assert_eq!(Profile::parse(&format!("{plain}\u{feff}tutorial 1\n")).unwrap().extra, ["\u{feff}tutorial 1"]);
        assert_eq!(Profile::parse("\u{feff}"), Err(ProfileError::BadHeader));
        assert_eq!(Profile::parse("\u{feff}pulsefire-profile 999\n"), Err(ProfileError::UnsupportedVersion(999)));

        let dir = std::env::temp_dir().join(format!("pulsefire-profile-bom-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("profile.txt");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, format!("\u{feff}{plain}")).unwrap();
        let (q, note) = load(&path);
        assert!(matches!(note, LoadNote::Loaded), "{note:?}");
        assert_eq!(q, p);
        assert!(!path.with_extension("bad").exists());
        save(&path, &q).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), plain);
        // A damaged row in a marked file is repaired in place, progress kept.
        std::fs::write(&path, format!("\u{feff}{plain}best x\n")).unwrap();
        let (q, note) = load(&path);
        assert!(matches!(note, LoadNote::Recovered(..)), "{note:?}");
        assert_eq!(q, p);
        assert_eq!(load(&path).0, p);
        // A newer build's marked profile is still kept and not saved over.
        std::fs::write(&path, "\u{feff}pulsefire-profile 999\n").unwrap();
        assert!(!load(&path).1.saves_allowed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appended_fields_follow_their_rows_across_saves() {
        let rows = [
            "pulsefire-profile 1 ext",
            "practice z hard 4 9000 0 8 long",
            "practice z hard 4 8000 0 2 short",
            "best z hard 0000000000000001 42 9000 S 0 0 1 2 0 tag 7",
            "tour z easy 1 42 0 badge",
            "medal z hard 1 gold",
            "daily 42 z 1 0 2 3 goal",
            "career 0 0 0 bonus",
            "route wired device",
            "offsets wired 1 2 latency",
            "seen z when",
            "tutorial 1 stage",
            "calibrated 1 taps",
            "set music_pct 60 mix",
        ];
        let mut p = Profile::parse(&rows.join("\n")).unwrap();
        p.record_practice("a", Difficulty::Hard, 4, 8, 9500, true);
        p.settings.set(Key::MusicVolume, 80);
        let saved = p.to_text();
        for row in rows {
            assert!(saved.lines().any(|l| l == row.replace("60 mix", "80 mix")), "{row}");
        }
        assert_eq!(Profile::parse(&saved).unwrap().to_text(), saved);
    }

    #[test]
    fn extensions_belong_to_one_daily_and_route() {
        let mut p = Profile::parse("pulsefire-profile 1\ndaily 042 z 01 0 2 3 goal\nroute wired device").unwrap();
        assert!(p.to_text().contains("daily 42 z 1 0 2 3 goal"));
        p.daily.as_mut().unwrap().day += 1;
        p.route = Some(AudioRoute::Usb);
        let saved = p.to_text();
        assert!(!saved.contains("goal") && !saved.contains("device"));
    }

    #[test]
    fn unfamiliar_difficulties_do_not_reset_the_slot() {
        let rows = [
            "best z master 0000000000000001 42 9000 S 0 0 1 2 0 tag",
            "practice z master 4 9000 0 8 long",
            "medal z master 1 gold",
            "tour z master 1 42 0 badge",
        ];
        let dir = std::env::temp_dir().join(format!("pulsefire-difficulty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("profile.txt");
        std::fs::write(&path, format!("pulsefire-profile 1\ntutorial 1\n{}\n", rows.join("\n"))).unwrap();
        let (mut p, note) = load(&path);
        assert!(matches!(note, LoadNote::Loaded), "{note:?}");
        assert!(p.tutorial_done);
        assert_eq!((p.total_stars(), p.total_medals(), p.tour_cleared()), (0, 0, false));
        p.insert("z", rec(Difficulty::Hard, 3));
        save(&path, &p).unwrap();
        let (q, _) = load(&path);
        assert_eq!(q.extra, rows);
        assert_eq!(q, p);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn legacy_practice_does_not_replace_an_exact_best_on_reload() {
        let mut p = Profile::parse("pulsefire-profile 1\npractice z hard 4 8000 0 8 exact\npractice z hard 4 9900 1 0 old").unwrap();
        let q = Profile::parse(&p.to_text()).unwrap();
        assert_eq!(q.practice_best("z", Difficulty::Hard, 4, 8), Some((8000, false)));
        assert_eq!(q, p);
        p.record_practice("z", Difficulty::Hard, 4, 12, 9000, false);
        assert!(p.to_text().contains("practice z hard 4 9900 1 12 old"));
    }
}

mod backups;
#[cfg(test)]
mod eras;
#[cfg(test)]
mod round_trip;
#[cfg(test)]
mod beyond;
#[cfg(test)]
mod duplicates;
#[cfg(test)]
mod fuzz;
#[cfg(test)]
mod disk_fuzz;
#[cfg(test)]
mod grades;
#[cfg(test)]
mod flags;
#[cfg(test)]
mod lessons;
#[cfg(test)]
mod cut;
#[cfg(test)]
mod stars;
#[cfg(test)]
mod wide_bits;

#[cfg(test)]
mod recovery {
    use super::*;
    use std::fs;

    #[test]
    fn damaged_rows_leave_other_progress_intact_across_restarts() {
        let dir = std::env::temp_dir().join(format!("pulsefire-rows-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("profile.txt");
        let header = "\r\npulsefire-profile 1 future\r\n";
        let good = [
            "career 93 17", "practice x easy 4 9700 1", "best x easy ab 10 9000 A 1 0 2 3",
            "offsets wired 15 -3 ext", "medal x easy 4", "daily 43 x 0 1 2", "future key data",
            "best x master ab 1 2 S 0 0 1 3", "tour x easy 1 10 0", "tutorial 1",
        ];
        let broken = [
            "career 42 x", "practice x easy 4 9900 0 x", "best x easy ab 20 9500 S 1 0 3 x",
            "offsets wired 9 x", "medal x easy -2", "daily 44 y 0 0 3 x", "tour x easy 2",
        ];
        let expected = Profile::parse(&format!("{header}{}", good.join("\n"))).unwrap();
        let mut seed = 17u32;
        for _ in 0..24 {
            let mut rows = good.to_vec();
            for row in broken {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                rows.insert(seed as usize % (rows.len() + 1), row);
            }
            // Saves end with a line break: without one the last row was cut.
            let text = format!("{header}{}\r\n", rows.join("\r\n"));
            assert!(matches!(Profile::parse(&text), Err(ProfileError::Syntax { .. })));
            fs::write(&path, &text).unwrap();
            let (p, note) = load(&path);
            let LoadNote::Recovered(backup, _) = note else { panic!("{note:?}") };
            assert_eq!(fs::read_to_string(backup).unwrap(), text);
            assert_eq!(p, expected);
            // Even an inactive slot may never receive a menu save.
            let (again, note) = load(&path);
            assert!(matches!(note, LoadNote::Loaded));
            assert_eq!(again, expected);
            save(&path, &again).unwrap();
            assert_eq!(load(&path).0, expected);
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn failed_repair_keeps_the_source_read_only_until_retry() {
        let dir = std::env::temp_dir().join(format!("pulsefire-retry-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("profile.txt");
        let text = "pulsefire-profile 1\ncareer 12 9\nbest x";
        fs::write(&path, text).unwrap();
        fs::write(path.with_extension("bad"), "older").unwrap();
        fs::create_dir(path.with_extension("tmp")).unwrap();
        let (p, note) = load(&path);
        assert!(!note.saves_allowed());
        assert_eq!(p.career.hits, 12);
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert!(!path.with_extension("bad1").exists());
        fs::remove_dir(path.with_extension("tmp")).unwrap();
        assert!(load(&path).1.saves_allowed());
        assert_eq!(fs::read_to_string(path.with_extension("bad")).unwrap(), "older");
        assert_eq!(fs::read_to_string(path.with_extension("bad1")).unwrap(), text);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn full_backup_set_keeps_the_original_until_a_slot_opens() {
        let dir = std::env::temp_dir().join(format!("pulsefire-full-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("profile.txt");
        fs::write(&path, "damaged").unwrap();
        fs::write(path.with_extension("bad"), "first").unwrap();
        for n in 1..1000 {
            fs::write(path.with_extension(format!("bad{n}")), "older").unwrap();
        }
        assert!(!load(&path).1.saves_allowed());
        assert_eq!(fs::read_to_string(&path).unwrap(), "damaged");
        assert_eq!(fs::read_to_string(path.with_extension("bad999")).unwrap(), "older");
        let gap = path.with_extension("bad42");
        fs::remove_file(&gap).unwrap();
        assert!(matches!(load(&path).1, LoadNote::Recovered(b, _) if b == gap));
        assert_eq!(fs::read_to_string(gap).unwrap(), "damaged");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn byte_damage_requires_a_known_header_and_a_lossless_backup() {
        let dir = std::env::temp_dir().join(format!("pulsefire-bytes-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("profile.txt");
        for bytes in [b"pulsefire-profile 10\n\xff".as_slice(), b"pulsefire-profile 1\xff\n"] {
            fs::write(&path, bytes).unwrap();
            assert!(!load(&path).1.saves_allowed());
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }

        let old = "\r\n pulsefire-profile 1\r\ncareer 93 17\npractice x easy 4 9700 1\n";
        let mut player = Profile::parse(old).unwrap();
        let mut seed = 37u32;
        for n in 0..16 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let mut bytes = old.as_bytes().to_vec();
            let start = old.find("career").unwrap();
            let at = start + seed as usize % (old.len() - start);
            bytes[at] = 0xff;
            fs::write(&path, &bytes).unwrap();
            let (fresh, note) = load(&path);
            assert!(note.saves_allowed());
            let LoadNote::Recovered(b, _) = note else { panic!("{note:?}") };
            assert_eq!(fs::read(b).unwrap(), bytes);
            // Only the row holding the bad byte is lost; a bad line break
            // joins two rows into one that no longer parses.
            let rows = match at.cmp(&old.find("\npractice").unwrap()) {
                std::cmp::Ordering::Less => "practice x easy 4 9700 1",
                std::cmp::Ordering::Equal => "",
                std::cmp::Ordering::Greater => "career 93 17",
            };
            assert_eq!(fresh, Profile::parse(&format!("pulsefire-profile 1\n{rows}")).unwrap(), "byte {at}");
            assert!(matches!(load(&path).1, LoadNote::Loaded), "the repaired file is written back");
            player.career.add(seed.into(), n);
            save(&path, &player).unwrap();
            let (again, note) = load(&path);
            assert!(matches!(note, LoadNote::Loaded));
            assert_eq!(again, player);
        }
        fs::remove_dir_all(dir).unwrap();
    }
}

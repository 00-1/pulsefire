//! Front-end state machine: title, song select, settings, pause and results
//! (GAME_DESIGN §7 "Menus"). The host feeds pointer rays, trigger edges and
//! stick input once per frame and receives `Command`s; gameplay itself is
//! the host's job while the screen is `Playing`.
//!
//! Responsiveness: a trigger edge activates the hovered button in the same
//! `update` call and the select feedback is emitted at once; nothing waits
//! for an animation.

use pulsefire_core::modifier::Modifier;
use crate::aim::{self, HandAim};
use crate::calib::{self, CalCommand, Calibration, Step, Stimulus, VerifyResult};
use crate::icon::{self, Icon};
use crate::profile::{Key, Profile, Settings, ARENAS, FIRE_POINTS, HAND_COLOURS, SHELLS, TRACER_COLOURS, TRACER_STREAK, TRACER_TOUR};
use crate::progress::{self, ChartStats, Progress, RunResult, SongInfo};
use crate::ui::{self, Align, ButtonLook, ButtonState, Label, Layout, PanelPose, Quad, Rect};
use crate::practice;
use pulsefire_core::calibration::AudioRoute;
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::score::Grade;

pub mod daily;
pub mod endless;
mod next;
pub mod players;
mod records;
mod rewards;
pub use rewards::RewardPreview;
pub mod tour;
pub use tour::TourRun;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    SongSelect,
    Settings,
    /// Tour select, and a finished tour's totals.
    Tour,
    /// Every song and difficulty with its best grade.
    Records,
    /// Cosmetic rewards: put one on, or see what it asks for.
    Rewards,
    /// Player slots.
    Players,
    Playing,
    Paused,
    Results,
    /// Audio and visual offset calibration (only if the host enables it).
    Calibrate,
    /// Watching the finished run's replay; any trigger or button returns to Results.
    Replay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Play,
    Tutorial,
    Settings,
    PrevSong,
    NextSong,
    Diff(Difficulty),
    NoFail,
    /// Song select: cycle the run modifier (none, MIRROR, FADE, 1 LIFE, 1 HAND).
    Mods,
    /// Song select: cycle the practice tempo (x1.00 -> x0.90 -> x0.75).
    Tempo,
    /// Song select: cycle section practice (whole song -> each section).
    Section,
    Start,
    Back,
    Resume,
    Restart,
    RestartAt(u32),
    FullSong,
    QuitSong,
    Retry,
    ToSongSelect,
    ApplyOffset,
    Dec(Key),
    Inc(Key),
    Toggle(Key),
    Calibrate,
    CalStart,
    CalAccept,
    CalRetry,
    CalSkip,
    CalDone,
    /// Step 3 review: apply the suggested shift to the input offset.
    CalShift,
    /// Step 3 review: input offset -/+ 2 ms.
    CalNudge(i32),
    WatchReplay,
    StopReplay,
    /// Song select: watch the saved best run of the selected chart.
    WatchBest,
    /// Song select: watch a flawless bot play the selected chart
    /// (GAME_DESIGN §10 Autoplay).
    Autoplay,
    /// Pause/title while audio is off: reopen the audio output.
    RetryAudio,
    /// Settings: show page `n` (tabs `1`, `2`, ...).
    Page(u8),
    /// Results: loop the section that went worst.
    Weakest,
    /// Results: the step offered after this run (`next.rs`).
    NextStep,
    /// Title: open the tour screen.
    Tour,
    /// Title: open the records grid.
    Records,
    RecordFilter,
    /// Records: song select on this chart.
    Record(usize, Difficulty),
    /// Title: open the rewards screen.
    Rewards,
    /// Rewards: put on choice `n` of this setting.
    Equip(Key, u8),
    /// Title: song select on the day's song and modifier.
    Daily,
    /// Title: open the player slots.
    Players,
    /// Players: hand over to slot `n`.
    Player(u8),
    /// Players: delete slot `n`, once held down for `CLEAR_HOLD_SECS`.
    ClearPlayer(u8),
    PrevTour,
    NextTour,
    StartTour,
    /// TOUR and ENDLESS for one hand, on or off.
    OneHandRuns,
    /// Results inside a tour: play its next song.
    NextTourSong,
    /// Results inside a tour: end it (or leave a finished one) for its totals.
    EndTour,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// Pointer or focus moved onto a button: 5 ms tick.
    Hover,
    /// Button pressed: 15 ms pulse.
    Select,
    /// Pressed a disabled button.
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// `speed_pct` < 100 is practice: the song re-rendered at that tempo
    /// (same chart, same pitch); no records, stars, unlocks or replays.
    /// `section` (index into `practice::sections`) loops that section with
    /// No-Fail until the player quits; it never reaches results.
    StartSong { song: usize, difficulty: Difficulty, no_fail: bool, speed_pct: u32, section: Option<u8> },
    Resume,
    QuitSong,
    SaveProfile,
    /// Save the running profile, then call `switch_player` with this slot.
    SwitchPlayer(usize),
    /// Call `clear_player` with this slot and delete its files.
    ClearPlayer(usize),
    /// Loop this song's preview (None = stop previews).
    Preview(Option<usize>),
    SettingChanged(Key),
    /// `hand` None for stick/button navigation.
    Feedback { hand: Option<Hand>, kind: Feedback, source: Option<Vec3> },
    /// Calibration stream control (see `calib`).
    Calibration(CalCommand),
    /// Play the finished run's replay (host feeds its inputs through a fresh run).
    WatchReplay,
    /// Stop the replay (the player cut it short).
    StopReplay,
    /// Load `FrontEnd::replay_file(song id, difficulty)` and watch it. If it
    /// cannot be played, call `replay_finished`.
    WatchBest { song: usize, difficulty: Difficulty },
    /// Watch a flawless bot play this chart (GAME_DESIGN §10 Autoplay)
    /// through the replay path: Screen::Replay, no records. If it cannot
    /// start, call `replay_finished`.
    Autoplay { song: usize, difficulty: Difficulty },
    /// The player asked to reopen the audio output after the host gave up
    /// on it (`AudioFault::Off`). The host answers with `set_audio_fault`.
    RetryAudio,
}

/// Why the game has no working audio clock, shown beside the pause menu
/// (and on the title while audio is off).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioFault {
    #[default]
    None,
    /// The run paused because the audio clock stopped (stall or gap); the
    /// host is reopening the stream. Clears when the clock returns.
    Lost,
    /// The host gave up on audio: play continues silent on the display
    /// clock until RETRY reopens it.
    Off,
    /// RETRY pressed, waiting for the host's answer.
    Retrying,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuInput {
    /// Aim ray per hand (left, right); None when not tracked.
    pub rays: [Option<Ray>; 2],
    /// Trigger rising edges this frame.
    pub trigger_down: [bool; 2],
    pub trigger_held: [bool; 2],
    /// Thumbstick (either hand), x right, y up.
    pub stick: [f32; 2],
    /// A/X pressed this frame: activate the focused button.
    pub confirm: bool,
    /// A/X down.
    pub confirm_held: bool,
    /// B/Y pressed this frame.
    pub back: bool,
}

/// Practice tempos offered on song select (percent of full tempo).
pub const PRACTICE_SPEEDS: [u32; 3] = [100, 90, 75];

/// `X0.75` for 75.
pub fn speed_label(pct: u32) -> String {
    format!("X{}.{:02}", pct / 100, pct % 100)
}

const PANEL_DIST: f32 = 2.3;
const PANEL_DROP: f32 = 0.25;
/// The pause panel sits higher: at `PANEL_DROP` its bottom edge (-15.8 deg)
/// covered the top of the play HUD's score under the target grid (-14 deg on
/// Expert standing; CI screenshot). Bottom edge now -12.7 deg, -13.4 with its
/// stone rim.
pub const PAUSE_DROP: f32 = 0.12;
/// Re-centre a menu when the player has turned this far away (radians).
const FOLLOW_YAW: f32 = 0.9;
const REPEAT_DELAY: f64 = 0.40;
const REPEAT_EVERY: f64 = 0.06;
const FLASH_SECS: f64 = 0.15;
/// Results grade: the slam lasts this long and ends on a downbeat of the
/// outro loop (GAME_DESIGN §7 Results).
const GRADE_SLAM_SECS: f64 = 0.25;
/// Results grade: how long to wait for the outro loop's clock before the
/// grade slams in off the beat (preview still building, or no audio).
const GRADE_WAIT_SECS: f64 = 0.6;
const LASER_LEN: f32 = 3.0;
/// Most settings rows one tab may hold: tall rows are easy pointer
/// targets at 2.3 m, and the panel fits this many under the tabs.
pub const SETTINGS_ROWS: usize = 8;

/// Settings tabs (GAME_DESIGN §7 Settings, its seven groups folded into
/// four one-word tabs). A tab is shown when the host shows any of its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsGroup {
    /// Hand, fire button, aim angle, timing offsets, aim assist.
    Input,
    /// Approach speed, ms numbers, brightness, colours, arena, shell.
    Visual,
    /// Seated, recentre, motion, floor, refresh rate, performance HUD, judge overlay.
    Comfort,
    /// Volumes and haptics.
    Audio,
}

impl SettingsGroup {
    pub const ALL: [SettingsGroup; 4] = [SettingsGroup::Input, SettingsGroup::Visual, SettingsGroup::Comfort, SettingsGroup::Audio];

    pub fn label(self) -> &'static str {
        match self {
            SettingsGroup::Input => "INPUT",
            SettingsGroup::Visual => "VISUAL",
            SettingsGroup::Comfort => "COMFORT",
            SettingsGroup::Audio => "AUDIO",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            SettingsGroup::Input => Icon::Trigger,
            SettingsGroup::Visual => Icon::Eye,
            SettingsGroup::Comfort => Icon::Person,
            SettingsGroup::Audio => Icon::Speaker,
        }
    }

    pub fn of(k: Key) -> SettingsGroup {
        match k {
            Key::InputOffset | Key::VisualOffset | Key::DominantHand | Key::FireButton | Key::FirePoint | Key::AimAngle | Key::Assist => SettingsGroup::Input,
            Key::ApproachSpeed | Key::ShowMs | Key::Brightness | Key::HandColours | Key::TracerColour | Key::Arena | Key::Shell => {
                SettingsGroup::Visual
            }
            Key::Seated | Key::Obstacles | Key::RecentreOnStart | Key::ReduceMotion | Key::FloorGrid | Key::RefreshRate | Key::PerfHud | Key::JudgeOverlay => {
                SettingsGroup::Comfort
            }
            Key::MusicVolume | Key::SfxVolume | Key::HitVolume | Key::WorldVolume | Key::Haptics => SettingsGroup::Audio,
        }
    }
}

pub struct FrontEnd {
    pub profile: Profile,
    pub songs: Vec<SongInfo>,
    screen: Screen,
    song: usize,
    difficulty: Difficulty,
    no_fail: bool,
    /// RECORDS only. None shows grades.
    record_filter: Modifier,
    /// Modifier for the next start.
    modifier: Modifier,
    /// Modifier of the run in progress.
    current_modifier: Modifier,
    /// Practice tempo for the next start (100 = full speed).
    speed_pct: u32,
    /// The run in progress (for Restart / Retry).
    current: Option<(usize, Difficulty, bool)>,
    /// Tempo of the run in progress.
    current_speed: u32,
    /// Section practice for the next start: 0 = whole song, n = section n - 1.
    section: usize,
    /// Section looped by the run in progress.
    current_section: Option<u8>,
    /// The last start was Restart (pause) or Retry (results), not a fresh
    /// start from song select or the title.
    start_retry: bool,
    /// Tour shown on the tour screen.
    tour: usize,
    tour_run: Option<TourRun>,
    endless: Option<endless::EndlessRun>,
    /// The next tour or ENDLESS run is for one hand (until the app closes, as MOD).
    one_hand_runs: bool,
    /// Play time not yet a whole second in the career totals.
    play_secs: f64,
    pose: PanelPose,
    anchor: bool,
    layout: Layout<Act>,
    dirty: bool,
    hover: [Option<usize>; 2],
    pointer: [Option<(Vec3, Vec3, bool)>; 2],
    /// Hand that last pulled its trigger in a menu; None = the dominant
    /// hand (GAME_DESIGN §7 Menus: one laser, dominant hand first).
    active: Option<usize>,
    focus: Option<usize>,
    record_focus: Option<usize>,
    stick_armed: bool,
    flash: Option<(Act, f64)>,
    /// REWARDS: the row pointed at and since when, and the arena shown.
    reward_aim: (Option<(Key, u8)>, f64),
    arena_look: Option<u8>,
    repeat: [Option<(Act, f64)>; 2],
    /// A button being held to confirm: since when and by which trigger
    /// (None = A/X).
    hold: Option<(Act, f64, Option<usize>)>,
    result: Option<(RunResult, Progress)>,
    results_t0: f64,
    /// Menu time the results grade lands (end of its slam); None until the
    /// outro loop's beat is known or `GRADE_WAIT_SECS` pass.
    grade_land: Option<f64>,
    /// Host: the menu music's beat now (quarter notes, display time) and
    /// seconds per beat; None without a music clock.
    music_beat: Option<(f64, f64)>,
    offset_applied: bool,
    settings_dirty: bool,
    /// Settings rows shown (the host lists the ones it implements).
    visible_keys: Vec<Key>,
    /// See [`FrontEnd::set_pull`].
    pull: [f32; 2],
    /// Settings page shown (`SETTINGS_ROWS` rows each).
    settings_page: usize,
    calibration_enabled: bool,
    cal: Option<Calibration>,
    /// The host holds a replay of the run on the results screen.
    replay_ready: bool,
    /// Best-run replay files on disk (`FrontEnd::replay_file` names).
    saved_replays: Vec<String>,
    /// Slot being played, and every slot's profile (the running one's entry
    /// is stale). Empty unless the host has slots.
    player: usize,
    slots: Vec<Profile>,
    /// Audio output last reported by the host.
    host_route: Option<AudioRoute>,
    /// Per song, per difficulty (`Difficulty as usize`), once the host has
    /// prepared the charts.
    chart_stats: Vec<Option<[[ChartStats; 4]; 2]>>,
    /// Screen a replay returns to.
    replay_return: Screen,
    /// Screen calibration returns to (song select when started from pause).
    cal_return: Screen,
    /// The audio output changed to one with no stored offsets.
    route_prompt: bool,
    /// Offsets an uncalibrated route inherited on entry (a guess). Leaving
    /// it with these unchanged must not record them as its own.
    route_guess: Option<(i32, i32)>,
    audio_fault: AudioFault,
    /// The controller whose loss paused the run, until it is back.
    hand_lost: Option<Hand>,
    rate: u32,
    t: f64,
}

/// Short name of an audio output for menus.
pub fn route_label(r: AudioRoute) -> &'static str {
    match r {
        AudioRoute::BuiltIn => "SPEAKER",
        AudioRoute::Wired => "WIRED",
        AudioRoute::Bluetooth => "BT",
        AudioRoute::Usb => "USB",
        AudioRoute::Other => "AUDIO",
    }
}

/// Calibration intro demo: square centre and its frame (x, y, w, h).
const INTRO_SQUARE_Y: f32 = 0.21;
const INTRO_FRAME: [(f32, f32, f32, f32); 4] = [
    (0.0, INTRO_SQUARE_Y + 0.08, 0.17, 0.01),
    (0.0, INTRO_SQUARE_Y - 0.08, 0.17, 0.01),
    (-0.08, INTRO_SQUARE_Y, 0.01, 0.17),
    (0.08, INTRO_SQUARE_Y, 0.01, 0.17),
];

/// Title grid: width, row height and centres, and the top of the line of
/// totals under it.
const TITLE_GRID_W: f32 = 1.0;
const TITLE_ROW_H: f32 = 0.085;
const TITLE_ROWS_Y: [f32; 4] = [-0.01, -0.11, -0.21, -0.31];
const TITLE_FOOT_Y: f32 = -0.385;

/// The two cells of a title row.
fn title_cells(row: Rect) -> [Rect; 2] {
    let w = row.hw - 0.0075;
    let off = row.hw - w / 2.0;
    [-off, off].map(|x| Rect::new(row.x + x, row.y, w, 2.0 * row.hh))
}

/// Song select: top edges of the song's stars row and the notes/s row above
/// the difficulty chips (chip tops at -0.015).
const STARS_ROW_Y: f32 = 0.12;
/// Left edge of the medals on the stars row, and a medal not yet earned.
const MEDALS_X: f32 = 0.14;
const MEDAL_OFF: [f32; 3] = [0.26, 0.28, 0.34];

/// A modifier's icon and short name.
fn modifier_look(m: Modifier) -> (Icon, &'static str) {
    match m {
        Modifier::None => (Icon::Mods, "MOD"),
        Modifier::Mirror => (Icon::Mirror, "MIRROR"),
        Modifier::Fade => (Icon::Fade, "FADE"),
        Modifier::OneLife => (Icon::OneLife, "1 LIFE"),
        Modifier::OneHand => (Icon::OneHand, "1 HAND"),
    }
}
const NPS_ROW_Y: f32 = 0.045;

/// Song select: centres of the practice row (NO-FAIL, TEMPO, SECTION, PLAY)
/// and the bottom row (BACK, AUTO, modifier, REPLAY). The section best sits
/// between them with at least 2 small glyph px above and below; the bottom
/// row ends 0.01 inside the panel edge (-0.5).
const PRACTICE_ROW_Y: f32 = -0.295;
const BOTTOM_ROW_Y: f32 = -0.455;
const SECTION_BEST_Y: f32 = PRACTICE_ROW_Y - 0.05 - 2.0 * ui::SMALL_PX;

/// Results unlock rows: 3 rows of up to 36 characters (about 1.4 m at
/// SMALL_PX) fit between the timing line and the offset button.
const NEWS_ROWS: usize = 3;
/// Left edge of the results stats column; the grade column sits left of it.
const RESULTS_COL_X: f32 = -0.20;
/// Centre of the grade, the stars and FAILED: between the aim discs and the column.
const GRADE_X: f32 = -0.416;
/// Centre of the strip of sections.
const STRIP_Y: f32 = -0.188;
const NEWS_ROW_CHARS: usize = 36;

/// Pack the results "new stars and unlocks" entries (GAME_DESIGN §7) into at
/// most `rows` rows of `max_chars`, in order, two spaces apart. Anything left
/// over is counted as `+N` at the end of the last row, never dropped silently.
fn pack_news(news: &[String], max_chars: usize, rows: usize) -> Vec<String> {
    let width = |row: &[&str]| row.iter().map(|s| s.len()).sum::<usize>() + 2 * row.len().saturating_sub(1);
    let mut out: Vec<Vec<&str>> = Vec::new();
    let mut shown = 0;
    for n in news {
        let fits = out.last().is_some_and(|row| width(row.as_slice()) + 2 + n.len() <= max_chars);
        if fits {
            out.last_mut().expect("a row").push(n.as_str());
        } else if out.len() < rows {
            out.push(vec![n.as_str()]);
        } else {
            break;
        }
        shown += 1;
    }
    let mut more = String::new();
    if shown < news.len() {
        let Some(last) = out.last_mut() else { return Vec::new() };
        loop {
            more = format!("+{}", news.len() - shown);
            if last.len() <= 1 || width(last.as_slice()) + 2 + more.len() <= max_chars {
                break;
            }
            last.pop();
            shown -= 1;
        }
    }
    let mut rows: Vec<String> = out.iter().map(|r| r.join("  ")).collect();
    if !more.is_empty() {
        let last = rows.last_mut().expect("a row");
        last.push_str("  ");
        last.push_str(&more);
    }
    rows
}

fn hand_of(i: usize) -> Hand {
    if i == 0 {
        Hand::Left
    } else {
        Hand::Right
    }
}

fn diff_label(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Easy => "EASY",
        Difficulty::Normal => "NORMAL",
        Difficulty::Hard => "HARD",
        Difficulty::Expert => "EXPERT",
    }
}

fn mmss(secs: u32) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

fn pct(bp: u32) -> String {
    format!("{}.{:02}%", bp / 100, bp % 100)
}

const HIST_EARLY: [f32; 3] = [0.25, 0.75, 1.0];
const HIST_LATE: [f32; 3] = [1.0, 0.48, 0.16];

/// Early/late histogram in `area`: one bar per 10 ms bin, early (cyan) on
/// the left, late (orange) on the right, the centre bin white, a tick at zero
/// and `E` / `L` beside the ends. Bars scale to the fullest bin; empty bins
/// leave a faint stub so the axis reads.
/// The song as a strip of sections, wide as they are long, coloured by
/// accuracy; the weakest is underlined, the ones not reached are dark.
fn results_sections<A: Copy + PartialEq>(l: &mut Layout<A>, secs: &[practice::PracticeSection], r: &RunResult, area: Rect) {
    let bars: u32 = secs.iter().map(|s| s.bars).sum();
    if bars == 0 || secs.len() != r.sections.len() {
        return;
    }
    let weak = r.weakest_section();
    for (i, (s, a)) in secs.iter().zip(&r.sections).enumerate() {
        let w = 2.0 * area.hw * s.bars as f32 / bars as f32;
        let x = area.x - area.hw + 2.0 * area.hw * (s.start_bar as f32 + s.bars as f32 / 2.0) / bars as f32;
        let (c, alpha) = match a.acc_bp {
            _ if a.judged == 0 => ([0.18, 0.18, 0.22], 1.0),
            9_500.. => (ui::GOLD, 0.9),
            8_000.. => (ui::ACCENT, 0.8),
            _ => (ui::WARN, 0.9),
        };
        l.fill(Rect::new(x, area.y, w - 0.008, 2.0 * area.hh), c, alpha);
        if weak == Some(i) {
            l.fill(Rect::new(x, area.y - area.hh - 0.007, w - 0.008, 0.005), ui::TEXT, 1.0);
        }
    }
}

/// One hand's shots as lit cells over a dim disc the size of the targets'
/// hit volume; the white dot is their mean.
fn results_aim<A: Copy + PartialEq>(l: &mut Layout<A>, aim: &HandAim, colour: [f32; 3], area: Rect) {
    let Some(mean) = aim.mean().filter(|_| aim.shots >= aim::MIN_SHOTS) else { return };
    let max = f32::from(aim.cells.iter().flatten().copied().max().unwrap_or(1));
    let pitch = 2.0 * area.hw / aim::CELLS as f32;
    let at = |off: [f32; 2]| (area.x + off[0] / aim::REACH * area.hw, area.y + off[1] / aim::REACH * area.hh);
    for (row, cells) in aim.cells.iter().enumerate() {
        for (col, &n) in cells.iter().enumerate() {
            let off = [aim::cell_centre(col), aim::cell_centre(row)];
            let disc = off[0].hypot(off[1]) <= 1.1;
            let (c, lit) = match n {
                0 if disc => ([0.16, 0.17, 0.22], 1.0),
                0 => continue,
                // Square root: single shots stay visible beside a full cell.
                _ => {
                    let k = 0.3 + 0.7 * (f32::from(n) / max).sqrt();
                    (colour.map(|v| v * k), k)
                }
            };
            let (x, y) = at(off);
            l.fill(Rect::new(x, y, pitch * 0.86, pitch * 0.86), c, lit);
        }
    }
    let (x, y) = at(mean);
    l.fill(Rect::new(x, y, 0.012, 0.012), [1.0, 1.0, 1.0], 1.0);
}

fn results_histogram<A: Copy + PartialEq>(l: &mut Layout<A>, hist: &[u16; progress::HIST_BINS], area: Rect) {
    let max = hist.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return;
    }
    let n = hist.len();
    let mid = n / 2;
    let pitch = 2.0 * area.hw / n as f32;
    let base = area.y - area.hh;
    for (i, &c) in hist.iter().enumerate() {
        let x = area.x - area.hw + pitch * (i as f32 + 0.5);
        let h = (2.0 * area.hh * f32::from(c) / f32::from(max)).max(0.004);
        let colour = match i.cmp(&mid) {
            std::cmp::Ordering::Less => HIST_EARLY,
            std::cmp::Ordering::Equal => ui::TEXT,
            std::cmp::Ordering::Greater => HIST_LATE,
        };
        let lit = if c == 0 { 0.25 } else { 1.0 };
        l.fill(Rect::new(x, base + h * 0.5, pitch * 0.72, h), [colour[0] * lit, colour[1] * lit, colour[2] * lit], lit);
    }
    l.fill(Rect::new(area.x, base - 0.009, 0.005, 0.014), ui::TEXT, 1.0);
    l.fill(Rect::new(area.x, base - 0.002, 2.0 * area.hw, 0.002), ui::DIM, 0.4);
    // Letters beside the axis ends, sitting on the baseline.
    let label_y = base + 7.0 * ui::SMALL_PX;
    l.label("E", area.x - area.hw - 0.01, label_y, ui::SMALL_PX, Align::Right, ui::DIM);
    l.label("L", area.x + area.hw + 0.01, label_y, ui::SMALL_PX, Align::Left, ui::DIM);
}

/// The results grade at `scale` times its resting size.
fn grade_label(grade: Grade, scale: f32) -> Label {
    let colour = match grade {
        Grade::F => ui::WARN,
        Grade::S | Grade::SPlus => ui::GOLD,
        _ => ui::ACCENT,
    };
    let px = 0.032 * scale;
    Label { text: grade.label().into(), x: GRADE_X, y: 0.20 + px * 3.5, px, align: Align::Centre, colour, scale: 1.0 }
}

/// Icon pixel size in a SETTINGS row.
const ROW_ICON_PX: f32 = 0.0075;

/// The value of setting `k` as a thin strip under its text: colours for the
/// colour sets, one cell per choice, or a level filled from its neutral
/// point (zero, or 100% for speed and brightness).
fn value_strip(l: &mut Layout<Act>, s: &Settings, k: Key, x: f32, y: f32) {
    const W: f32 = 0.34;
    const H: f32 = 0.010;
    const OFF: [f32; 3] = [0.14, 0.17, 0.24];
    let v = s.get(k);
    let (lo, hi, step, _) = k.range();
    let mut cells = |n: usize, colour: &dyn Fn(usize) -> [f32; 3]| {
        let w = W / n as f32;
        for i in 0..n {
            l.fill(Rect::new(x - W * 0.5 + w * (i as f32 + 0.5), y, w - 0.010, H), colour(i), 1.0);
        }
    };
    let (_, left, right) = HAND_COLOURS[s.get(Key::HandColours) as usize];
    let hands = |i: usize| if i == 0 { left } else { right };
    match k {
        Key::HandColours => cells(2, &hands),
        // Choice 0 takes each hand's own colour.
        Key::TracerColour if v == 0 => cells(2, &hands),
        Key::TracerColour => cells(1, &|_| TRACER_COLOURS[v as usize].1),
        Key::DominantHand | Key::FireButton | Key::RefreshRate | Key::Arena | Key::Shell | Key::Obstacles => {
            let chosen = ((v - lo) / step) as usize;
            cells(((hi - lo) / step) as usize + 1, &|i| if i == chosen { ui::GOLD } else { OFF });
        }
        _ => {
            let at = |v: i32| W * ((v - lo) as f32 / (hi - lo) as f32 - 0.5);
            let neutral = if matches!(k, Key::ApproachSpeed | Key::Brightness) { 100 } else { 0 };
            let (a, b) = (at(v.min(neutral)), at(v.max(neutral)));
            l.fill(Rect::new(x, y, W, H * 0.5), OFF, 1.0);
            if lo < neutral {
                // A tick marks the neutral point of a two-sided range.
                l.fill(Rect::new(x + at(neutral), y, 0.004, H), ui::DIM, 1.0);
            }
            if b > a {
                l.fill(Rect::new(x + (a + b) * 0.5, y, b - a, H), ui::GOLD, 1.0);
            }
        }
    }
}

/// PULL: the whole pull as a strip, a mark at every choice (the chosen one
/// gold) and how far each hand's button is pulled now, left over right.
fn pull_strip(l: &mut Layout<Act>, s: &Settings, pull: [f32; 2], x: f32, y: f32) {
    const W: f32 = 0.34;
    const H: f32 = 0.012;
    let (_, left, right) = HAND_COLOURS[s.get(Key::HandColours) as usize];
    l.fill(Rect::new(x, y, W, H), [0.14, 0.17, 0.24], 1.0);
    for (depth, colour, dy) in [(pull[0], left, 0.25 * H), (pull[1], right, -0.25 * H)] {
        if depth > 0.0 {
            l.fill(Rect::new(x - W * 0.5 * (1.0 - depth), y + dy, W * depth, 0.4 * H), colour, 1.0);
        }
    }
    for (i, &percent) in FIRE_POINTS.iter().enumerate().skip(1) {
        let chosen = i as i32 == s.get(Key::FirePoint);
        let (w, h, colour) = if chosen { (0.008, 1.6 * H, ui::GOLD) } else { (0.004, H, ui::DIM) };
        l.fill(Rect::new(x + W * (percent as f32 / 100.0 - 0.5), y, w, h), colour, 1.0);
    }
}

impl FrontEnd {
    pub fn new(profile: Profile, songs: Vec<SongInfo>) -> FrontEnd {
        assert!(!songs.is_empty(), "front end needs at least one song");
        // Start on the first non-tutorial song the player can play.
        let song = songs.iter().position(|s| !s.tutorial && progress::song_unlocked(&profile, s)).unwrap_or(0);
        let n_songs = songs.len();
        // An output switched to but never calibrated keeps its NEW AUDIO
        // prompt across a relaunch (only when some other route is known).
        let route_prompt = profile.route.is_some_and(|r| profile.route_offsets(r).is_none()) && !profile.route_offsets.is_empty();
        let route_guess = route_prompt.then(|| (profile.settings.get(Key::InputOffset), profile.settings.get(Key::VisualOffset)));
        FrontEnd {
            profile,
            songs,
            screen: Screen::Title,
            song,
            difficulty: Difficulty::Normal,
            no_fail: false,
            record_filter: Modifier::None,
            modifier: Modifier::None,
            current_modifier: Modifier::None,
            speed_pct: 100,
            current: None,
            current_speed: 100,
            section: 0,
            current_section: None,
            start_retry: false,
            tour: 0,
            tour_run: None,
            endless: None,
            one_hand_runs: false,
            play_secs: 0.0,
            pose: PanelPose { centre: Vec3::ZERO, yaw: 0.0 },
            anchor: true,
            layout: Layout::new(1.0, 1.0),
            dirty: true,
            hover: [None; 2],
            pointer: [None; 2],
            active: None,
            focus: None,
            record_focus: None,
            stick_armed: true,
            flash: None,
            reward_aim: (None, 0.0),
            arena_look: None,
            repeat: [None; 2],
            hold: None,
            result: None,
            results_t0: 0.0,
            grade_land: None,
            music_beat: None,
            offset_applied: false,
            settings_dirty: false,
            visible_keys: Key::ALL.to_vec(),
            pull: [0.0; 2],
            settings_page: 0,
            calibration_enabled: false,
            cal: None,
            replay_ready: false,
            saved_replays: Vec::new(),
            player: 0,
            slots: Vec::new(),
            host_route: None,
            chart_stats: vec![None; n_songs],
            replay_return: Screen::Results,
            cal_return: Screen::Title,
            route_prompt,
            route_guess,
            audio_fault: AudioFault::None,
            hand_lost: None,
            rate: 48_000,
            t: 0.0,
        }
    }

    /// Host: note counts and density of `song`'s charts, indexed by
    /// `Difficulty as usize` (shown over the difficulty chips), as written
    /// and for 1 HAND.
    pub fn set_chart_stats(&mut self, song: usize, full: [ChartStats; 4], one_hand: [ChartStats; 4]) {
        let stats = [full, one_hand];
        if let Some(s) = self.chart_stats.get_mut(song) {
            if *s != Some(stats) {
                *s = Some(stats);
                self.dirty |= song == self.song && self.screen == Screen::SongSelect;
            }
        }
    }

    /// The numbers for the chosen modifier's charts.
    pub fn chart_stats(&self, song: usize) -> Option<&[ChartStats; 4]> {
        self.chart_stats.get(song).and_then(Option::as_ref).map(|s| &s[usize::from(self.modifier == Modifier::OneHand)])
    }

    /// Restrict the settings screen to the keys the host applies.
    pub fn set_visible_settings(&mut self, keys: &[Key]) {
        self.visible_keys = keys.to_vec();
        self.settings_page = self.settings_page.min(self.settings_pages() - 1);
        self.dirty = true;
    }

    /// Settings tabs shown, in order: the groups holding a visible key.
    pub fn settings_groups(&self) -> impl Iterator<Item = SettingsGroup> + '_ {
        SettingsGroup::ALL.into_iter().filter(|&g| self.visible_keys.iter().any(|&k| SettingsGroup::of(k) == g))
    }

    /// Number of settings pages (tabs; at least one).
    pub fn settings_pages(&self) -> usize {
        self.settings_groups().count().max(1)
    }

    /// Settings page (tab) holding `k`'s row, if the host shows it.
    pub fn settings_page_of(&self, k: Key) -> Option<usize> {
        if !self.visible_keys.contains(&k) {
            return None;
        }
        self.settings_groups().position(|g| g == SettingsGroup::of(k))
    }

    /// The page with the PULL row is open: the host should call
    /// [`FrontEnd::set_pull`] every frame.
    pub fn wants_pull(&self) -> bool {
        self.screen == Screen::Settings && self.settings_page_of(Key::FirePoint) == Some(self.settings_page)
    }

    /// How far each hand's fire button is pulled, 0..=1, for the PULL row.
    pub fn set_pull(&mut self, pull: [f32; 2]) {
        // In steps of 2%: a resting button does not rebuild the page.
        let pull = pull.map(|p| (p.clamp(0.0, 1.0) * 50.0).round() / 50.0);
        if pull != self.pull {
            self.pull = pull;
            self.dirty = true;
        }
    }

    /// Rows on settings page `page`, in the host's order.
    fn settings_rows(&self, page: usize) -> impl Iterator<Item = Key> + '_ {
        let g = self.settings_groups().nth(page);
        self.visible_keys.iter().copied().filter(move |&k| Some(SettingsGroup::of(k)) == g).take(SETTINGS_ROWS)
    }

    /// Shows the CALIBRATE entry; the host must then handle
    /// `Command::Calibration` and call `calibration_frame` / `calibration_tap`.
    pub fn set_calibration_enabled(&mut self, on: bool, audio_rate: u32) {
        self.calibration_enabled = on;
        self.rate = audio_rate;
        self.dirty = true;
    }

    /// Host: whether a replay of the run on the results screen can be
    /// watched (shows REPLAY). Call after `song_finished`.
    pub fn set_replay_available(&mut self, on: bool) {
        self.replay_ready = on;
        self.dirty = true;
    }

    /// Host: a best-run replay file exists (at start-up and after each save).
    pub fn set_saved_replay(&mut self, name: &str) {
        if !self.saved_replays.iter().any(|n| n == name) {
            self.saved_replays.push(name.to_string());
            self.dirty = true;
        }
    }

    /// Host: modifier of the run being started or played.
    pub fn run_modifier(&self) -> Modifier {
        self.current_modifier
    }

    /// Host: modifier chosen on song select (AUTO shows it).
    pub fn chosen_modifier(&self) -> Modifier {
        self.modifier
    }

    fn best_replay_saved(&self) -> bool {
        let s = &self.songs[self.song];
        progress::song_unlocked(&self.profile, s)
            && self.saved_replays.contains(&self.replay_file(s.id, self.difficulty))
    }

    /// Autoplay is offered for a chart the player could start (not the
    /// tutorial, which plays its own staged chart).
    fn can_autoplay(&self) -> bool {
        let s = &self.songs[self.song];
        !s.tutorial && progress::song_unlocked(&self.profile, s) && progress::difficulty_unlocked(&self.profile, s, self.difficulty)
    }

    /// Host: menu button or focus loss during a replay; back to the results.
    /// The host moved its play space (recentre): place the panel in front
    /// of the head again on the next update.
    pub fn reanchor(&mut self) {
        self.anchor = true;
    }

    pub fn stop_replay(&mut self, cmds: &mut Vec<Command>) {
        self.activate_quiet(Act::StopReplay, cmds);
    }

    /// Host: the replay reached its end (or could not start); back to the
    /// screen it was started from.
    pub fn replay_finished(&mut self, cmds: &mut Vec<Command>) {
        if self.screen == Screen::Replay {
            self.go(self.replay_return, cmds);
        }
    }

    /// Host: the audio output in use (after every stream open). Offsets are
    /// kept per route: leaving a route stores its live offsets, entering a
    /// known route restores its own, and entering an unknown one keeps the
    /// current values and flags CALIBRATE. The first route ever reported
    /// adopts the existing offsets. `None` (unknown) changes nothing.
    pub fn set_audio_route(&mut self, route: Option<AudioRoute>, cmds: &mut Vec<Command>) {
        let Some(new) = route else { return };
        self.host_route = route;
        if self.profile.route == Some(new) {
            return;
        }
        let first = self.profile.route.is_none();
        // A review (including CHECK) measures the old output. Leave as on
        // Back before restoring offsets, keeping only already accepted edits.
        if !first && self.screen == Screen::Calibrate && self.cal.as_ref().is_some_and(|c| !matches!(c.step, Step::Done)) {
            self.leave_calibration(cmds);
            self.settings_dirty = false; // saved below with the new route
        }
        let live = (self.profile.settings.get(Key::InputOffset), self.profile.settings.get(Key::VisualOffset));
        if !(self.route_prompt && self.route_guess == Some(live)) {
            self.profile.store_route_offsets();
        }
        self.profile.route = Some(new);
        self.route_guess = None;
        match self.profile.route_offsets(new) {
            Some((i, v)) => {
                self.route_prompt = false;
                self.profile.settings.set(Key::InputOffset, i);
                self.profile.settings.set(Key::VisualOffset, v);
                cmds.push(Command::SettingChanged(Key::InputOffset));
                cmds.push(Command::SettingChanged(Key::VisualOffset));
            }
            None => {
                self.route_prompt = !first;
                self.route_guess = self.route_prompt.then_some(live);
            }
        }
        cmds.push(Command::SaveProfile);
        self.dirty = true;
    }

    /// Host: the audio clock's state (see `AudioFault`). `Retrying` is set
    /// by the front end only; the host reports `None`, `Lost` or `Off`.
    pub fn set_audio_fault(&mut self, f: AudioFault) {
        if self.audio_fault != f {
            self.audio_fault = f;
            self.dirty = true;
        }
    }

    /// Host: the run paused because this controller dropped out (None: it is
    /// back, or the run goes on without it).
    pub fn set_hand_lost(&mut self, h: Option<Hand>) {
        if self.hand_lost != h {
            self.hand_lost = h;
            self.dirty = true;
        }
    }

    pub fn hand_lost(&self) -> Option<Hand> {
        self.hand_lost
    }

    pub fn audio_fault(&self) -> AudioFault {
        self.audio_fault
    }

    /// The current audio output has no calibrated offsets yet.
    pub fn route_prompt(&self) -> bool {
        self.route_prompt && self.calibration_enabled
    }

    /// True while the host runs calibration step 3 (draw gameplay, judge
    /// shots with the current offsets, no menu panel).
    pub fn verifying(&self) -> bool {
        self.screen == Screen::Calibrate && matches!(self.cal.as_ref().map(|c| &c.step), Some(Step::Verifying))
    }

    /// Host: step 3 ended (every target judged). Stops the stream.
    pub fn verify_finished(&mut self, result: VerifyResult, cmds: &mut Vec<Command>) {
        if !self.verifying() {
            return;
        }
        if let Some(c) = &mut self.cal {
            c.step = Step::VerifyReview { result, shifted: false };
        }
        cmds.push(Command::Calibration(CalCommand::Stop));
        self.dirty = true;
    }

    /// True while trigger edges should go to `calibration_tap`.
    pub fn calibration_running(&self) -> bool {
        self.screen == Screen::Calibrate && matches!(self.cal.as_ref().map(|c| &c.step), Some(Step::Running(_)))
    }

    /// Song frames of the clicks or flashes of the running step (tools).
    pub fn calibration_stimuli(&self) -> Vec<i64> {
        match self.cal.as_ref().map(|c| &c.step) {
            Some(Step::Running(s)) if self.screen == Screen::Calibrate => s.stimuli().collect(),
            _ => Vec::new(),
        }
    }

    /// Host, every frame on the calibration screen: song frame at the audio
    /// clock and at the predicted display time (None without a clock).
    pub fn calibration_frame(&mut self, now: Option<i64>, display: Option<i64>, cmds: &mut Vec<Command>) {
        if self.screen != Screen::Calibrate {
            return;
        }
        if let Some(c) = &mut self.cal {
            if c.frame(now, display) {
                cmds.push(Command::Calibration(CalCommand::Stop));
                self.dirty = true;
            }
        }
    }

    /// Host: a trigger edge at song frame `frame` during a running step.
    /// Returns true if it counted as a tap.
    pub fn calibration_tap(&mut self, frame: i64) -> bool {
        let t = self.t;
        self.calibration_running() && self.cal.as_mut().is_some_and(|c| c.tap(frame, t))
    }

    /// The last song start was RESTART (pause) or RETRY (results) rather
    /// than a fresh start; AUTO RECENTRE only re-faces fresh starts.
    pub fn start_is_retry(&self) -> bool {
        self.start_retry
    }

    pub fn screen(&self) -> Screen {
        self.screen
    }
    pub fn selected_song(&self) -> usize {
        self.song
    }
    pub fn layout(&self) -> &Layout<Act> {
        &self.layout
    }
    pub fn pose(&self) -> PanelPose {
        self.pose
    }
    /// Laser per hand: (start, end, over a button). Empty while playing.
    pub fn pointers(&self) -> [Option<(Vec3, Vec3, bool)>; 2] {
        self.pointer
    }
    pub fn result(&self) -> Option<&(RunResult, Progress)> {
        self.result.as_ref()
    }

    fn go(&mut self, s: Screen, cmds: &mut Vec<Command>) {
        let was = self.screen;
        let streaming = self.calibration_running() || self.verifying();
        self.screen = s;
        self.anchor = true;
        self.dirty = true;
        self.hover = [None; 2];
        self.focus = None;
        self.record_focus = None;
        self.reward_aim = (None, self.t);
        self.arena_look = None;
        self.repeat = [None; 2];
        self.hold = None;
        if was == Screen::Calibrate && s != Screen::Calibrate && streaming {
            cmds.push(Command::Calibration(CalCommand::Stop));
        }
        match s {
            Screen::SongSelect | Screen::Tour => cmds.push(Command::Preview(self.preview())),
            Screen::Playing | Screen::Paused => {}
            // Outro bed: the song's low-passed preview loop under the results
            // (GAME_DESIGN §7 Results), also back from watching the replay.
            Screen::Results => cmds.push(Command::Preview(self.result.as_ref().map(|(r, _)| r.song))),
            _ if matches!(was, Screen::SongSelect | Screen::Tour | Screen::Results) => cmds.push(Command::Preview(None)),
            _ => {}
        }
    }

    /// Time without input samples cannot count towards deleting a slot
    /// or repeating a settings change. Resume requires a fresh press.
    pub fn cancel_holds(&mut self) {
        self.hold = None;
        self.repeat = [None; 2];
    }

    /// Discard an interrupted timing sample set. Returning to the title
    /// also persists any offset already accepted in the previous step.
    pub fn interrupt_calibration(&mut self, cmds: &mut Vec<Command>) {
        if self.calibration_running() {
            self.activate_quiet(Act::Back, cmds);
        } else if self.verifying() {
            // Offsets from steps 1-2 are already live; offer step 3 again.
            if let Some(c) = &mut self.cal {
                c.step = Step::VerifyIntro;
            }
            cmds.push(Command::Calibration(CalCommand::Stop));
            self.dirty = true;
        }
    }

    /// Section chosen on song select for the selected song (None = whole song).
    pub fn selected_section(&self) -> Option<practice::PracticeSection> {
        self.section.checked_sub(1).and_then(|i| self.sections(self.song).get(i).cloned())
    }

    /// Practice sections of song `i` (none for the tutorial).
    pub fn sections(&self, i: usize) -> Vec<practice::PracticeSection> {
        practice::sections(self.songs[i].id)
    }

    pub fn preview(&self) -> Option<usize> {
        progress::song_unlocked(&self.profile, &self.songs[self.song]).then_some(self.song)
    }

    /// Host: the menu button was pressed or the session lost focus mid-song.
    pub fn pause(&mut self, cmds: &mut Vec<Command>) {
        if self.screen == Screen::Playing {
            self.go(Screen::Paused, cmds);
        }
    }

    /// Host: the song ended (cleared or failed). Records it and shows results.
    pub fn song_finished(&mut self, r: RunResult, cmds: &mut Vec<Command>) {
        let mut prog = if self.songs[r.song].tutorial {
            // The tutorial's result is its final lesson over the practice
            // track: show it, but it sets no record, stars or unlocks
            // (GAME_DESIGN §7). Reaching the end completes the tutorial,
            // also when lessons were skipped after three tries.
            self.profile.tutorial_done = true;
            Progress::default()
        } else if r.speed_pct != 100 {
            // Practice tempo: a different (easier) run of the chart.
            Progress::default()
        } else {
            let id = self.songs[r.song].id;
            let before = self.crown(id, r.difficulty);
            let mut p = progress::record_result(&mut self.profile, &self.songs, &r);
            // Beaten, not equalled: two flawless runs score the same.
            let after = self.crown(id, r.difficulty);
            p.crown = before.zip(after).is_some_and(|(b, a)| b.0 != self.player && a.0 == self.player && a.1 > b.1);
            p
        };
        if !self.songs[r.song].tutorial {
            let hits = r.counts[..3].iter().map(|&n| u64::from(n)).sum();
            // The longest combo, like records, is for plain full-tempo runs.
            let combo = if r.flagged() || r.speed_pct != 100 { 0 } else { r.max_combo };
            self.profile.career.add(hits, combo);
        }
        let had_tour = self.profile.tour_cleared();
        self.tour_song_finished(&r);
        if !had_tour && self.profile.tour_cleared() {
            prog.tracers_unlocked.push(TRACER_TOUR);
        }
        let had_streak = progress::tracer_unlocked(&self.profile, TRACER_STREAK);
        prog.daily = self.daily_song_finished(&r);
        if !had_streak && progress::tracer_unlocked(&self.profile, TRACER_STREAK) {
            prog.tracers_unlocked.push(TRACER_STREAK);
        }
        self.result = Some((r, prog));
        self.results_t0 = self.t;
        self.grade_land = None;
        self.offset_applied = false;
        self.replay_ready = false;
        cmds.push(Command::SaveProfile);
        self.go(Screen::Results, cmds);
    }

    /// Host, every frame before `update`: the menu music's beat position
    /// (quarter notes from the song start, 4/4, at display time) and the
    /// seconds per beat, or None while no preview or outro loop is audible.
    pub fn set_music_beat(&mut self, beat: Option<(f64, f64)>) {
        self.music_beat = beat.filter(|(b, spb)| b.is_finite() && spb.is_finite() && *spb > 0.0);
    }

    /// Results grade size factor now: None while it waits for its downbeat,
    /// then 2.2 easing to 1.0 over the slam, with a small kick on each
    /// later beat of the outro loop.
    pub fn grade_scale(&self) -> Option<f32> {
        let land = self.grade_land?;
        let k = 1.0 - (land - self.t) / GRADE_SLAM_SECS;
        if k < 0.0 {
            return None;
        }
        let k = k.min(1.0) as f32;
        let ease = 1.0 - (1.0 - k) * (1.0 - k);
        let kick = match self.music_beat {
            Some((b, _)) if self.t > land => (1.0 - b.rem_euclid(1.0) / 0.2).max(0.0) as f32 * 0.06,
            _ => 0.0,
        };
        Some(2.2 - 1.2 * ease + kick)
    }

    /// Locks the results grade's landing time to the outro loop's next
    /// downbeat once its clock is known (or lands it off the beat after
    /// `GRADE_WAIT_SECS`). Locked once, so clock jitter cannot move it.
    fn schedule_grade(&mut self) {
        if self.screen != Screen::Results || self.grade_land.is_some() || self.result.is_none() {
            return;
        }
        self.grade_land = match self.music_beat {
            // A downbeat closer than the slam still lands on it, with the
            // slam partly done: never wait more than one bar.
            Some((b, spb)) => Some(self.t + (4.0 - b.rem_euclid(4.0)) * spb),
            None if self.t - self.results_t0 >= GRADE_WAIT_SECS => Some(self.t + GRADE_SLAM_SECS),
            None => None,
        };
    }

    pub fn update(&mut self, t: f64, head: Vec3, yaw: f32, input: &MenuInput, cmds: &mut Vec<Command>) {
        let dt = t - self.t;
        self.t = t;
        self.schedule_grade();
        if self.screen == Screen::Playing {
            self.count_play_time(dt);
            self.pointer = [None; 2];
            return;
        }
        if self.verifying() {
            // Targets are in flight: no panel, no lasers; B/Y cancels.
            self.pointer = [None; 2];
            if input.back {
                self.activate(Act::Back, None, None, cmds);
            }
            return;
        }
        if self.screen == Screen::Replay {
            self.pointer = [None; 2];
            if input.trigger_down.contains(&true) || input.confirm || input.back {
                let hand = input.trigger_down.iter().position(|d| *d).map(hand_of);
                self.activate(Act::StopReplay, hand, None, cmds);
            }
            return;
        }
        let dyaw = (yaw - self.pose.yaw + core::f32::consts::PI).rem_euclid(core::f32::consts::TAU) - core::f32::consts::PI;
        if self.anchor || dyaw.abs() > FOLLOW_YAW {
            let drop = if self.screen == Screen::Paused { PAUSE_DROP } else { PANEL_DROP };
            self.pose = PanelPose::in_front(head, yaw, PANEL_DIST, drop);
            self.anchor = false;
        }
        let had_focus = self.focus.is_some();
        if self.dirty {
            // A new daily, audio prompt or replay can insert buttons before
            // the one in focus. Keep the action, never its old slot.
            let layout = self.build_layout();
            let remap = |i: usize| layout.find(self.layout.buttons[i].act);
            self.focus = self.focus.and_then(remap);
            self.hover = self.hover.map(|i| i.and_then(remap));
            self.layout = layout;
            self.dirty = false;
        }

        // Pointers and hover. Both hands hover (either trigger can select),
        // but only the pointing hand draws a laser and gets hover ticks.
        let previous_laser = self.laser_button();
        let previous_focus = self.focus;
        let pointing = self.pointing_hand(&input);
        for h in 0..2 {
            let prev = self.hover[h];
            self.hover[h] = None;
            self.pointer[h] = None;
            let Some(ray) = input.rays[h] else { continue };
            let dir = ray.dir.norm();
            match self.pose.hit(ray) {
                Some((x, y, d)) if x.abs() <= self.layout.w * 0.5 && y.abs() <= self.layout.h * 0.5 => {
                    let b = self.layout.button_at(x, y);
                    self.hover[h] = b;
                    self.pointer[h] = Some((ray.origin, ray.origin + dir * d, b.is_some()));
                    // A press on entry already gets the stronger selection cue.
                    let selecting = input.trigger_down[h] && !self.calibration_running();
                    if h == pointing && !selecting && b != prev && b.is_some_and(|i| self.layout.buttons[i].enabled) {
                        cmds.push(Command::Feedback { hand: Some(hand_of(h)), kind: Feedback::Hover, source: self.button_source(b) });
                    }
                }
                _ => self.pointer[h] = Some((ray.origin, ray.origin + dir * LASER_LEN, false)),
            }
        }
        self.pointer[1 - pointing] = None;
        self.aim_reward_preview(t);

        // Consume the stick edge even when a press wins this frame. A held
        // stick must not move focus on the screen we are about to open.
        let [sx, sy] = input.stick;
        let mag = sx.abs().max(sy.abs());
        let navigate = mag > 0.6 && self.stick_armed;
        if mag < 0.3 {
            self.stick_armed = true;
        } else if navigate {
            self.stick_armed = false;
        }

        // Resolve one press against the visible panel. Back wins, then a
        // trigger on a button (visible laser first), then A/X. Never use
        // the old panel again after an action changes screens.
        if input.back {
            let act = match self.screen {
                Screen::SongSelect
                | Screen::Settings
                | Screen::Tour
                | Screen::Records
                | Screen::Rewards
                | Screen::Players => Some(Act::Back),
                Screen::Paused => Some(Act::Resume),
                // B/Y must not throw away a tour with songs left.
                Screen::Results if self.tour_active() => None,
                Screen::Results if self.tour_run.is_some() => Some(Act::EndTour),
                Screen::Results => Some(Act::ToSongSelect),
                Screen::Calibrate => Some(Act::Back),
                Screen::Replay => Some(Act::StopReplay),
                Screen::Title | Screen::Playing => None,
            };
            if let Some(a) = act {
                self.cancel_holds();
                self.activate(a, None, None, cmds);
                return;
            }
        }
        let hands = [pointing, 1 - pointing];
        if !self.calibration_running() {
            if let Some(h) = hands
                .into_iter()
                .find(|&h| input.trigger_down[h] && self.hover[h].is_some())
            {
                self.active = Some(h);
                self.press(self.hover[h], Some(h), cmds);
                self.run_hold(input, cmds);
                return;
            }
            // A pull off the panel can still switch the laser.
            if let Some(h) = hands
                .into_iter()
                .find(|&h| input.trigger_down[h] && input.rays[h].is_some())
            {
                self.active = Some(h);
            }
        }
        if input.confirm {
            // A disappearing RETRY must not turn a confirm into RESUME.
            let target = if had_focus { self.focus } else { self.default_focus() };
            self.press(target, None, cmds);
            self.run_hold(input, cmds);
            return;
        }

        for h in 0..2 {
            if let Some((act, next)) = self.repeat[h] {
                let still = self.hover[h].map(|i| self.layout.buttons[i].act) == Some(act);
                if !input.trigger_held[h] || !still {
                    self.repeat[h] = None;
                } else if t >= next {
                    self.repeat[h] = Some((act, next + REPEAT_EVERY));
                    self.activate_quiet(act, cmds);
                }
            }
        }
        if navigate {
            let (dx, dy) = if sx.abs() > sy.abs() {
                (sx.signum(), 0.0)
            } else {
                (0.0, sy.signum())
            };
            let next = match self.focus {
                None => self.default_focus(),
                Some(f) => self.layout.neighbour(f, dx, dy).or(Some(f)),
            };
            if next != self.focus {
                self.focus = next;
                cmds.push(Command::Feedback {
                    hand: None,
                    kind: Feedback::Hover,
                    source: self.button_source(next),
                });
            }
        }
        if self.screen == Screen::Records && !self.dirty {
            self.inspect_record(previous_laser, previous_focus);
        }
        self.run_hold(input, cmds);
    }

    fn press(&mut self, target: Option<usize>, trigger: Option<usize>, cmds: &mut Vec<Command>) {
        self.cancel_holds();
        let hand = trigger.map(hand_of);
        let Some(i) = target.filter(|&i| self.layout.buttons[i].enabled) else {
            cmds.push(Command::Feedback {
                hand,
                kind: Feedback::Denied,
                source: self.button_source(target),
            });
            return;
        };
        self.focus = Some(i);
        let act = self.layout.buttons[i].act;
        if matches!(act, Act::ClearPlayer(_)) {
            self.start_hold(act, trigger, cmds);
            return;
        }
        if let (Some(h), Act::Dec(_) | Act::Inc(_)) = (trigger, act) {
            self.repeat[h] = Some((act, self.t + REPEAT_DELAY));
        }
        self.activate(act, hand, Some(i), cmds);
    }

    fn default_focus(&self) -> Option<usize> {
        // Title: A/X and the first stick push go to the offered entry
        // (CALIBRATE on first launch, then TUTORIAL), not past it to PLAY.
        // CALIBRATE first when both are offered (NEW AUDIO before the
        // tutorial is done): the tutorial judges against the offsets.
        if self.screen == Screen::Title {
            for act in [Act::Calibrate, Act::Tutorial] {
                let offered = self.layout.buttons.iter().position(|b| b.enabled && b.look == ButtonLook::Selected && b.act == act);
                if offered.is_some() {
                    return offered;
                }
            }
        }
        // Records: the chart last chosen, so the stick starts near it.
        if self.screen == Screen::Records {
            let at = self.layout.find(Act::Record(self.song, self.difficulty)).filter(|&i| self.layout.buttons[i].enabled);
            if at.is_some() {
                return at;
            }
        }
        let primary = self.layout.buttons.iter().position(|b| b.enabled && b.look == ButtonLook::Primary);
        primary.or_else(|| self.layout.buttons.iter().position(|b| b.enabled))
    }

    // Capture the emitting button before activation can replace the panel.
    // Hardware shortcuts have no button, even if a laser is over one.
    fn button_source(&self, index: Option<usize>) -> Option<Vec3> {
        let r = self.layout.buttons.get(index?)?.rect;
        Some(self.pose.to_world(Vec3 { x: r.x, y: r.y, z: 0.0 }))
    }

    fn activate(&mut self, act: Act, hand: Option<Hand>, index: Option<usize>, cmds: &mut Vec<Command>) {
        self.flash = Some((act, self.t));
        cmds.push(Command::Feedback { hand, kind: Feedback::Select, source: self.button_source(index) });
        self.activate_quiet(act, cmds);
    }

    /// Saves edits not saved yet: leaving their screen does, and so does
    /// the app going away, which may be for good.
    pub fn flush_settings(&mut self, cmds: &mut Vec<Command>) {
        if std::mem::take(&mut self.settings_dirty) {
            cmds.push(Command::SaveProfile);
        }
    }

    fn leave_calibration(&mut self, cmds: &mut Vec<Command>) {
        // Leaving CHECK keeps steps 1-2 even when they matched the inherited offsets.
        if self.cal.as_ref().is_some_and(|c| matches!(c.step, Step::VerifyIntro | Step::Verifying | Step::VerifyReview { .. })) {
            self.calibration_done();
        }
        self.go(self.cal_return, cmds); // stops any active stream
        self.cal = None;
    }

    /// The offsets now belong to the current audio route.
    fn calibration_done(&mut self) {
        self.profile.store_route_offsets();
        self.route_prompt = false;
        self.route_guess = None;
        self.settings_dirty = true;
        self.dirty = true;
    }

    fn start(&mut self, song: usize, d: Difficulty, no_fail: bool, speed_pct: u32, section: Option<u8>, cmds: &mut Vec<Command>) {
        // The tutorial always runs at full tempo (its lessons are timed).
        let tut = self.songs[song].tutorial;
        let speed_pct = if tut { 100 } else { speed_pct };
        let section = section.filter(|&i| !tut && usize::from(i) < self.sections(song).len());
        self.current = Some((song, d, no_fail));
        self.current_speed = speed_pct;
        self.current_section = section;
        self.start_retry = false;
        // Song select's START and the retries set it after this.
        self.current_modifier = Modifier::None;
        cmds.push(Command::Preview(None));
        cmds.push(Command::StartSong { song, difficulty: d, no_fail, speed_pct, section });
        self.go(Screen::Playing, cmds);
    }

    /// The hand whose laser is drawn: the last to pull its trigger, else
    /// the dominant hand; the other hand when that one has no ray.
    fn pointing_hand(&self, input: &MenuInput) -> usize {
        let h = self.active.unwrap_or(match self.profile.settings.dominant_hand() {
            Hand::Left => 0,
            Hand::Right => 1,
        });
        if input.rays[h].is_none() && input.rays[1 - h].is_some() { 1 - h } else { h }
    }

    fn change_setting(&mut self, k: Key, dir: i32, cmds: &mut Vec<Command>) {
        if k == Key::DominantHand {
            // Show the change at once: the laser moves to the new hand.
            self.active = None;
        }
        let before = self.profile.settings.get(k);
        let unlocked = |p: &Profile, v: i32| match k {
            Key::TracerColour => progress::tracer_unlocked(p, v as usize),
            Key::Arena => progress::arena_unlocked(p, v as usize),
            Key::Shell => progress::shell_unlocked(p, v as usize),
            _ => true,
        };
        if matches!(k, Key::TracerColour | Key::Arena | Key::Shell) {
            // Skip choices not yet earned; the toggle-style press (dir 0) steps forward.
            let dir = if dir == 0 { 1 } else { dir };
            let mut v = before;
            loop {
                let (lo, hi, _, _) = k.range();
                v += dir.signum();
                if v < lo || v > hi {
                    v = before;
                    break;
                }
                if unlocked(&self.profile, v) {
                    break;
                }
            }
            self.profile.settings.set(k, v);
        } else if dir == 0 {
            self.profile.settings.step(k, 1);
        } else {
            self.profile.settings.step(k, dir);
        }
        if self.profile.settings.get(k) != before {
            self.settings_dirty = true;
            self.dirty = true;
            cmds.push(Command::SettingChanged(k));
        }
    }

    fn activate_quiet(&mut self, act: Act, cmds: &mut Vec<Command>) {
        match act {
            Act::Play => self.go(Screen::SongSelect, cmds),
            Act::Tutorial => {
                self.tour_run = None;
                if let Some(i) = self.songs.iter().position(|s| s.tutorial) {
                    self.start(i, Difficulty::Easy, true, 100, None, cmds);
                }
            }
            Act::Settings => {
                self.settings_dirty = false;
                self.settings_page = 0;
                self.go(Screen::Settings, cmds)
            }
            Act::Page(n) => {
                if usize::from(n) < self.settings_pages() && usize::from(n) != self.settings_page {
                    self.settings_page = usize::from(n);
                    self.dirty = true;
                    self.hover = [None; 2];
                    self.repeat = [None; 2];
                }
            }
            Act::PrevSong | Act::NextSong => {
                let n = self.songs.len();
                self.song = if act == Act::NextSong { (self.song + 1) % n } else { (self.song + n - 1) % n };
                // Sections differ per song: back to the whole song.
                self.section = 0;
                let s = &self.songs[self.song];
                if !s.tutorial && !progress::difficulty_unlocked(&self.profile, s, self.difficulty) {
                    self.difficulty = Difficulty::Hard;
                }
                self.dirty = true;
                cmds.push(Command::Preview(self.preview()));
            }
            Act::Diff(d) => {
                self.difficulty = d;
                self.dirty = true;
            }
            Act::NoFail => {
                self.no_fail = !self.no_fail;
                if self.no_fail && self.modifier == Modifier::OneLife {
                    self.modifier = Modifier::None;
                }
                self.dirty = true;
            }
            Act::Mods => {
                self.modifier = self.modifier.next();
                if self.modifier == Modifier::OneLife {
                    self.no_fail = false;
                }
                self.dirty = true;
            }
            Act::Tempo => {
                let i = PRACTICE_SPEEDS.iter().position(|&p| p == self.speed_pct).unwrap_or(0);
                self.speed_pct = PRACTICE_SPEEDS[(i + 1) % PRACTICE_SPEEDS.len()];
                self.dirty = true;
            }
            Act::Section => {
                let n = self.sections(self.song).len();
                self.section = if n == 0 { 0 } else { (self.section + 1) % (n + 1) };
                self.dirty = true;
                // The preview follows: the chosen section, or the drop again.
                cmds.push(Command::Preview(self.preview()));
            }
            Act::Start => {
                let s = &self.songs[self.song];
                if progress::song_unlocked(&self.profile, s) && (s.tutorial || progress::difficulty_unlocked(&self.profile, s, self.difficulty)) {
                    self.tour_run = None;
                    let section = self.section.checked_sub(1).map(|i| i as u8);
                    self.start(self.song, self.difficulty, self.no_fail, self.speed_pct, section, cmds);
                    // Section practice is No-Fail: 1 LIFE would only be a label.
                    let idle = self.songs[self.song].tutorial || (section.is_some() && self.modifier == Modifier::OneLife);
                    self.current_modifier = if idle { Modifier::None } else { self.modifier };
                }
            }
            Act::Back => {
                if self.screen == Screen::Calibrate {
                    self.leave_calibration(cmds);
                    self.flush_settings(cmds);
                    return;
                }
                if matches!(self.screen, Screen::Settings | Screen::Rewards) {
                    self.flush_settings(cmds);
                }
                self.go(Screen::Title, cmds);
            }
            Act::Resume => {
                cmds.push(Command::Resume);
                self.go(Screen::Playing, cmds);
            }
            // A tour or an endless run gives one try.
            Act::Restart | Act::Retry | Act::RestartAt(_) | Act::FullSong if self.one_try() => {}
            Act::Restart | Act::Retry | Act::RestartAt(_) | Act::FullSong => {
                if let Some((s, d, nf)) = self.current {
                    let modifier = self.current_modifier;
                    let speed = match act {
                        Act::FullSong => 100,
                        Act::RestartAt(p) if PRACTICE_SPEEDS.contains(&p) => p,
                        _ => self.current_speed,
                    };
                    let section = if act == Act::FullSong { None } else { self.current_section };
                    self.start(s, d, nf, speed, section, cmds);
                    self.current_modifier = modifier;
                    self.start_retry = true;
                }
            }
            Act::Weakest => {
                let weak = self.result.as_ref().and_then(|(r, _)| Some((r.song, r.difficulty, r.speed_pct, r.modifier, r.weakest_section()?)));
                if let Some((song, d, speed, modifier, i)) = weak.filter(|_| self.tour_run.is_none()) {
                    self.start(song, d, false, speed, Some(i as u8), cmds);
                    // Section practice cannot fail (see START).
                    self.current_modifier = if modifier == Modifier::OneLife { Modifier::None } else { modifier };
                    self.start_retry = true;
                }
            }
            Act::NextStep => self.take_next_step(cmds),
            Act::QuitSong => {
                cmds.push(Command::QuitSong);
                let to = if self.one_try() { Screen::Tour } else { Screen::SongSelect };
                self.end_tour();
                self.go(to, cmds);
            }
            Act::ToSongSelect => self.go(Screen::SongSelect, cmds),
            Act::ApplyOffset => {
                if let Some(hint) = self.result.as_ref().and_then(|(r, _)| r.offset_hint()) {
                    let v = self.profile.settings.get(Key::InputOffset) + hint;
                    self.profile.settings.set(Key::InputOffset, v);
                    self.offset_applied = true;
                    self.dirty = true;
                    cmds.push(Command::SettingChanged(Key::InputOffset));
                    cmds.push(Command::SaveProfile);
                }
            }
            Act::RetryAudio => {
                if self.audio_fault == AudioFault::Off {
                    self.set_audio_fault(AudioFault::Retrying);
                    cmds.push(Command::RetryAudio);
                }
            }
            Act::Calibrate => {
                // From pause (new audio mid-song): end the run, calibrate,
                // then go back to song select with the same song.
                self.cal_return = match self.screen {
                    Screen::Paused => {
                        cmds.push(Command::QuitSong);
                        let to = if self.one_try() { Screen::Tour } else { Screen::SongSelect };
                        self.end_tour();
                        to
                    }
                    // From SETTINGS > AUDIO: keep the edits made so far, come
                    // back to the same tab.
                    Screen::Settings => {
                        self.flush_settings(cmds);
                        Screen::Settings
                    }
                    _ => Screen::Title,
                };
                self.cal = Some(Calibration::new(self.rate));
                self.settings_dirty = false;
                cmds.push(Command::Preview(None));
                self.go(Screen::Calibrate, cmds);
            }
            Act::CalStart | Act::CalRetry => {
                if let Some(c) = &mut self.cal {
                    let cmd = match &c.step {
                        Step::VerifyIntro | Step::VerifyReview { .. } => c.start_verify(),
                        Step::Intro(s) | Step::Review(s, _) => c.start(*s),
                        _ => c.start(Stimulus::Click),
                    };
                    cmds.push(Command::Calibration(cmd));
                    self.dirty = true;
                }
            }
            Act::CalShift => {
                let Some(Calibration { step: Step::VerifyReview { result, shifted }, .. }) = &mut self.cal else { return };
                if let (Some(d), false) = (result.shift_ms(), *shifted) {
                    *shifted = true;
                    let v = self.profile.settings.get(Key::InputOffset) + d;
                    self.profile.settings.set(Key::InputOffset, v);
                    cmds.push(Command::SettingChanged(Key::InputOffset));
                    self.settings_dirty = true;
                    self.dirty = true;
                }
            }
            Act::CalNudge(dir) => {
                if matches!(self.cal.as_ref().map(|c| &c.step), Some(Step::VerifyReview { .. })) {
                    let v = pulsefire_core::calibration::nudge(self.profile.settings.get(Key::InputOffset) as f32, dir.signum());
                    self.profile.settings.set(Key::InputOffset, v.round() as i32);
                    cmds.push(Command::SettingChanged(Key::InputOffset));
                    self.settings_dirty = true;
                    self.dirty = true;
                }
            }
            Act::CalAccept => {
                let Some(c) = &mut self.cal else { return };
                if matches!(c.step, Step::VerifyReview { .. }) {
                    c.step = Step::Done;
                    self.calibration_done();
                    return;
                }
                let Step::Review(stim, Ok(r)) = &c.step else { return };
                let (median, stim) = (r.median_ms, *stim);
                match stim {
                    Stimulus::Click => {
                        let was = self.profile.settings.get(Key::InputOffset);
                        let input = self.profile.settings.set(Key::InputOffset, median.round() as i32);
                        // A new output changes only how late the sound is: until
                        // the flash step measures it, the picture moves as much.
                        if self.route_prompt && self.profile.calibrated {
                            let v = self.profile.settings.get(Key::VisualOffset) + was - input;
                            self.profile.settings.set(Key::VisualOffset, v);
                            cmds.push(Command::SettingChanged(Key::VisualOffset));
                        }
                        c.step = Step::Intro(Stimulus::Flash);
                        cmds.push(Command::SettingChanged(Key::InputOffset));
                    }
                    Stimulus::Flash => {
                        let input = self.profile.settings.get(Key::InputOffset) as f32;
                        let v = pulsefire_core::calibration::visual_offset_ms(median, input);
                        self.profile.settings.set(Key::VisualOffset, v.round() as i32);
                        self.profile.calibrated = true;
                        c.step = Step::VerifyIntro;
                        cmds.push(Command::SettingChanged(Key::VisualOffset));
                    }
                }
                self.settings_dirty = true;
                self.dirty = true;
            }
            Act::CalSkip => {
                if let Some(c) = &mut self.cal {
                    // Skipping the visual step still offers the check; skipping the check ends.
                    let verify = matches!(c.step, Step::Intro(Stimulus::Flash) | Step::Review(Stimulus::Flash, _));
                    c.step = if verify { Step::VerifyIntro } else { Step::Done };
                    self.profile.calibrated = true;
                    if !verify {
                        self.calibration_done();
                    }
                    self.settings_dirty = true;
                    self.dirty = true;
                }
            }
            Act::CalDone => self.activate_quiet(Act::Back, cmds),
            Act::WatchReplay => {
                if self.replay_ready && self.screen == Screen::Results {
                    cmds.push(Command::WatchReplay);
                    self.replay_return = Screen::Results;
                    self.go(Screen::Replay, cmds);
                }
            }
            Act::WatchBest => {
                if self.screen == Screen::SongSelect && self.best_replay_saved() {
                    cmds.push(Command::WatchBest { song: self.song, difficulty: self.difficulty });
                    self.replay_return = Screen::SongSelect;
                    self.go(Screen::Replay, cmds);
                }
            }
            Act::Autoplay => {
                if self.screen == Screen::SongSelect && self.can_autoplay() {
                    cmds.push(Command::Autoplay { song: self.song, difficulty: self.difficulty });
                    self.replay_return = Screen::SongSelect;
                    self.go(Screen::Replay, cmds);
                }
            }
            Act::StopReplay => {
                if self.screen == Screen::Replay {
                    cmds.push(Command::StopReplay);
                    self.go(self.replay_return, cmds);
                }
            }
            Act::Tour => {
                self.tour_run = None;
                self.endless = None;
                self.select_tour(self.tour);
                self.go(Screen::Tour, cmds);
            }
            Act::Records => {
                self.record_filter = Modifier::None;
                self.go(Screen::Records, cmds);
            }
            Act::RecordFilter => {
                self.record_filter = self.record_filter.next();
                self.dirty = true;
            }
            Act::Rewards => {
                self.settings_dirty = false;
                self.go(Screen::Rewards, cmds)
            }
            Act::Equip(k, i) => self.equip(k, i, cmds),
            Act::Record(song, d) => self.open_record(song, d, cmds),
            Act::Daily => self.open_daily(cmds),
            Act::PrevTour => self.step_tour(tour::tours(&self.songs).len(), cmds),
            Act::NextTour => self.step_tour(1, cmds),
            Act::OneHandRuns => {
                self.one_hand_runs ^= true;
                self.dirty = true;
            }
            Act::StartTour if self.endless_page() => self.start_endless(cmds),
            Act::StartTour => self.start_tour(cmds),
            Act::NextTourSong => self.next_tour_song(cmds),
            Act::EndTour => {
                self.end_tour();
                self.go(Screen::Tour, cmds);
            }
            Act::Players => self.go(Screen::Players, cmds),
            Act::Player(n) if usize::from(n) == self.player => self.go(Screen::Title, cmds),
            Act::Player(n) => cmds.push(Command::SwitchPlayer(n.into())),
            Act::ClearPlayer(n) => cmds.push(Command::ClearPlayer(n.into())),
            Act::Dec(k) => self.change_setting(k, -1, cmds),
            Act::Inc(k) => self.change_setting(k, 1, cmds),
            Act::Toggle(k) => self.change_setting(k, 0, cmds),
        }
    }

    // ---- Layouts -------------------------------------------------------

    fn build_layout(&self) -> Layout<Act> {
        match self.screen {
            Screen::Title => self.title_layout(),
            Screen::SongSelect => self.select_layout(),
            Screen::Tour if self.endless_page() => self.endless_layout(),
            Screen::Tour => self.tour_layout(),
            Screen::Records => self.records_layout(),
            Screen::Rewards => self.rewards_layout(),
            Screen::Players => self.players_layout(),
            Screen::Settings => self.settings_layout(),
            Screen::Paused => self.pause_layout(),
            Screen::Results => self.results_layout(),
            Screen::Calibrate => self.calibrate_layout(),
            Screen::Playing | Screen::Replay => Layout::new(0.0, 0.0),
        }
    }

    fn title_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.4, 0.95);
        l.label("PULSEFIRE", 0.0, 0.40, ui::TITLE_PX, Align::Centre, ui::ACCENT);
        let has_tut = self.songs.iter().any(|s| s.tutorial);
        let tut = if self.profile.tutorial_done { "TUTORIAL \u{2713}" } else { "TUTORIAL" };
        // Offered once (GAME_DESIGN §7): highlighted until done, after calibration.
        let offer = |first: bool| if first && !self.profile.tutorial_done { ButtonLook::Selected } else { ButtonLook::Normal };
        // PLAY over a two-column grid; a row with one entry spans both.
        let row = |y: f32| Rect::new(0.0, y, TITLE_GRID_W, TITLE_ROW_H);
        l.icon_button(Act::Play, Rect::new(0.0, 0.11, TITLE_GRID_W, 0.12), Icon::Play, "PLAY", true, ButtonLook::Primary);
        self.daily_title(&mut l, row(TITLE_ROWS_Y[0]));
        let [left, right] = title_cells(row(TITLE_ROWS_Y[1]));
        l.chip(Act::Records, left, Icon::Records, "RECORDS", true, ButtonLook::Normal);
        l.chip(Act::Rewards, right, Icon::Gift, "REWARDS", true, ButtonLook::Normal);
        let [left, right] = title_cells(row(TITLE_ROWS_Y[2]));
        if self.calibration_enabled {
            l.chip(Act::Tutorial, left, Icon::Target, tut, has_tut, offer(self.profile.calibrated));
            // Uncalibrated players (or a new audio output) see the entry highlighted.
            let look = if self.profile.calibrated && !self.route_prompt { ButtonLook::Normal } else { ButtonLook::Selected };
            l.chip(Act::Calibrate, right, Icon::Pulse, "CALIBRATE", true, look);
            let mut settings = row(TITLE_ROWS_Y[3]);
            if !self.slots.is_empty() {
                let [left, right] = title_cells(settings);
                self.player_title(&mut l, right);
                settings = left;
            }
            l.chip(Act::Settings, settings, Icon::Gear, "SETTINGS", true, ButtonLook::Normal);
        } else {
            l.chip(Act::Tutorial, left, Icon::Target, tut, has_tut, offer(true));
            l.chip(Act::Settings, right, Icon::Gear, "SETTINGS", true, ButtonLook::Normal);
            if !self.slots.is_empty() {
                self.player_title(&mut l, row(TITLE_ROWS_Y[3]));
            }
        }
        l.label(format!("* {}", self.profile.total_stars()), -0.66, TITLE_FOOT_Y, ui::BODY_PX, Align::Left, ui::GOLD);
        // Modifier medals opposite the stars, once there is one.
        let medals = self.profile.total_medals();
        if medals > 0 {
            l.icon(Icon::Medal, 0.44, TITLE_FOOT_Y + ui::BODY_PX, ui::BODY_PX, ui::GOLD);
            l.label(medals.to_string(), 0.53, TITLE_FOOT_Y, ui::BODY_PX, Align::Left, ui::GOLD);
        }
        if matches!(self.audio_fault, AudioFault::Off | AudioFault::Retrying) {
            // Silent display clock: say so and offer to reopen the output.
            let ready = self.audio_fault == AudioFault::Off;
            l.chip(Act::RetryAudio, Rect::new(0.0, TITLE_FOOT_Y - 0.03, 0.42, 0.07), Icon::Speaker, "NO AUDIO", ready, ButtonLook::Selected);
        } else if self.calibration_enabled && self.route_prompt {
            // Why CALIBRATE is lit.
            l.label("NEW AUDIO", 0.0, TITLE_FOOT_Y - 0.007, ui::SMALL_PX, Align::Centre, ui::WARN);
        }
        l
    }

    fn select_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.0);
        let p = &self.profile;
        let s = &self.songs[self.song];
        let unlocked = progress::song_unlocked(p, s);
        l.label(format!("{} / {}", self.song + 1, self.songs.len()), 0.0, 0.47, ui::SMALL_PX, Align::Centre, ui::DIM);
        self.daily_mark(&mut l);
        l.label(format!("* {}", p.total_stars()), 0.76, 0.47, ui::SMALL_PX, Align::Right, ui::GOLD);
        // Carousel: the neighbouring songs as narrow cards either side, each
        // with its accent swatch over the arrow and its stars (or a lock with
        // the stars still needed) under it. Pointing at one moves to it.
        let n = self.songs.len();
        for (act, side, k, arrow) in [(Act::PrevSong, -1.0f32, n - 1, "<"), (Act::NextSong, 1.0, 1, ">")] {
            let ns = &self.songs[(self.song + k) % n];
            let x = 0.72 * side;
            let open = progress::song_unlocked(p, ns);
            let swatch = if open { ns.accent } else { [0.2, 0.2, 0.25] };
            l.fill(Rect::new(x, 0.385, 0.10, 0.012), swatch, 1.0);
            l.button(act, Rect::new(x, 0.23, 0.12, 0.22), arrow, true, ButtonLook::Normal);
            // The tutorial earns no stars: no `*0` under its card.
            if ns.tutorial {
                continue;
            }
            let (txt, col) = if open {
                (format!("*{}", p.song_stars(ns.id)), ui::GOLD)
            } else {
                (format!("@{}", ns.unlock_stars.saturating_sub(p.total_stars())), ui::WARN)
            };
            l.label(txt, x, 0.11, ui::SMALL_PX, Align::Centre, col);
        }
        let accent = if unlocked { s.accent } else { [0.2, 0.2, 0.25] };
        l.fill(Rect::new(0.0, 0.385, 1.1, 0.012), accent, 1.0);
        let title_col = if unlocked { [1.0, 1.0, 1.0] } else { ui::DIM };
        l.label(s.title.to_uppercase(), 0.0, 0.34, ui::HEAD_PX * 1.1, Align::Centre, title_col);
        // Centre the chip and details together, leaving room for the tutorial tag.
        let tag = if s.tutorial { "  TUTORIAL" } else { "" };
        let bpm = if s.top_bpm > s.bpm { format!("{:.0}-{:.0}", s.bpm, s.top_bpm) } else { format!("{:.0}", s.bpm) };
        let details = format!("{bpm} BPM  {}{}", mmss(s.secs), tag);
        let width = crate::font::text_width(&details) as f32 * ui::BODY_PX;
        let chip = 7.0 * ui::BODY_PX;
        let gap = 3.0 * ui::BODY_PX;
        // The arena this song's run will use: a locked choice, or PURE
        // without a full combo, falls back to the song's own palette.
        let (base, _) = progress::arena_for(p, s.id);
        l.fill(Rect::new(-(width + gap) / 2.0, 0.20 - chip / 2.0, chip, chip), base, 1.0);
        l.label(details, (chip + gap) / 2.0, 0.20, ui::BODY_PX, Align::Centre, ui::DIM);
        // Rows between BPM and the difficulty chips (label y is the top edge):
        // at least 2 glyph px apart (headset readability; screenshots showed
        // notes/s sitting 0.4 px above the chips).
        if s.tutorial {
            // Its own No-Fail lessons: no stars, difficulties or NO-FAIL.
        } else if unlocked {
            l.label(format!("* {} / 12", p.song_stars(s.id)), -0.16, STARS_ROW_Y, ui::BODY_PX, Align::Centre, ui::GOLD);
            // The chosen difficulty's modifier medals beside them.
            let medals = p.medals(s.id, self.difficulty);
            for (i, m) in Modifier::MEDALS.into_iter().enumerate() {
                let c = if medals & m.medal_bit() != 0 { ui::GOLD } else { MEDAL_OFF };
                // A little smaller than body text: clear of the notes/s below.
                let px = 0.007;
                let y = STARS_ROW_Y - 3.5 * ui::BODY_PX + crate::icon::SIZE as f32 * px / 2.0;
                l.icon(modifier_look(m).0, MEDALS_X + 0.11 * i as f32, y, px, c);
            }
        } else {
            let need = s.unlock_stars - p.total_stars();
            l.label(format!("@  {need} *"), 0.0, STARS_ROW_Y, ui::BODY_PX, Align::Centre, ui::WARN);
        }
        for (i, d) in Difficulty::ALL.into_iter().enumerate().filter(|_| !s.tutorial) {
            let x = -0.5625 + 0.375 * i as f32;
            let open = unlocked && progress::difficulty_unlocked(p, s, d);
            let look = if d == self.difficulty { ButtonLook::Selected } else { ButtonLook::Normal };
            l.chip(Act::Diff(d), Rect::new(x, -0.06, 0.355, 0.09), Icon::Bars(i as u8 + 1), diff_label(d), open, look);
            if let Some(st) = self.chart_stats(self.song).map(|a| a[d as usize]) {
                // Notes per second above the chip, brighter for the chosen one.
                let col = if d == self.difficulty { ui::TEXT } else { ui::DIM };
                l.label(format!("{:.1}/S", st.nps), x, NPS_ROW_Y, ui::SMALL_PX, Align::Centre, col);
            }
            match p.record(s.id, d) {
                Some(r) if r.plays > 0 => {
                    let fc = if r.full_combo { " FC" } else { "" };
                    let nf = if r.no_fail { " NF" } else { "" };
                    let aa = if r.assist { " AA" } else { "" };
                    l.label(format!("{}{}{}{}", r.grade.label(), fc, nf, aa), x, -0.115, ui::SMALL_PX, Align::Centre, ui::GOLD);
                    l.label(pct(r.acc_bp), x, -0.172, ui::SMALL_PX, Align::Centre, ui::DIM);
                }
                _ if d == Difficulty::Expert && unlocked && !open => {
                    l.label("@ HARD", x, -0.115, ui::SMALL_PX, Align::Centre, ui::DIM)
                }
                _ => l.label("-", x, -0.115, ui::SMALL_PX, Align::Centre, ui::DIM),
            }
        }
        let nf_look = if self.no_fail { ButtonLook::Selected } else { ButtonLook::Normal };
        l.chip(Act::NoFail, Rect::new(-0.59, PRACTICE_ROW_Y, 0.38, 0.1), Icon::Heart, "NO-FAIL", unlocked && !s.tutorial, nf_look);
        // Practice tempo chip: TEMPO at full speed, X0.90 / X0.75 lit when slowed.
        let (tempo, tempo_look) = match self.speed_pct {
            100 => ("TEMPO".to_string(), ButtonLook::Normal),
            p => (speed_label(p), ButtonLook::Selected),
        };
        l.chip(Act::Tempo, Rect::new(-0.245, PRACTICE_ROW_Y, 0.29, 0.1), Icon::Clock, tempo, unlocked && !s.tutorial, tempo_look);
        // Section practice chip: SECTION for the whole song, else the looped section lit.
        let secs = self.sections(self.song);
        let (sec, sec_look) = match self.section.checked_sub(1).and_then(|i| secs.get(i)) {
            Some(x) => (x.label.clone(), ButtonLook::Selected),
            None => ("SECTION".to_string(), ButtonLook::Normal),
        };
        l.chip(Act::Section, Rect::new(0.10, PRACTICE_ROW_Y, 0.38, 0.1), Icon::Section, sec, unlocked && !secs.is_empty(), sec_look);
        // The chosen section's best full-tempo pass, dim under the chip (no
        // stars, no word: it must stay clear of LOOP on the right).
        if let Some((acc, fc)) = self.section.checked_sub(1).and_then(|i| secs.get(i)).and_then(|x| p.practice_best(s.id, self.difficulty, x.start_bar, x.bars)) {
            let fc = if fc { " FC" } else { "" };
            l.label(format!("{}{fc}", pct(acc)), 0.10, SECTION_BEST_Y, ui::SMALL_PX, Align::Centre, ui::DIM);
        }
        let can_play = unlocked && (s.tutorial || progress::difficulty_unlocked(p, s, self.difficulty));
        let (icon, play) = if self.section > 0 { (Icon::Loop, "LOOP") } else { (Icon::Play, "PLAY") };
        l.icon_button(Act::Start, Rect::new(0.545, PRACTICE_ROW_Y, 0.47, 0.12), icon, play, can_play, ButtonLook::Primary);
        // The bottom row lines up with the practice row above it.
        l.chip(Act::Back, Rect::new(-0.59, BOTTOM_ROW_Y, 0.38, 0.07), Icon::Back, "BACK", true, ButtonLook::Normal);
        if self.route_prompt() {
            l.label("NEW AUDIO", -0.76, 0.47, ui::SMALL_PX, Align::Left, ui::WARN);
        } else {
            self.crown_mark(&mut l);
        }
        let (icon, name) = modifier_look(self.modifier);
        let look = if self.modifier == Modifier::None { ButtonLook::Normal } else { ButtonLook::Selected };
        l.chip(Act::Mods, Rect::new(0.10, BOTTOM_ROW_Y, 0.38, 0.07), icon, name, unlocked && !s.tutorial, look);
        if self.best_replay_saved() {
            l.chip(Act::WatchBest, Rect::new(0.545, BOTTOM_ROW_Y, 0.47, 0.07), Icon::Replay, "REPLAY", true, ButtonLook::Normal);
        }
        // Autoplay: a flawless bot plays the chart (GAME_DESIGN §10).
        if self.can_autoplay() {
            l.chip(Act::Autoplay, Rect::new(-0.245, BOTTOM_ROW_Y, 0.29, 0.07), Icon::Bot, "AUTO", true, ButtonLook::Normal);
        }
        l
    }

    fn settings_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.5, 1.2);
        let s = &self.profile.settings;
        l.icon(Icon::Gear, -0.70, 0.562, 0.0115, ui::ACCENT);
        l.label("SETTINGS", -0.55, 0.556, ui::HEAD_PX, Align::Left, ui::ACCENT);
        // One-word tabs in a row under the title.
        let groups: Vec<SettingsGroup> = self.settings_groups().collect();
        let mut top = 0.41;
        if groups.len() > 1 {
            let w = 1.46 / groups.len() as f32;
            for (p, g) in groups.iter().enumerate() {
                let x = -0.73 + w * (p as f32 + 0.5);
                let look = if p == self.settings_page { ButtonLook::Selected } else { ButtonLook::Normal };
                l.icon_button(Act::Page(p as u8), Rect::new(x, 0.41, w - 0.012, 0.068), g.icon(), g.label(), true, look);
            }
            top = 0.27;
        }
        let pitch = 0.10;
        let mut rows = 0;
        for (i, k) in self.settings_rows(self.settings_page).enumerate() {
            rows = i + 1;
            let y = top - pitch * i as f32;
            l.icon(k.icon(), -0.70, y + 0.5 * icon::SIZE as f32 * ROW_ICON_PX, ROW_ICON_PX, ui::ACCENT);
            l.label(k.label(), -0.60, y + 0.023, ui::SMALL_PX, Align::Left, ui::TEXT);
            if k.is_toggle() && k != Key::DominantHand {
                let look = if s.flag(k) { ButtonLook::Selected } else { ButtonLook::Normal };
                l.button(Act::Toggle(k), Rect::new(0.32, y, 0.40, 0.075), s.display(k), true, look);
            } else {
                l.button(Act::Dec(k), Rect::new(0.07, y, 0.10, 0.075), "-", true, ButtonLook::Normal);
                l.button(Act::Inc(k), Rect::new(0.57, y, 0.10, 0.075), "+", true, ButtonLook::Normal);
                l.label(s.display(k), 0.32, y + 0.030, ui::SMALL_PX, Align::Centre, ui::GOLD);
                match k {
                    Key::FirePoint => pull_strip(&mut l, s, self.pull, 0.32, y - 0.029),
                    _ => value_strip(&mut l, s, k, 0.32, y - 0.029),
                }
            }
        }
        // GAME_DESIGN §7: calibration is also reachable from Settings. The
        // row names the output whose offsets it sets; it returns here.
        if self.calibration_enabled && groups.get(self.settings_page).copied().unwrap_or(SettingsGroup::Audio) == SettingsGroup::Audio {
            let y = top - pitch * rows as f32;
            let (text, col) = if self.route_prompt { ("NEW AUDIO", ui::WARN) } else { (self.profile.route.map_or("AUDIO", route_label), ui::TEXT) };
            l.icon(Icon::Output, -0.70, y + 0.5 * icon::SIZE as f32 * ROW_ICON_PX, ROW_ICON_PX, ui::ACCENT);
            l.label(text, -0.60, y + 0.023, ui::SMALL_PX, Align::Left, col);
            let look = if self.profile.calibrated && !self.route_prompt { ButtonLook::Normal } else { ButtonLook::Selected };
            l.icon_button(Act::Calibrate, Rect::new(0.32, y, 0.60, 0.075), Icon::Pulse, "CALIBRATE", true, look);
        }
        l.icon_button(Act::Back, Rect::new(0.0, -0.53, 0.6, 0.08), Icon::Back, "BACK", true, ButtonLook::Primary);
        l
    }

    fn pause_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.2, 0.8);
        l.label("PAUSED", 0.0, 0.34, ui::HEAD_PX * 1.4, Align::Centre, ui::ACCENT);
        if let Some((s, d, nf)) = self.current {
            let mut sp = if self.current_speed != 100 { format!(" {}", speed_label(self.current_speed)) } else { String::new() };
            if let Some(x) = self.current_section.and_then(|i| self.sections(s).get(usize::from(i)).cloned()) {
                sp = format!("{sp} {}", x.label);
            }
            if self.current_modifier != Modifier::None {
                sp = format!(" {}{sp}", modifier_look(self.current_modifier).1);
            }
            if self.endless_active() {
                // The drop's number says it; the line has no room for more.
                sp.clear();
            }
            let t = format!("{}{}{} - {}{}{sp}", self.endless_tag(), self.tour_tag(s), self.songs[s].title.to_uppercase(), diff_label(d), if nf { " NF" } else { "" });
            l.label(t, 0.0, 0.19, ui::SMALL_PX, Align::Centre, ui::DIM);
        }
        // With a new-audio prompt or an audio fault the menu column moves
        // left of centre.
        let prompt = self.route_prompt();
        let fault = !prompt && self.audio_fault != AudioFault::None;
        let practice = !self.one_try() && (self.current_section.is_some() || self.current_speed != 100);
        let cx = if prompt || fault || practice { -0.30 } else { 0.0 };
        l.row_button(Act::Resume, Rect::new(cx, 0.05, 0.62, 0.12), Icon::Play, "RESUME", true, ButtonLook::Primary);
        l.row_button(Act::Restart, Rect::new(cx, -0.11, 0.62, 0.1), Icon::Retry, "RESTART", !self.one_try(), ButtonLook::Normal);
        l.row_button(Act::QuitSong, Rect::new(cx, -0.24, 0.62, 0.1), Icon::Quit, "QUIT", true, ButtonLook::Normal);
        if let Some(h) = self.hand_lost {
            let text = if h == Hand::Left { "LEFT LOST" } else { "RIGHT LOST" };
            l.icon(Icon::Trigger, cx - 0.27, -0.3225, ui::SMALL_PX, ui::WARN);
            l.label(text, cx - 0.17, -0.33, ui::SMALL_PX, Align::Left, ui::WARN);
        }
        if prompt {
            // Audio output changed mid-song to one without offsets: offer
            // calibration in a column right of the menu (ends the run).
            l.w = 1.5;
            l.label("NEW AUDIO", 0.38, 0.10, ui::SMALL_PX, Align::Centre, ui::WARN);
            l.label(self.profile.route.map_or("?", route_label), 0.38, 0.03, ui::SMALL_PX, Align::Centre, ui::TEXT);
            l.icon_button(Act::Calibrate, Rect::new(0.40, -0.11, 0.62, 0.1), Icon::Pulse, "CALIBRATE", true, ButtonLook::Selected);
        } else if fault {
            // Why the run stopped: the audio clock (the chip names the
            // output). Off: the song plays silent until RETRY reopens it.
            l.w = 1.5;
            let (head, col) = match self.audio_fault {
                AudioFault::Lost => ("AUDIO LOST", ui::WARN),
                AudioFault::Retrying => ("AUDIO ...", ui::DIM),
                _ => ("NO AUDIO", ui::WARN),
            };
            l.label(head, 0.38, 0.10, ui::SMALL_PX, Align::Centre, col);
            if let Some(r) = self.profile.route {
                l.label(route_label(r), 0.38, 0.03, ui::SMALL_PX, Align::Centre, ui::TEXT);
            }
            if matches!(self.audio_fault, AudioFault::Off | AudioFault::Retrying) {
                let ready = self.audio_fault == AudioFault::Off;
                l.icon_button(Act::RetryAudio, Rect::new(0.38, -0.11, 0.5, 0.1), Icon::Retry, "RETRY", ready, ButtonLook::Selected);
            }
        } else if practice {
            l.w = 1.5;
            let other = PRACTICE_SPEEDS.into_iter().filter(|&p| p != self.current_speed);
            for (speed, y) in other.zip([0.05, -0.11]) {
                l.row_button(Act::RestartAt(speed), Rect::new(0.38, y, 0.62, 0.1), Icon::Retry, speed_label(speed), true, ButtonLook::Normal);
            }
            if self.current_section.is_some() {
                l.row_button(Act::FullSong, Rect::new(0.38, -0.24, 0.62, 0.1), Icon::Songs, "FULL X1.00", true, ButtonLook::Normal);
            }
        }
        l
    }

    fn results_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.15);
        let Some((r, prog)) = &self.result else { return l };
        let s = &self.songs[r.song];
        let sp = if r.speed_pct != 100 { format!(" - {}", speed_label(r.speed_pct)) } else { String::new() };
        let flags = match (r.no_fail, r.assist) {
            (true, true) => " - NF AA",
            (true, false) => " - NO-FAIL",
            (false, true) => " - ASSIST",
            (false, false) => "",
        };
        // With a modifier the flags shorten and the tempo is left to the
        // stars' place, so the longest title still fits the panel.
        let (flags, sp) = match modifier_look(r.modifier).1 {
            _ if r.modifier == Modifier::None => (flags.to_string(), sp),
            m => (format!(" - {}{}{m}", if r.no_fail { "NF " } else { "" }, if r.assist { "AA " } else { "" }), String::new()),
        };
        let head = if s.tutorial { s.title.to_uppercase() } else { format!("{}{} - {}{flags}{sp}", self.tour_tag(r.song), s.title.to_uppercase(), diff_label(r.difficulty)) };
        l.label(head, 0.0, 0.53, ui::SMALL_PX, Align::Centre, ui::DIM);
        // The grade letter itself is drawn animated in `build`.
        if r.speed_pct != 100 {
            // Practice earns no stars: show the tempo where they would be.
            l.label(speed_label(r.speed_pct), GRADE_X, 0.04, ui::HEAD_PX, Align::Centre, ui::GOLD);
        } else if s.tutorial {
            // The tutorial earns no stars (GAME_DESIGN §7): none drawn.
        } else if r.cleared() {
            let stars = progress::stars_for(r.grade, r.flagged());
            for i in 0..3u8 {
                let c = if i < stars { ui::GOLD } else { [0.18, 0.18, 0.22] };
                l.label("*", GRADE_X + 0.12 * (f32::from(i) - 1.0), 0.04, ui::HEAD_PX, Align::Centre, c);
            }
        } else {
            // Body size: any larger and it runs into the PERFECT column beside
            // it, reading as one line (CI results-failed screenshot).
            l.label("FAILED", GRADE_X, 0.04, ui::BODY_PX, Align::Centre, ui::WARN);
        }
        let x = RESULTS_COL_X;
        l.label(format!("{}", r.score), x, 0.43, ui::HEAD_PX * 1.3, Align::Left, [1.0, 1.0, 1.0]);
        l.label(pct(r.acc_bp), x, 0.27, ui::HEAD_PX, Align::Left, ui::TEXT);
        // Longest combo: chain links and the number.
        l.icon(Icon::Chain, 0.40, 0.2625, ui::BODY_PX, ui::ACCENT);
        l.label(format!("{}", r.max_combo), 0.50, 0.254, ui::BODY_PX, Align::Left, ui::TEXT);
        let mut badges = Vec::new();
        if r.perfect_run {
            badges.push("PERFECT RUN");
        } else if r.full_combo {
            badges.push("FULL COMBO");
        }
        if prog.new_best {
            badges.push("NEW BEST!");
        }
        l.label(badges.join("  "), x, 0.135, ui::SMALL_PX, Align::Left, ui::GOLD);
        // Points against the earlier best, at the score's right.
        if let Some(d) = prog.score_diff.filter(|&d| d != 0) {
            // Smaller beside a seven-digit score.
            let px = if r.score < 1_000_000 { ui::SMALL_PX } else { 0.0055 };
            l.label(format!("{d:+}"), 0.76, 0.40, px, Align::Right, if d > 0 { ui::GOLD } else { ui::DIM });
        }
        let [pf, gr, gd, ms, mh, st] = r.counts;
        // One column per judgement: short heading, count under it.
        for (dx, name, n, col) in [(0.0, "PERFECT", pf, ui::GOLD), (0.33, "GREAT", gr, ui::ACCENT), (0.58, "GOOD", gd, ui::TEXT), (0.79, "MISS", ms, ui::WARN)] {
            let live = n > 0;
            l.label(name, x + dx, 0.06, ui::SMALL_PX, Align::Left, if live { col } else { ui::DIM });
            l.label(format!("{n}"), x + dx, -0.005, ui::BODY_PX, Align::Left, if live { ui::TEXT } else { ui::DIM });
        }
        // Mines shot and stray shots, only when there were any.
        let mut ix = x;
        for (icon, n, col) in [(Icon::Mine, mh, ui::WARN), (Icon::Stray, st, ui::DIM)] {
            if n > 0 {
                l.icon(icon, ix, -0.09, ui::SMALL_PX, col);
                l.label(format!("{n}"), ix + 0.072, -0.0965, ui::SMALL_PX, Align::Left, ui::TEXT);
                ix += if n < 100 { 0.16 } else { 0.21 };
            }
        }
        // Walls and beams: how many were hit, or a gold tick for none.
        let (passed, all) = r.obstacles;
        if all > 0 {
            let clean = passed == all;
            l.icon(Icon::Wall, ix, -0.09, ui::SMALL_PX, if clean { ui::GOLD } else { ui::WARN });
            if clean {
                l.icon(Icon::Check, ix + 0.072, -0.09, ui::SMALL_PX, ui::GOLD);
            } else {
                l.label(format!("{}", all - passed), ix + 0.072, -0.0965, ui::SMALL_PX, Align::Left, ui::TEXT);
            }
        }
        // Left hand above right, in the hand colours, left of the grade.
        let (_, left, right) = HAND_COLOURS[self.profile.settings.get(Key::HandColours) as usize];
        for (h, (c, y)) in [(left, 0.375), (right, 0.17)].into_iter().enumerate() {
            results_aim(&mut l, &r.aim.hands[h], c, Rect::new(-0.695, y, 0.18, 0.18));
        }
        results_histogram(&mut l, &r.hist, Rect::new(-0.49, -0.11, 0.42, 0.09));
        if let Some((mean, sd)) = r.timing_ms {
            // Mean and spread; the histogram's E / L ends show the direction.
            l.label(format!("{mean:+.0} MS \u{b1}{sd:.0}"), 0.76, -0.0965, ui::SMALL_PX, Align::Right, ui::DIM);
        }
        results_sections(&mut l, &self.sections(r.song), r, Rect::new(0.0, STRIP_Y, 1.24, 0.028));
        let weak = r.weakest_section().and_then(|i| self.sections(r.song).get(i).map(|s| s.label.clone()));
        let mut y = -0.222;
        let mut news = Vec::new();
        if prog.stars_gained > 0 {
            news.push(format!("+{} *  TOTAL {}", prog.stars_gained, self.profile.total_stars()));
        }
        if prog.crown {
            news.push("+ CROWN".to_string());
        }
        if let Some(m) = prog.medal {
            news.push(format!("+ MEDAL {}", modifier_look(m).1));
        }
        if let Some(n) = prog.daily {
            news.push(format!("+ DAILY X{n}"));
        }
        for &i in &prog.songs_unlocked {
            news.push(format!("+ {}", self.songs[i].title.to_uppercase()));
        }
        if prog.expert_unlocked {
            news.push("+ EXPERT".to_string());
        }
        for &i in &prog.tracers_unlocked {
            news.push(format!("+ TRACER {}", TRACER_COLOURS[i].0));
        }
        for &i in &prog.shells_unlocked {
            news.push(format!("+ SHELL {}", SHELLS[i].0));
        }
        for &i in &prog.arenas_unlocked {
            news.push(format!("+ ARENA {}", ARENAS[i].0));
        }
        if prog.pure_unlocked {
            news.push("+ ARENA PURE".to_string());
        }
        for row in pack_news(&news, NEWS_ROW_CHARS, NEWS_ROWS) {
            l.label(row, 0.0, y, ui::SMALL_PX, Align::Centre, ui::GOLD);
            y -= 0.0555;
        }
        if let Some(h) = r.offset_hint() {
            let text = if self.offset_applied {
                format!("OFFSET {:+} MS  OK", self.profile.settings.get(Key::InputOffset))
            } else {
                format!("OFFSET {h:+} MS")
            };
            l.icon_button(Act::ApplyOffset, Rect::new(0.0, -0.42, 1.24, 0.06), Icon::Pulse, text, !self.offset_applied, ButtonLook::Normal);
        }
        if self.tour_run.is_some() {
            self.tour_results_buttons(&mut l);
        } else {
            let step = self.next_step().map(|n| n.look());
            let mut buttons = vec![(Act::Retry, Icon::Retry, "RETRY", ButtonLook::Normal)];
            // One press loops the section that went worst.
            buttons.extend(weak.as_deref().map(|label| (Act::Weakest, Icon::Loop, label, ButtonLook::Normal)));
            if self.replay_ready {
                buttons.push((Act::WatchReplay, Icon::Replay, "REPLAY", ButtonLook::Normal));
            }
            buttons.extend(step.map(|(icon, text)| (Act::NextStep, icon, text, ButtonLook::Normal)));
            buttons.push((Act::ToSongSelect, Icon::Songs, "SONGS", ButtonLook::Primary));
            // With all five, the two best-known icons go without their words.
            if buttons.len() == 5 {
                for b in buttons.iter_mut().filter(|b| matches!(b.0, Act::Retry | Act::WatchReplay)) {
                    b.2 = "";
                }
            }
            // As wide as their words, so that all have the same text size.
            let width = |text: &str| 0.13 + 0.04 * text.len() as f32;
            let gap = 0.03;
            let gaps = gap * (buttons.len() - 1) as f32;
            let words: f32 = buttons.iter().map(|b| width(b.2)).sum();
            // Few buttons share the same row, so they get wider.
            let wider = ((1.24 - gaps) / words).max(1.0);
            let mut left = -(words * wider + gaps) / 2.0;
            for (act, icon, text, look) in buttons {
                let w = width(text) * wider;
                l.icon_button(act, Rect::new(left + w / 2.0, -0.51, w, 0.1), icon, text, true, look);
                left += w + gap;
            }
        }
        l
    }

    fn calibrate_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.4, 0.95);
        let Some(c) = &self.cal else { return l };
        let head = |l: &mut Layout<Act>, t: &str| l.label(t, 0.0, 0.42, 0.0105, Align::Centre, ui::ACCENT);
        let lines = |l: &mut Layout<Act>, ls: &[&str]| {
            for (i, t) in ls.iter().enumerate() {
                l.label(*t, 0.0, 0.26 - 0.07 * i as f32, ui::BODY_PX, Align::Centre, ui::TEXT);
            }
        };
        let s = &self.profile.settings;
        // Which output these offsets belong to (top right).
        if let Some(route) = self.profile.route {
            l.label(route_label(route), 0.66, -0.41, ui::SMALL_PX, Align::Right, if self.route_prompt { ui::WARN } else { ui::DIM });
        }
        // Intros show the step as a demonstration (see `build`): a square
        // lit on the beat, then a trigger blink. Words: one label each.
        let demo = |l: &mut Layout<Act>, verb: &str| {
            for (x, y, w, h) in INTRO_FRAME {
                l.fill(Rect::new(x, y, w, h), ui::DIM, 0.8);
            }
            l.label(format!("{verb} > TRIGGER"), 0.0, 0.07, ui::BODY_PX, Align::Centre, ui::TEXT);
        };
        match &c.step {
            Step::Intro(Stimulus::Click) => {
                head(&mut l, "1/3  AUDIO");
                demo(&mut l, "CLICK");
                l.label(format!("INPUT {:+} MS", s.get(Key::InputOffset)), 0.0, -0.03, ui::SMALL_PX, Align::Centre, ui::DIM);
                l.icon_button(Act::CalStart, Rect::new(0.0, -0.17, 0.54, 0.11), Icon::Play, "START", true, ButtonLook::Primary);
                l.icon_button(Act::Back, Rect::new(0.0, -0.32, 0.36, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
            }
            Step::Intro(Stimulus::Flash) => {
                head(&mut l, "2/3  VISUAL");
                demo(&mut l, "FLASH");
                l.label("NO SOUND", 0.0, -0.03, ui::SMALL_PX, Align::Centre, ui::DIM);
                l.icon_button(Act::CalStart, Rect::new(0.0, -0.17, 0.54, 0.11), Icon::Play, "START", true, ButtonLook::Primary);
                l.icon_button(Act::CalSkip, Rect::new(0.0, -0.32, 0.36, 0.08), Icon::Skip, "SKIP", true, ButtonLook::Normal);
            }
            Step::Running(sess) => {
                let audio = sess.stimulus == Stimulus::Click;
                head(&mut l, if audio { "CLICK > TRIGGER" } else { "FLASH > TRIGGER" });
                // Square target frame; its centre is drawn live in `build`.
                for (x, y, w, h) in [(0.0, 0.17, 0.26, 0.012), (0.0, -0.07, 0.26, 0.012), (-0.124, 0.05, 0.012, 0.25), (0.124, 0.05, 0.012, 0.25)] {
                    l.fill(Rect::new(x, y, w, h), ui::DIM, 0.8);
                }
                l.label("B/Y BACK", 0.0, -0.36, ui::SMALL_PX, Align::Centre, ui::DIM);
            }
            Step::Review(stim, res) => {
                let audio = *stim == Stimulus::Click;
                head(&mut l, if audio { "AUDIO TIMING" } else { "VISUAL TIMING" });
                match res {
                    Ok(r) => {
                        // Histogram: 10 ms bins, 65 ms each side of its centre.
                        let max = r.histogram.iter().copied().max().unwrap_or(1).max(1) as f32;
                        for (i, &n) in r.histogram.iter().enumerate() {
                            let x = -0.36 + 0.06 * i as f32;
                            let h = 0.008 + 0.2 * n as f32 / max;
                            let c = if i == calib::HIST_BINS / 2 { ui::GOLD } else { ui::ACCENT };
                            l.fill(Rect::new(x, 0.08 + h / 2.0, 0.045, h), c, 0.9);
                        }
                        // Far from zero the ends are numbers, not EARLY / LATE.
                        let mid = r.centre_ms;
                        let marks = if mid == 0 { ["EARLY".into(), "0".into(), "LATE".into()] } else { [mid - 60, mid, mid + 60].map(|v| format!("{v:+}")) };
                        for (text, x) in marks.into_iter().zip([-0.36, 0.0, 0.36]) {
                            l.label(text, x, 0.05, ui::SMALL_PX, Align::Centre, ui::DIM);
                        }
                        l.label(
                            format!("MEDIAN {:+.0} MS   SPREAD {:.0} MS", r.median_ms, r.mad_ms),
                            0.0,
                            -0.01,
                            ui::SMALL_PX,
                            Align::Centre,
                            ui::TEXT,
                        );
                        let proposal = if audio {
                            format!("INPUT OFFSET {:+} MS", Key::InputOffset.clamp_value(r.median_ms.round() as i32))
                        } else {
                            let v = pulsefire_core::calibration::visual_offset_ms(r.median_ms, s.get(Key::InputOffset) as f32);
                            format!("VISUAL OFFSET {:+} MS", Key::VisualOffset.clamp_value(v.round() as i32))
                        };
                        l.label(proposal, 0.0, -0.07, ui::BODY_PX, Align::Centre, ui::GOLD);
                        l.icon_button(Act::CalAccept, Rect::new(-0.17, -0.24, 0.32, 0.1), Icon::Check, "ACCEPT", true, ButtonLook::Primary);
                        l.icon_button(Act::CalRetry, Rect::new(0.17, -0.24, 0.32, 0.1), Icon::Retry, "RETRY", true, ButtonLook::Normal);
                    }
                    Err(e) => {
                        let (a, b) = calib::error_text(e);
                        l.label(a, 0.0, 0.20, ui::BODY_PX, Align::Centre, ui::WARN);
                        l.label(b, 0.0, 0.12, ui::SMALL_PX, Align::Centre, ui::DIM);
                        l.icon_button(Act::CalRetry, Rect::new(-0.17, -0.10, 0.32, 0.1), Icon::Retry, "RETRY", true, ButtonLook::Primary);
                        let (act, icon, text) = if audio { (Act::Back, Icon::Back, "BACK") } else { (Act::CalSkip, Icon::Skip, "SKIP") };
                        l.icon_button(act, Rect::new(0.17, -0.10, 0.32, 0.1), icon, text, true, ButtonLook::Normal);
                    }
                }
            }
            Step::VerifyIntro => {
                head(&mut l, "3/3  CHECK");
                lines(&mut l, &["SHOOT X8"]);
                l.icon_button(Act::CalStart, Rect::new(0.0, -0.06, 0.54, 0.11), Icon::Play, "START", true, ButtonLook::Primary);
                l.icon_button(Act::CalSkip, Rect::new(0.0, -0.21, 0.36, 0.08), Icon::Skip, "SKIP", true, ButtonLook::Normal);
            }
            // Gameplay owns the view; nothing is drawn (see `build`).
            Step::Verifying => {}
            Step::VerifyReview { result, shifted } => {
                head(&mut l, "CHECK");
                // One tick per hit on a +-60 ms line; gold centre.
                const SPAN_MS: f32 = 60.0;
                const HALF: f32 = 0.42;
                l.fill(Rect::new(0.0, 0.20, 2.0 * HALF, 0.006), ui::DIM, 0.8);
                l.fill(Rect::new(0.0, 0.20, 0.008, 0.09), ui::GOLD, 0.9);
                for e in &result.errors_ms {
                    let x = (e / SPAN_MS).clamp(-1.0, 1.0) * HALF;
                    let c = if *e > 0.0 { [1.0, 0.55, 0.25] } else { ui::ACCENT };
                    l.fill(Rect::new(x, 0.20, 0.010, 0.06), c, 1.0);
                }
                l.label("EARLY", -HALF, 0.12, ui::SMALL_PX, Align::Centre, ui::DIM);
                l.label("LATE", HALF, 0.12, ui::SMALL_PX, Align::Centre, ui::DIM);
                let hits = result.errors_ms.len();
                let total = hits + result.misses as usize;
                let avg = match result.mean_ms() {
                    Some(m) if !*shifted => format!("AVG {m:+.0} MS   HITS {hits}/{total}"),
                    Some(_) => format!("SHIFTED   HITS {hits}/{total}"),
                    None => format!("HITS {hits}/{total}"),
                };
                l.label(avg, 0.0, 0.055, ui::SMALL_PX, Align::Centre, ui::TEXT);
                // Input offset with 2 ms nudges.
                let input = s.get(Key::InputOffset);
                let (min, max, _, _) = Key::InputOffset.range();
                l.button(Act::CalNudge(-1), Rect::new(-0.43, -0.06, 0.12, 0.08), "-", input > min, ButtonLook::Normal);
                l.label(format!("INPUT {input:+} MS"), 0.0, -0.03, ui::BODY_PX, Align::Centre, ui::GOLD);
                l.button(Act::CalNudge(1), Rect::new(0.43, -0.06, 0.12, 0.08), "+", input < max, ButtonLook::Normal);
                let shift = result.shift_ms().map(|d| Key::InputOffset.clamp_value(input + d) - input).filter(|&d| !*shifted && d != 0);
                let text = shift.map_or_else(|| "SHIFT".to_string(), |d| format!("SHIFT {d:+} MS"));
                l.button(Act::CalShift, Rect::new(-0.33, -0.23, 0.62, 0.09), text, shift.is_some(), ButtonLook::Normal);
                l.icon_button(Act::CalRetry, Rect::new(0.18, -0.23, 0.32, 0.09), Icon::Retry, "AGAIN", true, ButtonLook::Normal);
                l.icon_button(Act::CalAccept, Rect::new(0.52, -0.23, 0.32, 0.09), Icon::Check, "DONE", true, ButtonLook::Primary);
            }
            Step::Done => {
                head(&mut l, "CALIBRATED");
                l.label(format!("INPUT  {:+} MS", s.get(Key::InputOffset)), 0.0, 0.22, ui::BODY_PX, Align::Centre, ui::TEXT);
                l.label(format!("VISUAL {:+} MS", s.get(Key::VisualOffset)), 0.0, 0.14, ui::BODY_PX, Align::Centre, ui::TEXT);
                l.icon_button(Act::CalDone, Rect::new(0.0, -0.15, 0.5, 0.11), Icon::Check, "DONE", true, ButtonLook::Primary);
            }
        }
        l
    }

    // ---- Rendering -----------------------------------------------------

    /// Appends the current menu's boxes (nothing while playing).
    pub fn build(&self, out: &mut Vec<Quad>) {
        self.build_in(&ui::Rim::default(), out);
    }

    /// As [`build`](Self::build), the panel's rim made of `rim`.
    pub fn build_in(&self, rim: &ui::Rim, out: &mut Vec<Quad>) {
        if matches!(self.screen, Screen::Playing | Screen::Replay) || self.verifying() {
            return;
        }
        let flash = self.flash.filter(|(_, t0)| self.t - t0 < FLASH_SECS);
        let state = |i: usize| {
            let b = &self.layout.buttons[i];
            ButtonState {
                hovered: self.hover.contains(&Some(i)),
                focused: self.focus == Some(i),
                flash: flash.filter(|(a, _)| *a == b.act).map_or(0.0, |(_, t0)| (1.0 - (self.t - t0) / FLASH_SECS) as f32),
            }
        };
        ui::render(&self.pose, &self.layout, rim, state, out);
        self.build_hold(out);
        if let (Screen::Calibrate, Some(c)) = (self.screen, &self.cal) {
            if let Step::Intro(stim) = &c.step {
                // Demonstration on the 100 BPM tap tempo: the square lights,
                // then a trigger blink (the player's part) just after it.
                let beat = 60.0 / f64::from(pulsefire_core::calibration::TAP_BPM);
                let ph = (self.t % beat) / beat;
                let lit = (1.0 - ph / 0.25).max(0.0) as f32;
                let base = if *stim == Stimulus::Click { ui::ACCENT } else { [1.0, 1.0, 1.0] };
                let colour = [0.06 + (base[0] - 0.06) * lit, 0.07 + (base[1] - 0.07) * lit, 0.10 + (base[2] - 0.10) * lit, 1.0];
                let p = self.pose.to_world(pulsefire_core::geom::v3(0.0, INTRO_SQUARE_Y, 0.012));
                out.push(Quad { pos: [p.x, p.y, p.z], size: [0.12, 0.12, 0.004], rot: self.pose.quat(), colour });
                // Trigger pip right of the frame blinks 40-140 ms after the beat.
                let on = (0.04..0.14).contains(&(ph * beat));
                let pc = if on { ui::GOLD } else { [0.15, 0.15, 0.18] };
                let q = self.pose.to_world(pulsefire_core::geom::v3(0.16, INTRO_SQUARE_Y, 0.012));
                out.push(Quad { pos: [q.x, q.y, q.z], size: [0.035, 0.035, 0.004], rot: self.pose.quat(), colour: [pc[0], pc[1], pc[2], 1.0] });
            }
            if let Step::Running(sess) = &c.step {
                let blink = (self.t - c.last_tap_t) < 0.08;
                let lit = c.flash_lit();
                let colour = if lit {
                    [1.0, 1.0, 1.0]
                } else if blink {
                    ui::ACCENT
                } else {
                    [0.06, 0.07, 0.10]
                };
                let p = self.pose.to_world(pulsefire_core::geom::v3(0.0, 0.05, 0.012));
                out.push(Quad { pos: [p.x, p.y, p.z], size: [0.2, 0.2, 0.004], rot: self.pose.quat(), colour: [colour[0], colour[1], colour[2], 1.0] });
                let (i, n) = c.progress().unwrap_or((0, sess.stimuli().count()));
                let text = if i == 0 { "GET READY".to_string() } else { format!("{i} / {n}   TAPS {}", c.taps) };
                let lab = Label { text, x: 0.0, y: -0.15, px: ui::BODY_PX, align: Align::Centre, colour: ui::TEXT, scale: 1.0 };
                ui::text_quads(&self.pose, &lab, 0.016, out);
            }
        }
        if self.screen == Screen::Results {
            if let Some((r, _)) = &self.result {
                // Grade slams in from 2.2x, landing on an outro downbeat.
                let Some(scale) = self.grade_scale() else { return };
                ui::block_text(&self.pose, &grade_label(r.grade, scale), out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_news_packs_rows_and_counts_the_overflow() {
        let news: Vec<String> = ["+2 *  TOTAL 14", "+ PARALLAX ENGINE", "+ EXPERT", "+ TRACER VIOLET", "+ SHELL PRISM", "+ ARENA MIDNIGHT", "+ ARENA PURE"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        // Few entries: packed in order, nothing hidden.
        assert_eq!(pack_news(&news[..3], 36, 3), vec!["+2 *  TOTAL 14  + PARALLAX ENGINE", "+ EXPERT"]);
        // Everything: 3 rows within the width; the rest is counted, in order.
        let rows = pack_news(&news, 36, 3);
        assert!(rows.len() <= 3 && rows.iter().all(|r| r.len() <= 36), "{rows:?}");
        let last = rows.last().unwrap();
        let shown = rows.iter().map(|r| r.matches("+ ").count() + r.matches(" *").count()).sum::<usize>();
        let more: usize = last.rsplit("  +").next().unwrap().parse().unwrap_or(0);
        assert!(more > 0, "{rows:?}");
        assert_eq!(shown + more, news.len(), "{rows:?}");
        // A narrow panel still says how many are hidden.
        let rows = pack_news(&news, 18, 1);
        assert_eq!(rows, vec!["+2 *  TOTAL 14  +6".to_string()]);
        assert!(pack_news(&[], 36, 3).is_empty());
    }
    use crate::progress::tests::{run, songs};
    use pulsefire_core::geom::v3;
    use pulsefire_core::score::Grade;

    const HEAD: Vec3 = v3(0.0, 1.6, 0.0);

    pub(super) struct Driver {
        pub(super) fe: FrontEnd,
        t: f64,
        cmds: Vec<Command>,
    }

    impl Driver {
        pub(super) fn new() -> Driver {
            let mut d = Driver { fe: FrontEnd::new(Profile::default(), songs()), t: 0.0, cmds: Vec::new() };
            d.frame(MenuInput::default());
            d
        }
        /// One frame; whatever screen it leaves must not look crowded.
        pub(super) fn frame(&mut self, input: MenuInput) {
            self.t += 1.0 / 90.0;
            self.fe.update(self.t, HEAD, 0.0, &input, &mut self.cmds);
            let bad = crowding(&self.fe);
            assert!(bad.is_empty(), "{:?} is crowded: {bad:?}", self.fe.screen());
        }
        fn ray_at(&self, act: Act) -> Ray {
            let l = self.fe.layout();
            let b = &l.buttons[l.find(act).unwrap_or_else(|| panic!("{act:?} not on {:?}", self.fe.screen()))];
            let target = self.fe.pose().to_world(v3(b.rect.x, b.rect.y, 0.0));
            Ray { origin: HEAD + v3(0.2, -0.3, 0.0), dir: target - (HEAD + v3(0.2, -0.3, 0.0)) }
        }
        /// Point the right hand at a button, then pull the trigger.
        pub(super) fn click(&mut self, act: Act) {
            self.frame(MenuInput::default());
            // A setting row on another page: open its tab first.
            if let Act::Dec(k) | Act::Inc(k) | Act::Toggle(k) = act {
                if self.fe.layout().find(act).is_none() {
                    if let Some(p) = self.fe.settings_page_of(k) {
                        self.click(Act::Page(p as u8));
                    }
                }
            }
            let ray = self.ray_at(act);
            self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
            self.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
            self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        }
        pub(super) fn take(&mut self) -> Vec<Command> {
            std::mem::take(&mut self.cmds).into_iter().filter(|c| !matches!(c, Command::Feedback { .. })).collect()
        }
    }

    #[test]
    fn results_grade_lands_on_the_outro_downbeat() {
        let mut d = Driver::new();
        d.fe.song_finished(run(0, Difficulty::Normal, Grade::A, 9_000, false), &mut d.cmds);
        // Outro loop at 120 BPM (0.5 s a beat), half a beat before beat 8.
        d.fe.set_music_beat(Some((7.5, 0.5)));
        d.frame(MenuInput::default());
        let land = d.t + 0.25;
        assert!(d.fe.grade_scale().is_some_and(|s| s > 2.1), "slam starts at once: {:?}", d.fe.grade_scale());
        while d.t < land - 1e-6 {
            d.fe.set_music_beat(Some((7.5 + (d.t + 1.0 / 90.0 - (land - 0.25)) * 2.0, 0.5)));
            d.frame(MenuInput::default());
        }
        let s = d.fe.grade_scale().unwrap();
        assert!((1.0..1.08).contains(&s), "landed on beat 8 with its kick: {s}");
        // Later beats do not move the landing.
        d.fe.set_music_beat(Some((8.5, 0.5)));
        d.frame(MenuInput::default());
        assert!(d.fe.grade_scale().is_some_and(|s| (s - 1.0).abs() < 1e-4), "no kick off the beat");

        // Beat 6.0: two beats (1 s) to the bar line, hidden until the slam starts.
        d.fe.song_finished(run(0, Difficulty::Normal, Grade::A, 9_000, false), &mut d.cmds);
        d.fe.set_music_beat(Some((6.0, 0.5)));
        d.frame(MenuInput::default());
        let land = d.t + 1.0;
        d.fe.set_music_beat(None);
        while d.t + 1.0 / 90.0 < land - 0.25 {
            d.frame(MenuInput::default());
            assert_eq!(d.fe.grade_scale(), None, "waits for the downbeat");
        }
        while d.t < land {
            d.frame(MenuInput::default());
        }
        assert!(d.fe.grade_scale().is_some());

        // No music clock: the grade slams in after the wait, off the beat.
        d.fe.song_finished(run(0, Difficulty::Normal, Grade::A, 9_000, false), &mut d.cmds);
        let t0 = d.t;
        while d.t - t0 < GRADE_WAIT_SECS - 0.02 {
            d.frame(MenuInput::default());
            assert_eq!(d.fe.grade_scale(), None);
        }
        for _ in 0..30 {
            d.frame(MenuInput::default());
        }
        assert!(d.fe.grade_scale().is_some_and(|s| (s - 1.0).abs() < 1e-4), "landed without a clock");
    }

    #[test]
    fn title_to_song_select_to_play_and_results() {
        let mut d = Driver::new();
        assert_eq!(d.fe.screen(), Screen::Title);
        d.click(Act::Play);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!(d.take(), vec![Command::Preview(Some(1))]);
        d.click(Act::NextSong);
        d.click(Act::Diff(Difficulty::Hard));
        d.click(Act::Start);
        assert_eq!(d.fe.screen(), Screen::Playing);
        let c = d.take();
        assert!(c.contains(&Command::StartSong { song: 2, difficulty: Difficulty::Hard, no_fail: false, speed_pct: 100, section: None }), "{c:?}");
        assert!(c.contains(&Command::Preview(None)));
        // Pause, resume, pause, restart.
        d.fe.pause(&mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Paused);
        d.click(Act::Resume);
        assert_eq!(d.take(), vec![Command::Resume]);
        d.fe.pause(&mut d.cmds);
        d.click(Act::Restart);
        assert!(d.take().contains(&Command::StartSong { song: 2, difficulty: Difficulty::Hard, no_fail: false, speed_pct: 100, section: None }));
        // Finish with an S: 3 stars, results shown, save requested.
        d.fe.song_finished(run(2, Difficulty::Hard, Grade::S, 9_000, false), &mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Results);
        assert_eq!(d.take(), vec![Command::SaveProfile, Command::Preview(Some(2))], "save, then the outro loop");
        assert_eq!(d.fe.profile.total_stars(), 3);
        assert!(d.fe.result().unwrap().1.expert_unlocked);
        // Offset hint: mean +15.4 ms late -> +15.
        d.click(Act::ApplyOffset);
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 15);
        assert!(d.take().contains(&Command::SaveProfile));
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::ApplyOffset).unwrap()].enabled, "applied once");
        d.click(Act::Retry);
        assert!(d.take().contains(&Command::StartSong { song: 2, difficulty: Difficulty::Hard, no_fail: false, speed_pct: 100, section: None }));
    }

    #[test]
    fn locked_songs_and_expert_cannot_start() {
        let mut d = Driver::new();
        d.click(Act::Play);
        for _ in 0..2 {
            d.click(Act::NextSong);
        }
        assert_eq!(d.fe.selected_song(), 3);
        let c = d.take();
        assert_eq!(c.last(), Some(&Command::Preview(None)), "no preview for a locked song");
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::Start).unwrap()].enabled);
        // Pressing a disabled button gives denied feedback and does nothing.
        let source = d.fe.button_source(l.find(Act::Start)).unwrap();
        d.click(Act::Start);
        assert!(d.cmds.contains(&Command::Feedback { hand: Some(Hand::Right), kind: Feedback::Denied, source: Some(source) }));
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        d.click(Act::PrevSong);
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::Diff(Difficulty::Expert)).unwrap()].enabled);
        assert!(l.labels.iter().any(|x| x.text == "@ HARD"));
    }

    #[test]
    fn settings_adjust_with_repeat_and_save_on_back() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        assert_eq!(d.fe.screen(), Screen::Settings);
        let ray = d.ray_at(Act::Inc(Key::InputOffset));
        d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        d.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, true], trigger_held: [false, true], ..Default::default() });
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 1);
        // Hold for one second at 90 Hz: 0.4 s delay then every 60 ms.
        for _ in 0..90 {
            d.frame(MenuInput { rays: [None, Some(ray)], trigger_held: [false, true], ..Default::default() });
        }
        let v = d.fe.profile.settings.get(Key::InputOffset);
        assert!((10..=12).contains(&v), "repeat gave {v}");
        d.click(Act::Toggle(Key::Seated));
        assert!(d.fe.profile.settings.flag(Key::Seated));
        // Tracer colours are locked at 0 stars: + does nothing.
        d.click(Act::Inc(Key::TracerColour));
        assert_eq!(d.fe.profile.settings.get(Key::TracerColour), 0);
        d.take();
        d.click(Act::Back);
        assert_eq!(d.take(), vec![Command::SaveProfile]);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn settings_pages_hold_every_row_without_collisions_and_skip_locked_arenas() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        let pages = d.fe.settings_pages();
        assert_eq!(pages, SettingsGroup::ALL.len());
        for g in SettingsGroup::ALL {
            let n = Key::ALL.iter().filter(|&&k| SettingsGroup::of(k) == g).count();
            assert!((1..=SETTINGS_ROWS).contains(&n), "{g:?} has {n} rows");
        }
        let mut seen = Vec::new();
        for p in 0..pages {
            d.click(Act::Page(p as u8));
            let l = d.fe.layout();
            assert_no_collisions(l, &format!("settings page {}", p + 1));
            let tab = &l.buttons[l.find(Act::Page(p as u8)).unwrap()];
            assert_eq!(tab.look, ButtonLook::Selected);
            assert_eq!(tab.text, SettingsGroup::ALL[p].label());
            for k in Key::ALL {
                if l.find(Act::Inc(k)).is_some() || l.find(Act::Toggle(k)).is_some() {
                    assert_eq!(d.fe.settings_page_of(k), Some(p));
                    seen.push(k);
                }
            }
        }
        let mut want = Vec::new();
        for g in SettingsGroup::ALL {
            want.extend(Key::ALL.iter().filter(|&&k| SettingsGroup::of(k) == g));
        }
        assert_eq!(seen, want, "every row once, tab by tab");
        // ARENA: everything locked at 0 stars.
        d.click(Act::Inc(Key::Arena));
        assert_eq!(d.fe.profile.settings.get(Key::Arena), 0);
        // 30 stars open DUSK; AURORA (45) and MIDNIGHT (60) are skipped; no FC: no PURE.
        let songs = songs();
        for s in 0..5 {
            for diff in [Difficulty::Easy, Difficulty::Normal] {
                progress::record_result(&mut d.fe.profile, &songs, &run(s, diff, Grade::S, 9_000, false));
            }
        }
        d.click(Act::Inc(Key::Arena));
        d.click(Act::Inc(Key::Arena));
        assert_eq!(d.fe.profile.settings.display(Key::Arena), "DUSK");
        let mut fc = run(1, Difficulty::Hard, Grade::S, 9_000, false);
        fc.full_combo = true;
        progress::record_result(&mut d.fe.profile, &songs, &fc);
        d.click(Act::Inc(Key::Arena));
        assert_eq!(d.fe.profile.settings.display(Key::Arena), "PURE");
        d.click(Act::Dec(Key::Arena));
        assert_eq!(d.fe.profile.settings.display(Key::Arena), "DUSK");
        // Re-entering settings opens page 1.
        d.click(Act::Back);
        d.click(Act::Settings);
        assert!(d.fe.layout().find(Act::Inc(Key::InputOffset)).is_some());
    }

    #[test]
    fn the_pull_row_shows_the_live_depth_against_the_fire_point() {
        let mut d = Driver::new();
        assert!(!d.fe.wants_pull());
        d.click(Act::Settings);
        d.fe.settings_page = d.fe.settings_page_of(Key::FirePoint).unwrap();
        assert!(d.fe.wants_pull());
        d.fe.profile.settings.set(Key::FirePoint, 3);
        let (_, left, right) = HAND_COLOURS[d.fe.profile.settings.get(Key::HandColours) as usize];
        // Right end of a hand's bar, and the gold mark.
        let ends = |d: &Driver| {
            let l = d.fe.settings_layout();
            let y = l.buttons[l.find(Act::Inc(Key::FirePoint)).unwrap()].rect.y;
            [left, right, ui::GOLD].map(|c| l.fills.iter().find(|f| f.1 == c && (f.0.y - y).abs() < 0.04).map(|f| if c == ui::GOLD { f.0.x } else { f.0.x + f.0.hw }))
        };
        assert_eq!(ends(&d)[..2], [None, None], "at rest");
        d.fe.dirty = false;
        d.fe.set_pull([0.004, 0.0]);
        assert!(!d.fe.dirty, "a resting button rebuilds nothing");
        d.fe.set_pull([0.3, 0.6]);
        assert!(d.fe.dirty);
        let [l, r, gold] = ends(&d).map(|x| x.unwrap());
        assert!(l < gold && gold < r, "left short of 50%, right past it: {l} {gold} {r}");
        d.fe.set_pull([0.5, 1.0]);
        assert!((ends(&d)[0].unwrap() - gold).abs() < 1e-4, "the bar meets the mark at the fire point");
        assert_no_collisions(&d.fe.settings_layout(), "pull row");
    }

    /// Every row has its own icon and fits at each end of its range, and the
    /// strip under a value follows it.
    #[test]
    fn settings_rows_are_led_by_icons_and_show_their_level() {
        for (i, a) in Key::ALL.iter().enumerate() {
            assert!(Key::ALL[i + 1..].iter().all(|b| b.icon() != a.icon()), "{a:?} shares its icon");
            assert!(a.label().split(' ').count() <= 2, "{a:?}");
        }
        let gold = |l: &Layout<Act>, y: f32| -> Vec<Rect> {
            l.fills.iter().filter(|f| f.1 == ui::GOLD && (f.0.y - y).abs() < 0.04).map(|f| f.0).collect()
        };
        let mut d = Driver::new();
        for at_max in [false, true] {
            for k in Key::ALL {
                let (lo, hi, _, _) = k.range();
                d.fe.profile.settings.set(k, if at_max { hi } else { lo });
            }
            for p in 0..d.fe.settings_pages() {
                d.fe.settings_page = p;
                let l = d.fe.settings_layout();
                assert_no_collisions(&l, &format!("settings page {} at max {at_max}", p + 1));
                for k in d.fe.settings_rows(p) {
                    assert!(l.icons.iter().any(|m| m.icon == k.icon()), "{k:?}");
                }
            }
        }
        d.fe.settings_page = d.fe.settings_page_of(Key::MusicVolume).unwrap();
        let mut widths = Vec::new();
        for v in [0, 50, 100] {
            d.fe.profile.settings.set(Key::MusicVolume, v);
            let l = d.fe.settings_layout();
            let y = l.buttons[l.find(Act::Inc(Key::MusicVolume)).unwrap()].rect.y;
            widths.push(gold(&l, y).iter().map(|r| 2.0 * r.hw).sum::<f32>());
        }
        assert!(widths[0] == 0.0 && widths[1] > 0.1 && (widths[2] - 2.0 * widths[1]).abs() < 1e-5, "{widths:?}");
        // Two-sided: early and late fill opposite sides of the zero mark.
        d.fe.settings_page = d.fe.settings_page_of(Key::AimAngle).unwrap();
        let mut side = |v: i32| {
            d.fe.profile.settings.set(Key::AimAngle, v);
            let l = d.fe.settings_layout();
            let b = l.buttons[l.find(Act::Inc(Key::AimAngle)).unwrap()].rect;
            gold(&l, b.y).first().map(|r| r.x - 0.32)
        };
        assert!(side(-10).unwrap() < 0.0 && side(10).unwrap() > 0.0 && side(0).is_none());
    }

    /// A hand with enough shots shows its plot, clear of every label.
    #[test]
    fn results_plot_the_aim_of_hands_that_shot() {
        let fills = |shots: [u32; 2]| {
            let mut d = Driver::new();
            let mut r = run(1, Difficulty::Normal, Grade::SPlus, 8_888_888, false);
            for (h, n) in shots.into_iter().enumerate() {
                for _ in 0..n {
                    r.aim.add(hand_of(h), [1.4, 1.4]);
                }
            }
            d.click(Act::Play);
            d.click(Act::Start);
            d.fe.song_finished(r, &mut d.cmds);
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            let plot: Vec<_> = l.fills.iter().map(|f| rect_box(&f.0)).filter(|b| b.2 < -0.56 && b.1 > 0.05).collect();
            for b in &plot {
                assert!(b.0 > -l.w * 0.5 && !l.labels.iter().any(|x| overlap(*b, label_box(x))), "{b:?}");
            }
            plot.len()
        };
        let min = aim::MIN_SHOTS;
        let one = fills([min, 0]);
        assert!(one > 30, "{one}");
        assert_eq!(fills([min, min]), 2 * one);
        assert_eq!(fills([min - 1, min]), one);
        assert_eq!(fills([0, 0]), 0);
    }

    /// The grade column (stars, FAILED, practice tempo) keeps at least 4
    /// small px to the stats column beside it.
    #[test]
    fn results_grade_column_clears_the_stats() {
        let cases = [(Grade::S, 100), (Grade::F, 100), (Grade::B, 75)];
        for (grade, speed) in cases {
            let mut d = Driver::new();
            // Song 1: the tutorial (song 0) draws no stars.
            let mut r = run(1, Difficulty::Normal, grade, 9_000, false);
            r.speed_pct = speed;
            d.fe.song_finished(r, &mut d.cmds);
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            let stats: Vec<_> = l.labels.iter().filter(|x| x.align == Align::Left && (x.x - RESULTS_COL_X).abs() < 1e-6).map(label_box).collect();
            assert!(!stats.is_empty());
            for g in l.labels.iter().map(label_box).filter(|b| b.2 < RESULTS_COL_X) {
                for s in stats.iter().filter(|s| s.1 < g.3 && g.1 < s.3) {
                    assert!(s.0 - g.2 >= 4.0 * ui::SMALL_PX - 1e-4, "{grade:?} x{speed}: gap {}", s.0 - g.2);
                }
            }
            assert_no_collisions(l, "results");
        }
    }

    #[test]
    fn results_announce_new_arenas() {
        let mut d = Driver::new();
        let songs = songs();
        for s in 0..5 {
            progress::record_result(&mut d.fe.profile, &songs, &run(s, Difficulty::Easy, Grade::S, 9_000, false));
        }
        for s in 0..4 {
            progress::record_result(&mut d.fe.profile, &songs, &run(s, Difficulty::Normal, Grade::S, 9_000, false));
        }
        assert_eq!(d.fe.profile.total_stars(), 27);
        let mut r = run(4, Difficulty::Normal, Grade::S, 9_000, false);
        r.full_combo = true;
        d.fe.song_finished(r, &mut d.cmds);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        let texts: Vec<&str> = l.labels.iter().map(|x| x.text.as_str()).collect();
        // Unlocks share rows (pack_news): look inside each label.
        assert!(texts.iter().any(|t| t.contains("+ ARENA DUSK")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("+ ARENA PURE")), "{texts:?}");
        assert_no_collisions(l, "results with unlocks");
    }

    #[test]
    fn settings_screen_lists_only_host_keys() {
        let mut d = Driver::new();
        d.fe.set_visible_settings(&[Key::InputOffset, Key::Seated]);
        d.click(Act::Settings);
        let l = d.fe.layout();
        assert!(l.find(Act::Inc(Key::InputOffset)).is_some());
        assert!(l.find(Act::Inc(Key::Haptics)).is_none());
        // Two tabs (INPUT, COMFORT); AUDIO and VISUAL have no rows.
        assert_eq!(d.fe.settings_pages(), 2);
        assert_eq!(d.fe.settings_page_of(Key::Seated), Some(1));
        assert_eq!(d.fe.settings_page_of(Key::Haptics), None);
        d.click(Act::Page(1));
        let l = d.fe.layout();
        assert!(l.find(Act::Toggle(Key::Seated)).is_some());
        assert_eq!(l.buttons[l.find(Act::Page(1)).unwrap()].text, "COMFORT");
    }

    /// Plays one calibration step: taps `late_ms` after each stimulus with
    /// `jitter_ms` alternating spread, then runs the clock past the end.
    fn run_step(d: &mut Driver, late_ms: i64, jitter_ms: i64) {
        let start = d.cmds.iter().rev().find_map(|c| match c {
            Command::Calibration(CalCommand::Start { first, period, count, .. }) => Some((*first, *period, *count)),
            _ => None,
        });
        let (first, period, count) = start.expect("calibration stream requested");
        assert!(d.fe.calibration_running());
        for i in 0..count as i64 {
            let f = first + i * period + (late_ms + if i % 2 == 0 { jitter_ms } else { -jitter_ms }) * 48;
            d.fe.calibration_frame(Some(f), Some(f), &mut d.cmds);
            // A trigger edge both taps and must not press buttons.
            d.fe.calibration_tap(f);
            d.frame(MenuInput { trigger_down: [true, false], ..Default::default() });
        }
        let end = first + count as i64 * period;
        d.fe.calibration_frame(Some(end), Some(end), &mut d.cmds);
        d.frame(MenuInput::default());
        assert!(!d.fe.calibration_running());
        assert_eq!(d.cmds.last(), Some(&Command::Calibration(CalCommand::Stop)));
    }

    #[test]
    fn calibration_flow_sets_input_then_visual_offset() {
        let mut d = Driver::new();
        let l = d.fe.layout();
        assert!(l.find(Act::Calibrate).is_none(), "hidden until the host enables it");
        d.fe.set_calibration_enabled(true, 48_000);
        d.click(Act::Calibrate);
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 30, 4);
        d.click(Act::CalAccept);
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 30);
        // Visual: taps 42 ms after the flash -> visual offset 42 - 30 = 12.
        d.click(Act::CalStart);
        run_step(&mut d, 42, 2);
        let mut out = Vec::new();
        d.fe.build(&mut out);
        d.click(Act::CalAccept);
        assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), 12);
        assert!(d.fe.profile.calibrated);
        // Step 3: the host runs eight targets with the new offsets.
        d.cmds.clear();
        d.click(Act::CalStart);
        assert!(d.take().contains(&Command::Calibration(CalCommand::Verify { period: 28_800, count: 16 })));
        assert!(d.fe.verifying() && !d.fe.calibration_running());
        let mut out = Vec::new();
        d.fe.build(&mut out);
        assert!(out.is_empty(), "no panel in front of the targets");
        // Triggers during the check do not press anything.
        d.frame(MenuInput { trigger_down: [true, true], ..Default::default() });
        assert!(d.fe.pointers().iter().all(Option::is_none));
        d.fe.verify_finished(VerifyResult { errors_ms: vec![4.0, 7.0, 6.0, 5.0, 8.0, 6.0, 6.0], misses: 1 }, &mut d.cmds);
        assert_eq!(d.cmds.last(), Some(&Command::Calibration(CalCommand::Stop)));
        assert!(!d.fe.verifying());
        d.click(Act::CalShift);
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 36);
        // Applied once only.
        d.frame(MenuInput::default());
        assert!(!d.fe.layout().buttons[d.fe.layout().find(Act::CalShift).unwrap()].enabled);
        d.click(Act::CalNudge(-1));
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 34);
        assert!(d.take().contains(&Command::SettingChanged(Key::InputOffset)));
        d.click(Act::CalAccept);
        d.cmds.clear();
        d.click(Act::CalDone);
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(d.take().contains(&Command::SaveProfile));
    }

    #[test]
    fn verify_can_be_cancelled_interrupted_and_skipped() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 10, 2);
        d.click(Act::CalAccept);
        // Skipping the visual step still offers the check.
        d.click(Act::CalSkip);
        d.click(Act::CalStart);
        assert!(d.fe.verifying());
        // Focus loss: back to the step 3 intro with the stream stopped.
        d.cmds.clear();
        d.fe.interrupt_calibration(&mut d.cmds);
        assert!(!d.fe.verifying());
        assert!(d.cmds.contains(&Command::Calibration(CalCommand::Stop)));
        d.click(Act::CalStart);
        assert!(d.fe.verifying());
        // B/Y cancels to the title, stops the stream and keeps step 1.
        d.cmds.clear();
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(d.cmds.contains(&Command::Calibration(CalCommand::Stop)));
        assert!(d.cmds.contains(&Command::SaveProfile));
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 10);
        // A stale report after cancelling is ignored.
        d.fe.verify_finished(VerifyResult::default(), &mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Title);
        // Skip at step 3 finishes.
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 10, 2);
        d.click(Act::CalAccept);
        d.click(Act::CalSkip);
        d.click(Act::CalSkip);
        assert!(d.fe.layout().find(Act::CalDone).is_some());
    }

    #[test]
    fn calibration_proposals_match_saved_offsets_at_the_limits() {
        let mut seed = 17_u32;
        let mut sample = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            i64::from(seed % 501) - 250
        };
        for (click, flash) in [(-200, 50), (249, -100), (250, 0)].into_iter().chain((0..32).map(|_| (sample(), sample()))) {
            let mut d = Driver::new();
            d.fe.set_calibration_enabled(true, 48_000);
            d.fe.profile.calibrated = true;
            d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
            d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
            d.click(Act::Calibrate);
            let input = click.max(-150);
            let visual = (flash - input).clamp(-250, 150);
            for (name, delay, want) in [("INPUT", click, input), ("VISUAL", flash, visual)] {
                d.click(Act::CalStart);
                run_step(&mut d, delay, 0);
                let label = format!("{name} OFFSET {want:+} MS");
                assert!(d.fe.layout().labels.iter().any(|l| l.text == label), "{label}");
                d.click(Act::CalAccept);
                if name == "INPUT" {
                    assert_eq!(i64::from(d.fe.profile.settings.get(Key::VisualOffset)), -input);
                }
            }
            d.click(Act::CalStart);
            d.fe.verify_finished(VerifyResult { errors_ms: vec![8.0; 8], misses: 0 }, &mut d.cmds);
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            assert_eq!(l.buttons[l.find(Act::CalNudge(-1)).unwrap()].enabled, input > -150);
            assert_eq!(l.buttons[l.find(Act::CalNudge(1)).unwrap()].enabled, input < 250);
            let shift = &l.buttons[l.find(Act::CalShift).unwrap()];
            let delta = 8.min(250 - input);
            assert_eq!(shift.enabled, delta > 0);
            if shift.enabled {
                assert_eq!(shift.text, format!("SHIFT {delta:+} MS"));
                d.click(Act::CalShift);
            }
            d.click(Act::CalAccept);
            let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
            assert_eq!(p.route_offsets(AudioRoute::Bluetooth), Some(((input + delta) as i32, visual as i32)));
        }
    }

    #[test]
    fn changing_output_cannot_transfer_a_calibration_review() {
        use AudioRoute::{Bluetooth, BuiltIn};
        for stage in 0..=7 {
            let mut d = Driver::new();
            d.fe.set_calibration_enabled(true, 48_000);
            d.fe.profile.settings.set(Key::InputOffset, 18);
            d.fe.set_audio_route(Some(BuiltIn), &mut d.cmds);
            d.fe.set_audio_route(Some(Bluetooth), &mut d.cmds);
            d.click(Act::Calibrate);
            d.click(Act::CalStart);
            for step in 0..stage {
                match step {
                    0 => run_step(&mut d, 200, 2),
                    1 | 4 => d.click(Act::CalAccept),
                    2 | 5 => d.click(Act::CalStart),
                    3 => run_step(&mut d, 30, 2),
                    _ => d.fe.verify_finished(VerifyResult { errors_ms: vec![8.0; 8], misses: 0 }, &mut d.cmds),
                }
            }
            d.cmds.clear();
            d.fe.set_audio_route(None, &mut d.cmds);
            d.fe.set_audio_route(Some(Bluetooth), &mut d.cmds);
            assert!(d.cmds.is_empty());
            assert_eq!(d.fe.screen(), Screen::Calibrate);

            d.fe.set_audio_route(Some(BuiltIn), &mut d.cmds);
            assert_eq!(d.fe.screen(), Screen::Title, "stage {stage}");
            let stops = d.cmds.iter().filter(|c| **c == Command::Calibration(CalCommand::Stop)).count();
            assert_eq!(stops, usize::from(matches!(stage, 0 | 3 | 6)));
            assert_eq!(d.cmds.iter().filter(|c| **c == Command::SaveProfile).count(), 1);
            let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
            assert_eq!(p.settings.get(Key::InputOffset), 18);
            assert_eq!(p.settings.get(Key::VisualOffset), 0);
            let expected = match stage {
                0 | 1 => None,
                2..=4 => Some((200, 0)),
                _ => Some((200, -170)),
            };
            assert_eq!(p.route_offsets(Bluetooth), expected);
        }
    }

    #[test]
    fn offsets_follow_the_audio_route() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.profile.settings.set(Key::InputOffset, 20);
        d.fe.profile.settings.set(Key::VisualOffset, 5);
        // The first route ever reported adopts the existing offsets, no prompt.
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        assert_eq!(d.fe.profile.route, Some(AudioRoute::BuiltIn));
        assert!(!d.fe.route_prompt());
        // Unknown output: offsets kept as a guess, CALIBRATE flagged on title and song select.
        d.cmds.clear();
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        assert!(d.fe.route_prompt());
        assert!(d.cmds.contains(&Command::SaveProfile));
        assert_eq!(d.fe.profile.route_offsets(AudioRoute::BuiltIn), Some((20, 5)));
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 20);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "NEW AUDIO"));
        d.click(Act::Play);
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "NEW AUDIO"));
        d.click(Act::Back);
        // Unknown routes change nothing.
        d.fe.set_audio_route(None, &mut d.cmds);
        assert_eq!(d.fe.profile.route, Some(AudioRoute::Bluetooth));
        // Calibrating stores the new route's offsets and clears the prompt.
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 120, 3);
        d.click(Act::CalAccept);
        d.click(Act::CalSkip);
        d.click(Act::CalSkip);
        assert!(!d.fe.route_prompt());
        assert_eq!(d.fe.profile.route_offsets(AudioRoute::Bluetooth), Some((120, 5)));
        // Back on the speakers: their own offsets return, and the Bluetooth ones survive a save.
        d.cmds.clear();
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        assert_eq!((d.fe.profile.settings.get(Key::InputOffset), d.fe.profile.settings.get(Key::VisualOffset)), (20, 5));
        assert!(d.cmds.contains(&Command::SettingChanged(Key::InputOffset)));
        let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(p.route, Some(AudioRoute::BuiltIn));
        assert_eq!(p.route_offsets(AudioRoute::Bluetooth), Some((120, 5)));
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 120);
        assert!(!d.fe.route_prompt());
        // B/Y out of the check (step 3) keeps steps 1-2 for the new output, as SKIP does.
        d.click(Act::CalDone);
        d.fe.set_audio_route(Some(AudioRoute::Usb), &mut d.cmds);
        assert!(d.fe.route_prompt());
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 60, 3);
        d.click(Act::CalAccept);
        d.click(Act::CalSkip);
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(!d.fe.route_prompt(), "NEW AUDIO clears");
        assert_eq!(d.fe.profile.route_offsets(AudioRoute::Usb).map(|o| o.0), Some(60));
    }

    #[test]
    fn a_new_output_moves_the_picture_with_the_sound_when_the_flash_step_is_skipped() {
        for calibrated in [true, false] {
            let mut d = Driver::new();
            d.fe.set_calibration_enabled(true, 48_000);
            d.fe.profile.calibrated = calibrated;
            d.fe.profile.settings.set(Key::InputOffset, 20);
            d.fe.profile.settings.set(Key::VisualOffset, 5);
            d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
            d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
            // Sound 180 ms later than on the speakers.
            d.click(Act::Calibrate);
            d.click(Act::CalStart);
            run_step(&mut d, 200, 2);
            let texts: Vec<&str> = d.fe.layout().labels.iter().map(|l| l.text.as_str()).collect();
            assert!(["+140", "+200", "+260"].iter().all(|t| texts.contains(t)), "{texts:?}");
            assert_no_collisions(d.fe.layout(), "late output review");
            d.click(Act::CalAccept);
            d.click(Act::CalSkip);
            d.click(Act::CalSkip);
            let want = if calibrated { (200, -175) } else { (200, 5) };
            assert_eq!(d.fe.profile.route_offsets(AudioRoute::Bluetooth), Some(want));
            // Calibrating the same output again is not a new delay.
            d.click(Act::CalDone);
            d.click(Act::Calibrate);
            d.click(Act::CalStart);
            run_step(&mut d, 210, 2);
            d.click(Act::CalAccept);
            assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), want.1);
        }
    }

    #[test]
    fn uncalibrated_route_keeps_its_prompt_when_left_and_relaunched() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.profile.settings.set(Key::InputOffset, 20);
        d.fe.profile.settings.set(Key::VisualOffset, 5);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        assert!(d.fe.route_prompt());
        // Away and back without calibrating: the speaker's offsets were only a guess.
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        assert_eq!(d.fe.profile.route_offsets(AudioRoute::Bluetooth), None);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        assert!(d.fe.route_prompt(), "NEW AUDIO again");
        // Relaunch on the uncalibrated output: the prompt survives.
        let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
        let mut fe = FrontEnd::new(p, songs());
        fe.set_calibration_enabled(true, 48_000);
        assert!(fe.route_prompt());
        // A hand-set offset on the new output is kept when leaving it.
        fe.profile.settings.set(Key::InputOffset, 90);
        let mut cmds = Vec::new();
        fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut cmds);
        assert_eq!(fe.profile.route_offsets(AudioRoute::Bluetooth), Some((90, 5)));
        assert_eq!(fe.profile.settings.get(Key::InputOffset), 20);
        // A fresh profile on its first output never prompts at launch.
        let mut fresh = Profile::default();
        fresh.route = Some(AudioRoute::BuiltIn);
        let mut fe = FrontEnd::new(fresh, songs());
        fe.set_calibration_enabled(true, 48_000);
        assert!(!fe.route_prompt());
    }

    #[test]
    fn audio_faults_show_beside_the_pause_menu_and_off_offers_retry() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.click(Act::Play);
        d.click(Act::Start);
        // Stall pause: the reason and the output, no RETRY (the host reopens).
        d.fe.pause(&mut d.cmds);
        d.fe.set_audio_fault(AudioFault::Lost);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(l.labels.iter().any(|l| l.text == "AUDIO LOST" && l.colour == ui::WARN));
        assert!(l.labels.iter().any(|l| l.text == "SPEAKER"));
        assert!(l.find(Act::RetryAudio).is_none());
        assert_no_collisions(l, "pause + audio lost");
        assert_eq!(l.buttons[d.fe.default_focus().unwrap()].act, Act::Resume);
        // A lost controller is named under the menu column until it is back.
        for h in [Hand::Left, Hand::Right] {
            d.fe.set_hand_lost(Some(h));
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            let lab = l.labels.iter().find(|l| l.text.ends_with(" LOST") && l.text != "AUDIO LOST").expect("hand named");
            assert!(label_box(lab).1 > -l.h / 2.0 + 0.01, "inside the panel");
            assert_no_collisions(l, "pause + hand lost");
        }
        d.fe.set_hand_lost(None);
        d.frame(MenuInput::default());
        assert!(!d.fe.layout().labels.iter().any(|l| l.text == "RIGHT LOST"));
        // The host gave up: NO AUDIO and RETRY, clear of the menu column.
        d.fe.set_audio_fault(AudioFault::Off);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(l.labels.iter().any(|l| l.text == "NO AUDIO"));
        assert_no_collisions(l, "pause + audio off");
        let b = &l.buttons[l.find(Act::RetryAudio).expect("RETRY on pause")];
        let resume = l.buttons[l.find(Act::Resume).unwrap()].rect;
        assert!(b.enabled && b.rect.x - b.rect.hw >= resume.x + resume.hw + 0.05);
        assert!(b.rect.x + b.rect.hw <= l.w / 2.0);
        d.take();
        d.click(Act::RetryAudio);
        assert_eq!(d.take(), vec![Command::RetryAudio]);
        assert_eq!(d.fe.audio_fault(), AudioFault::Retrying);
        assert_eq!(d.fe.screen(), Screen::Paused);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::RetryAudio).unwrap()].enabled, "one retry at a time");
        // Still off: the title says so too, and RETRY works from there.
        d.fe.set_audio_fault(AudioFault::Off);
        d.click(Act::QuitSong);
        while d.fe.screen() != Screen::Title {
            d.click(Act::Back);
        }
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_no_collisions(l, "title + audio off");
        let b = &l.buttons[l.find(Act::RetryAudio).expect("NO AUDIO on title")];
        assert!(b.rect.x + b.rect.hw <= l.w / 2.0);
        for o in &l.buttons {
            if o.act != Act::RetryAudio {
                let (a, c) = (b.rect, o.rect);
                assert!(a.x - a.hw >= c.x + c.hw || a.y + a.hh <= c.y - c.hh || a.y - a.hh >= c.y + c.hh, "NO AUDIO overlaps {}", o.text);
            }
        }
        d.click(Act::RetryAudio);
        assert!(d.take().contains(&Command::RetryAudio));
        // Back: nothing on title or pause.
        d.fe.set_audio_fault(AudioFault::None);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::RetryAudio).is_none());
    }

    #[test]
    fn settings_audio_tab_calibrates_and_returns() {
        let mut d = Driver::new();
        d.click(Act::Settings);
        let audio = d.fe.settings_page_of(Key::MusicVolume).expect("audio tab");
        d.click(Act::Page(audio as u8));
        assert!(d.fe.layout().find(Act::Calibrate).is_none(), "hidden until the host enables it");
        d.click(Act::Back);
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_route(Some(AudioRoute::Wired), &mut d.cmds);
        d.click(Act::Settings);
        // Only on the AUDIO tab.
        assert_eq!(d.fe.settings_page, 0);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Calibrate).is_none());
        // An unsaved edit is saved on the way into calibration.
        d.click(Act::Dec(Key::MusicVolume));
        assert_eq!(d.fe.settings_page, audio);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        let b = &l.buttons[l.find(Act::Calibrate).expect("CALIBRATE on the AUDIO tab")];
        let back = &l.buttons[l.find(Act::Back).unwrap()];
        assert!(b.rect.y - b.rect.hh > back.rect.y + back.rect.hh + 0.02, "clears SAVE + BACK");
        assert!(crate::font::text_width(&b.text) as f32 * ui::button_px(b.rect) <= b.rect.hw * 2.0 - 0.02, "CALIBRATE text inside its button");
        for o in l.buttons.iter().filter(|o| o.act != Act::Calibrate) {
            let apart = (b.rect.x - o.rect.x).abs() >= b.rect.hw + o.rect.hw || (b.rect.y - o.rect.y).abs() >= b.rect.hh + o.rect.hh;
            assert!(apart, "CALIBRATE overlaps {:?}", o.act);
        }
        d.cmds.clear();
        d.click(Act::Calibrate);
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        assert!(d.cmds.contains(&Command::SaveProfile));
        // BACK (or B/Y) returns to the same tab, not the title.
        d.click(Act::Back);
        assert_eq!(d.fe.screen(), Screen::Settings);
        assert_eq!(d.fe.settings_page, audio);
        // The full flow (step 1, then SKIP visual and check) to DONE also returns to Settings.
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 10, 2);
        d.click(Act::CalAccept);
        d.click(Act::CalSkip);
        d.click(Act::CalSkip);
        d.click(Act::CalDone);
        assert_eq!(d.fe.screen(), Screen::Settings);
        assert_eq!(d.fe.settings_page, audio);
    }

    #[test]
    fn new_audio_mid_song_pauses_with_a_calibrate_prompt() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.click(Act::Play);
        let song = d.fe.selected_song();
        d.click(Act::Start);
        // Known route: the pause screen has no prompt.
        d.fe.pause(&mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Calibrate).is_none());
        d.click(Act::Resume);
        // Headphones plugged mid-song: the host pauses, then reports the route.
        d.fe.pause(&mut d.cmds);
        d.fe.set_audio_route(Some(AudioRoute::Wired), &mut d.cmds);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(l.labels.iter().any(|l| l.text == "NEW AUDIO") && l.labels.iter().any(|l| l.text == "WIRED"));
        assert_no_collisions(l, "pause + new audio");
        let b = &l.buttons[l.find(Act::Calibrate).expect("CALIBRATE on pause")];
        let resume = l.buttons[l.find(Act::Resume).unwrap()].rect;
        assert!(b.rect.x - b.rect.hw >= resume.x + resume.hw + 0.05, "clear of the menu column");
        assert!(b.rect.x + b.rect.hw <= l.w / 2.0);
        // RESUME stays the default; CALIBRATE ends the run and calibrates.
        assert_eq!(l.buttons[d.fe.default_focus().unwrap()].act, Act::Resume);
        d.take();
        d.click(Act::Calibrate);
        assert_eq!(d.fe.screen(), Screen::Calibrate);
        assert!(d.take().contains(&Command::QuitSong));
        // The calibration screens name the route.
        d.frame(MenuInput::default());
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "WIRED" && l.colour == ui::WARN));
        d.click(Act::CalStart);
        run_step(&mut d, 40, 3);
        d.click(Act::CalAccept);
        d.click(Act::CalSkip);
        d.click(Act::CalSkip);
        assert!(!d.fe.route_prompt());
        assert_eq!(d.fe.profile.route_offsets(AudioRoute::Wired).map(|o| o.0), Some(40));
        // DONE goes back to song select on the same song.
        d.click(Act::CalDone);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!(d.fe.selected_song(), song);
        // From the title, calibration still returns to the title.
        d.click(Act::Back);
        d.click(Act::Calibrate);
        d.click(Act::Back);
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn calibration_intros_are_demonstrations_not_prose() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.click(Act::Calibrate);
        for step in 0..2 {
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            assert_no_collisions(l, "calibration intro");
            assert!(l.labels.iter().all(|l| l.text.split_whitespace().count() <= 3), "{:?}", l.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
            assert!(l.labels.iter().any(|l| l.text.ends_with("> TRIGGER")));
            // The demo square lights on the beat and goes dark between beats.
            let lum = |d: &mut Driver, t: f64| {
                d.fe.t = t;
                let mut out = Vec::new();
                d.fe.build(&mut out);
                out.iter().filter(|q| (q.size[0] - 0.12).abs() < 1e-6).map(|q| q.colour[0] + q.colour[1] + q.colour[2]).next().unwrap()
            };
            let on = lum(&mut d, 0.005);
            let off = lum(&mut d, 0.3);
            assert!(on > 1.8 && off < 0.5, "step {step}: lit {on}, dark {off}");
            if step == 0 {
                d.click(Act::CalStart);
                run_step(&mut d, 10, 2);
                d.click(Act::CalAccept);
            }
        }
    }

    #[test]
    fn unsteady_taps_must_be_retried_and_back_cancels() {
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.click(Act::Calibrate);
        d.click(Act::CalStart);
        run_step(&mut d, 0, 60);
        let l = d.fe.layout();
        assert!(l.find(Act::CalAccept).is_none());
        assert!(l.labels.iter().any(|x| x.text == "UNEVEN"), "{:?}", l.labels);
        d.click(Act::CalRetry);
        assert!(d.fe.calibration_running());
        d.cmds.clear();
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(d.cmds.contains(&Command::Calibration(CalCommand::Stop)));
        assert_eq!(d.fe.profile.settings.get(Key::InputOffset), 0);
    }

    #[test]
    fn confirm_keeps_the_visible_action_when_the_title_changes() {
        let mut d = Driver::new();
        d.fe.focus = d.fe.layout().find(Act::Settings);
        d.fe.set_calibration_enabled(true, 48_000);
        d.frame(MenuInput { confirm: true, stick: [0.0, 1.0], ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Settings);
        d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
        assert_eq!(d.fe.focus, None, "the held stick must not navigate the new panel");
    }

    #[test]
    fn losing_focus_does_not_confirm_the_default_in_the_same_frame() {
        let mut d = Driver::new();
        d.fe.set_audio_fault(AudioFault::Off);
        d.frame(MenuInput::default());
        d.fe.focus = d.fe.layout().find(Act::RetryAudio);
        d.fe.set_audio_fault(AudioFault::None);
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
        assert_eq!(d.fe.focus, None);
        assert_eq!(d.cmds.last(), Some(&Command::Feedback { hand: None, kind: Feedback::Denied, source: None }));
        d.frame(MenuInput::default());
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Playing);
    }

    #[test]
    fn simultaneous_presses_commit_only_the_visible_choice() {
        let mut d = Driver::new();
        let source = d.fe.button_source(d.fe.layout().find(Act::Play)).unwrap();
        let rays = [Some(d.ray_at(Act::Tutorial)), Some(d.ray_at(Act::Play))];
        d.frame(MenuInput {
            rays,
            trigger_down: [true; 2],
            confirm: true,
            ..Default::default()
        });
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        let cues: Vec<_> = d.cmds.iter().filter(|c| matches!(c, Command::Feedback { .. })).collect();
        assert_eq!(cues, [&Command::Feedback { hand: Some(Hand::Right), kind: Feedback::Select, source: Some(source) }]);
        assert!(matches!(d.take().as_slice(), [Command::Preview(Some(_))]));
        d.frame(MenuInput::default());
        let mods = Some(d.ray_at(Act::Mods));
        d.frame(MenuInput {
            rays: [mods; 2],
            trigger_down: [true; 2],
            ..Default::default()
        });
        assert_eq!(d.fe.chosen_modifier(), Modifier::None.next());
        d.frame(MenuInput::default());
        let start = Some(d.ray_at(Act::Start));
        d.frame(MenuInput {
            rays: [start; 2],
            trigger_down: [true; 2],
            back: true,
            ..Default::default()
        });
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(matches!(d.take().as_slice(), [Command::Preview(None)]));
    }

    #[test]
    fn stick_focus_navigation_and_back_button() {
        let mut d = Driver::new();
        // A first launch offers the tutorial: A/X goes there, not past it.
        let l = d.fe.layout();
        assert_eq!(l.buttons[d.fe.default_focus().unwrap()].act, Act::Tutorial);
        assert!(!l.labels.iter().any(|x| x.text.contains("B/Y")), "B/Y does nothing on the title");
        // Calibrated, tutorial not done, then a new output: both are
        // offered and A/X goes to CALIBRATE first.
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.profile.calibrated = true;
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        assert!(d.fe.route_prompt());
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_eq!(l.buttons[d.fe.default_focus().unwrap()].act, Act::Calibrate, "NEW AUDIO before the tutorial");
        d.fe.set_calibration_enabled(false, 48_000);
        d.fe.profile.tutorial_done = true;
        d.fe.dirty = true; // relayout: TUTORIAL no longer offered
        d.frame(MenuInput::default());
        // Confirm with nothing focused presses the primary button.
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        d.frame(MenuInput::default());
        // Focus starts on PLAY; down-left reaches BACK via geometry.
        d.frame(MenuInput { stick: [0.0, -1.0], ..Default::default() });
        let f = d.fe.focus.unwrap();
        assert_eq!(d.fe.layout().buttons[f].act, Act::Start);
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        assert_eq!(d.fe.layout().buttons[d.fe.focus.unwrap()].act, Act::Start, "stick must re-arm");
        d.frame(MenuInput::default());
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        assert_eq!(d.fe.layout().buttons[d.fe.focus.unwrap()].act, Act::Section);
        d.frame(MenuInput::default());
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        assert_eq!(d.fe.layout().buttons[d.fe.focus.unwrap()].act, Act::Tempo);
        d.frame(MenuInput::default());
        d.frame(MenuInput { stick: [-1.0, 0.0], ..Default::default() });
        assert_eq!(d.fe.layout().buttons[d.fe.focus.unwrap()].act, Act::NoFail);
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
    }

    #[test]
    fn modifier_cycles_excludes_no_fail_on_one_life_and_lasts_through_retries() {
        let mut d = Driver::new();
        d.fe.song = 1;
        d.click(Act::Play);
        d.click(Act::NoFail);
        d.click(Act::Mods);
        d.click(Act::Mods);
        assert_eq!((d.fe.chosen_modifier(), d.fe.no_fail), (Modifier::Fade, true));
        d.click(Act::Mods);
        assert_eq!((d.fe.chosen_modifier(), d.fe.no_fail), (Modifier::OneLife, false), "1 LIFE ends NO-FAIL");
        d.click(Act::NoFail);
        assert_eq!((d.fe.chosen_modifier(), d.fe.no_fail), (Modifier::None, true), "and the other way round");
        d.click(Act::NoFail);
        d.click(Act::Mods);
        d.click(Act::Start);
        assert_eq!(d.fe.run_modifier(), Modifier::Mirror);
        let mut cmds = Vec::new();
        d.fe.pause(&mut cmds);
        assert!(d.fe.pause_layout().labels.iter().any(|l| l.text.ends_with("NORMAL MIRROR")));
        d.click(Act::Restart);
        assert_eq!((d.fe.run_modifier(), d.fe.start_is_retry()), (Modifier::Mirror, true));
        // Section practice cannot fail: 1 LIFE is dropped, the others stay.
        for (m, want) in [(Modifier::OneLife, Modifier::None), (Modifier::Fade, Modifier::Fade)] {
            (d.fe.screen, d.fe.modifier, d.fe.section) = (Screen::SongSelect, m, 1);
            d.fe.activate_quiet(Act::Start, &mut cmds);
            assert_eq!(d.fe.run_modifier(), want);
        }
        // The tutorial never takes one.
        d.fe.activate_quiet(Act::Tutorial, &mut cmds);
        assert_eq!(d.fe.run_modifier(), Modifier::None);
    }

    #[test]
    fn records_follow_the_visible_laser_then_stick_without_opening_a_chart() {
        let mut d = Driver::new();
        let song = d.fe.selected_song();
        let id = d.fe.songs[song].id;
        let mut best = clear(123_456_789);
        best.acc_bp = 10_000;
        best.plays = u32::MAX;
        best.no_fail = true;
        best.assist = true;
        d.fe.profile.insert(id, best);
        d.click(Act::Records);
        d.frame(MenuInput::default());
        let totals = d.fe.layout().clone();
        let normal = d.ray_at(Act::Record(song, Difficulty::Normal));
        let easy = d.ray_at(Act::Record(song, Difficulty::Easy));
        let rays = [Some(normal), Some(easy)];
        d.frame(MenuInput { rays, ..Default::default() });
        assert_eq!(d.fe.layout(), &totals);
        d.frame(MenuInput { rays, stick: [1.0, 0.0], ..Default::default() });
        let detail = d.fe.layout().clone();
        assert_no_collisions(&detail, "chart best");
        for value in ["123456789", "100.00%", "4294M"] {
            assert!(detail.labels.iter().any(|m| m.text == value));
        }
        for icon in [Icon::Magnet, Icon::Heart] {
            assert!(detail.icons.iter().any(|m| m.icon == icon));
        }
        assert_eq!(detail.buttons, totals.buttons);
        assert!(detail.labels.iter().any(|m| m.text == d.fe.songs[song].title.to_uppercase() && m.colour == ui::ACCENT));
        assert!(detail.icons.iter().any(|m| m.icon == Icon::Bars(2) && m.colour == ui::ACCENT));
        d.frame(MenuInput { rays, ..Default::default() });
        assert_eq!(d.fe.layout(), &detail);
        d.frame(MenuInput { rays: [None, Some(normal)], ..Default::default() });
        d.frame(MenuInput { rays, ..Default::default() });
        assert_eq!(d.fe.layout(), &totals);
        d.frame(MenuInput { rays: [Some(normal), None], ..Default::default() });
        assert_eq!(d.fe.layout(), &detail);
        d.click(Act::RecordFilter);
        d.frame(MenuInput { rays: [None, Some(normal)], ..Default::default() });
        let medals = d.fe.layout();
        assert_no_collisions(medals, "medal grid with chart best");
        assert!(medals.labels.iter().any(|m| m.text == "0/16"));
        assert!(medals.labels.iter().any(|m| m.text == "123456789"));
        assert!(medals.labels.iter().any(|m| m.text == d.fe.songs[song].title.to_uppercase() && m.colour == ui::ACCENT));
        assert_eq!(d.fe.screen(), Screen::Records);
    }

    #[test]
    fn records_show_every_chart_and_open_the_pressed_one() {
        let mut d = Driver::new();
        d.fe.songs = crate::catalogue::songs();
        let songs = d.fe.songs.clone();
        let at = |id: &str| songs.iter().position(|s| s.id == id).unwrap();
        let cell = |l: &Layout<Act>, s: usize, diff| l.buttons[l.find(Act::Record(s, diff)).unwrap()].clone();
        let fits = |l: &Layout<Act>, what: &str| {
            assert_no_collisions(l, what);
            for x in l.labels.iter().map(label_box).chain(l.buttons.iter().map(|b| rect_box(&b.rect))) {
                assert!(x.0 >= -l.w / 2.0 && x.2 <= l.w / 2.0 && x.1 >= -l.h / 2.0 && x.3 <= l.h / 2.0, "{what}: {x:?} off the panel");
            }
            for (i, a) in l.buttons.iter().enumerate() {
                assert!(l.buttons[i + 1..].iter().all(|b| !overlap(rect_box(&a.rect), rect_box(&b.rect))), "{what}: '{}' overlaps a button", a.text);
            }
        };
        assert_no_collisions(&d.fe.title_layout(), "title");
        d.click(Act::Records);
        let l = d.fe.layout().clone();
        fits(&l, "new profile");
        let (glass, courier) = (at("glasswork"), at("night-courier"));
        assert!(cell(&l, glass, Difficulty::Normal).enabled && !cell(&l, glass, Difficulty::Expert).enabled);
        assert!(!cell(&l, courier, Difficulty::Easy).enabled, "locked song");
        // The stick starts on the chart last chosen.
        assert_eq!(d.fe.default_focus(), l.find(Act::Record(d.fe.selected_song(), Difficulty::Normal)));
        // A press opens that chart as a whole song; B goes back to the title.
        d.fe.section = 2;
        d.take();
        d.click(Act::Record(glass, Difficulty::Hard));
        assert_eq!((d.fe.screen(), d.fe.selected_song(), d.fe.difficulty, d.fe.section), (Screen::SongSelect, glass, Difficulty::Hard, 0));
        assert!(d.take().contains(&Command::Preview(Some(glass))));
        d.click(Act::Back);
        d.click(Act::Records);
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
        // Everything played, at the widest numbers there can be.
        for (i, _) in songs.iter().enumerate().filter(|(_, s)| !s.tutorial) {
            for diff in Difficulty::ALL {
                let mut r = run(i, diff, Grade::SPlus, 1_526_680, false);
                r.full_combo = true;
                progress::record_result(&mut d.fe.profile, &songs, &r);
            }
        }
        d.fe.profile.record_mut("glasswork", Difficulty::Easy).unwrap().plays = 99_999;
        d.fe.profile.career.add(99_999_999, 99_999);
        d.fe.profile.career.secs = 359_999;
        d.click(Act::Records);
        let l = d.fe.layout().clone();
        fits(&l, "all played");
        for (i, _) in songs.iter().enumerate().filter(|(_, s)| !s.tutorial) {
            for diff in Difficulty::ALL {
                let b = cell(&l, i, diff);
                assert!(b.enabled && b.text == "S+" && b.look == ButtonLook::Selected && b.accent == ui::GOLD);
            }
        }
    }

    #[test]
    fn lifetime_totals_count_hits_but_no_tutorial_or_flagged_combo() {
        let mut d = Driver::new();
        let career = |d: &Driver| (d.fe.profile.career.hits, d.fe.profile.career.combo);
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::S, 10, true), &mut d.cmds);
        assert_eq!(career(&d), (0, 0), "tutorial");
        d.fe.song_finished(run(1, Difficulty::Easy, Grade::S, 10, true), &mut d.cmds);
        assert_eq!(career(&d), (17, 0), "No-Fail");
        let mut slow = run(1, Difficulty::Easy, Grade::S, 10, false);
        slow.speed_pct = 75;
        d.fe.song_finished(slow, &mut d.cmds);
        assert_eq!(career(&d), (34, 0), "practice tempo");
        d.fe.song_finished(run(1, Difficulty::Easy, Grade::S, 10, false), &mut d.cmds);
        assert_eq!(career(&d), (51, 10));
    }

    #[test]
    fn the_title_counts_medals_once_there_is_one() {
        let mut d = Driver::new();
        let medal = |l: &Layout<Act>| l.icons.iter().any(|i| i.icon == Icon::Medal);
        assert!(!medal(&d.fe.title_layout()));
        // Every medal there can be: the widest count, beside the widest stars.
        for s in 0..12 {
            for diff in Difficulty::ALL {
                d.fe.profile.add_medals(&format!("song-{s}"), diff, 15);
            }
        }
        for calibrate in [false, true] {
            d.fe.set_calibration_enabled(calibrate, 48_000);
            let l = d.fe.title_layout();
            assert!(medal(&l) && l.labels.iter().any(|x| x.text == "192"));
            assert_no_collisions(&l, "title with medals");
        }
    }

    #[test]
    fn a_new_medal_lights_on_the_results_and_the_card() {
        let mut d = Driver::new();
        let r = RunResult { modifier: Modifier::OneLife, ..crate::progress::tests::run(1, Difficulty::Normal, Grade::A, 9_000, false) };
        d.fe.song_finished(r, &mut Vec::new());
        let l = d.fe.results_layout();
        assert!(l.labels.iter().any(|x| x.text.contains("+ MEDAL 1 LIFE")) && l.labels[0].text.ends_with("- 1 LIFE"));
        assert_no_collisions(&l, "medal results");
        (d.fe.song, d.fe.difficulty) = (1, Difficulty::Normal);
        let lit = |fe: &FrontEnd| fe.select_layout().icons.iter().filter(|i| i.colour == ui::GOLD).map(|i| i.icon).collect::<Vec<_>>();
        assert_eq!(lit(&d.fe), vec![Icon::OneLife]);
        d.fe.difficulty = Difficulty::Hard;
        assert!(lit(&d.fe).is_empty(), "per difficulty");
        // The longest headers stay on the panel.
        for song in 0..d.fe.songs.len() {
            for m in Modifier::MEDALS {
                let r = RunResult { modifier: m, no_fail: m != Modifier::OneLife, assist: true, speed_pct: 75, ..crate::progress::tests::run(song, Difficulty::Expert, Grade::A, 1, false) };
                d.fe.song_finished(r, &mut Vec::new());
                let l = d.fe.results_layout();
                let b = label_box(&l.labels[0]);
                assert!(b.0 > -l.w / 2.0 && b.2 < l.w / 2.0, "{}", l.labels[0].text);
            }
        }
    }

    #[test]
    fn results_offer_the_weakest_section_and_loop_it() {
        use crate::progress::SectionAcc;
        let mut d = Driver::new();
        let secs = d.fe.sections(1);
        let mut sections = vec![SectionAcc { acc_bp: 9_900, judged: 20 }; secs.len()];
        let finish = |d: &mut Driver, sections: &[SectionAcc], m| {
            let r = RunResult { sections: sections.to_vec(), modifier: m, speed_pct: 90, ..crate::progress::tests::run(1, Difficulty::Normal, Grade::B, 8_888_888, false) };
            d.fe.song_finished(r, &mut Vec::new());
            d.frame(MenuInput::default());
        };
        finish(&mut d, &sections, Modifier::None);
        assert!(d.fe.layout().find(Act::Weakest).is_none(), "nothing to practise");
        for (i, s) in secs.iter().enumerate() {
            sections[i].acc_bp = 6_000;
            for m in [Modifier::Mirror, Modifier::OneLife] {
                for replay in [false, true] {
                    finish(&mut d, &sections, m);
                    d.fe.replay_ready = replay;
                    let l = d.fe.results_layout();
                    assert_no_collisions(&l, &s.label);
                    let b = &l.buttons[l.find(Act::Weakest).expect("practice button")];
                    assert_eq!(b.text, s.label);
                    // The strip: one block a section, a line under the weakest.
                    let strip: Vec<_> = l.fills.iter().filter(|f| (f.0.y - STRIP_Y).abs() < 1e-6).collect();
                    assert_eq!(strip.len(), secs.len());
                    assert!(strip.iter().enumerate().all(|(k, f)| (f.1 == ui::WARN) == (k == i)));
                    assert_eq!(l.fills.iter().filter(|f| f.0.y < STRIP_Y - 0.015).count(), 1);
                    assert!(l.buttons.iter().all(|b| b.rect.x.abs() + b.rect.hw <= l.w / 2.0));
                    for (k, a) in l.buttons.iter().enumerate() {
                        assert!(l.buttons[k + 1..].iter().all(|b| !overlap(rect_box(&a.rect), rect_box(&b.rect))), "buttons overlap");
                    }
                }
                d.take();
                d.click(Act::Weakest);
                assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 90, section: Some(i as u8) }));
                assert_eq!(d.fe.run_modifier(), if m == Modifier::OneLife { Modifier::None } else { m });
            }
            sections[i].acc_bp = 9_900;
        }
    }

    #[test]
    fn results_show_the_points_against_the_earlier_best() {
        let mut d = Driver::new();
        let mut finish = |score| {
            let r = RunResult { score, full_combo: true, perfect_run: true, ..crate::progress::tests::run(1, Difficulty::Normal, Grade::SPlus, 1, false) };
            d.fe.song_finished(r, &mut Vec::new());
            let l = d.fe.results_layout();
            assert_no_collisions(&l, "score difference");
            assert!(l.labels.iter().all(|x| label_box(x).2 <= l.w / 2.0));
            l.labels.iter().find(|x| x.y == 0.40).map(|x| x.text.clone())
        };
        assert_eq!(finish(1_000), None, "a first run has nothing to beat");
        assert_eq!(finish(8_888_888).as_deref(), Some("+8887888"));
        assert_eq!(finish(8_888_000).as_deref(), Some("-888"));
        assert_eq!(finish(8_888_888), None, "level");
    }

    #[test]
    fn tutorial_card_shows_no_stars_difficulties_or_no_fail() {
        let mut d = Driver::new();
        d.click(Act::Play);
        d.click(Act::Diff(Difficulty::Hard));
        while d.fe.selected_song() != 0 {
            d.click(Act::PrevSong);
        }
        let l = d.fe.layout();
        assert!(Difficulty::ALL.iter().all(|&x| l.find(Act::Diff(x)).is_none()), "no difficulty chips");
        assert!(!l.buttons[l.find(Act::NoFail).unwrap()].enabled);
        assert!(!l.labels.iter().any(|x| x.text.contains("/ 12")), "no song stars row");
        assert!(l.buttons[l.find(Act::Start).unwrap()].enabled);
        assert_no_collisions(l, "tutorial card");
        // Passing the card keeps the chosen difficulty.
        d.click(Act::NextSong);
        assert_eq!(d.fe.difficulty, Difficulty::Hard);
        d.click(Act::PrevSong);
        d.cmds.clear();
        d.click(Act::Start);
        assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { song: 0, .. })), "PLAY starts the tutorial at any chosen difficulty");
    }

    #[test]
    fn tutorial_runs_no_fail_and_marks_done() {
        let mut d = Driver::new();
        d.click(Act::Tutorial);
        assert!(d.take().contains(&Command::StartSong { song: 0, difficulty: Difficulty::Easy, no_fail: true, speed_pct: 100, section: None }));
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::B, 100, true), &mut d.cmds);
        assert!(d.fe.profile.tutorial_done);
    }

    #[test]
    fn section_chip_shows_the_practice_best_dim_under_it() {
        let mut d = Driver::new();
        d.click(Act::Play);
        let song = d.fe.selected_song();
        let id = d.fe.songs[song].id;
        let secs = d.fe.sections(song);
        assert!(secs.len() >= 2, "song {song} has sections");
        let best = |d: &Driver| d.fe.layout().labels.iter().find(|l| l.text.contains('%') && (l.y - SECTION_BEST_Y).abs() < 1e-6).map(|l| (l.text.clone(), l.colour));
        d.fe.profile.record_practice(id, Difficulty::Normal, secs[1].start_bar, secs[1].bars, 9650, true);
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(best(&d), None, "nothing for the whole song");
        d.click(Act::Section);
        assert_eq!(best(&d), None, "nothing for a section never looped");
        d.click(Act::Section);
        assert_eq!(best(&d), Some(("96.50% FC".to_string(), ui::DIM)));
        // Per difficulty.
        d.click(Act::Diff(Difficulty::Easy));
        assert_eq!(best(&d), None);
        d.click(Act::Diff(Difficulty::Normal));
        // Clear of REPLAY and the new-audio prompt.
        d.fe.set_saved_replay(&crate::profile::replay_file(id, Difficulty::Normal));
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert!(d.fe.route_prompt() && best(&d).is_some());
        assert_section_best_spaced(d.fe.layout());
        d.fe.profile.record_practice(id, Difficulty::Normal, secs[1].start_bar, secs[1].bars, 10_000, true);
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(best(&d).unwrap().0, "100.00% FC");
        assert_no_collisions(d.fe.layout(), "song select + practice best");
    }

    #[test]
    fn practice_restarts_at_the_tempo_pointed_at() {
        let mut d = Driver::new();
        d.click(Act::Play);
        d.click(Act::Mods);
        d.click(Act::Section);
        d.click(Act::Start);
        let modifier = d.fe.run_modifier();
        for speed in [75, 90, 100] {
            d.fe.pause(&mut d.cmds);
            d.frame(MenuInput::default());
            assert_no_collisions(d.fe.layout(), "practice pause");
            assert!(d.fe.layout().find(Act::RestartAt(d.fe.current_speed)).is_none());
            d.take();
            d.click(Act::RestartAt(speed));
            assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: speed, section: Some(0) }));
            assert_eq!(d.fe.run_modifier(), modifier);
            assert!(d.fe.start_is_retry());
        }
    }

    #[test]
    fn leave_a_slow_loop_for_the_full_chart() {
        let mut d = Driver::new();
        for act in [Act::Play, Act::Tempo, Act::Section, Act::Mods, Act::Start] {
            d.click(act);
        }
        d.fe.pause(&mut d.cmds);
        d.fe.set_audio_fault(AudioFault::Off);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::FullSong).is_none());
        d.fe.set_audio_fault(AudioFault::None);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.default_focus(), d.fe.layout().find(Act::Resume));
        d.take();
        d.click(Act::FullSong);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 100, section: None }));
        assert_eq!(d.fe.run_modifier(), Modifier::Mirror);
        d.fe.pause(&mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::FullSong).is_none());
        assert!(d.fe.layout().find(Act::RestartAt(75)).is_none());
    }

    #[test]
    fn section_chip_cycles_sections_and_loops_the_chosen_one() {
        let mut d = Driver::new();
        d.click(Act::Play);
        let label = |d: &Driver| d.fe.layout().buttons.iter().find(|b| b.act == Act::Section).unwrap().text.clone();
        let start = |d: &Driver| d.fe.layout().buttons.iter().find(|b| b.act == Act::Start).unwrap().text.clone();
        assert_eq!((label(&d), start(&d)), ("SECTION".to_string(), "PLAY".to_string()));
        let secs = d.fe.sections(1);
        assert!(secs.len() >= 5);
        d.take();
        d.click(Act::Section);
        assert_eq!(label(&d), secs[0].label);
        assert!(d.take().contains(&Command::Preview(Some(1))), "the preview restarts on the chosen section");
        assert_eq!(d.fe.selected_section(), Some(secs[0].clone()));
        d.click(Act::Section);
        d.click(Act::Section);
        assert_eq!((label(&d), start(&d)), (secs[2].label.clone(), "LOOP".to_string()));
        d.click(Act::Tempo);
        d.take();
        d.click(Act::Start);
        let c = d.take();
        assert!(c.contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 90, section: Some(2) }), "{c:?}");
        // Pause names the section; Restart loops the same one.
        d.fe.pause(&mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().labels.iter().any(|t| t.text.ends_with(&format!("X0.90 {}", secs[2].label))));
        d.click(Act::Restart);
        assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { section: Some(2), .. })));
        d.fe.pause(&mut d.cmds);
        d.click(Act::QuitSong);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!(label(&d), secs[2].label, "kept for the next start");
        // Cycling past the last section returns to the whole song.
        for _ in 2..secs.len() {
            d.click(Act::Section);
        }
        assert_eq!(label(&d), "SECTION");
        d.click(Act::Section);
        // Another song starts on its whole song again.
        d.click(Act::NextSong);
        assert_eq!(label(&d), "SECTION");
        // The tutorial card offers no sections and never loops one.
        while d.fe.selected_song() != 0 {
            d.click(Act::NextSong);
        }
        assert!(!d.fe.layout().buttons.iter().find(|b| b.act == Act::Section).unwrap().enabled);
        d.click(Act::Back);
        d.take();
        d.click(Act::Tutorial);
        assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { section: None, .. })));
    }

    #[test]
    fn practice_tempo_starts_slowed_and_records_nothing() {
        let mut d = Driver::new();
        d.click(Act::Play);
        let label = |d: &Driver| d.fe.layout().buttons.iter().find(|b| b.act == Act::Tempo).unwrap().text.clone();
        assert_eq!(label(&d), "TEMPO");
        d.click(Act::Tempo);
        assert_eq!(label(&d), "X0.90");
        d.click(Act::Tempo);
        assert_eq!(label(&d), "X0.75");
        d.take();
        d.click(Act::Start);
        let c = d.take();
        assert!(c.contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 75, section: None }), "{c:?}");
        // Restart keeps the run's tempo.
        d.fe.pause(&mut d.cmds);
        d.click(Act::Restart);
        assert!(d.take().contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct: 75, section: None }));
        let before = d.fe.profile.clone();
        let mut r = progress::tests::run(1, Difficulty::Normal, Grade::S, 9_000, false);
        r.speed_pct = 75;
        d.fe.song_finished(r, &mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Results);
        assert!(d.fe.profile.record_mut(d.fe.songs[1].id, Difficulty::Normal).is_none(), "no record from practice");
        assert_eq!(d.fe.profile.total_stars(), before.total_stars());
        assert!(!d.fe.result().unwrap().1.new_best);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(l.labels.iter().any(|t| t.text == "X0.75"), "tempo shown where the stars would be");
        // Back on song select the chip cycles back to full tempo; the tutorial ignores it.
        d.click(Act::ToSongSelect);
        d.click(Act::Tempo);
        assert_eq!(label(&d), "TEMPO");
        d.click(Act::Tempo);
        d.take();
        d.click(Act::Back);
        d.click(Act::Tutorial);
        assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { speed_pct: 100, .. })));
    }

    #[test]
    fn title_offers_the_tutorial_until_it_is_done() {
        let look = |d: &Driver| d.fe.layout().buttons.iter().find(|b| b.act == Act::Tutorial).unwrap().look;
        let d = Driver::new();
        assert_eq!(d.fe.screen(), Screen::Title);
        assert_eq!(look(&d), ButtonLook::Selected);
        let mut d = Driver::new();
        let mut p = Profile::default();
        p.tutorial_done = true;
        d.fe = FrontEnd::new(p, songs());
        d.frame(MenuInput::default());
        assert_eq!(look(&d), ButtonLook::Normal);
        // With calibration on, calibration is offered first.
        let mut d = Driver::new();
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(look(&d), ButtonLook::Normal, "uncalibrated: CALIBRATE is the highlighted entry");
        d.fe.profile.calibrated = true;
        d.fe.dirty = true;
        d.frame(MenuInput::default());
        assert_eq!(look(&d), ButtonLook::Selected);
    }

    #[test]
    fn tutorial_result_sets_no_records_stars_or_unlocks() {
        let mut d = Driver::new();
        let before = d.fe.profile.clone();
        let unlocked = |p: &Profile, d: &Driver| d.fe.songs.iter().filter(|s| progress::song_unlocked(p, s)).count();
        let n_unlocked = unlocked(&before, &d);
        // A strong final lesson: S grade, FC, without No-Fail.
        d.click(Act::Tutorial);
        d.take();
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::S, 900_000, false), &mut d.cmds);
        assert!(d.fe.profile.tutorial_done);
        assert_eq!(d.fe.profile.total_stars(), before.total_stars(), "no stars from the tutorial");
        assert!(d.fe.profile.record_mut(d.fe.songs[0].id, Difficulty::Easy).is_none(), "no record for the practice chart");
        assert_eq!(unlocked(&d.fe.profile, &d), n_unlocked, "nothing unlocked");
        assert_eq!(d.fe.profile.seen_unlocks, before.seen_unlocks);
        let (r, prog) = d.fe.result().unwrap();
        assert_eq!(r.score, 900_000, "results still show the lesson score");
        assert_eq!(*prog, Progress::default());
        assert_eq!(d.fe.screen(), Screen::Results);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(!l.labels.iter().any(|x| x.text == "*"), "the tutorial earns no stars, so none are drawn");
        assert!(l.labels.iter().any(|x| x.text == "FIRST LIGHT"), "header is the title only: {:?}", l.labels.iter().map(|x| &x.text).collect::<Vec<_>>());
        assert!(d.take().contains(&Command::SaveProfile), "completion is saved");

        // Lessons skipped after three tries: a failing grade still completes it.
        let mut d = Driver::new();
        d.click(Act::Tutorial);
        d.take();
        d.fe.song_finished(run(0, Difficulty::Easy, Grade::F, 0, true), &mut d.cmds);
        assert!(d.fe.profile.tutorial_done);
        assert_eq!(d.fe.profile.total_stars(), 0);
    }

    #[test]
    fn immediate_selection_plays_once_at_the_button_for_pointer_and_stick() {
        for pointer in [true, false] {
            let mut d = Driver::new();
            let mut input = MenuInput::default();
            let act = if pointer {
                input.rays[1] = Some(d.ray_at(Act::Settings));
                input.trigger_down[1] = true;
                Act::Settings
            } else {
                input.stick = [0.0, 1.0];
                input.confirm = true;
                d.fe.layout.buttons[d.fe.default_focus().unwrap()].act
            };
            let ray = d.ray_at(act);
            d.cmds.clear();
            d.frame(input);
            let mut cues = d.cmds.iter().filter_map(|c| match c {
                Command::Feedback { hand, kind, source } => Some((*hand, *kind, *source)),
                _ => None,
            });
            let (hand, kind, source) = cues.next().unwrap();
            assert_eq!((hand, kind), (pointer.then_some(Hand::Right), Feedback::Select));
            assert!((source.unwrap() - ray.origin - ray.dir).len() < 1e-5);
            assert!(cues.next().is_none());
        }
    }

    #[test]
    fn one_laser_from_the_last_trigger_hand_and_dominant_hand_first() {
        let mut d = Driver::new();
        let ray = d.ray_at(Act::Settings);
        let both = |down: [bool; 2]| MenuInput { rays: [Some(ray), Some(ray)], trigger_down: down, trigger_held: down, ..Default::default() };
        let lasers = |d: &Driver| d.fe.pointers().map(|p| p.is_some());
        let hovers = |c: &[Command]| c.iter().filter_map(|c| match c {
            Command::Feedback { hand, kind: Feedback::Hover, .. } => *hand,
            _ => None,
        }).collect::<Vec<_>>();
        d.cmds.clear();
        d.frame(both([false; 2]));
        assert_eq!(lasers(&d), [false, true], "default dominant hand is right");
        assert_eq!(hovers(&d.cmds), vec![Hand::Right], "hover tick only on the pointing hand");
        // The left trigger selects too, and the laser moves to that hand.
        d.frame(both([true, false]));
        assert_eq!(d.fe.screen(), Screen::Settings);
        d.frame(both([false; 2]));
        assert_eq!(lasers(&d), [true, false]);
        // An untracked pointing hand hands the laser to the other one.
        d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        assert_eq!(lasers(&d), [false, true]);
        // DOMINANT HAND = LEFT: the laser goes there at once and is the default.
        d.click(Act::Dec(Key::DominantHand));
        assert_eq!(d.fe.profile.settings.dominant_hand(), Hand::Left);
        d.frame(both([false; 2]));
        assert_eq!(lasers(&d), [true, false]);
        let mut fresh = FrontEnd::new(d.fe.profile.clone(), songs());
        fresh.update(0.0, HEAD, 0.0, &both([false; 2]), &mut Vec::new());
        assert_eq!(fresh.pointers().map(|p| p.is_some()), [true, false]);
    }

    #[test]
    fn every_screen_renders_inside_its_panel_and_pointer_tracks() {
        let mut d = Driver::new();
        let mut out = Vec::new();
        let mut check = |d: &mut Driver| {
            out.clear();
            d.frame(MenuInput::default());
            d.fe.build(&mut out);
            assert!(out.len() > 50, "{:?} drew {}", d.fe.screen(), out.len());
            let pose = d.fe.pose();
            let l = d.fe.layout();
            for lab in &l.labels {
                let w = crate::font::text_width(&lab.text) as f32 * lab.px;
                let x0 = match lab.align {
                    Align::Left => lab.x,
                    Align::Centre => lab.x - w / 2.0,
                    Align::Right => lab.x - w,
                };
                assert!(x0 >= -l.w / 2.0 - 1e-3 && x0 + w <= l.w / 2.0 + 1e-3, "{:?}: '{}' overflows", d.fe.screen(), lab.text);
                assert!(lab.y <= l.h / 2.0 && lab.y - 7.0 * lab.px >= -l.h / 2.0, "'{}' off panel vertically", lab.text);
            }
            for b in &l.buttons {
                let c = b.content();
                let w = crate::font::text_width(&b.text) as f32 * c.text.1;
                assert!(b.icon.is_none() || c.icon.is_some() || matches!(b.act, Act::Section | Act::Tempo), "button '{}' lost its icon", b.text);
                assert!(c.text.0 >= b.rect.x - b.rect.hw - 1e-3 && c.text.0 + w <= b.rect.x + b.rect.hw + 1e-3, "button '{}' content off its button", b.text);
                assert!(7.0 * ui::button_px(b.rect) <= b.rect.hh * 2.0, "button '{}' text too tall", b.text);
                assert!(w <= b.rect.hw * 2.0 + 1e-3, "button '{}' text too wide", b.text);
                assert!(b.rect.x.abs() + b.rect.hw <= l.w / 2.0 + 1e-3 && b.rect.y.abs() + b.rect.hh <= l.h / 2.0 + 1e-3);
            }
            for q in &out {
                assert!(q.pos.iter().all(|v| v.is_finite()));
                assert!((v3(q.pos[0], q.pos[1], q.pos[2]) - pose.centre).len() < 1.2);
            }
        };
        check(&mut d);
        d.click(Act::Play);
        check(&mut d);
        d.click(Act::Back);
        d.click(Act::Settings);
        check(&mut d);
        // Every tab, with the AUDIO tab's CALIBRATE row shown.
        d.fe.set_calibration_enabled(true, 48_000);
        for p in 0..d.fe.settings_pages() {
            d.click(Act::Page(p as u8));
            check(&mut d);
        }
        d.fe.set_calibration_enabled(false, 48_000);
        d.click(Act::Back);
        d.click(Act::Play);
        d.click(Act::Start);
        d.fe.pause(&mut d.cmds);
        check(&mut d);
        let mut r = run(1, Difficulty::Normal, Grade::SPlus, 123_456, false);
        r.full_combo = true;
        d.fe.song_finished(r, &mut d.cmds);
        check(&mut d);
        d.fe.set_replay_available(true);
        check(&mut d);
        // Laser ends on the panel when pointing at a button.
        let ray = d.ray_at(Act::Retry);
        d.frame(MenuInput { rays: [Some(ray), None], ..Default::default() });
        let (_, end, over) = d.fe.pointers()[0].unwrap();
        assert!(over);
        let (x, y, _) = d.fe.pose().hit(Ray { origin: HEAD, dir: end - HEAD }).unwrap();
        let l = d.fe.layout();
        assert_eq!(l.button_at(x, y), l.find(Act::Retry));
        // Title with a new-audio prompt, and every calibration screen.
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
        d.fe.set_audio_route(Some(AudioRoute::Usb), &mut d.cmds);
        d.click(Act::ToSongSelect);
        check(&mut d);
        d.click(Act::Back);
        check(&mut d);
        d.click(Act::Calibrate);
        check(&mut d);
        d.click(Act::CalStart);
        run_step(&mut d, 12, 2);
        check(&mut d);
        d.click(Act::CalAccept);
        check(&mut d);
        d.click(Act::CalSkip);
        check(&mut d);
        d.click(Act::CalStart);
        d.fe.verify_finished(VerifyResult { errors_ms: vec![-70.0, -12.0, 3.0, 9.0, 80.0], misses: 3 }, &mut d.cmds);
        check(&mut d);
        d.click(Act::CalAccept);
        check(&mut d);
    }

    /// Panel-space box (x0, y0, x1, y1) of a label.
    fn label_box(lab: &Label) -> (f32, f32, f32, f32) {
        let w = crate::font::text_width(&lab.text) as f32 * lab.px;
        let x0 = match lab.align {
            Align::Left => lab.x,
            Align::Centre => lab.x - w / 2.0,
            Align::Right => lab.x - w,
        };
        (x0, lab.y - 7.0 * lab.px, x0 + w, lab.y)
    }

    fn rect_box(r: &Rect) -> (f32, f32, f32, f32) {
        (r.x - r.hw, r.y - r.hh, r.x + r.hw, r.y + r.hh)
    }

    fn overlap(a: (f32, f32, f32, f32), b: (f32, f32, f32, f32)) -> bool {
        a.0 < b.2 - 1e-4 && b.0 < a.2 - 1e-4 && a.1 < b.3 - 1e-4 && b.1 < a.3 - 1e-4
    }

    /// Elements of the current screen closer than they should be. Text and
    /// icons keep 1.5 small glyph px to each other and to buttons, 1 to bars
    /// and swatches, 1.5 to the panel's edge; buttons keep 8 mm. Unlike `assert_no_collisions` this
    /// counts the results grade, which `build` draws outside the layout.
    fn crowding(fe: &FrontEnd) -> Vec<String> {
        let l = fe.layout();
        let mut text: Vec<(String, (f32, f32, f32, f32))> = l.labels.iter().map(|x| (x.text.clone(), label_box(x))).collect();
        text.extend(l.icons.iter().map(|m| {
            let s = crate::icon::SIZE as f32 * m.px;
            (format!("{:?}", m.icon), (m.x, m.y - s, m.x + s, m.y))
        }));
        if let (Screen::Results, Some((r, _))) = (fe.screen(), &fe.result) {
            text.push((format!("grade {}", r.grade.label()), label_box(&grade_label(r.grade, 1.0))));
        }
        let wide = |b: (f32, f32, f32, f32), g: f32| (b.0 - g, b.1 - g, b.2 + g, b.3 + g);
        let mut bad = Vec::new();
        for (i, (name, a)) in text.iter().enumerate().filter(|(_, t)| !t.0.is_empty()) {
            let m = 1.5 * ui::SMALL_PX;
            if a.0 < -l.w / 2.0 + m || a.2 > l.w / 2.0 - m || a.1 < -l.h / 2.0 + m || a.3 > l.h / 2.0 - m {
                bad.push(format!("'{name}' and the panel's edge"));
            }
            for (other, b) in text[i + 1..].iter().filter(|t| !t.0.is_empty()) {
                if overlap(wide(*a, 1.5 * ui::SMALL_PX), *b) {
                    bad.push(format!("'{name}' and '{other}'"));
                }
            }
            for b in l.buttons.iter().filter(|b| overlap(wide(*a, 1.5 * ui::SMALL_PX), rect_box(&b.rect))) {
                bad.push(format!("'{name}' and button '{}'", b.text));
            }
            if let Some((r, _, _)) = l.fills.iter().find(|f| overlap(wide(*a, ui::SMALL_PX), rect_box(&f.0))) {
                bad.push(format!("'{name}' and the bar at {:.3} {:.3}", r.x, r.y));
            }
        }
        for (i, a) in l.buttons.iter().enumerate() {
            for b in l.buttons[i + 1..].iter().filter(|b| overlap(wide(rect_box(&a.rect), 0.008 - 1e-4), rect_box(&b.rect))) {
                bad.push(format!("buttons '{}' and '{}'", a.text, b.text));
            }
        }
        bad
    }

    /// Every real song on a profile with the longest of everything.
    #[test]
    fn nothing_is_crowded_on_a_full_profile() {
        let songs = crate::catalogue::songs();
        let mut p = Profile { tutorial_done: true, calibrated: true, ..Default::default() };
        for s in &songs {
            for d in Difficulty::ALL {
                p.insert(s.id, crate::profile::Record { difficulty: d, chart_hash: 1, score: 1_234_560, acc_bp: 10_000, grade: Grade::SPlus, full_combo: true, no_fail: false, plays: 9, stars: 3, assist: true });
                p.add_medals(s.id, d, 15);
            }
        }
        let mut d = Driver { fe: FrontEnd::new(p, songs.clone()), t: 0.0, cmds: Vec::new() };
        d.fe.set_calibration_enabled(true, 48_000);
        d.fe.set_day(20_805);
        // Everybody at the top, with every crown and medal on the page.
        let mut top = d.fe.profile.clone();
        top.records.iter_mut().for_each(|(_, r)| r.assist = false);
        d.fe.set_players(3, [(); players::PLAYERS].map(|_| top.clone()));
        d.frame(MenuInput::default());
        d.click(Act::Players);
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "full players");
        d.click(Act::Back);
        for (done, streak) in [(false, 0), (false, 365), (true, 365)] {
            let daily = d.fe.profile.daily.as_mut().expect("a daily");
            (daily.done, daily.streak, daily.best) = (done, streak, streak);
            for fault in [AudioFault::None, AudioFault::Off] {
                d.fe.set_audio_fault(fault);
                d.fe.dirty = true;
                d.frame(MenuInput::default());
                assert_no_collisions(d.fe.layout(), "full title");
            }
        }
        for (i, s) in songs.iter().enumerate() {
            let stats = [ChartStats { notes: 900, mines: 9, nps: 10.4 }; 4];
            d.fe.set_chart_stats(i, stats, stats);
            d.fe.screen = Screen::SongSelect;
            d.fe.song = i;
            d.fe.replay_ready = true;
            for section in 0..=d.fe.sections(i).len() {
                d.fe.section = section;
                d.fe.dirty = true;
                d.frame(MenuInput::default());
                assert_no_collisions(d.fe.layout(), s.id);
            }
            let secs = d.fe.sections(i).len();
            let r = RunResult {
                score: 1_234_560,
                full_combo: true,
                timing_ms: Some((-104.0, 38.0)),
                hist: [9; progress::HIST_BINS],
                counts: [1_180, 128, 104, 12, 12, 112],
                obstacles: (18, 24),
                max_combo: 1_212,
                sections: vec![crate::progress::SectionAcc { acc_bp: 6_000, judged: 9 }; secs],
                aim: full_aim(),
                ..run(i, Difficulty::Expert, Grade::SPlus, 1_234_560, false)
            };
            d.fe.song_finished(r, &mut d.cmds);
            for replay in [false, true] {
                d.fe.set_replay_available(replay);
                d.frame(MenuInput::default());
                assert_no_collisions(d.fe.layout(), "full results");
            }
        }
    }

    fn clear(score: u64) -> crate::profile::Record {
        crate::profile::Record { difficulty: Difficulty::Normal, chart_hash: 1, score, acc_bp: 9_000, grade: Grade::A, full_combo: false, no_fail: false, plays: 1, stars: 2, assist: false }
    }

    /// Four players; the second holds `glasswork` Normal.
    fn four_players() -> Driver {
        let mut d = Driver { fe: FrontEnd::new(Profile { tutorial_done: true, calibrated: true, ..Default::default() }, crate::catalogue::songs()), t: 0.0, cmds: Vec::new() };
        d.fe.set_calibration_enabled(true, 48_000);
        let mut slots = [(); players::PLAYERS].map(|_| Profile::default());
        slots[1].tutorial_done = true;
        slots[1].settings.set(Key::DominantHand, 0);
        slots[1].insert("glasswork", clear(5_000));
        d.fe.set_players(0, slots);
        d.frame(MenuInput::default());
        d
    }

    #[test]
    fn players_keep_their_own_progress_settings_and_replays() {
        let mut d = four_players();
        let replay = d.fe.replay_file("glasswork", Difficulty::Normal);
        assert_eq!(replay, crate::profile::replay_file("glasswork", Difficulty::Normal), "the first player's files stay where they were");
        d.fe.set_saved_replay(&replay);
        d.fe.set_audio_route(Some(AudioRoute::Usb), &mut d.cmds);
        d.fe.profile.insert("glasswork", clear(4_000));
        let first = d.fe.profile.clone();
        d.click(Act::Players);
        assert_eq!(d.fe.screen(), Screen::Players);
        d.take();
        d.click(Act::Player(1));
        assert_eq!(d.take(), vec![Command::SwitchPlayer(1)], "the host saves before the swap");
        d.fe.switch_player(1, &mut d.cmds);
        assert_eq!((d.fe.player(), d.fe.screen()), (1, Screen::Title));
        assert_eq!(d.fe.profile.total_stars(), 2);
        assert_eq!(d.fe.profile.settings.dominant_hand(), Hand::Left);
        assert_eq!(d.fe.profile.route, Some(AudioRoute::Usb), "the output in use now");
        assert_eq!(d.fe.replay_file("glasswork", Difficulty::Normal), format!("p2/{replay}"));
        d.frame(MenuInput::default());
        d.click(Act::Play);
        assert!(d.fe.layout().find(Act::WatchBest).is_none(), "the first player's replay is not offered");
        d.fe.switch_player(0, &mut d.cmds);
        assert_eq!(d.fe.profile, first, "nothing lost on the way");
        // Their own card only closes the page.
        d.frame(MenuInput::default());
        d.click(Act::Players);
        d.take();
        d.click(Act::Player(0));
        assert_eq!((d.take(), d.fe.screen()), (vec![], Screen::Title));
    }

    #[test]
    fn a_slot_is_cleared_only_by_holding_its_bin() {
        let mut d = four_players();
        let theirs = players::player_file(1, &crate::profile::replay_file("glasswork", Difficulty::Normal));
        let mine = d.fe.replay_file("glasswork", Difficulty::Normal);
        d.fe.set_saved_replay(&theirs);
        d.fe.set_saved_replay(&mine);
        d.click(Act::Players);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::ClearPlayer(2)).is_none(), "nothing to clear");
        // A press, and a hold that slips off the bin, do nothing.
        let (bin, card) = (d.ray_at(Act::ClearPlayer(1)), d.ray_at(Act::Player(2)));
        d.click(Act::ClearPlayer(1));
        let hold = |ray, down| MenuInput { rays: [None, Some(ray)], trigger_down: [false, down], trigger_held: [false, true], ..Default::default() };
        d.take();
        d.frame(hold(bin, true));
        for i in 0..300 {
            d.frame(hold(if i == 60 { card } else { bin }, false));
        }
        assert_eq!(d.take(), vec![]);
        // Suspension can skip all input samples until after the deadline.
        d.frame(hold(bin, true));
        d.fe.cancel_holds();
        d.t += players::CLEAR_HOLD_SECS;
        d.frame(hold(bin, false));
        assert_eq!(d.take(), vec![]);
        // Held: once, after its time.
        let t0 = d.t;
        d.frame(hold(bin, true));
        while d.fe.hold.is_some() {
            d.frame(hold(bin, false));
        }
        assert!((d.t - t0 - players::CLEAR_HOLD_SECS).abs() < 0.05, "{}", d.t - t0);
        assert_eq!(d.take(), vec![Command::ClearPlayer(1)]);
        d.fe.clear_player(1, &mut d.cmds);
        for _ in 0..300 {
            d.frame(hold(bin, false));
        }
        assert_eq!((d.take(), d.fe.screen()), (vec![], Screen::Players));
        assert!(d.fe.layout().find(Act::ClearPlayer(1)).is_none());
        assert_eq!(d.fe.crown("glasswork", Difficulty::Normal), None);
        assert_eq!(d.fe.saved_replays, vec![mine], "only theirs");
        // With the stick and A/X, on the player's own slot: back to a first launch.
        d.fe.focus = d.fe.layout().find(Act::ClearPlayer(0));
        d.frame(MenuInput { confirm: true, confirm_held: true, ..Default::default() });
        for _ in 0..200 {
            d.frame(MenuInput { confirm_held: true, ..Default::default() });
        }
        assert_eq!(d.take(), vec![Command::ClearPlayer(0)]);
        d.fe.clear_player(0, &mut d.cmds);
        assert_eq!((d.fe.screen(), d.fe.player(), d.fe.profile.tutorial_done), (Screen::Title, 0, false));
        assert!(d.fe.saved_replays.is_empty());
    }

    #[test]
    fn the_crown_goes_to_the_best_plain_clear_once_two_have_played() {
        let mut d = four_players();
        let song = d.fe.songs.iter().position(|s| s.id == "glasswork").unwrap();
        let crown = |d: &Driver| d.fe.crown("glasswork", Difficulty::Normal);
        assert_eq!(crown(&d), Some((1, 5_000)));
        d.click(Act::Play);
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "2  5000"), "the score to beat");
        for (score, no_fail, takes) in [(4_000, false, false), (9_000, true, false), (6_000, false, true), (7_000, false, false)] {
            d.fe.song_finished(run(song, Difficulty::Normal, Grade::A, score, no_fail), &mut d.cmds);
            assert_eq!(d.fe.result().unwrap().1.crown, takes, "{score}");
            d.frame(MenuInput::default());
            assert_eq!(d.fe.layout().labels.iter().any(|l| l.text.contains("+ CROWN")), takes);
        }
        assert_eq!(crown(&d), Some((0, 7_000)));
        // Equalling the holder takes nothing.
        let mut tie = four_players();
        tie.fe.song_finished(run(song, Difficulty::Normal, Grade::A, 5_000, false), &mut tie.cmds);
        assert!(!tie.fe.result().unwrap().1.crown);
        // A headset with one player shows none.
        let mut one = four_players();
        one.fe.set_players(0, [(); players::PLAYERS].map(|_| Profile::default()));
        one.fe.profile.insert("glasswork", clear(4_000));
        assert_eq!(crown(&one), None);
    }

    fn full_aim() -> aim::AimPlot {
        let mut p = aim::AimPlot::default();
        for i in 0..60 {
            let a = i as f32;
            p.add(Hand::Left, [a.cos(), a.sin()]);
            p.add(Hand::Right, [a.cos(), a.sin()]);
        }
        p
    }

    /// The section best keeps at least 2 small glyph px to the practice row
    /// above and to everything below it that it shares columns with (review
    /// claude-w5 17:00 #4: it sat 0.8 px under SECTION, 1 px over NEW AUDIO).
    fn assert_section_best_spaced(l: &Layout<Act>) {
        let min_gap = 2.0 * ui::SMALL_PX - 1e-4;
        let best = label_box(l.labels.iter().find(|x| x.text.contains('%') && (x.y - SECTION_BEST_Y).abs() < 1e-6).expect("section best"));
        let sec = rect_box(&l.buttons[l.find(Act::Section).unwrap()].rect);
        assert!(sec.1 - best.3 >= min_gap, "SECTION to its best: {}", sec.1 - best.3);
        let below = l.buttons.iter().filter(|b| b.rect.y < sec.1).map(|b| (b.text.clone(), rect_box(&b.rect)));
        let below = below.chain(l.labels.iter().filter(|x| x.y < best.1).map(|x| (x.text.clone(), label_box(x))));
        for (text, b) in below {
            if b.0 < best.2 && best.0 < b.2 {
                assert!(best.1 - b.3 >= min_gap, "section best to '{text}': {}", best.1 - b.3);
            }
        }
        // The practice row (PLAY is the tallest) keeps the same gap to the
        // grade and accuracy rows under the difficulty chips.
        for b in l.buttons.iter().filter(|b| (b.rect.y - PRACTICE_ROW_Y).abs() < 1e-6) {
            let r = rect_box(&b.rect);
            for x in l.labels.iter().map(label_box).filter(|x| x.1 > r.3 && x.0 < r.2 && r.0 < x.2) {
                assert!(x.1 - r.3 >= min_gap, "'{}' to the row above: {}", b.text, x.1 - r.3);
            }
        }
    }

    /// No two labels overlap, no label or icon overlaps a button, a fill or
    /// the other kind.
    pub(super) fn assert_no_collisions(l: &Layout<Act>, what: &str) {
        for m in &l.icons {
            let s = crate::icon::SIZE as f32 * m.px;
            let b = (m.x, m.y - s, m.x + s, m.y);
            assert!(b.0 >= -l.w / 2.0 && b.2 <= l.w / 2.0 && b.3 <= l.h / 2.0, "{what}: {:?} off the panel", m.icon);
            assert!(l.labels.iter().all(|x| !overlap(label_box(x), b)), "{what}: {:?} under a label", m.icon);
            assert!(l.buttons.iter().all(|x| !overlap(rect_box(&x.rect), b)), "{what}: {:?} under a button", m.icon);
            assert!(l.fills.iter().all(|x| !overlap(rect_box(&x.0), b)), "{what}: {:?} under a fill", m.icon);
        }
        for (i, a) in l.labels.iter().enumerate() {
            for b in &l.labels[i + 1..] {
                assert!(!overlap(label_box(a), label_box(b)), "{what}: '{}' overlaps '{}'", a.text, b.text);
            }
            for b in &l.buttons {
                assert!(!overlap(label_box(a), rect_box(&b.rect)), "{what}: '{}' overlaps button '{}'", a.text, b.text);
            }
            for (r, _, _) in &l.fills {
                assert!(!overlap(label_box(a), rect_box(r)), "{what}: '{}' overlaps a fill at {:?}", a.text, r);
            }
        }
    }

    #[test]
    fn arena_chip_tracks_song_and_setting_beside_bpm() {
        let mut d = Driver::new();
        for arena in 0..crate::profile::ARENAS.len() {
            d.fe.profile.settings.set(Key::Arena, arena as i32);
            for song in 0..d.fe.songs.len() {
                d.fe.song = song;
                let l = d.fe.select_layout();
                let bpm = label_box(l.labels.iter().find(|lab| lab.text.contains(" BPM")).unwrap());
                let id = d.fe.songs[song].id;
                let (base, _) = progress::arena_for(&d.fe.profile, id);
                // A fresh profile has no stars and no full combo: every
                // choice but the song's own palette is locked, and the chip
                // must show what the run will use, not the raw setting.
                assert_eq!(base, crate::catalogue::arena_palette(0, id).0, "locked arena {arena} on {id}");
                let (chip, colour, _) = l.fills.iter().find(|(r, _, _)| r.y > bpm.1 && r.y < bpm.3).unwrap();
                assert_eq!(*colour, base);
                assert!(chip.x + chip.hw < bpm.0);
                assert!((chip.x - chip.hw + bpm.2).abs() < 1e-4);
                for button in &l.buttons {
                    assert!(!overlap(rect_box(chip), rect_box(&button.rect)));
                }
                assert_no_collisions(&l, "arena chip");
            }
        }
    }

    #[test]
    fn song_select_carousel_shows_both_neighbours_on_every_card() {
        carousel(songs());
        // The real cards too: longest titles, a two-tempo song.
        carousel(crate::catalogue::songs());
    }

    fn carousel(list: Vec<SongInfo>) {
        let mut d = Driver { fe: FrontEnd::new(Profile::default(), list), t: 0.0, cmds: Vec::new() };
        d.frame(MenuInput::default());
        d.click(Act::Play);
        let n = d.fe.songs.len();
        let first = d.fe.selected_song();
        for _ in 0..n {
            d.frame(MenuInput::default());
            let cur = d.fe.selected_song();
            let l = d.fe.layout();
            assert_no_collisions(l, "song select carousel");
            for (act, k, side) in [(Act::PrevSong, n - 1, -1.0f32), (Act::NextSong, 1, 1.0)] {
                let ns = d.fe.songs[(cur + k) % n];
                let b = &l.buttons[l.find(act).expect("neighbour card")];
                assert!(b.rect.x * side > 0.6, "{act:?} card on its side");
                // Swatch above the card: the neighbour's accent, grey when locked.
                let open = progress::song_unlocked(&d.fe.profile, &ns);
                let sw = l.fills.iter().find(|f| (f.0.x - b.rect.x).abs() < 1e-4).expect("swatch");
                assert_eq!(sw.1 == ns.accent, open, "{}: swatch", ns.id);
                // Under it: its stars, or a lock with the stars still needed
                // (nothing for the tutorial, which earns no stars).
                let lab = l.labels.iter().find(|x| (x.x - b.rect.x).abs() < 1e-4);
                if ns.tutorial {
                    assert!(lab.is_none(), "no stars under the tutorial card");
                    continue;
                }
                let lab = lab.expect("stars or lock");
                let want = if open {
                    format!("*{}", d.fe.profile.song_stars(ns.id))
                } else {
                    format!("@{}", ns.unlock_stars - d.fe.profile.total_stars())
                };
                assert_eq!(lab.text, want);
            }
            d.click(Act::NextSong);
            assert_eq!(d.fe.selected_song(), (cur + 1) % n);
        }
        // Round the whole list and back; both directions wrap.
        assert_eq!(d.fe.selected_song(), first);
        d.click(Act::PrevSong);
        assert_eq!(d.fe.selected_song(), (first + n - 1) % n);
    }

    #[test]
    fn song_cards_show_density_and_results_show_the_early_late_histogram() {
        let mut d = Driver::new();
        d.click(Act::Play);
        let song = d.fe.selected_song();
        assert!(!d.fe.layout().labels.iter().any(|l| l.text.ends_with("/S")), "nothing before the host has charts");
        let st = |notes, nps| ChartStats { notes, mines: 3, nps };
        d.fe.set_chart_stats(song, [st(180, 1.2), st(296, 1.9), st(540, 3.6), st(812, 5.4)], [st(170, 1.1); 4]);
        d.fe.modifier = Modifier::OneHand;
        assert!(d.fe.select_layout().labels.iter().filter(|x| x.text == "1.1/S").count() == 4, "1 HAND shows its own charts");
        d.fe.modifier = Modifier::None;
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        let dens: Vec<&str> = l.labels.iter().filter(|l| l.text.ends_with("/S")).map(|l| l.text.as_str()).collect();
        assert_eq!(dens, ["1.2/S", "1.9/S", "3.6/S", "5.4/S"]);
        let lit: Vec<&str> = l.labels.iter().filter(|l| l.text.ends_with("/S") && l.colour == ui::TEXT).map(|l| l.text.as_str()).collect();
        assert_eq!(lit, ["1.9/S"], "the chosen difficulty (Normal) is brighter");
        assert_no_collisions(l, "song select");
        // The rows from BPM down to the difficulty chips keep at least 2
        // small glyph px between them (they touched on the 5x7 renders).
        let min_gap = 2.0 * ui::SMALL_PX - 1e-4;
        let bpm = label_box(l.labels.iter().find(|x| x.text.contains(" BPM")).unwrap());
        let stars = label_box(l.labels.iter().find(|x| x.text.ends_with(" / 12")).unwrap());
        let chips = rect_box(&l.buttons[l.find(Act::Diff(Difficulty::Easy)).unwrap()].rect);
        assert!(bpm.1 - stars.3 >= min_gap, "BPM to stars: {}", bpm.1 - stars.3);
        for x in l.labels.iter().filter(|x| x.text.ends_with("/S")) {
            let b = label_box(x);
            assert!(stars.1 - b.3 >= min_gap, "stars to {}: {}", x.text, stars.1 - b.3);
            assert!(b.1 - chips.3 >= min_gap, "{} to the chips: {}", x.text, b.1 - chips.3);
        }
        d.click(Act::Diff(Difficulty::Hard));
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "3.6/S" && l.colour == ui::TEXT));

        // Results: a bar per 10 ms bin, coloured early / centre / late.
        let mut r = run(song, Difficulty::Normal, Grade::A, 50_000, false);
        for (i, h) in r.hist.iter_mut().enumerate() {
            *h = (i as u16 % 7) * 3;
        }
        r.hist[progress::HIST_BINS / 2] = 40;
        d.fe.song_finished(r.clone(), &mut d.cmds);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_eq!(l.fills.len(), progress::HIST_BINS + 2, "bars + zero tick + axis");
        let tallest = l.fills.iter().take(progress::HIST_BINS).map(|f| f.0.hh).fold(0.0, f32::max);
        assert_eq!(l.fills[progress::HIST_BINS / 2].0.hh, tallest);
        assert_eq!(l.fills[progress::HIST_BINS / 2].1, ui::TEXT);
        assert_eq!((l.fills[1].1, l.fills[progress::HIST_BINS - 1].1), (HIST_EARLY, HIST_LATE), "lit bins");
        assert!(l.fills[0].0.x < l.fills[progress::HIST_BINS - 1].0.x, "early on the left");
        assert_no_collisions(l, "results");
        d.fe.set_replay_available(true);
        assert_no_collisions(d.fe.layout(), "results + replay");
        // Failed run: FAILED label sits clear of the histogram too.
        r.grade = Grade::F;
        d.fe.song_finished(r.clone(), &mut d.cmds);
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "failed results");
        // No hits: no histogram.
        r.hist = [0; progress::HIST_BINS];
        d.fe.song_finished(r, &mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().fills.is_empty());
    }

    #[test]
    fn results_replay_button_watches_and_returns() {
        let mut d = Driver::new();
        d.fe.song_finished(run(1, Difficulty::Normal, Grade::A, 50_000, false), &mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::WatchReplay).is_none(), "no REPLAY until the host has one");
        d.fe.set_replay_available(true);
        d.click(Act::WatchReplay);
        assert_eq!(d.fe.screen(), Screen::Replay);
        assert!(d.take().contains(&Command::WatchReplay));
        let mut out = Vec::new();
        d.fe.build(&mut out);
        assert!(out.is_empty() && d.fe.pointers().iter().all(|p| p.is_none()), "nothing drawn over the replay");
        // Any trigger cuts it short.
        d.frame(MenuInput { trigger_down: [true, false], trigger_held: [true, false], ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Results);
        assert!(d.take().contains(&Command::StopReplay));
        // Or it runs to its end.
        d.click(Act::WatchReplay);
        d.fe.replay_finished(&mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::Results);
        let c = d.take();
        assert!(!c.contains(&Command::StopReplay));
        assert_eq!(c.last(), Some(&Command::Preview(Some(d.fe.result().unwrap().0.song))), "the outro loop returns");
        // Song select offers the saved best of the selected chart.
        d.click(Act::ToSongSelect);
        let song = d.fe.selected_song();
        let (id, diff) = (d.fe.songs[song].id, Difficulty::Normal);
        d.click(Act::Diff(diff));
        assert!(d.fe.layout().find(Act::WatchBest).is_none());
        d.fe.set_saved_replay(&crate::profile::replay_file(id, diff));
        d.take();
        d.click(Act::WatchBest);
        assert_eq!(d.fe.screen(), Screen::Replay);
        assert!(d.take().contains(&Command::WatchBest { song, difficulty: diff }));
        d.fe.replay_finished(&mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::SongSelect, "back where it started");
        d.click(Act::Diff(Difficulty::Easy));
        assert!(d.fe.layout().find(Act::WatchBest).is_none(), "only the selected chart's replay");
        // AUTO watches a flawless bot on the selected chart, then comes back.
        d.take();
        d.click(Act::Autoplay);
        assert_eq!(d.fe.screen(), Screen::Replay);
        assert!(d.take().contains(&Command::Autoplay { song, difficulty: Difficulty::Easy }));
        d.fe.replay_finished(&mut d.cmds);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        // Not on the tutorial (it plays its own staged chart).
        if let Some(t) = d.fe.songs.iter().position(|s| s.tutorial) {
            d.fe.song = t;
            d.fe.dirty = true;
            d.frame(MenuInput::default());
            assert!(d.fe.layout().find(Act::Autoplay).is_none(), "no AUTO on the tutorial");
        }
        // A new result hides the button until the host offers its replay.
        d.fe.song_finished(run(1, Difficulty::Normal, Grade::A, 40_000, false), &mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::WatchReplay).is_none());
    }

    fn starts(cmds: &[Command]) -> Vec<(usize, Difficulty, bool, u32)> {
        let f = |c: &Command| match c {
            Command::StartSong { song, difficulty, no_fail, speed_pct, section: None } => Some((*song, *difficulty, *no_fail, *speed_pct)),
            _ => None,
        };
        cmds.iter().filter_map(f).collect()
    }

    /// A driver with 9 stars, so the one test tour (four songs) is open.
    fn tour_driver() -> Driver {
        let mut d = Driver::new();
        for diff in [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard] {
            let r = run(1, diff, Grade::S, 10, false);
            progress::record_result(&mut d.fe.profile, &songs(), &r);
        }
        d.click(Act::Tour);
        assert_eq!(d.fe.screen(), Screen::Tour);
        d
    }

    #[test]
    fn tours_group_songs_in_unlock_order_without_a_lone_last_song() {
        let base = songs()[1];
        let of = |n: usize| -> Vec<usize> {
            let mut v = vec![songs()[0]];
            v.extend((0..n).map(|i| SongInfo { unlock_stars: i as u32, ..base }));
            tour::tours(&v).iter().map(Vec::len).collect()
        };
        assert_eq!((of(3), of(4), of(5), of(7), of(11)), (vec![3], vec![4], vec![5], vec![4, 3], vec![4, 4, 3]));
        let mut v = songs();
        v.swap(1, 4);
        assert_eq!(tour::tours(&v), vec![vec![2, 4, 3, 1]], "unlock order, no tutorial");
        // The real catalogue: every song but the tutorial, once.
        let real = crate::catalogue::songs();
        let mut all = tour::tours(&real).concat();
        all.sort_unstable();
        assert_eq!(all, (0..real.len()).filter(|&i| !real[i].tutorial).collect::<Vec<_>>());
    }

    #[test]
    fn a_tour_plays_its_songs_in_order_and_keeps_the_best() {
        let mut d = tour_driver();
        // Song-select modifiers do not leak into a tour.
        d.fe.no_fail = true;
        d.fe.speed_pct = 75;
        assert!(d.take().contains(&Command::Preview(Some(1))));
        d.click(Act::StartTour);
        for (i, song) in [1usize, 2, 3, 4].into_iter().enumerate() {
            assert_eq!(starts(&d.take()), vec![(song, Difficulty::Normal, false, 100)]);
            assert_eq!(d.fe.selected_song(), song, "results keep the song's arena");
            d.fe.pause(&mut d.cmds);
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            assert!(!l.buttons[l.find(Act::Restart).unwrap()].enabled, "one try per song");
            d.click(Act::Resume);
            d.fe.song_finished(run(song, Difficulty::Normal, Grade::A, 1_000, false), &mut d.cmds);
            d.frame(MenuInput::default());
            assert!(d.take().contains(&Command::SaveProfile));
            assert!(d.fe.layout().find(Act::Retry).is_none());
            let b = &d.fe.profile.tours[0];
            assert_eq!((b.cleared, b.score), (i as u32 + 1, 1_000 * (i as u64 + 1)), "stored after every song");
            // The last song brings the MINT tracer, once.
            let won = d.fe.result().unwrap().1.tracers_unlocked.contains(&TRACER_TOUR);
            assert_eq!((won, progress::tracer_unlocked(&d.fe.profile, TRACER_TOUR)), (i == 3, i == 3));
            if i < 3 {
                // B/Y does nothing: it must not end the tour.
                d.frame(MenuInput { back: true, ..Default::default() });
                assert_eq!(d.fe.screen(), Screen::Results);
                d.click(Act::NextTourSong);
            }
        }
        assert!(d.fe.layout().find(Act::NextTourSong).is_none(), "nothing left");
        d.click(Act::EndTour);
        assert_eq!(d.fe.screen(), Screen::Tour);
        let r = d.fe.tour_run().unwrap();
        assert!(r.over && r.new_best && r.cleared() == 4 && r.score() == 4_000);
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "4/4  4000  NEW BEST!"));
        // Every song also set its own record.
        assert!((1..=4).all(|i| d.fe.profile.record(d.fe.songs[i].id, Difficulty::Normal).is_some()));
        // Outside the tour the results screen is the usual one again.
        d.click(Act::Back);
        d.click(Act::Play);
        d.fe.no_fail = false;
        d.click(Act::Start);
        d.fe.song_finished(run(4, Difficulty::Normal, Grade::A, 1_000, false), &mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::Retry).is_some() && d.fe.layout().find(Act::EndTour).is_none());
        assert!(!d.fe.result().unwrap().1.tracers_unlocked.contains(&TRACER_TOUR));
        // An assisted tour does not count.
        d.fe.profile.tours[0].assist = true;
        assert!(!progress::tracer_unlocked(&d.fe.profile, TRACER_TOUR));
    }

    #[test]
    fn endless_chains_drops_until_it_fails_and_keeps_its_own_best() {
        use pulsefire_core::score::ScoreState;
        let mut d = tour_driver();
        d.fe.songs = crate::catalogue::songs();
        d.click(Act::Back);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        assert!(d.fe.endless_page());
        assert_no_collisions(d.fe.layout(), "endless");
        d.take();
        d.click(Act::StartTour);
        let section = |cmds: &[Command]| cmds.iter().find_map(|c| if let Command::StartSong { song, section, no_fail, .. } = c { Some((*song, section.unwrap(), *no_fail)) } else { None });
        let (song, s, no_fail) = section(&d.take()).expect("started");
        assert!(d.fe.sections(song)[usize::from(s)].label.starts_with("DROP") && !no_fail);
        assert!(!d.fe.start_is_retry(), "the first drop may recentre");
        let mut score = ScoreState::new(Difficulty::Normal, false);
        (score.score, score.perfect, score.max_combo) = (900, 40, 30);
        d.fe.endless_cleared(&score, &mut d.cmds);
        let cmds = d.take();
        assert!(cmds.contains(&Command::SaveProfile));
        assert!(section(&cmds).is_some_and(|c| c.0 != song), "another song");
        assert!(d.fe.start_is_retry() && d.fe.screen() == Screen::Playing);
        d.fe.pause(&mut d.cmds);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert!(!l.buttons[l.find(Act::Restart).unwrap()].enabled && l.labels.iter().any(|l| l.text.starts_with("2  ")));
        d.click(Act::Resume);
        (score.score, score.perfect) = (1_000, 45);
        d.fe.endless_failed(&score, &mut d.cmds);
        d.frame(MenuInput::default());
        assert_eq!(d.fe.screen(), Screen::Tour);
        let r = d.fe.endless_run().unwrap();
        assert!(r.over && r.new_best && (r.cleared, r.score) == (1, 1_000));
        assert_eq!((d.fe.profile.career.hits, d.fe.profile.career.combo), (45, 30), "hits counted once");
        assert!(!d.fe.profile.tour_cleared(), "one drop is not a whole tour");
        let back = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert_eq!(back.tours, d.fe.profile.tours);
        // The longest pause line fits its panel.
        let (long, _) = d.fe.songs.iter().enumerate().max_by_key(|(_, s)| s.title.len()).unwrap();
        let e = d.fe.endless.as_mut().unwrap();
        (e.over, e.cleared) = (false, 98);
        (d.fe.current, d.fe.current_section, d.fe.current_modifier) = (Some((long, Difficulty::Expert, false)), Some(s), Modifier::OneLife);
        let l = d.fe.pause_layout();
        assert!(l.labels.iter().all(|x| label_box(x).0 >= -l.w / 2.0 && label_box(x).2 <= l.w / 2.0), "pause line too long");
        d.fe.end_tour();
        // Quitting shows the totals too; a late report changes nothing.
        d.click(Act::StartTour);
        d.fe.endless_cleared(&score, &mut d.cmds);
        d.fe.pause(&mut d.cmds);
        (score.score, score.perfect) = (1_500, 50);
        d.fe.endless_paused(&score, &mut d.cmds);
        d.frame(MenuInput::default());
        d.click(Act::QuitSong);
        assert!(d.fe.screen() == Screen::Tour && !d.fe.endless_active());
        assert_eq!((d.fe.endless_run().unwrap().score, d.fe.profile.tours[0].score), (1_500, 1_500), "points of the drop quit in");
        assert_eq!(d.fe.profile.career.hits, 95, "hits counted once");
        d.take();
        d.fe.endless_cleared(&score, &mut d.cmds);
        assert!(d.take().is_empty());
        // Widest numbers fit.
        d.fe.profile.tours[0].assist = true;
        d.fe.profile.tours[0].score = 88_888_888;
        d.fe.endless.as_mut().unwrap().score = 88_888_888;
        d.fe.endless.as_mut().unwrap().cleared = 888;
        d.fe.endless.as_mut().unwrap().new_best = true;
        let l = d.fe.endless_layout();
        assert_no_collisions(&l, "endless totals");
        assert!(l.labels.iter().all(|x| label_box(x).0 >= -0.8 && label_box(x).2 <= 0.8 && label_box(x).1 >= -0.5));
    }

    #[test]
    fn ten_endless_drops_open_the_diamond_and_one_hand_keeps_its_own_best() {
        use crate::profile::{ENDLESS_KEY, ENDLESS_ONE_HAND_KEY, SHELL_ENDLESS, SHELL_ENDLESS_DROPS};
        use pulsefire_core::score::ScoreState;
        let mut d = tour_driver();
        d.fe.songs = crate::catalogue::songs();
        d.click(Act::Back);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        let mut score = ScoreState::new(Difficulty::Normal, false);
        let mut run = |d: &mut Driver, drops: u32| {
            d.click(Act::StartTour);
            for n in 1..=drops {
                let stage = d.fe.endless_run().unwrap().stage();
                assert_eq!(d.fe.run_modifier(), stage.modifier);
                score.score = u64::from(n) * 100;
                d.fe.endless_cleared(&score, &mut d.cmds);
            }
            let stage = d.fe.endless_run().unwrap().stage();
            d.fe.endless_failed(&score, &mut d.cmds);
            d.frame(MenuInput::default());
            stage
        };
        let shell = |d: &Driver| (progress::shell_unlocked(&d.fe.profile, SHELL_ENDLESS), d.fe.layout().labels.iter().any(|l| l.text == "+ SHELL DIAMOND"));
        // Aim assist earns no shell, and does not stand in the way of it.
        d.fe.profile.settings.set(Key::Assist, 1);
        run(&mut d, SHELL_ENDLESS_DROPS + 2);
        assert_eq!(shell(&d), (false, false));
        d.fe.profile.settings.set(Key::Assist, 0);
        run(&mut d, SHELL_ENDLESS_DROPS - 1);
        assert_eq!(shell(&d), (false, false));
        assert!(d.fe.profile.tours[0].assist, "a shorter plain run leaves the assisted best");
        assert_eq!(run(&mut d, SHELL_ENDLESS_DROPS).modifier, Modifier::None);
        assert_eq!(shell(&d), (true, true));
        assert_no_collisions(d.fe.layout(), "endless with a new shell");
        run(&mut d, SHELL_ENDLESS_DROPS);
        assert_eq!(shell(&d), (true, false), "told once");
        // 1 HAND: every drop, also where FADE would be, and a best of its own.
        d.click(Act::OneHandRuns);
        assert_no_collisions(d.fe.layout(), "endless for one hand");
        let last = run(&mut d, 9);
        assert_eq!((last.difficulty, last.modifier, last.life), (Difficulty::Expert, Modifier::OneHand, 88));
        let best = |d: &Driver, key| d.fe.profile.tour_best(key, Difficulty::Normal).map(|b| b.cleared);
        assert_eq!((best(&d, ENDLESS_KEY), best(&d, ENDLESS_ONE_HAND_KEY)), (Some(SHELL_ENDLESS_DROPS), Some(9)));
        assert!(!d.fe.profile.tour_cleared());
        assert_eq!(Profile::parse(&d.fe.profile.to_text()).unwrap().tours, d.fe.profile.tours);
        // The chosen MOD of song select is not touched.
        assert_eq!(d.fe.chosen_modifier(), Modifier::None);
    }

    #[test]
    fn a_tour_for_one_hand_stays_so_and_keeps_its_own_best() {
        let mut d = tour_driver();
        let play = |d: &mut Driver, score: u64| {
            d.click(Act::StartTour);
            for song in 1..=4 {
                let m = d.fe.run_modifier();
                d.fe.song_finished(RunResult { modifier: m, ..run(song, Difficulty::Normal, Grade::A, score, false) }, &mut d.cmds);
                assert_eq!(m == Modifier::OneHand, d.fe.tour_run().unwrap().one_hand, "song {song}");
                d.frame(MenuInput::default());
                if song < 4 {
                    d.click(Act::NextTourSong);
                }
            }
            d.click(Act::EndTour);
        };
        d.click(Act::OneHandRuns);
        assert_no_collisions(d.fe.layout(), "tour for one hand");
        play(&mut d, 500);
        assert!(d.fe.profile.tour_cleared(), "counts as a whole tour");
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "4/4  2000  NEW BEST!"));
        // Its numbers go with the button, and two hands start from nothing.
        d.click(Act::OneHandRuns);
        assert!(!d.fe.layout().labels.iter().any(|l| l.text == "2000" || l.text.starts_with("4/4")));
        play(&mut d, 300);
        let t = &d.fe.profile.tours;
        assert_eq!(t.iter().map(|b| (b.cleared, b.score)).collect::<Vec<_>>(), [(4, 2_000), (4, 1_200)]);
        assert!(t[0].songs.starts_with(crate::profile::TOUR_ONE_HAND_PREFIX) && !t[0].endless());
        assert_eq!(&Profile::parse(&d.fe.profile.to_text()).unwrap().tours, t);
        assert_eq!(d.fe.chosen_modifier(), Modifier::None, "the MOD of song select is not touched");
    }

    #[test]
    fn a_failed_song_or_quit_ends_the_tour() {
        let mut d = tour_driver();
        d.click(Act::StartTour);
        d.fe.song_finished(run(1, Difficulty::Normal, Grade::B, 700, false), &mut d.cmds);
        d.click(Act::NextTourSong);
        d.fe.song_finished(run(2, Difficulty::Normal, Grade::F, 50, false), &mut d.cmds);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::NextTourSong).is_none(), "a fail ends it");
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Tour);
        let best = d.fe.profile.tours[0].clone();
        assert_eq!((best.cleared, best.score), (1, 750), "points before the fail count");
        // A worse tour, quit from pause: totals shown, best kept.
        d.click(Act::StartTour);
        d.fe.song_finished(run(1, Difficulty::Normal, Grade::B, 300, false), &mut d.cmds);
        d.click(Act::NextTourSong);
        d.fe.pause(&mut d.cmds);
        d.take();
        d.click(Act::QuitSong);
        assert_eq!(d.fe.screen(), Screen::Tour);
        assert!(d.take().contains(&Command::QuitSong));
        let r = d.fe.tour_run().unwrap();
        assert!(r.over && !r.new_best && r.score() == 300);
        assert_eq!(d.fe.profile.tours, vec![best]);
    }

    #[test]
    fn locked_tours_cannot_start_and_every_tour_screen_fits() {
        let mut d = Driver::new();
        d.fe.songs = crate::catalogue::songs();
        d.click(Act::Tour);
        d.take();
        d.click(Act::StartTour);
        assert!(starts(&d.take()).is_empty() && d.fe.screen() == Screen::Tour, "no stars: a song is locked");
        for stars in [false, true] {
            if stars {
                for (i, s) in crate::catalogue::songs().iter().enumerate().filter(|(_, s)| !s.tutorial) {
                    for diff in Difficulty::ALL {
                        let r = run(i, diff, Grade::SPlus, 1_526_680, false);
                        progress::record_result(&mut d.fe.profile, &crate::catalogue::songs(), &r);
                    }
                    assert!(d.fe.profile.song_stars(s.id) == 12);
                }
            }
            for t in 0..tour::tours(&d.fe.songs).len() {
                assert_eq!(d.fe.tour, t);
                assert_no_collisions(&d.fe.tour_layout(), "tour");
                if stars {
                    d.fe.difficulty = Difficulty::Expert;
                    d.fe.dirty = true;
                    d.click(Act::StartTour);
                    let list = d.fe.tour_run().unwrap().songs.clone();
                    for &s in &list {
                        let mut r = run(s, Difficulty::Expert, Grade::SPlus, 1_526_680, false);
                        r.assist = true;
                        d.fe.song_finished(r, &mut d.cmds);
                        assert_no_collisions(&d.fe.results_layout(), "tour results");
                        for lab in &d.fe.results_layout().labels {
                            assert!(label_box(lab).0 >= -0.8 && label_box(lab).2 <= 0.8, "'{}' off the panel", lab.text);
                        }
                        d.click(if s == *list.last().unwrap() { Act::EndTour } else { Act::NextTourSong });
                    }
                    let l = d.fe.tour_layout();
                    assert_no_collisions(&l, "tour totals");
                    assert!(l.labels.iter().all(|x| label_box(x).0 >= -0.8 && label_box(x).2 <= 0.8 && label_box(x).1 >= -0.5));
                }
                d.click(Act::NextTour);
            }
            assert!(d.fe.endless_page());
            assert_no_collisions(&d.fe.endless_layout(), "endless");
            d.click(Act::NextTour);
        }
    }

    #[test]
    fn panel_follows_when_player_turns_away() {
        let mut d = Driver::new();
        let c0 = d.fe.pose().centre;
        d.fe.update(1.0, HEAD, 0.5, &MenuInput::default(), &mut d.cmds);
        assert_eq!(d.fe.pose().centre, c0, "small turns keep the panel still");
        d.fe.update(1.1, HEAD, 1.5, &MenuInput::default(), &mut d.cmds);
        assert!((d.fe.pose().yaw - 1.5).abs() < 1e-6);
    }

    #[test]
    fn the_daily_pick_is_stable_for_the_day_and_never_repeats_the_song() {
        let mut d = Driver::new();
        assert!(d.fe.layout().find(Act::Daily).is_none(), "no clock, no DAILY");
        d.fe.set_day(0);
        assert!(d.fe.profile.daily.is_none());
        // Everything unlocked: three stars on each difficulty of song 1 is 9, enough here.
        let mut d = tour_driver();
        let (mut songs_seen, mut mods) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        let mut last = String::new();
        for day in 20_000..20_060 {
            d.fe.set_day(day);
            let pick = d.fe.profile.daily.clone().unwrap();
            assert_ne!(pick.song, last, "day {day}");
            d.fe.set_day(day);
            d.fe.set_day(day - 1);
            assert_eq!(d.fe.profile.daily, Some(pick.clone()), "same day, or one back");
            songs_seen.insert(pick.song.clone());
            mods.insert(pick.modifier.medal_bit());
            last = pick.song;
        }
        assert_eq!((songs_seen.len(), mods.len()), (4, 5), "every unlocked song and modifier comes up");
        // A clock set far ahead and then corrected starts over.
        d.fe.set_day(20_000);
        assert_eq!(d.fe.profile.daily.as_ref().map(|x| x.day), Some(20_000));
    }

    #[test]
    fn daily_opens_its_run_and_a_plain_clear_extends_the_streak_once() {
        let mut d = Driver::new();
        let day = (20_000..).find(|&n| {
            d.fe.profile.daily = None;
            d.fe.set_day(n);
            d.fe.profile.daily.as_ref().unwrap().modifier == Modifier::OneLife
        });
        let day = day.unwrap();
        d.frame(MenuInput::default());
        assert_no_collisions(d.fe.layout(), "title with daily");
        d.fe.no_fail = true;
        d.fe.speed_pct = 75;
        d.click(Act::Daily);
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        let pick = d.fe.profile.daily.clone().unwrap();
        assert_eq!((d.fe.songs[d.fe.song].id, d.fe.modifier, d.fe.no_fail, d.fe.speed_pct), (pick.song.as_str(), Modifier::OneLife, false, 100));
        assert_no_collisions(d.fe.layout(), "daily song select");
        let song = d.fe.song;
        let good = RunResult { modifier: Modifier::OneLife, ..run(song, Difficulty::Easy, Grade::B, 8_000, false) };
        let finish = |d: &mut Driver, r: RunResult| {
            d.fe.song_finished(r, &mut Vec::new());
            d.fe.result().unwrap().1.daily
        };
        // Wrong modifier, No-Fail, assist, slowed, failed: none count.
        for r in [
            RunResult { modifier: Modifier::None, ..good.clone() },
            RunResult { no_fail: true, ..good.clone() },
            RunResult { assist: true, ..good.clone() },
            RunResult { speed_pct: 90, ..good.clone() },
            RunResult { grade: Grade::F, ..good.clone() },
        ] {
            assert_eq!(finish(&mut d, r), None);
        }
        assert_eq!(finish(&mut d, good.clone()), Some(1));
        assert_no_collisions(&d.fe.results_layout(), "daily results");
        assert_eq!(finish(&mut d, good), None, "once a day");
        // The next day keeps the streak until it is missed.
        d.fe.set_day(day + 1);
        let x = d.fe.profile.daily.clone().unwrap();
        assert_eq!((x.done, x.streak), (false, 1));
        assert_no_collisions(&d.fe.title_layout(), "title with a streak");
        d.fe.set_day(day + 2);
        assert_eq!(d.fe.profile.daily.as_ref().unwrap().streak, 0);
    }

    #[test]
    fn seven_daily_days_unlock_a_tracer_that_a_missed_day_keeps() {
        let mut d = tour_driver();
        let mut won = Vec::new();
        for day in 20_000..20_007 {
            d.fe.set_day(day);
            let pick = d.fe.profile.daily.clone().unwrap();
            let song = d.fe.songs.iter().position(|s| s.id == pick.song).unwrap();
            let r = RunResult { modifier: pick.modifier, ..run(song, Difficulty::Easy, Grade::B, 8_000, false) };
            d.fe.song_finished(r, &mut d.cmds);
            won.push(d.fe.result().unwrap().1.tracers_unlocked.contains(&TRACER_STREAK));
        }
        assert_eq!(won, [false, false, false, false, false, false, true]);
        d.fe.set_day(20_020);
        let x = d.fe.profile.daily.clone().unwrap();
        assert_eq!((x.streak, x.best), (0, 7));
        assert!(progress::tracer_unlocked(&d.fe.profile, TRACER_STREAK));
    }

    #[test]
    fn rewards_show_what_they_ask_for_and_put_on_the_open_ones() {
        let mut d = Driver::new();
        let fits = |l: &Layout<Act>, what: &str| {
            assert_no_collisions(l, what);
            for x in l.labels.iter().map(label_box).chain(l.buttons.iter().map(|b| rect_box(&b.rect))) {
                assert!(x.0 >= -l.w / 2.0 && x.2 <= l.w / 2.0 && x.1 >= -l.h / 2.0 && x.3 <= l.h / 2.0, "{what}: {x:?} off the panel");
            }
            for b in &l.buttons {
                let w = crate::font::text_width(&b.text) as f32 * b.content().text.1;
                assert!(w <= 2.0 * b.rect.hw && 7.0 * b.content().text.1 < 2.0 * b.rect.hh, "{what}: '{}' too big", b.text);
            }
        };
        d.click(Act::Rewards);
        fits(d.fe.layout(), "nothing earned");
        let enabled = |d: &Driver, a| d.fe.layout().buttons[d.fe.layout().find(a).unwrap()].enabled;
        assert!(enabled(&d, Act::Equip(Key::TracerColour, 0)) && !enabled(&d, Act::Equip(Key::TracerColour, 1)));
        d.take();
        d.click(Act::Equip(Key::TracerColour, 1));
        d.click(Act::Equip(Key::Shell, 0));
        assert_eq!(d.take(), vec![], "locked, and already on");
        d.click(Act::Back);
        assert_eq!(d.take(), vec![], "nothing to save");
        // Every reward earned, at the widest counts.
        for (i, s) in songs().iter().enumerate().skip(1) {
            for diff in Difficulty::ALL {
                let r = RunResult { full_combo: true, ..run(i, diff, Grade::SPlus, 1_000, false) };
                progress::record_result(&mut d.fe.profile, &songs(), &r);
                d.fe.profile.add_medals(s.id, diff, 7);
            }
        }
        let mut extra = d.fe.profile.records[0].1;
        for id in ["a", "b", "c", "d"] {
            for diff in Difficulty::ALL {
                extra.difficulty = diff;
                d.fe.profile.insert(id, extra);
            }
        }
        d.fe.profile.record_tour(crate::profile::TourBest { songs: "a".into(), difficulty: Difficulty::Easy, cleared: 1, score: 1, assist: false });
        d.fe.profile.record_tour(crate::profile::TourBest { songs: crate::profile::ENDLESS_KEY.into(), difficulty: Difficulty::Easy, cleared: 10, score: 1, assist: false });
        d.fe.set_day(20_000);
        d.fe.profile.daily.as_mut().unwrap().best = 999;
        d.click(Act::Rewards);
        fits(d.fe.layout(), "all earned");
        assert!(d.fe.layout().buttons.iter().all(|b| b.enabled));
        d.take();
        for (k, n) in [(Key::TracerColour, TRACER_COLOURS.len()), (Key::Shell, SHELLS.len()), (Key::Arena, ARENAS.len())] {
            d.click(Act::Equip(k, n as u8 - 1));
            assert_eq!(d.take(), vec![Command::SettingChanged(k)]);
            assert_eq!(d.fe.profile.settings.get(k), n as i32 - 1);
        }
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Title);
        assert!(d.take().contains(&Command::SaveProfile));
    }

    #[test]
    fn rewards_preview_follows_the_pointer_and_arenas_wait() {
        let mut d = Driver::new();
        assert_eq!(d.fe.reward_preview(), None);
        d.click(Act::Rewards);
        let show = |d: &Driver| d.fe.reward_preview().map(|r| (r.tracer, r.shell, r.arena)).unwrap();
        (0..60).for_each(|_| d.frame(MenuInput::default()));
        assert_eq!(show(&d), (0, 0, None), "what is on");
        // Locked rows show too, one column at a time, and nothing is put on.
        d.click(Act::Equip(Key::TracerColour, 3));
        assert_eq!(show(&d), (3, 0, None));
        let r = d.fe.reward_preview().unwrap();
        assert!(r.shot_first && d.t - r.since < 0.1, "starts over on a new row");
        d.click(Act::Equip(Key::Shell, 2));
        assert_eq!(show(&d), (0, 2, None));
        assert!(!d.fe.reward_preview().unwrap().shot_first);
        // The arena only after the pointer has rested on it.
        d.click(Act::Equip(Key::Arena, 2));
        assert_eq!(show(&d), (0, 0, None));
        let ray = d.ray_at(Act::Equip(Key::Arena, 2));
        (0..60).for_each(|_| d.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() }));
        assert_eq!(show(&d), (0, 0, Some(2)));
        assert_eq!(d.fe.profile.settings.get(Key::Arena), 0);
        d.click(Act::Back);
        assert_eq!(d.fe.reward_preview(), None);
        d.click(Act::Rewards);
        assert_eq!(show(&d).2, None);
    }

    #[test]
    fn play_time_counts_runs_and_not_menus_or_sleep() {
        let mut d = Driver::new();
        (0..900).for_each(|_| d.frame(MenuInput::default()));
        assert_eq!(d.fe.profile.career.secs, 0);
        d.click(Act::Play);
        d.click(Act::Start);
        (0..910).for_each(|_| d.frame(MenuInput::default()));
        d.t += 600.0;
        d.frame(MenuInput::default());
        assert_eq!(d.fe.profile.career.secs, 10);
    }
}

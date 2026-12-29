//! Front-end state machine: title, song select, settings, pause and results
//! (GAME_DESIGN §7 "Menus"). The host feeds pointer rays, trigger edges and
//! stick input once per frame and receives `Command`s; gameplay itself is
//! the host's job while the screen is `Playing`.
//!
//! Responsiveness: a trigger edge activates the hovered button in the same
//! `update` call and the select feedback is emitted at once; nothing waits
//! for an animation.

use pulsefire_core::modifier::Modifier;
use crate::calib::{self, CalCommand, Calibration, Step};
use crate::icon::{self, Icon};
pub use grade::Tally;
use crate::profile::{Key, Profile, ARENAS, ARENA_MISSIONS, BLASTERS, BLASTER_TOUR, HAND_COLOURS, SHELLS, SHELL_MISSIONS, TRACER_COLOURS, TRACER_STREAKS, TRACER_TOUR};
use crate::progress::{self, ChartStats, Progress, RunResult, SongInfo};
use crate::ui::{self, Align, ButtonLook, ButtonState, Label, Layout, PanelPose, Quad, Rect};
use crate::{missions, practice};
use pulsefire_core::calibration::AudioRoute;
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::knobs::Knob;
use pulsefire_core::score::Grade;

mod calibration;
pub mod daily;
pub mod endless;
mod grade;
mod guide;
mod held;
mod lab;
mod mission_rows;
mod next;
pub mod players;
mod presses;
mod edge;
mod fill_steps;
mod flip;
mod tabs;
mod recall;
mod retrace;
mod records;
mod replay;
mod rewards;
mod results_front;
mod results_news;
mod results_plots;
mod routes;
mod settings_pages;
mod settings_strip;
mod sync;
mod timing;
use timing::OffsetAdvice;
pub use held::HOLD_SECS;
pub use routes::route_label;
pub use rewards::RewardPreview;
pub mod tour;
pub mod weekly;
pub use tour::TourRun;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Title,
    /// First launch: STAND or SIT (`guide.rs`).
    Welcome,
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
    /// First launch: play seated, or standing.
    Posture(bool),
    Tutorial,
    TutorialOneHand,
    Settings,
    PrevSong,
    NextSong,
    Diff(Difficulty),
    NoFail,
    /// Song select: cycle the run modifier (none, MIRROR, FADE, 1 LIFE, 1 HAND).
    Mods,
    /// Song select: cycle the practice tempo (x1.00 -> x0.90 -> x0.75).
    Tempo,
    ResetPractice,
    /// Song select: cycle section practice (whole song -> each section).
    Section,
    /// Jump within the practice grid (zero based).
    JumpSection(usize),
    Start,
    Back,
    Resume,
    Restart,
    SitRestart,
    RestartAt(u32),
    FullSong,
    QuitSong,
    Retry,
    ToSongSelect,
    ApplyOffset,
    /// Results: the plots and counts behind the grade, and back.
    Details,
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
    /// LAB (`lab.rs`): open or close it, show a page, turn a knob up or
    /// down, and try it against its default.
    Lab,
    LabPage(u8),
    LabTurn(Knob, bool),
    LabAb(Knob),
    /// Results: loop the section that went worst.
    Weakest,
    /// Results: the step offered after this run (`next.rs`).
    NextStep,
    /// Title: open the tour screen.
    Tour,
    /// Title: open the records grid.
    Records,
    RecordFilter,
    Crowns,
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
    /// Players: delete slot `n`, once held down for `held::HOLD_SECS`.
    ClearPlayer(u8),
    PrevTour,
    NextTour,
    StartTour,
    /// TOUR and ENDLESS for one hand, on or off.
    OneHandRuns,
    /// Tour screen: the WEEKLY modifier on the week's tour, on or off.
    WeeklyMod,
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
    /// The stick pushed against the end of a list: focus stays put.
    Edge,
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
    /// Results: a sound of the count, the grade, a star or the news.
    Tally(Tally),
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
    /// LAB turned a knob: for the log.
    Knob { knob: Knob, from: f32, to: f32 },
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
const LASER_LEN: f32 = 3.0;
/// Most settings rows one tab may hold: tall rows are easy pointer
/// targets at 2.3 m, and the panel fits this many under the tabs.
pub const SETTINGS_ROWS: usize = 8;

/// Settings tabs (GAME_DESIGN §7 Settings, its seven groups folded into
/// five one-word tabs). A tab is shown when the host shows any of its rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsGroup {
    /// Hand, fire button, aim angle, timing offsets, aim assist.
    Input,
    /// Approach speed, ms numbers, brightness, colours, arena, shell.
    Visual,
    /// Seated, obstacles, recentre, motion, ride speed, floor.
    Comfort,
    /// Volumes and haptics.
    Audio,
    /// Refresh rate, performance HUD, judge overlay.
    System,
}

impl SettingsGroup {
    pub const ALL: [SettingsGroup; 5] =
        [SettingsGroup::Input, SettingsGroup::Visual, SettingsGroup::Comfort, SettingsGroup::Audio, SettingsGroup::System];

    pub fn label(self) -> &'static str {
        match self {
            SettingsGroup::Input => "INPUT",
            SettingsGroup::Visual => "VISUAL",
            SettingsGroup::Comfort => "COMFORT",
            SettingsGroup::Audio => "AUDIO",
            SettingsGroup::System => "SYSTEM",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            SettingsGroup::Input => Icon::Trigger,
            SettingsGroup::Visual => Icon::Eye,
            SettingsGroup::Comfort => Icon::Person,
            SettingsGroup::Audio => Icon::Speaker,
            SettingsGroup::System => Icon::Display,
        }
    }

    pub fn of(k: Key) -> SettingsGroup {
        match k {
            Key::InputOffset | Key::VisualOffset | Key::DominantHand | Key::OneHand | Key::FireButton | Key::FirePoint | Key::AimAngle | Key::Assist => SettingsGroup::Input,
            Key::ApproachSpeed | Key::LargeMenu | Key::ShowMs | Key::Brightness | Key::HandColours | Key::TracerColour | Key::Arena | Key::Shell | Key::Blaster => {
                SettingsGroup::Visual
            }
            Key::Seated | Key::Obstacles | Key::RecentreOnStart | Key::ReduceMotion | Key::RideSpeed | Key::FloorGrid => SettingsGroup::Comfort,
            Key::MusicVolume | Key::SfxVolume | Key::HitVolume | Key::WorldVolume | Key::Haptics => SettingsGroup::Audio,
            Key::RefreshRate | Key::PerfHud | Key::JudgeOverlay => SettingsGroup::System,
        }
    }
}

pub struct FrontEnd {
    pub profile: Profile,
    pub songs: Vec<SongInfo>,
    screen: Screen,
    song: usize,
    difficulty: Difficulty,
    /// Hard is temporary while browsing past an Expert lock.
    resume_expert: bool,
    no_fail: bool,
    /// RECORDS only. None shows grades.
    record_filter: Modifier,
    /// RECORDS counts missions (the MOD chip's first stop).
    show_missions: bool,
    show_crowns: bool,
    records_from_select: bool,
    /// Modifier for the next start.
    modifier: Modifier,
    /// Modifier of the run in progress.
    current_modifier: Modifier,
    /// The tutorial in progress is the first launch's short one.
    first_lessons: bool,
    quick_losses: u8,
    /// Practice tempo for the next start (100 = full speed).
    speed_pct: u32,
    /// The run in progress (for Restart / Retry).
    current: Option<(usize, Difficulty, bool)>,
    /// Tempo of the run in progress.
    current_speed: u32,
    /// XR conversion is unavailable now, or was unavailable during this run.
    estimated_input: bool,
    estimated_run: bool,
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
    /// The week's tour is played with its modifier (on each visit to TOUR).
    weekly_armed: bool,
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
    /// Where the stick starts after BACK (`recall.rs`).
    recall: recall::Recall,
    /// The stick's latest moves, to retrace them (`retrace.rs`).
    trail: retrace::Trail,
    /// The way the stick last bumped an edge (`edge.rs`).
    bumped: Option<(f32, f32)>,
    record_focus: Option<usize>,
    stick_armed: bool,
    /// When a held stick next moves focus (`held.rs`).
    stick_repeat: Option<f64>,
    flash: Option<(Act, f64)>,
    /// REWARDS: the row pointed at and since when, and the arena shown.
    reward_aim: (Option<(Key, u8)>, f64),
    arena_look: Option<u8>,
    repeat: [Option<(Act, f64)>; 2],
    /// A held A/X repeating a focused - or + (`held.rs`).
    confirm_repeat: Option<(Act, f64)>,
    /// A button being held to confirm: since when and by which trigger
    /// (None = A/X).
    hold: Option<(Act, f64, Option<usize>)>,
    /// A hold let go too soon: which button, when, and how full (`held.rs`).
    let_go: Option<(Act, f64, f32)>,
    result: Option<(RunResult, Progress)>,
    grade: grade::Animation,
    /// Results: the second page is open.
    details: bool,
    offset_advice: OffsetAdvice,
    settings_dirty: bool,
    /// Settings rows shown (the host lists the ones it implements).
    visible_keys: Vec<Key>,
    /// See [`FrontEnd::set_pull`].
    pull: [f32; 2],
    /// Settings page shown (`SETTINGS_ROWS` rows each).
    lab: Option<lab::Lab>,
    settings_page: usize,
    calibration_enabled: bool,
    /// New players are led through the first launch (`guide.rs`).
    guided: bool,
    /// When the guide takes the steady taps on screen by itself.
    cal_auto: Option<f64>,
    cal: Option<Calibration>,
    /// The host holds a replay of the run on the results screen.
    replay_ready: bool,
    /// Best-run replay files on disk (`FrontEnd::replay_file` names).
    saved_replays: Vec<String>,
    /// Slot being played, and every slot's profile (the running one's entry
    /// is stale). Empty unless the host has slots.
    player: usize,
    slots: Vec<Profile>,
    can_save: [bool; players::PLAYERS],
    /// Audio output last reported by the host.
    host_route: Option<AudioRoute>,
    /// None until the host reports a date, zero while its clock is unavailable.
    host_day: Option<u32>,
    daily_dirty: bool,
    /// Per song, per difficulty (`Difficulty as usize`), once the host has
    /// prepared the charts.
    chart_stats: Vec<Option<[[ChartStats; 4]; 2]>>,
    /// Screen a replay returns to.
    replay_return: Screen,
    /// Screen calibration returns to (song select when started from pause).
    cal_return: Screen,
    audio_fault: AudioFault,
    /// The controller whose loss paused the run, until it is back.
    hand_lost: Option<Hand>,
    offer_seat: bool,
    seat_offered: bool,
    quit_only: bool,
    rate: u32,
    t: f64,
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
const TITLE_ROWS_Y: [f32; 4] = [0.095, -0.005, -0.105, -0.205];
const TITLE_FOOT_Y: f32 = -0.28;

/// The two cells of a title row.
fn title_cells(row: Rect) -> [Rect; 2] {
    let w = row.hw - 0.0075;
    let off = row.hw - w / 2.0;
    [-off, off].map(|x| Rect::new(row.x + x, row.y, w, 2.0 * row.hh))
}

/// Song select: top edges of the song's stars row and the level row above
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

/// A timing offset in ms, centred at `y`: its icon and the signed number.
fn offset_mark(l: &mut Layout<Act>, icon: Icon, ms: i32, y: f32) {
    let text = format!("{ms:+}");
    let side = crate::icon::SIZE as f32 * ui::BODY_PX;
    let gap = 0.03;
    let x = -(side + gap + crate::font::text_width(&text) as f32 * ui::BODY_PX) / 2.0;
    l.icon(icon, x, y + ui::BODY_PX, ui::BODY_PX, ui::GOLD);
    l.label(text, x + side + gap, y, ui::BODY_PX, Align::Left, ui::GOLD);
}

const LEVEL_ROW_Y: f32 = 0.045;
/// Stars that bring the whole of song select.
const SIMPLE_STARS: u32 = 3;

/// Song select: centres of the practice row (NO-FAIL, TEMPO, SECTION, PLAY)
/// and the bottom row (BACK, AUTO, FULL, modifier, REPLAY). The section best sits
/// or the missions sit between them with at least 2 small glyph px above and
/// below; the bottom row ends 0.01 inside the panel edge (-0.54).
const PRACTICE_ROW_Y: f32 = -0.295;
const BOTTOM_ROW_Y: f32 = -0.495;
const MISSIONS_ROW_Y: f32 = -0.407;
const SECTION_BEST_Y: f32 = PRACTICE_ROW_Y - 0.05 - 2.0 * ui::SMALL_PX;

/// Results: centres of the missions, the offset button and the buttons.
const RESULTS_MISSIONS_Y: f32 = -0.40;
const RESULTS_OFFSET_Y: f32 = -0.497;
const RESULTS_BUTTONS_Y: f32 = -0.587;

/// Left edge of the results stats column; the grade column sits left of it.
const RESULTS_COL_X: f32 = -0.20;
/// Centre of the grade, the stars and FAILED: between the aim discs and the column.
const GRADE_X: f32 = -0.416;
/// Results: the button that opens the plots, on both pages.
const DETAILS_X: f32 = -0.69;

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
    Pct(bp).to_string()
}

/// Hundredths of a percent, as `97.05%`.
struct Pct(u32);

impl std::fmt::Display for Pct {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}.{:02}%", self.0 / 100, self.0 % 100)
    }
}

/// The results grade at `scale` times its resting size.
fn grade_label(grade: Grade, scale: f32) -> Label<&'static str> {
    let colour = match grade {
        Grade::F => ui::WARN,
        Grade::S | Grade::SPlus => ui::GOLD,
        _ => ui::ACCENT,
    };
    let px = 0.032 * scale;
    Label { text: grade.label(), x: GRADE_X, y: 0.20 + px * 3.5, px, align: Align::Centre, colour, scale: 1.0 }
}

/// Icon pixel size in a SETTINGS row.
const ROW_ICON_PX: f32 = 0.0075;

impl FrontEnd {
    pub fn new(mut profile: Profile, songs: Vec<SongInfo>) -> FrontEnd {
        assert!(!songs.is_empty(), "front end needs at least one song");
        // Start on the first non-tutorial song the player can play.
        let song = songs.iter().position(|s| !s.tutorial && progress::song_unlocked(&profile, s)).unwrap_or(0);
        let n_songs = songs.len();
        profile.route_guess = routes::initial_guess(&profile);
        let one_hand = profile.settings.flag(Key::OneHand);
        FrontEnd {
            profile,
            songs,
            screen: Screen::Title,
            song,
            difficulty: Difficulty::Normal,
            resume_expert: false,
            no_fail: false,
            record_filter: Modifier::None,
            show_missions: false,
            show_crowns: false,
            records_from_select: false,
            modifier: if one_hand { Modifier::OneHand } else { Modifier::None },
            current_modifier: Modifier::None,
            first_lessons: false,
            quick_losses: 0,
            speed_pct: 100,
            current: None,
            current_speed: 100,
            estimated_input: false,
            estimated_run: false,
            section: 0,
            current_section: None,
            start_retry: false,
            tour: 0,
            tour_run: None,
            endless: None,
            one_hand_runs: one_hand,
            weekly_armed: true,
            play_secs: 0.0,
            pose: PanelPose { centre: Vec3::ZERO, yaw: 0.0 },
            anchor: true,
            layout: Layout::new(1.0, 1.0),
            dirty: true,
            hover: [None; 2],
            pointer: [None; 2],
            active: None,
            focus: None,
            recall: recall::Recall::default(),
            trail: retrace::Trail::default(),
            bumped: None,
            record_focus: None,
            stick_armed: true,
            stick_repeat: None,
            flash: None,
            reward_aim: (None, 0.0),
            arena_look: None,
            repeat: [None; 2],
            confirm_repeat: None,
            hold: None,
            let_go: None,
            result: None,
            grade: grade::Animation::default(),
            details: false,
            offset_advice: OffsetAdvice::Ready,
            settings_dirty: false,
            visible_keys: Key::ALL.into_iter().filter(|&k| k != Key::Blaster).collect(),
            pull: [0.0; 2],
            settings_page: 0,
            lab: None,
            calibration_enabled: false,
            guided: false,
            cal_auto: None,
            cal: None,
            replay_ready: false,
            saved_replays: Vec::new(),
            player: 0,
            slots: Vec::new(),
            can_save: [true; players::PLAYERS],
            host_route: None,
            host_day: None,
            daily_dirty: false,
            chart_stats: vec![None; n_songs],
            replay_return: Screen::Results,
            cal_return: Screen::Title,
            audio_fault: AudioFault::None,
            hand_lost: None,
            offer_seat: false,
            seat_offered: false,
            quit_only: false,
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
                // A newly rated chart can make NEXT available on Results.
                self.dirty |= self.screen == Screen::Results;
                if self.screen == Screen::Records {
                    self.dirty |= self.record_focus.is_some_and(|i| matches!(self.layout.buttons[i].act, Act::Record(n, _) if n == song));
                }
            }
        }
    }

    /// The numbers for the chosen modifier's charts.
    pub fn chart_stats(&self, song: usize) -> Option<&[ChartStats; 4]> {
        self.stats_for(song, self.modifier)
    }

    fn stats_for(&self, song: usize, modifier: Modifier) -> Option<&[ChartStats; 4]> {
        self.chart_stats.get(song).and_then(Option::as_ref).map(|s| &s[usize::from(modifier == Modifier::OneHand)])
    }

    /// Host: modifier of the run being started or played.
    pub fn run_modifier(&self) -> Modifier {
        self.current_modifier
    }

    /// Host: modifier chosen on song select (AUTO shows it).
    pub fn chosen_difficulty(&self) -> Difficulty {
        self.difficulty
    }

    pub fn chosen_modifier(&self) -> Modifier {
        self.modifier
    }

    /// The host moved its play space (recentre): place the panel in front
    /// of the head again on the next update.
    pub fn reanchor(&mut self) {
        self.anchor = true;
    }

    /// Host: the audio clock's state (see `AudioFault`). `Retrying` is set
    /// by the front end only; the host reports `None`, `Lost` or `Off`.
    pub fn set_audio_fault(&mut self, f: AudioFault) {
        if self.audio_fault != f {
            self.audio_fault = f;
            if self.audio_off() {
                self.discard_offset_advice();
            }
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

    /// Keep button positions stable while only QUIT is available.
    pub fn set_quit_only(&mut self, enabled: bool) {
        if self.quit_only != enabled {
            self.quit_only = enabled;
            self.dirty |= self.screen == Screen::Paused;
        }
    }

    pub fn hand_lost(&self) -> Option<Hand> {
        self.hand_lost
    }

    pub fn audio_fault(&self) -> AudioFault {
        self.audio_fault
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
        self.recall_leaving(s);
        let was = self.screen;
        let streaming = self.calibration_running() || self.syncing() || self.verifying();
        self.screen = s;
        if s != Screen::Paused {
            self.offer_seat = false;
        }
        if was == Screen::Results {
            self.drop_tally();
        }
        self.close_lab();
        // BACK from RECORDS resumes browsing. Picking a chart clears the fallback in open_chart.
        if was == Screen::Tour || (was == Screen::SongSelect && s != Screen::Records) {
            self.resume_expert = false;
        }
        // ENDLESS can leave Expert selected on a locked song, even via a lesson.
        if s == Screen::SongSelect {
            self.open_difficulty();
        }
        self.anchor = true;
        self.dirty = true;
        self.hover = [None; 2];
        self.focus = None;
        self.record_focus = None;
        self.reward_aim = (None, self.t);
        self.arena_look = None;
        self.cancel_holds();
        self.let_go = None;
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
        self.confirm_repeat = None;
        self.stick_repeat = None;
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

    /// Once per run, on a pause where a seated restart is possible.
    pub fn offer_seated_restart(&mut self) {
        if self.screen == Screen::Paused && !self.one_try() && !self.seat_offered && !self.profile.settings.flag(Key::Seated)
            && self.profile.settings.obstacles() != pulsefire_core::obstacle::Level::Off
        {
            self.offer_seat = true;
            self.seat_offered = true;
            self.dirty = true;
        }
    }

    /// Called once at the end of a full live song, before the results open.
    pub fn track_loss(&mut self, quick: bool) {
        self.quick_losses = if quick { self.quick_losses.saturating_add(1) } else { 0 };
    }

    /// Host: the song ended (cleared or failed). Records it and shows results.
    pub fn song_finished(&mut self, r: RunResult, cmds: &mut Vec<Command>) {
        let mut prog = if self.songs[r.song].tutorial {
            // The tutorial's result is its final lesson over the practice
            // track: show it, but it sets no record, stars or unlocks
            // (GAME_DESIGN §7). Reaching the end completes the tutorial,
            // also when lessons were skipped after three tries.
            self.profile.tutorial_done = true;
            // The short one leaves the rest for when a chart needs it.
            self.profile.untaught = if self.first_lessons { crate::tutorial::later_bits(crate::tutorial::LATER) } else { 0 };
            Progress::default()
        } else if r.speed_pct != 100 || self.estimated_run {
            // Practice tempo or estimated input times.
            Progress::default()
        } else {
            let id = self.songs[r.song].id;
            let before = self.crown(id, r.difficulty);
            let mut p = progress::record_result(&mut self.profile, &self.songs, &r);
            // The first tour can open after today's DAILY was cached.
            // Retry the weekly draw on unlock, off the per-frame path.
            if !p.songs_unlocked.is_empty() {
                if let Some(day) = self.host_day.filter(|&day| day != 0) {
                    self.set_week(day);
                }
            }
            // Beaten, not equalled: two flawless runs score the same.
            let after = self.crown(id, r.difficulty);
            if let Some(st) = self.stats_for(r.song, r.modifier).map(|a| a[r.difficulty as usize]) {
                let open = |p: &Profile| (ARENA_MISSIONS.map(|a| progress::arena_unlocked(p, a.0)), SHELL_MISSIONS.map(|s| progress::shell_unlocked(p, s.0)));
                let had = open(&self.profile);
                p.missions = missions::record(&mut self.profile, id, &r, &st);
                let now = open(&self.profile);
                p.arenas_unlocked.extend((0..ARENA_MISSIONS.len()).filter(|&i| now.0[i] && !had.0[i]).map(|i| ARENA_MISSIONS[i].0));
                p.shells_unlocked.extend((0..SHELL_MISSIONS.len()).filter(|&i| now.1[i] && !had.1[i]).map(|i| SHELL_MISSIONS[i].0));
            }
            p.crown = before.zip(after).is_some_and(|(b, a)| b.0 != self.player && a.0 == self.player && a.1 > b.1);
            p
        };
        if !self.songs[r.song].tutorial {
            let hits = r.counts[..3].iter().map(|&n| u64::from(n)).sum();
            // The longest combo, like records, is for plain full-tempo runs.
            let combo = if self.estimated_run || r.flagged() || r.speed_pct != 100 { 0 } else { r.max_combo };
            self.profile.career.add(hits, combo);
        }
        let had_tour = (self.profile.tour_cleared(), progress::blaster_unlocked(&self.profile, BLASTER_TOUR));
        self.tour_song_finished(&r);
        if !had_tour.0 && self.profile.tour_cleared() {
            prog.tracers_unlocked.push(TRACER_TOUR);
        }
        if !had_tour.1 && progress::blaster_unlocked(&self.profile, BLASTER_TOUR) {
            prog.blasters_unlocked.push(BLASTER_TOUR);
        }
        let had_streak = TRACER_STREAKS.map(|(i, _)| progress::tracer_unlocked(&self.profile, i));
        if !self.estimated_run {
            prog.daily = self.daily_song_finished(&r);
        }
        for ((i, _), had) in TRACER_STREAKS.into_iter().zip(had_streak) {
            if !had && progress::tracer_unlocked(&self.profile, i) {
                prog.tracers_unlocked.push(i);
            }
        }
        self.result = Some((r, prog));
        self.details = false;
        self.start_tally();
        self.replay_ready = false;
        cmds.push(Command::SaveProfile);
        self.go(Screen::Results, cmds);
    }

    pub fn update(&mut self, t: f64, head: Vec3, yaw: f32, input: &MenuInput, cmds: &mut Vec<Command>) {
        let dt = t - self.t;
        self.t = t;
        if self.screen == Screen::Results && self.result.is_some() {
            self.run_tally(dt, cmds);
        }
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
        self.take_steady_taps(cmds);
        let dyaw = (yaw - self.pose.yaw + core::f32::consts::PI).rem_euclid(core::f32::consts::TAU) - core::f32::consts::PI;
        if self.anchor || dyaw.abs() > FOLLOW_YAW {
            // Move the shared drawing and pointing plane. Keep the usual
            // centre angle, except on pause where the lower rim must stay
            // above the score even with the larger panel.
            let large = self.profile.settings.flag(Key::LargeMenu);
            let scale = if large { 0.8 } else { 1.0 };
            let drop = match (self.screen, large) {
                (Screen::Paused, true) => 0.0,
                (Screen::Paused, false) => PAUSE_DROP,
                _ => PANEL_DROP * scale,
            };
            self.pose = PanelPose::in_front(head, yaw, PANEL_DIST * scale, drop);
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
            if self.screen == Screen::Results {
                self.set_tally_panel(true);
            }
        } else if self.screen == Screen::Results {
            self.set_tally_panel(false);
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
        if self.screen == Screen::Rewards {
            let laser = self.laser_button();
            if laser != previous_laser {
                self.inspect_reward(laser.or(self.focus));
            }
            self.tick_arena();
        }

        // Consume the stick edge even when a press wins this frame. A held
        // stick must not move focus on the screen we are about to open.
        let navigate = self.stick_step(input).filter(|&(dx, _)| !self.sync_stick(dx));

        // Resolve one press against the visible panel. Back wins, then a
        // trigger on a button (visible laser first), then A/X. Never use
        // the old panel again after an action changes screens.
        if input.back {
            let act = match self.screen {
                _ if self.lab_open() => Some(Act::Lab),
                Screen::SongSelect
                | Screen::Settings
                | Screen::Tour
                | Screen::Records
                | Screen::Rewards
                | Screen::Players => Some(Act::Back),
                Screen::Paused => Some(Act::Resume),
                Screen::Results if self.details => Some(Act::Details),
                // B/Y must not throw away a tour with songs left.
                Screen::Results if self.tour_active() => None,
                Screen::Results if self.tour_run.is_some() => Some(Act::EndTour),
                Screen::Results => Some(Act::ToSongSelect),
                Screen::Calibrate => Some(Act::Back),
                Screen::Replay => Some(Act::StopReplay),
                Screen::Title | Screen::Welcome | Screen::Playing => None,
            };
            if let Some(a) = act {
                self.cancel_holds();
                self.activate(a, None, None, cmds);
                return;
            }
        }
        if self.handle_press(input, pointing, had_focus, cmds) {
            self.run_hold(input, cmds);
            return;
        }

        self.repeat_settings(input, cmds);
        self.repeat_confirm(input, cmds);
        if navigate.is_none() && self.stick_armed {
            self.bumped = None;
        }
        if let Some((dx, dy)) = navigate.filter(|&(dx, dy)| !self.flip_stick(dx, dy, cmds)) {
            let next = self.stick_target(dx, dy);
            self.follow_tabs(next, dy, cmds);
            self.bump_edge(next, (dx, dy), cmds);
            if next != self.focus {
                self.focus = next;
                if self.screen == Screen::Rewards {
                    self.inspect_reward(next);
                }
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

    /// Only after updating the pointers with ordinary controls blocked.
    /// Use the current panel (an audio prompt can move QUIT), never focus.
    pub fn quit_if_pointed(&mut self, hand: usize, cmds: &mut Vec<Command>) {
        if self.quit_only && self.screen == Screen::Paused && self.pointer[hand].is_some() {
            // A pull, not a hold: with the head lost no held trigger arrives.
            let quit = self.hover[hand].filter(|&i| self.layout.buttons[i].act == Act::QuitSong);
            if let Some(i) = quit.filter(|&i| self.layout.buttons[i].enabled) {
                self.cancel_holds();
                self.activate(Act::QuitSong, Some(hand_of(hand)), Some(i), cmds);
            }
        }
    }

    fn press(&mut self, target: Option<usize>, trigger: Option<usize>, cmds: &mut Vec<Command>) {
        self.cancel_holds();
        if self.screen == Screen::Rewards {
            self.inspect_reward(target);
        }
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
        if act.needs_hold() {
            self.start_hold(act, trigger, cmds);
            return;
        }
        match trigger {
            Some(h) if held::steps(act) => self.repeat[h] = Some((act, self.t + REPEAT_DELAY)),
            Some(_) => {}
            None => self.arm_confirm_repeat(act),
        }
        self.activate(act, hand, Some(i), cmds);
    }

    fn default_focus(&self) -> Option<usize> {
        // Title: A/X and the first stick push go to the offered entry
        // (CALIBRATE on first launch, then TUTORIAL), not past it to PLAY.
        // CALIBRATE first when both are offered (NEW AUDIO before the
        // tutorial is done): the tutorial judges against the offsets.
        if self.screen == Screen::Title {
            for act in [Act::Calibrate, Act::Tutorial, Act::TutorialOneHand] {
                let offered = self.layout.buttons.iter().position(|b| b.enabled && b.look == ButtonLook::Selected && b.act == act);
                if offered.is_some() {
                    return offered;
                }
            }
        }
        // Records: the chart last chosen, so the stick starts near it.
        if self.screen == Screen::Records {
            // Locked songs have disabled cells. Stay in the chosen column
            // near that row in unlock order. The tutorial has no row.
            let row = self.layout.find(Act::Record(self.song, self.difficulty)).unwrap_or(0);
            let buttons = &self.layout.buttons;
            let at = (0..buttons.len())
                .filter(|&i| buttons[i].enabled && matches!(buttons[i].act, Act::Record(_, d) if d == self.difficulty))
                .min_by_key(|&i| i.abs_diff(row));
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

    /// Every full profile write includes the current DAILY rotation.
    pub fn profile_saved(&mut self) {
        self.daily_dirty = false;
    }

    /// A title-only visit can end without a settings edit or a run.
    pub fn daily_unsaved(&self) -> bool {
        self.daily_dirty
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

    fn start(&mut self, song: usize, d: Difficulty, no_fail: bool, speed_pct: u32, section: Option<u8>, cmds: &mut Vec<Command>) {
        // The tutorial always runs at full tempo (its lessons are timed).
        let tut = self.songs[song].tutorial;
        let d = if tut { Difficulty::Easy } else { d };
        if tut && self.early() {
            self.difficulty = Difficulty::Easy;
        }
        let speed_pct = if tut { 100 } else { speed_pct };
        let section = section.filter(|&i| !tut && usize::from(i) < self.sections(song).len());
        self.start_timing();
        self.seat_offered = false;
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
            if k == Key::LargeMenu {
                self.anchor = true;
            }
            if k == Key::OneHand {
                self.one_hand_runs = self.profile.settings.flag(k);
                if self.one_hand_runs {
                    self.modifier = Modifier::OneHand;
                } else if self.modifier == Modifier::OneHand {
                    self.modifier = Modifier::None;
                }
            }
            self.settings_dirty = true;
            self.dirty = true;
            cmds.push(Command::SettingChanged(k));
        }
    }

    /// Check locks only for Expert, including a temporary fallback on the previous page.
    fn browse_expert(&mut self, available: impl FnOnce(&Self) -> bool) {
        if self.difficulty == Difficulty::Expert || self.resume_expert {
            self.resume_expert = !available(self);
            self.difficulty = if self.resume_expert { Difficulty::Hard } else { Difficulty::Expert };
        }
    }

    fn activate_quiet(&mut self, act: Act, cmds: &mut Vec<Command>) {
        match act {
            Act::Play | Act::ToSongSelect => self.go(Screen::SongSelect, cmds),
            Act::Posture(seated) => self.choose_posture(seated, cmds),
            Act::Tutorial | Act::TutorialOneHand => {
                self.first_lessons = false;
                self.tour_run = None;
                if let Some(i) = self.songs.iter().position(|s| s.tutorial) {
                    self.start(i, Difficulty::Easy, true, 100, None, cmds);
                    if act == Act::TutorialOneHand {
                        self.current_modifier = Modifier::OneHand;
                    }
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
                self.open_difficulty();
                self.dirty = true;
                cmds.push(Command::Preview(self.preview()));
            }
            Act::Diff(d) => {
                self.resume_expert = false;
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
            Act::ResetPractice => {
                self.speed_pct = 100;
                if self.section != 0 {
                    self.section = 0;
                    cmds.push(Command::Preview(self.preview()));
                }
                self.dirty = true;
            }
            Act::Section | Act::JumpSection(_) => {
                self.section = match act {
                    Act::JumpSection(i) => i + 1,
                    _ => (self.section + 1) % (self.sections(self.song).len() + 1),
                };
                self.dirty = true;
                // The preview follows: the chosen section, or the drop again.
                cmds.push(Command::Preview(self.preview()));
            }
            Act::Start => {
                // The tutorial's own card has every lesson.
                self.first_lessons = false;
                let s = &self.songs[self.song];
                if progress::song_unlocked(&self.profile, s) && (s.tutorial || progress::difficulty_unlocked(&self.profile, s, self.difficulty)) {
                    self.tour_run = None;
                    let section = self.section.checked_sub(1).map(|i| i as u8);
                    self.start(self.song, self.difficulty, self.no_fail, self.speed_pct, section, cmds);
                    self.current_modifier = self.select_modifier();
                }
            }
            Act::Back if self.screen == Screen::Records && self.records_from_select => self.go(Screen::SongSelect, cmds),
            Act::Back => {
                if self.screen == Screen::Calibrate {
                    self.leave_calibration(cmds);
                    self.flush_settings(cmds);
                    return;
                }
                if matches!(self.screen, Screen::Settings | Screen::Rewards | Screen::Welcome) {
                    self.flush_settings(cmds);
                }
                if self.screen == Screen::Welcome {
                    self.leave_lessons_for_later(cmds);
                }
                // REWARDS opens from RECORDS.
                self.go(if self.screen == Screen::Rewards { Screen::Records } else { Screen::Title }, cmds);
            }
            Act::Resume => {
                cmds.push(Command::Resume);
                self.go(Screen::Playing, cmds);
            }
            Act::SitRestart => {
                if self.offer_seat && !self.one_try() {
                    self.profile.settings.set(Key::Seated, 1);
                    cmds.push(Command::SaveProfile);
                    self.activate_quiet(Act::Restart, cmds);
                }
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
                    if matches!(act, Act::RestartAt(_) | Act::FullSong) {
                        self.speed_pct = speed;
                        self.section = section.map_or(0, |i| usize::from(i) + 1);
                    }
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
            Act::Details => {
                self.details = !self.details;
                self.finish_tally(cmds);
                self.dirty = true;
            }
            Act::ApplyOffset => {
                if let Some(hint) = self.result_offset().filter(|_| self.offset_advice == OffsetAdvice::Ready) {
                    let v = self.profile.settings.get(Key::InputOffset) + hint;
                    self.profile.settings.set(Key::InputOffset, v);
                    self.offset_advice = OffsetAdvice::Applied;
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
                    Screen::Welcome => Screen::Welcome,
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
                        Step::Sync { visual, .. } => c.start_sync(*visual),
                        _ => c.start(),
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
            Act::CalNudge(dir) if self.sync_nudge(dir) => {}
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
                let guiding = self.guiding();
                let Some(c) = &mut self.cal else { return };
                if matches!(c.step, Step::VerifyReview { .. }) {
                    c.step = Step::Done;
                    self.calibration_done();
                    return;
                }
                if matches!(c.step, Step::Sync { .. }) {
                    return self.accept_sync(cmds);
                }
                let Step::Review(Ok(r)) = &c.step else { return };
                let median = r.median_ms;
                if guiding {
                    return self.guide_timed(Some(median), cmds);
                }
                self.accept_taps(median, cmds);
            }
            Act::CalSkip if self.guiding() => self.guide_timed(None, cmds),
            Act::CalSkip => {
                if self.syncing() {
                    cmds.push(Command::Calibration(CalCommand::Stop));
                }
                if let Some(c) = &mut self.cal {
                    // Skipping the visual step still offers the check; skipping the check ends.
                    let verify = matches!(c.step, Step::Sync { .. });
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
            Act::WatchReplay | Act::WatchBest | Act::Autoplay => self.start_replay(act, cmds),
            Act::StopReplay => self.stop_replay(cmds),
            Act::Tour => {
                self.tour_run = None;
                self.endless = None;
                self.weekly_armed = true;
                self.select_tour(self.weekly_page().unwrap_or(self.tour));
                self.go(Screen::Tour, cmds);
            }
            Act::Records => {
                self.records_from_select = self.screen == Screen::SongSelect;
                self.show_crowns = false;
                self.show_missions = false;
                self.record_filter = Modifier::None;
                self.go(Screen::Records, cmds);
            }
            Act::Crowns => {
                self.show_crowns = !self.show_crowns;
                self.show_missions = false;
                self.dirty = true;
            }
            Act::RecordFilter => {
                self.show_crowns = false;
                // Grades, missions, then a medal grid per modifier.
                self.show_missions = self.record_filter == Modifier::None && !self.show_missions;
                if !self.show_missions {
                    self.record_filter = self.record_filter.next();
                }
                self.dirty = true;
            }
            Act::Rewards => {
                self.settings_dirty = false;
                self.go(Screen::Rewards, cmds)
            }
            Act::Equip(k, i) => self.equip(k, i, cmds),
            Act::Record(song, d) => self.open_record(song, d, cmds),
            Act::Daily => self.open_daily(cmds),
            Act::PrevTour => self.step_tour(tour::count(&self.songs), cmds),
            Act::NextTour => self.step_tour(1, cmds),
            Act::OneHandRuns => {
                self.one_hand_runs ^= true;
                self.dirty = true;
            }
            Act::WeeklyMod => {
                self.weekly_armed ^= true;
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
            Act::Lab | Act::LabPage(_) | Act::LabTurn(..) | Act::LabAb(_) => self.lab_act(act, cmds),
        }
    }

    // ---- Layouts -------------------------------------------------------

    fn build_layout(&self) -> Layout<Act> {
        let mut l = self.screen_layout();
        self.hint_hold(&mut l);
        l
    }

    fn screen_layout(&self) -> Layout<Act> {
        match self.screen {
            _ if self.lab_open() => self.lab_layout(),
            Screen::Title => self.title_layout(),
            Screen::Welcome => self.welcome_layout(),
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

    fn tutorial_hand(&self) -> &'static str {
        match self.profile.settings.dominant_hand() {
            Hand::Left => "1 HAND L",
            Hand::Right => "1 HAND R",
        }
    }

    fn title_layout(&self) -> Layout<Act> {
        // The name stands in the valley over the panel (`quest/src/title.rs`).
        let mut l = Layout::new(1.4, 0.74);
        let has_tut = self.songs.iter().any(|s| s.tutorial);
        let tut = if self.profile.tutorial_done { "TUTORIAL \u{2713}" } else { "TUTORIAL" };
        // Offered once (GAME_DESIGN §7): highlighted until done, after calibration.
        let offer = |first: bool| if first && !self.profile.tutorial_done { ButtonLook::Selected } else { ButtonLook::Normal };
        // PLAY over a two-column grid; a row with one entry spans both.
        // TUTORIAL and CALIBRATE show while they are still to do: after that
        // they are the first song card and SETTINGS > AUDIO.
        let row = |y: f32| Rect::new(0.0, y, TITLE_GRID_W, TITLE_ROW_H);
        l.icon_button(Act::Play, Rect::new(0.0, 0.215, TITLE_GRID_W, 0.12), Icon::Play, "PLAY", true, ButtonLook::Primary);
        // A new player has no TOUR, DAILY or RECORDS yet. REWARDS is in RECORDS.
        let early = self.early();
        let mut rows = TITLE_ROWS_Y.into_iter().map(row);
        let mut next = || rows.next().unwrap_or(row(TITLE_ROWS_Y[TITLE_ROWS_Y.len() - 1]));
        if !early {
            self.daily_title(&mut l, next());
        }
        let solo = self.profile.settings.flag(Key::OneHand);
        let mut todo = Vec::with_capacity(2);
        if has_tut && (!self.guided || !self.profile.tutorial_done) {
            let ready = !self.calibration_enabled || self.profile.calibrated;
            let (act, icon, text) = if solo { (Act::TutorialOneHand, Icon::OneHand, self.tutorial_hand()) } else { (Act::Tutorial, Icon::Target, tut) };
            todo.push((act, icon, text, true, offer(ready)));
        }
        // Uncalibrated players (or a new audio output) see the entry highlighted.
        if self.calibration_enabled && (!self.guided || !self.profile.calibrated || self.route_prompt()) {
            todo.push((Act::Calibrate, Icon::Pulse, "CALIBRATE", !self.audio_off(), self.calibration_look()));
        }
        if !todo.is_empty() {
            let wide = next();
            let both = title_cells(wide);
            for (i, &(act, icon, text, on, look)) in todo.iter().enumerate() {
                let cell = if todo.len() == 1 { wide } else { both[i] };
                l.chip(act, cell, icon, text, on, look);
            }
        }
        let mut settings = next();
        if !early {
            let [left, right] = title_cells(settings);
            l.chip(Act::Records, left, Icon::Records, "RECORDS", true, ButtonLook::Normal);
            settings = right;
            if !self.slots.is_empty() {
                self.player_title(&mut l, next());
            }
        } else if !self.slots.is_empty() {
            let [left, right] = title_cells(settings);
            self.player_title(&mut l, right);
            settings = left;
        }
        l.chip(Act::Settings, settings, Icon::Gear, "SETTINGS", true, ButtonLook::Normal);
        l.label(format!("* {}", self.profile.total_stars()), -0.66, TITLE_FOOT_Y, ui::BODY_PX, Align::Left, ui::GOLD);
        // Modifier medals opposite the stars, once there is one.
        let medals = self.profile.total_medals();
        if medals > 0 {
            l.icon(Icon::Medal, 0.44, TITLE_FOOT_Y + ui::BODY_PX, ui::BODY_PX, ui::GOLD);
            l.label(medals.to_string(), 0.53, TITLE_FOOT_Y, ui::BODY_PX, Align::Left, ui::GOLD);
        }
        if self.audio_off() {
            // Silent display clock: say so and offer to reopen the output.
            let ready = self.audio_fault == AudioFault::Off;
            l.chip(Act::RetryAudio, Rect::new(0.0, TITLE_FOOT_Y - 0.03, 0.42, 0.07), Icon::Speaker, "NO AUDIO", ready, ButtonLook::Selected);
        } else if self.estimated_input {
            l.label("PRACTICE", 0.0, TITLE_FOOT_Y - 0.007, ui::SMALL_PX, Align::Centre, ui::WARN);
        } else if self.route_prompt() {
            // Why CALIBRATE is lit.
            l.label("NEW AUDIO", 0.0, TITLE_FOOT_Y - 0.007, ui::SMALL_PX, Align::Centre, ui::WARN);
        }
        l
    }

    // Section loops cannot fail. Keep the choice for the whole song,
    // but only light the modifier that PLAY or LOOP will actually use.
    fn select_modifier(&self) -> Modifier {
        if self.songs[self.song].tutorial || (self.section != 0 && self.modifier == Modifier::OneLife) {
            Modifier::None
        } else {
            self.modifier
        }
    }

    fn select_header(&self, l: &mut Layout<Act>, unlocked: bool, secs: &[practice::PracticeSection]) {
        let p = &self.profile;
        let s = &self.songs[self.song];
        let position = format!("{}/{}", self.song + 1, self.songs.len());
        l.chip(Act::Records, Rect::new(0.0, 0.445, 0.32, 0.08), Icon::Records, position, true, ButtonLook::Normal);
        if self.estimated_input {
            l.label("PRACTICE", -0.76, 0.47, ui::SMALL_PX, Align::Left, ui::WARN);
        } else {
            self.daily_mark(l);
        }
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
        // In loop mode trade whole-song details for direct jumps. Keep the
        // arrows, difficulty and transport in place while auditioning.
        if unlocked && self.section > 0 && !secs.is_empty() && secs.len() <= 10 {
            let cols = secs.len().div_ceil(2);
            for (i, section) in secs.iter().enumerate() {
                let x = (i % cols) as f32 - (cols - 1) as f32 / 2.0;
                let y = 0.19 - 0.09 * (i / cols) as f32;
                let look = if self.section == i + 1 { ButtonLook::Selected } else { ButtonLook::Normal };
                let rect = Rect::new(x * 0.256, y, 0.242, 0.075);
                l.button(Act::JumpSection(i), rect, section.label.replace(' ', ""), true, look);
                l.buttons.last_mut().unwrap().small = true;
            }
            return;
        }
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
        // this row sitting 0.4 px above the chips).
        if s.tutorial {
            // Its own No-Fail lessons: no stars, difficulties or NO-FAIL.
        } else if unlocked {
            let simple = self.simple_select();
            let stars_x = if simple { 0.0 } else { -0.16 };
            l.label(format!("* {} / 12", p.song_stars(s.id)), stars_x, STARS_ROW_Y, ui::BODY_PX, Align::Centre, ui::GOLD);
            // The chosen difficulty's modifier medals beside them.
            let medals = p.medals(s.id, self.difficulty);
            for (i, m) in Modifier::MEDALS.into_iter().enumerate().filter(|_| !simple) {
                let c = if medals & m.medal_bit() != 0 { ui::GOLD } else { MEDAL_OFF };
                // A little smaller than body text: clear of the levels below.
                let px = 0.007;
                let y = STARS_ROW_Y - 3.5 * ui::BODY_PX + crate::icon::SIZE as f32 * px / 2.0;
                l.icon(modifier_look(m).0, MEDALS_X + 0.11 * i as f32, y, px, c);
            }
        } else {
            let need = s.unlock_stars - p.total_stars();
            l.label(format!("@  {need} *"), 0.0, STARS_ROW_Y, ui::BODY_PX, Align::Centre, ui::WARN);
        }
    }

    /// A new player's card holds only the song, its difficulties and PLAY.
    /// The practice row, modifiers and AUTO come with three stars, or with a
    /// first try at the song, and stay while any of them is switched on.
    fn simple_select(&self) -> bool {
        let id = self.songs[self.song].id;
        self.guided
            && self.profile.total_stars() < SIMPLE_STARS
            && !self.profile.records.iter().any(|(s, _)| s == id)
            && !self.no_fail
            && self.speed_pct == 100
            && self.section == 0
            && self.modifier == Modifier::None
    }

    fn select_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.08);
        let p = &self.profile;
        let s = &self.songs[self.song];
        let unlocked = progress::song_unlocked(p, s);
        let secs = self.sections(self.song);
        self.select_header(&mut l, unlocked, &secs);
        for (i, d) in Difficulty::ALL.into_iter().enumerate().filter(|_| !s.tutorial) {
            let x = -0.5625 + 0.375 * i as f32;
            let open = unlocked && progress::difficulty_unlocked(p, s, d);
            let look = if d == self.difficulty { ButtonLook::Selected } else { ButtonLook::Normal };
            l.chip(Act::Diff(d), Rect::new(x, -0.06, 0.355, 0.09), Icon::Bars(i as u8 + 1), diff_label(d), open, look);
            if let Some(st) = self.chart_stats(self.song).map(|a| a[d as usize]) {
                // How hard it is above the chip, brighter for the chosen one.
                let col = if d == self.difficulty { ui::TEXT } else { ui::DIM };
                l.label(format!("LV {}", st.level), x, LEVEL_ROW_Y, ui::SMALL_PX, Align::Centre, col);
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
        let simple = self.simple_select();
        let nf_look = if self.no_fail { ButtonLook::Selected } else { ButtonLook::Normal };
        if !simple {
            l.chip(Act::NoFail, Rect::new(-0.59, PRACTICE_ROW_Y, 0.38, 0.1), Icon::Heart, "NO-FAIL", unlocked && !s.tutorial, nf_look);
            // Practice tempo chip: TEMPO at full speed, X0.90 / X0.75 lit when slowed.
            let (tempo, tempo_look) = match self.speed_pct {
                100 => ("TEMPO".to_string(), ButtonLook::Normal),
                p => (speed_label(p), ButtonLook::Selected),
            };
            l.chip(Act::Tempo, Rect::new(-0.245, PRACTICE_ROW_Y, 0.29, 0.1), Icon::Clock, tempo, unlocked && !s.tutorial, tempo_look);
            // Section practice chip: SECTION for the whole song, else the looped section lit.
            let (sec, sec_look) = match self.section.checked_sub(1).and_then(|i| secs.get(i)) {
                Some(x) => (x.label.clone(), ButtonLook::Selected),
                None => ("SECTION".to_string(), ButtonLook::Normal),
            };
            l.chip(Act::Section, Rect::new(0.10, PRACTICE_ROW_Y, 0.38, 0.1), Icon::Section, sec, unlocked && !secs.is_empty(), sec_look);
        }
        // The chosen section's best full-tempo pass, dim under the chip (no
        // stars, no word: it must stay clear of LOOP on the right).
        if let Some((acc, fc)) = self.section.checked_sub(1).and_then(|i| secs.get(i)).and_then(|x| p.practice_best(s.id, self.difficulty, x.start_bar, x.bars)) {
            let fc = if fc { " FC" } else { "" };
            l.label(format!("{}{fc}", pct(acc)), 0.10, SECTION_BEST_Y, ui::SMALL_PX, Align::Centre, ui::DIM);
        }
        self.select_missions(&mut l, unlocked);
        let can_play = unlocked && (s.tutorial || progress::difficulty_unlocked(p, s, self.difficulty));
        let (icon, play) = if self.section > 0 { (Icon::Loop, "LOOP") } else { (Icon::Play, "PLAY") };
        let play = if self.early() && !s.tutorial && self.section == 0 { diff_label(self.difficulty) } else { play };
        let solo_lesson = s.tutorial && p.settings.flag(Key::OneHand);
        let start = if solo_lesson { Act::TutorialOneHand } else { Act::Start };
        let play_x = if simple { 0.0 } else { 0.545 };
        l.icon_button(start, Rect::new(play_x, PRACTICE_ROW_Y, 0.47, 0.12), icon, play, can_play, ButtonLook::Primary);
        // Fixed slots so dropping FULL never puts another action under the ray.
        if unlocked && !s.tutorial && (self.section != 0 || self.speed_pct != 100) {
            l.chip(Act::ResetPractice, Rect::new(-0.09, BOTTOM_ROW_Y, 0.26, 0.07), Icon::Songs, "FULL", true, ButtonLook::Normal);
        }
        l.chip(Act::Back, Rect::new(-0.65, BOTTOM_ROW_Y, 0.26, 0.07), Icon::Back, "BACK", true, ButtonLook::Normal);
        if self.route_prompt() {
            l.label("NEW AUDIO", -0.76, 0.47, ui::SMALL_PX, Align::Left, ui::WARN);
        } else {
            self.crown_mark(&mut l);
        }
        let mods = Rect::new(0.25, BOTTOM_ROW_Y, 0.38, 0.07);
        if solo_lesson {
            l.chip(Act::Tutorial, mods, Icon::Target, "2 HANDS", unlocked, ButtonLook::Normal);
        } else if s.tutorial {
            l.chip(Act::TutorialOneHand, mods, Icon::OneHand, self.tutorial_hand(), unlocked, ButtonLook::Normal);
        } else if !simple {
            let (icon, name) = modifier_look(self.modifier);
            let look = if self.select_modifier() == Modifier::None { ButtonLook::Normal } else { ButtonLook::Selected };
            l.chip(Act::Mods, mods, icon, name, unlocked, look);
        }
        if self.best_replay_saved() {
            l.chip(Act::WatchBest, Rect::new(0.62, BOTTOM_ROW_Y, 0.32, 0.07), Icon::Replay, "REPLAY", true, ButtonLook::Normal);
        }
        // Autoplay: a flawless bot plays the chart (GAME_DESIGN §10).
        if !simple && self.can_autoplay() {
            l.chip(Act::Autoplay, Rect::new(-0.37, BOTTOM_ROW_Y, 0.26, 0.07), Icon::Bot, "AUTO", true, ButtonLook::Normal);
        }
        l
    }

    fn settings_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.68, 1.2);
        let s = &self.profile.settings;
        l.icon(Icon::Gear, -0.70, 0.562, 0.0115, ui::ACCENT);
        l.label("SETTINGS", -0.55, 0.556, ui::HEAD_PX, Align::Left, ui::ACCENT);
        // One-word tabs in a row under the title.
        let groups: Vec<SettingsGroup> = self.settings_groups().collect();
        let mut top = 0.41;
        if groups.len() > 1 {
            // Each as wide as its word asks, the rest shared out.
            const ROW: f32 = 1.64;
            let word = |g: &SettingsGroup| crate::font::text_width(g.label()) as f32 * ui::SMALL_PX;
            let spare = (ROW - groups.iter().map(word).sum::<f32>()) / groups.len() as f32;
            let mut right = -ROW / 2.0;
            for (p, g) in groups.iter().enumerate() {
                let w = word(g) + spare;
                let x = right + w / 2.0;
                right += w;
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
                settings_strip::draw(&mut l, s, k, self.pull, 0.32, y - 0.029);
            }
        }
        // GAME_DESIGN §7: calibration is also reachable from Settings. The
        // row names the output whose offsets it sets; it returns here.
        if self.calibration_enabled && groups.get(self.settings_page).copied().unwrap_or(SettingsGroup::Audio) == SettingsGroup::Audio {
            let y = top - pitch * rows as f32;
            let button = Rect::new(0.32, y, 0.60, 0.075);
            l.icon(Icon::Output, -0.70, y + 0.5 * icon::SIZE as f32 * ROW_ICON_PX, ROW_ICON_PX, ui::ACCENT);
            let (text, col) = if self.audio_off() {
                l.icon_button(Act::RetryAudio, button, Icon::Retry, "RETRY", self.audio_fault == AudioFault::Off, ButtonLook::Selected);
                ("NO AUDIO", ui::WARN)
            } else {
                l.icon_button(Act::Calibrate, button, Icon::Pulse, "CALIBRATE", true, self.calibration_look());
                if self.profile.route_guess.is_some() { ("NEW AUDIO", ui::WARN) } else { (self.profile.route.map_or("AUDIO", route_label), ui::TEXT) }
            };
            l.label(text, -0.60, y + 0.023, ui::SMALL_PX, Align::Left, col);
        }
        self.lab_button(&mut l, Rect::new(0.55, -0.53, 0.3, 0.08));
        l.icon_button(Act::Back, Rect::new(0.0, -0.53, 0.6, 0.08), Icon::Back, "BACK", true, ButtonLook::Primary);
        l
    }

    fn pause_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.2, 0.8);
        if self.offer_seat {
            l.label("SITTING? WALLS ONLY", -0.08, 0.37, ui::BODY_PX, Align::Centre, ui::ACCENT);
        } else {
            l.label("PAUSED", 0.0, 0.375, ui::HEAD_PX * 1.4, Align::Centre, ui::ACCENT);
        }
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
            // Keep long practice settings readable at the normal text size.
            let wide = crate::font::text_width(&t) as f32 * ui::SMALL_PX > l.w - 0.04;
            if let Some((song, settings)) = t.rsplit_once(" - ").filter(|_| wide) {
                l.label(song, 0.0, 0.235, ui::SMALL_PX, Align::Centre, ui::DIM);
                l.label(settings, 0.0, 0.175, ui::SMALL_PX, Align::Centre, ui::DIM);
            } else {
                l.label(t, 0.0, 0.19, ui::SMALL_PX, Align::Centre, ui::DIM);
            }
        }
        // With a new-audio prompt or an audio fault the menu column moves
        // left of centre.
        let prompt = self.route_prompt();
        let fault = !prompt && self.audio_fault != AudioFault::None;
        let practice = !self.one_try() && (self.current_section.is_some() || self.current_speed != 100);
        let cx = if prompt || fault || practice { -0.30 } else { 0.0 };
        let resume = if self.offer_seat { ButtonLook::Normal } else { ButtonLook::Primary };
        l.row_button(Act::Resume, Rect::new(cx, 0.05, 0.62, 0.12), Icon::Play, "RESUME", true, resume);
        let restart = Rect::new(cx, -0.11, 0.62, 0.1);
        if self.offer_seat {
            l.row_button(Act::SitRestart, restart, Icon::Retry, "SIT + RETRY", true, ButtonLook::Primary);
        } else {
            l.row_button(Act::Restart, restart, Icon::Retry, "RESTART", !self.one_try(), ButtonLook::Normal);
        }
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
            if self.audio_off() {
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
        let right = 0.5 * l.w;
        self.lab_button(&mut l, Rect::new(right - 0.12, 0.335, 0.20, 0.07));
        if self.quit_only {
            for button in &mut l.buttons {
                button.enabled &= button.act == Act::QuitSong;
            }
        }
        l
    }

    fn results_layout(&self) -> Layout<Act> {
        self.results_layout_at(None)
    }

    /// The complete results, or with `Some` the panel under the count, before
    /// or after the grade has landed; `build_tally` draws the rest. The
    /// buttons never change with it: presses go by the complete layout.
    fn results_layout_at(&self, counting: Option<bool>) -> Layout<Act> {
        let mut l = Layout::new(1.6, 1.304);
        let Some((r, prog)) = &self.result else { return l };
        let s = &self.songs[r.song];
        self.results_title(&mut l, r);
        l.icon_button(Act::Details, Rect::new(DETAILS_X, 0.42, 0.14, 0.11), Icon::Graph, "", true, if self.details { ButtonLook::Selected } else { ButtonLook::Normal });
        if self.details {
            self.results_details(&mut l, r);
        } else {
            self.results_front(&mut l, r, prog, counting);
        }
        let weak = self.weakest_label(r);
        if let Some(h) = self.result_offset() {
            let applied = self.offset_advice == OffsetAdvice::Applied;
            let text = if applied {
                format!("OFFSET {:+} MS  OK", self.profile.settings.get(Key::InputOffset))
            } else {
                format!("OFFSET {h:+} MS")
            };
            l.icon_button(Act::ApplyOffset, Rect::new(0.0, RESULTS_OFFSET_Y, 1.24, 0.06), Icon::Pulse, text, !applied, ButtonLook::Normal);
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
            // After a clear A/X leads on, so a player who only ever presses
            // the green button still meets something new.
            let (on, songs) = if step.is_some() && (s.tutorial || r.won() || self.quick_losses >= 2) { (ButtonLook::Primary, ButtonLook::Normal) } else { (ButtonLook::Normal, ButtonLook::Primary) };
            buttons.extend(step.as_ref().map(|(icon, text)| (Act::NextStep, *icon, text.as_str(), on)));
            buttons.push((Act::ToSongSelect, Icon::Songs, "SONGS", songs));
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
                l.icon_button(act, Rect::new(left + w / 2.0, RESULTS_BUTTONS_Y, w, 0.1), icon, text, true, look);
                left += w + gap;
            }
        }
        l
    }

    fn calibrate_layout(&self) -> Layout<Act> {
        let mut l = Layout::new(1.4, 0.95);
        let Some(c) = &self.cal else { return l };
        // A disconnect can leave an intro or review open. Keep the step
        // but never measure timing against the silent display clock.
        if self.audio_off() && !matches!(c.step, Step::Done) {
            l.label("NO AUDIO", 0.0, 0.15, ui::BODY_PX, Align::Centre, ui::WARN);
            l.icon_button(Act::RetryAudio, Rect::new(0.0, -0.05, 0.54, 0.11), Icon::Retry, "RETRY", self.audio_fault == AudioFault::Off, ButtonLook::Primary);
            l.icon_button(Act::Back, Rect::new(0.0, -0.25, 0.36, 0.08), Icon::Back, "BACK", true, ButtonLook::Normal);
            return l;
        }
        let head = |l: &mut Layout<Act>, t: &str| l.label(t, 0.0, 0.42, 0.0105, Align::Centre, ui::ACCENT);
        let lines = |l: &mut Layout<Act>, ls: &[&str]| {
            for (i, t) in ls.iter().enumerate() {
                l.label(*t, 0.0, 0.26 - 0.07 * i as f32, ui::BODY_PX, Align::Centre, ui::TEXT);
            }
        };
        let s = &self.profile.settings;
        // Which output these offsets belong to (top right).
        if let Some(route) = self.profile.route {
            l.label(route_label(route), 0.66, -0.41, ui::SMALL_PX, Align::Right, if self.profile.route_guess.is_some() { ui::WARN } else { ui::DIM });
        }
        // Intros show the step as a demonstration (see `build`): a square
        // lit on the beat, then a trigger blink. Words: one label each.
        let guide = self.guiding();
        if guide && !matches!(c.step, Step::Running(_)) {
            Self::guide_steps(&mut l, 1);
        }
        match &c.step {
            Step::Intro => {
                head(&mut l, if guide { "AUDIO" } else { "1/3  AUDIO" });
                for (x, y, w, h) in INTRO_FRAME {
                    l.fill(Rect::new(x, y, w, h), ui::DIM, 0.8);
                }
                l.label("TRIGGER ON CLICK", 0.0, 0.07, ui::BODY_PX, Align::Centre, ui::TEXT);
                if !guide {
                    l.label(format!("INPUT {:+} MS", s.get(Key::InputOffset)), 0.0, -0.03, ui::SMALL_PX, Align::Centre, ui::DIM);
                }
                l.icon_button(Act::CalStart, Rect::new(0.0, -0.17, 0.54, 0.11), Icon::Play, "START", true, ButtonLook::Primary);
                let (act, icon, text) = if guide { (Act::CalSkip, Icon::Skip, "SKIP") } else { (Act::Back, Icon::Back, "BACK") };
                l.icon_button(act, Rect::new(0.0, if guide { -0.285 } else { -0.32 }, 0.36, 0.08), icon, text, true, ButtonLook::Normal);
            }
            Step::Sync { visual, playing } => Self::sync_layout(&mut l, *visual, *playing),
            Step::Running(_) => {
                head(&mut l, "TRIGGER ON CLICK");
                // Square target frame; its centre is drawn live in `build`.
                for (x, y, w, h) in [(0.0, 0.17, 0.26, 0.012), (0.0, -0.07, 0.26, 0.012), (-0.124, 0.05, 0.012, 0.25), (0.124, 0.05, 0.012, 0.25)] {
                    l.fill(Rect::new(x, y, w, h), ui::DIM, 0.8);
                }
                l.label("B/Y BACK", 0.0, -0.36, ui::SMALL_PX, Align::Centre, ui::DIM);
            }
            Step::Review(res) => {
                head(&mut l, "AUDIO");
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
                        let marks = if guide { ["EARLY".into(), String::new(), "LATE".into()] } else if mid == 0 { ["EARLY".into(), "0".into(), "LATE".into()] } else { [mid - 60, mid, mid + 60].map(|v| format!("{v:+}")) };
                        for (text, x) in marks.into_iter().zip([-0.36, 0.0, 0.36]) {
                            l.label(text, x, 0.05, ui::SMALL_PX, Align::Centre, ui::DIM);
                        }
                        if self.cal_auto.is_some() {
                            // Steady taps are taken as they are.
                            let px = 0.012;
                            l.icon(Icon::Check, -(crate::icon::SIZE as f32) * px / 2.0, -0.07, px, ui::ACCENT);
                            return l;
                        }
                        if !guide {
                            offset_mark(&mut l, Icon::Press, Key::InputOffset.clamp_value(r.median_ms.round() as i32), -0.07);
                        }
                        l.icon_button(Act::CalAccept, Rect::new(-0.17, -0.24, 0.32, 0.1), Icon::Check, "ACCEPT", true, ButtonLook::Primary);
                        l.icon_button(Act::CalRetry, Rect::new(0.17, -0.24, 0.32, 0.1), Icon::Retry, "RETRY", true, ButtonLook::Normal);
                    }
                    Err(e) => {
                        let (a, b) = calib::error_text(e);
                        l.label(a, 0.0, 0.20, ui::BODY_PX, Align::Centre, ui::WARN);
                        if !guide {
                            l.label(b, 0.0, 0.12, ui::SMALL_PX, Align::Centre, ui::DIM);
                        }
                        l.icon_button(Act::CalRetry, Rect::new(-0.17, -0.10, 0.32, 0.1), Icon::Retry, "RETRY", true, ButtonLook::Primary);
                        let (act, icon, text) = if !guide { (Act::Back, Icon::Back, "BACK") } else { (Act::CalSkip, Icon::Skip, "SKIP") };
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
                offset_mark(&mut l, Icon::Press, s.get(Key::InputOffset), 0.22);
                offset_mark(&mut l, Icon::Eye, s.get(Key::VisualOffset), 0.12);
                l.icon_button(Act::CalDone, Rect::new(0.0, -0.15, 0.5, 0.11), Icon::Check, "DONE", true, ButtonLook::Primary);
            }
        }
        l
    }

    // ---- Rendering -----------------------------------------------------

    // Same two marks in the demo and the exercise. The small square
    // is the stimulus alone: even an early tap cannot mask its onset.
    fn calibration_marks(&self, out: &mut Vec<Quad>, y: f32, side: f32, square: [f32; 3], tap: bool) {
        let pip = if tap { ui::GOLD } else { [0.15, 0.15, 0.18] };
        for (x, side, c) in [(0.0, side, square), (0.16, 0.035, pip)] {
            let p = self.pose.to_world(pulsefire_core::geom::v3(x, y, 0.012));
            out.push(Quad { pos: [p.x, p.y, p.z], size: [side, side, 0.004], rot: self.pose.quat(), colour: [c[0], c[1], c[2], 1.0] });
        }
    }

    /// Appends the current menu's boxes (nothing while playing).
    pub fn build(&self, out: &mut Vec<Quad>) {
        self.build_in(&ui::Rim::default(), out);
    }

    /// As [`build`](Self::build), the panel's rim made of `rim`.
    pub fn build_in(&self, rim: &ui::Rim, out: &mut Vec<Quad>) {
        if matches!(self.screen, Screen::Playing | Screen::Replay) || self.verifying() {
            return;
        }
        let calm = self.profile.settings.flag(Key::ReduceMotion);
        let flash = self.flash.filter(|(_, t0)| self.t - t0 < FLASH_SECS);
        let part = self.tally_panel();
        // The frame a song ends, `self.layout` is still the last screen's.
        let layout = part.unwrap_or(&self.layout);
        let state = |i: usize| {
            let b = &layout.buttons[i];
            ButtonState {
                hovered: match b.act {
                    Act::Equip(k, n) => self.reward_aim.0 == Some((k, n)),
                    _ => self.hover.contains(&Some(i)),
                },
                focused: self.focus == Some(i),
                flash: flash.filter(|(a, _)| *a == b.act).map_or(0.0, |(_, t0)| (1.0 - (self.t - t0) / FLASH_SECS) as f32),
            }
        };
        ui::render(&self.pose, layout, rim, calm, state, out);
        if part.is_some() {
            self.build_tally(out);
        }
        self.build_hold(out);
        if let (Screen::Calibrate, Some(c)) = (self.screen, &self.cal) {
            if self.audio_off() {
                return;
            }
            let calm_square = |lit: bool| if lit { [0.65; 3] } else { [0.06, 0.07, 0.10] };
            if matches!(c.step, Step::Intro) {
                // Demonstration on the 100 BPM tap tempo: the square lights,
                // then a trigger blink (the player's part) just after it.
                let beat = 60.0 / f64::from(pulsefire_core::calibration::TAP_BPM);
                let ph = (self.t % beat) / beat;
                let on = (0.04..0.14).contains(&(ph * beat));
                if calm {
                    self.calibration_marks(out, INTRO_SQUARE_Y, 0.06, calm_square(ph * beat < calib::FLASH_SECS), on);
                } else {
                    let lit = (1.0 - ph / 0.25).max(0.0) as f32;
                    let base = ui::ACCENT;
                    let colour = [0.06 + (base[0] - 0.06) * lit, 0.07 + (base[1] - 0.07) * lit, 0.10 + (base[2] - 0.10) * lit];
                    self.calibration_marks(out, INTRO_SQUARE_Y, 0.12, colour, on);
                }
            }
            if let Some((close, lit)) = c.ring() {
                self.sync_ring(out, close, lit);
            }
            if let Step::Running(sess) = &c.step {
                let blink = (self.t - c.last_tap_t) < 0.08;
                if calm {
                    self.calibration_marks(out, 0.05, 0.06, calm_square(false), blink);
                } else {
                    let colour = if blink { ui::ACCENT } else { [0.06, 0.07, 0.10] };
                    let p = self.pose.to_world(pulsefire_core::geom::v3(0.0, 0.05, 0.012));
                    out.push(Quad { pos: [p.x, p.y, p.z], size: [0.2, 0.2, 0.004], rot: self.pose.quat(), colour: [colour[0], colour[1], colour[2], 1.0] });
                }
                let (i, n) = c.progress().unwrap_or((0, sess.stimuli().count()));
                use std::fmt::Write as _;
                let mut text = ui::ShortText::default();
                let _ = if i == 0 { write!(text, "GET READY") } else { write!(text, "{i} / {n}   TAPS {}", c.taps) };
                let lab = Label { text, x: 0.0, y: -0.15, px: ui::BODY_PX, align: Align::Centre, colour: ui::TEXT, scale: 1.0 };
                ui::text_quads(&self.pose, &lab, 0.016, out);
            }
        }
        if self.screen == Screen::Results {
            if let Some((r, _)) = &self.result {
                // Grade slams in from 2.2x, landing on an outro downbeat.
                if self.details {
                    return;
                }
                let Some(scale) = self.grade_scale() else { return };
                ui::block_text(&self.pose, &grade_label(r.grade, scale), out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::TRACER_STREAK;
    use crate::aim;
    use crate::calib::VerifyResult;

    mod calibration;
    mod calm;
    mod difficulty;
    mod grade;
    mod held;
    mod medal_goals;
    mod practice_reset;
    mod presses;
    mod edge;
    mod flip;
    mod tabs;
    mod recall;
    mod retrace;
    mod replay;
    mod results_plots;
    mod routes;
    mod run_goals;
    mod reach;
    mod records_locked;

    use crate::progress::tests::{run, songs};
    use pulsefire_core::geom::v3;
    use pulsefire_core::score::Grade;

    const HEAD: Vec3 = v3(0.0, 1.6, 0.0);

    pub(super) struct Driver {
        pub(super) fe: FrontEnd,
        t: f64,
        pub(super) cmds: Vec<Command>,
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
        pub(in crate::menu) fn ray_at(&self, act: Act) -> Ray {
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
        /// Point at a button and keep the trigger down until it goes through
        /// (`Act::needs_hold`).
        pub(in crate::menu) fn hold(&mut self, act: Act) {
            self.frame(MenuInput::default());
            let ray = self.ray_at(act);
            self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
            let mut down = true;
            let t0 = self.t;
            while down || self.fe.hold.is_some() {
                self.frame(MenuInput { rays: [None, Some(ray)], trigger_down: [false, down], trigger_held: [false, true], ..Default::default() });
                down = false;
                assert!(self.t - t0 < 2.0 * crate::menu::held::HOLD_SECS, "{act:?} never went through");
            }
            self.frame(MenuInput { rays: [None, Some(ray)], ..Default::default() });
        }
        pub(super) fn take(&mut self) -> Vec<Command> {
            std::mem::take(&mut self.cmds).into_iter().filter(|c| !matches!(c, Command::Feedback { .. })).collect()
        }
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
    fn browsing_past_a_lock_keeps_expert_until_a_chip_is_chosen() {
        let mut d = Driver::new();
        progress::record_result(&mut d.fe.profile, &songs(), &run(1, Difficulty::Hard, Grade::S, 10, false));
        d.click(Act::Play);
        for choice in [Difficulty::Hard, Difficulty::Easy] {
            d.click(Act::Diff(Difficulty::Expert));
            d.click(Act::NextSong);
            assert_eq!(d.fe.difficulty, Difficulty::Hard);
            d.click(Act::PrevSong);
            assert_eq!(d.fe.difficulty, Difficulty::Expert);
            d.click(Act::NextSong);
            d.click(Act::Diff(choice));
            d.click(Act::PrevSong);
            assert_eq!(d.fe.difficulty, choice);
        }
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

    /// Plays one calibration step: taps `late_ms` after each stimulus with
    /// `jitter_ms` alternating spread, then runs the clock past the end.
    pub(super) fn run_step(d: &mut Driver, late_ms: i64, jitter_ms: i64) {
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

    /// Steps the picture of step 2 to within 1 ms of `want`, or the limit.
    pub(super) fn nudge_to(d: &mut Driver, want: i32) -> i32 {
        loop {
            d.frame(MenuInput::default());
            let Some(Step::Sync { visual, playing: true }) = d.fe.cal.as_ref().map(|c| &c.step) else { panic!("step 2 runs") };
            let visual = *visual;
            let dir = (want - visual).signum();
            let l = d.fe.layout();
            if (want - visual).abs() <= 1 || !l.buttons[l.find(Act::CalNudge(dir)).unwrap()].enabled {
                return visual;
            }
            d.click(Act::CalNudge(dir));
        }
    }

    #[test]
    fn calibration_proposals_match_saved_offsets_at_the_limits() {
        let mut seed = 17_u32;
        let mut sample = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            i64::from(seed % 331) - 80
        };
        for (click, flash) in [(-80, 50), (249, -100), (250, 0)].into_iter().chain((0..32).map(|_| (sample(), sample()))) {
            let mut d = Driver::new();
            d.fe.set_calibration_enabled(true, 48_000);
            d.fe.profile.calibrated = true;
            d.fe.set_audio_route(Some(AudioRoute::BuiltIn), &mut d.cmds);
            d.fe.set_audio_route(Some(AudioRoute::Bluetooth), &mut d.cmds);
            d.click(Act::Calibrate);
            let input = click.max(-150);
            let visual = (flash - input).clamp(-250, 150);
            d.click(Act::CalStart);
            run_step(&mut d, click, 0);
            let label = format!("{input:+}");
            assert!(d.fe.layout().labels.iter().any(|l| l.text == label && l.colour == ui::GOLD), "INPUT {label}");
            d.click(Act::CalAccept);
            assert_eq!(i64::from(d.fe.profile.settings.get(Key::VisualOffset)), -input);
            // 2 ms steps from there, and no further than the range.
            let visual = nudge_to(&mut d, visual as i32);
            d.click(Act::CalAccept);
            assert_eq!(d.fe.profile.settings.get(Key::VisualOffset), visual);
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
            assert_eq!(p.route_offsets(AudioRoute::Bluetooth), Some(((input + delta) as i32, visual)));
        }
    }

    #[test]
    fn changing_output_cannot_transfer_a_calibration_review() {
        use AudioRoute::{Bluetooth, BuiltIn};
        for stage in 0..=6 {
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
                    1 | 3 => d.click(Act::CalAccept),
                    2 => assert_eq!(nudge_to(&mut d, -170), -170),
                    4 => d.click(Act::CalStart),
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
            assert_eq!(stops, usize::from(matches!(stage, 0 | 2 | 3 | 5)));
            assert_eq!(d.cmds.iter().filter(|c| **c == Command::SaveProfile).count(), 1);
            let p = Profile::parse(&d.fe.profile.to_text()).unwrap();
            assert_eq!(p.settings.get(Key::InputOffset), 18);
            assert_eq!(p.settings.get(Key::VisualOffset), 0);
            let expected = match stage {
                0 | 1 => None,
                // The picture follows a late output until it is measured.
                2 | 3 => Some((200, -200)),
                _ => Some((200, -170)),
            };
            assert_eq!(p.route_offsets(Bluetooth), expected);
        }
    }

    #[test]
    fn seated_retry_is_optional_and_offered_once() {
        for accept in [false, true] {
            let mut d = Driver::new();
            d.click(Act::Play);
            d.click(Act::Start);
            d.take();
            d.fe.pause(&mut d.cmds);
            d.fe.offer_seated_restart();
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            assert_no_collisions(l, "seated retry");
            assert_eq!(l.buttons[d.fe.default_focus().unwrap()].act, Act::SitRestart);
            assert!(l.labels.iter().any(|l| l.text == "SITTING? WALLS ONLY"));
            if accept {
                d.click(Act::SitRestart);
                let commands = d.take();
                assert!(commands.contains(&Command::SaveProfile));
                assert!(commands.iter().any(|c| matches!(c, Command::StartSong { .. })));
            } else {
                d.click(Act::Resume);
            }
            assert_eq!(d.fe.profile.settings.flag(Key::Seated), accept);
            d.fe.pause(&mut d.cmds);
            d.fe.offer_seated_restart();
            d.frame(MenuInput::default());
            assert!(d.fe.layout().find(Act::SitRestart).is_none());
        }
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
        d.hold(Act::QuitSong);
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
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_no_collisions(l, "calibration intro");
        assert!(l.labels.iter().all(|l| l.text.split_whitespace().count() <= 3), "{:?}", l.labels.iter().map(|l| &l.text).collect::<Vec<_>>());
        assert!(l.labels.iter().any(|l| l.text == "TRIGGER ON CLICK"));
        // The demo square lights on the beat and goes dark between beats.
        let lum = |d: &mut Driver, t: f64| {
            d.fe.t = t;
            let mut out = Vec::new();
            d.fe.build(&mut out);
            out.iter().filter(|q| (q.size[0] - 0.12).abs() < 1e-6).map(|q| q.colour[0] + q.colour[1] + q.colour[2]).next().unwrap()
        };
        let on = lum(&mut d, 0.005);
        let off = lum(&mut d, 0.3);
        assert!(on > 1.8 && off < 0.5, "lit {on}, dark {off}");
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
    fn records_preview_follows_late_charts_and_the_modifier_that_will_open() {
        let mut d = Driver::new();
        d.fe.modifier = Modifier::OneHand;
        d.click(Act::Records);
        let song = d.fe.selected_song();
        let act = Act::Record(song, Difficulty::Normal);
        let rays = [None, Some(d.ray_at(act))];
        let hover = || MenuInput { rays, ..Default::default() };
        d.frame(hover());
        let totals = d.fe.layout().clone();
        let mut full = [ChartStats { notes: 999, hits: 999, mines: 10, nps: 12.3, level: 11 }; 4];
        let single = full;
        full[Difficulty::Normal as usize].notes = 1234;
        d.fe.set_chart_stats(song, full, single);
        d.frame(hover());
        let check = |fe: &FrontEnd, count: &str| {
            let l = fe.layout();
            assert_no_collisions(l, "chart preview");
            assert_eq!(l.buttons[l.find(act).unwrap()], totals.buttons[totals.find(act).unwrap()]);
            for text in [count, "LV 11", "10"] {
                assert!(l.labels.iter().any(|m| m.text == text && m.y < -0.38));
            }
            assert!(l.icons.iter().any(|m| m.icon == Icon::Bars(2) && m.colour == ui::ACCENT));
        };
        check(&d.fe, "999");
        d.frame(MenuInput::default());
        assert_eq!(d.fe.layout(), &totals);
        d.click(Act::RecordFilter);
        d.click(Act::RecordFilter);
        d.frame(hover());
        check(&d.fe, "1234");
        d.click(act);
        assert_eq!(d.fe.chart_stats(song).unwrap()[Difficulty::Normal as usize].notes, 1234);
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
    fn locked_carousel_card_offers_the_nearest_open_chart_by_stick() {
        let mut d = Driver::new();
        for act in [Act::Play, Act::Diff(Difficulty::Hard), Act::NextSong, Act::NextSong] {
            d.click(act);
        }
        assert_eq!(d.fe.preview(), None);
        d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
        assert_eq!(d.fe.focus, d.fe.layout().find(Act::Records));
        let confirm = MenuInput { confirm: true, ..Default::default() };
        d.frame(confirm);
        assert_eq!(d.fe.screen(), Screen::Records);
        d.frame(MenuInput { stick: [0.0, 1.0], ..Default::default() });
        assert_eq!(d.fe.focus, d.fe.layout().find(Act::Record(2, Difficulty::Hard)));
        d.frame(MenuInput { confirm: true, ..Default::default() });
        assert_eq!((d.fe.screen(), d.fe.preview(), d.fe.difficulty), (Screen::SongSelect, Some(2), Difficulty::Hard));
        d.frame(MenuInput::default());
        assert_eq!(d.fe.default_focus(), d.fe.layout().find(Act::Start));
    }

    #[test]
    fn carousel_grid_cancels_to_the_same_loop_or_jumps_to_a_whole_chart() {
        let mut d = Driver::new();
        d.click(Act::Play);
        d.click(Act::Tempo);
        d.click(Act::Section);
        let speed = d.fe.speed_pct;
        let song = d.fe.song;
        assert!(d.fe.selected_section().is_some());
        d.take();
        d.click(Act::Records);
        assert_eq!(d.take(), vec![Command::Preview(None)]);
        d.click(Act::RecordFilter);
        d.click(Act::RecordFilter);
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::SongSelect);
        assert_eq!(d.take(), vec![Command::Preview(Some(song))]);
        assert_eq!((d.fe.section, d.fe.speed_pct, d.fe.modifier), (1, speed, Modifier::None));
        d.click(Act::Records);
        assert_eq!(d.fe.record_filter, Modifier::None);
        d.click(Act::Record(song, Difficulty::Hard));
        assert_eq!((d.fe.difficulty, d.fe.speed_pct, d.fe.section), (Difficulty::Hard, speed, 0));
        d.click(Act::Back);
        d.click(Act::Records);
        d.click(Act::Back);
        assert_eq!(d.fe.screen(), Screen::Title);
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
    fn oversized_saved_totals_fit_records_and_results() {
        let mut d = Driver::new();
        d.fe.profile = Profile::parse(concat!(
            "pulsefire-profile 1\n",
            "career 18446744073709551615 4294967295 18446744073709551615\n",
            "best glasswork normal 1 18446744073709551615 9000 A 0 0 1 2\n",
        )).unwrap();
        d.click(Act::Records);
        assert_no_collisions(d.fe.layout(), "lifetime totals");
        d.fe.song_finished(run(1, Difficulty::Normal, Grade::A, 8_888_888, false), &mut Vec::new());
        let l = d.fe.results_layout();
        assert_no_collisions(&l, "saved difference");
        assert!(l.labels.iter().any(|x| x.text == "-18E18"));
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
    fn tutorial_card_starts_one_hand_without_changing_song_mods() {
        let mut d = Driver::new();
        d.click(Act::Play);
        d.click(Act::Mods);
        let original = d.fe.chosen_modifier();
        while d.fe.selected_song() != 0 {
            d.click(Act::PrevSong);
        }
        d.click(Act::TutorialOneHand);
        assert_eq!(d.fe.screen(), Screen::Playing);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
        assert_eq!(d.fe.chosen_modifier(), original);
        d.fe.activate_quiet(Act::Restart, &mut d.cmds);
        assert_eq!(d.fe.run_modifier(), Modifier::OneHand);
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
        assert!(d.take().iter().any(|c| matches!(c, Command::StartSong { song: 0, difficulty: Difficulty::Easy, .. })), "the hidden choice must not label a lesson Hard");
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
    fn pause_fits_every_section_with_tempo_modifier_and_no_fail() {
        let mut fe = FrontEnd::new(Profile::default(), crate::catalogue::songs());
        for song in 0..fe.songs.len() {
            for (i, section) in fe.sections(song).iter().enumerate() {
                fe.start(song, Difficulty::Expert, true, 75, Some(i as u8), &mut Vec::new());
                fe.current_modifier = Modifier::OneHand;
                let layout = fe.pause_layout();
                assert_no_collisions(&layout, fe.songs[song].title);
                let suffix = format!("EXPERT NF 1 HAND X0.75 {}", section.label);
                assert!(layout.labels.iter().any(|t| t.text.ends_with(&suffix)));
            }
        }
    }

    #[test]
    fn quitting_practice_keeps_the_last_explicit_choice_for_play() {
        for from in PRACTICE_SPEEDS {
            for action in PRACTICE_SPEEDS.into_iter().map(Act::RestartAt).chain([Act::FullSong]) {
                if action == Act::RestartAt(from) {
                    continue;
                }
                let mut d = Driver::new();
                d.click(Act::Play);
                for _ in PRACTICE_SPEEDS.iter().take_while(|&&p| p != from) {
                    d.click(Act::Tempo);
                }
                for act in [Act::Mods, Act::Section, Act::Section, Act::Start] {
                    d.click(act);
                }
                d.fe.pause(&mut d.cmds);
                d.take();
                d.click(action);
                let (speed_pct, section) = match action {
                    Act::RestartAt(p) => (p, Some(1)),
                    _ => (100, None),
                };
                let expected = Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct, section };
                assert!(d.take().contains(&expected));
                d.fe.pause(&mut d.cmds);
                d.hold(Act::QuitSong);
                d.take();
                d.click(Act::Start);
                assert!(d.take().contains(&expected), "{from} -> {action:?}");
                assert_eq!(d.fe.run_modifier(), Modifier::Mirror);
            }
        }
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
    fn songs_remembers_pause_practice_choices() {
        for (action, speed_pct, section) in [(Act::RestartAt(75), 75, Some(0)), (Act::FullSong, 100, None)] {
            let mut d = Driver::new();
            for a in [Act::Play, Act::Tempo, Act::Section, Act::Start] {
                d.click(a);
            }
            d.fe.pause(&mut d.cmds);
            d.click(action);
            d.fe.pause(&mut d.cmds);
            d.hold(Act::QuitSong);
            d.take();
            d.click(Act::Start);
            let cmds = d.take();
            assert!(cmds.contains(&Command::StartSong { song: 1, difficulty: Difficulty::Normal, no_fail: false, speed_pct, section }), "{cmds:?}");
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
        d.hold(Act::QuitSong);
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
    fn label_box<T: AsRef<str>>(lab: &Label<T>) -> (f32, f32, f32, f32) {
        let w = crate::font::text_width(lab.text.as_ref()) as f32 * lab.px;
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
        if let (Screen::Results, Some((r, _)), false) = (fe.screen(), &fe.result, fe.details) {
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
            let stats = [ChartStats { notes: 9_000, hits: 9_000, mines: 9, nps: 10.4, level: 10 }; 4];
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
                boss: Some(true),
                max_combo: 1_212,
                sections: vec![crate::progress::SectionAcc { acc_bp: 6_000, judged: 9 }; secs],
                aim: full_aim(),
                bullseyes: (1_180, 1_180),
                overdrives: 14,
                ..run(i, Difficulty::Expert, Grade::SPlus, 1_234_560, false)
            };
            d.fe.song_finished(r, &mut d.cmds);
            for replay in [false, true] {
                d.fe.set_replay_available(replay);
                d.frame(MenuInput::default());
                assert_no_collisions(d.fe.layout(), "full results");
                d.fe.details = true;
                assert_no_collisions(&d.fe.results_layout(), "full details");
                d.fe.details = false;
            }
        }
    }

    #[test]
    fn results_show_how_the_boss_fight_ended() {
        let mut d = Driver::new();
        let mut boss = |boss, perfect_run| {
            let r = RunResult { boss, perfect_run, counts: [10, 5, 2, 1, 12, 140], obstacles: (2, 4), bullseyes: (8, 17), ..run(1, Difficulty::Hard, Grade::A, 9_000, false) };
            d.fe.song_finished(r, &mut Vec::new());
            d.frame(MenuInput::default());
            assert_no_collisions(d.fe.layout(), "boss on the results");
            let l = d.fe.layout();
            let badge = l.labels.iter().find(|b| b.y == 0.135).unwrap();
            let heads: Vec<_> = l.icons.iter().filter(|m| m.icon == Icon::Boss).collect();
            assert!(heads.iter().all(|m| m.x >= badge.x + crate::font::text_width(&badge.text) as f32 * badge.px), "after the badges");
            heads.iter().map(|m| m.colour).collect::<Vec<_>>()
        };
        assert_eq!(boss(Some(true), true), [ui::GOLD], "burst: gold, after PERFECT RUN and NEW BEST!");
        assert_eq!(boss(Some(false), false), [ui::DIM], "got away: dim");
        assert_eq!(boss(None, false), [[0.0; 3]; 0], "no fight, nothing drawn");
    }

    fn clear(score: u64) -> crate::profile::Record {
        crate::profile::Record { difficulty: Difficulty::Normal, chart_hash: 1, score, acc_bp: 9_000, grade: Grade::A, full_combo: false, no_fail: false, plays: 1, stars: 2, assist: false }
    }

    /// Four players; the second holds `glasswork` Normal.
    pub(super) fn four_players() -> Driver {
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
    fn failed_best_withdraws_only_its_song_select_button() {
        let mut d = four_players();
        d.click(Act::Play);
        let name = d.fe.replay_file(d.fe.songs[d.fe.song].id, d.fe.difficulty);
        d.fe.set_replay_available(true);
        d.fe.set_saved_replay(&name);
        d.fe.set_saved_replay(&format!("p2/{name}"));
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::WatchBest).is_some());
        d.fe.forget_saved_replay(&name);
        d.frame(MenuInput::default());
        assert!(d.fe.layout().find(Act::WatchBest).is_none());
        assert!(d.fe.replay_ready);
        assert_eq!(d.fe.saved_replays, [format!("p2/{name}")]);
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
    fn personal_settings_reserve_a_card_without_starting_a_crown_race() {
        let mut d = four_players();
        d.fe.profile = Profile::default();
        d.fe.profile.settings.set(Key::MusicVolume, 30);
        d.fe.set_audio_route(Some(AudioRoute::Usb), &mut d.cmds);
        d.fe.switch_player(2, &mut d.cmds);
        d.fe.set_day(20_805); // automatic pick on the title
        d.fe.set_audio_route(Some(AudioRoute::Wired), &mut d.cmds);
        d.fe.switch_player(3, &mut d.cmds);
        d.fe.profile.settings.set(Key::InputOffset, 42);
        d.fe.set_audio_route(Some(AudioRoute::Usb), &mut d.cmds);
        d.fe.profile.settings.set(Key::InputOffset, 0);
        d.fe.switch_player(1, &mut d.cmds);
        d.frame(MenuInput::default());
        d.click(Act::Players);
        let l = d.fe.layout();
        for (n, text) in [(0, "1"), (2, "+"), (3, "4")] {
            assert_eq!(l.buttons[l.find(Act::Player(n)).unwrap()].text, text);
            assert_eq!(l.find(Act::ClearPlayer(n)).is_some(), text != "+");
        }
        assert_eq!(d.fe.crown("glasswork", Difficulty::Normal), None);
        d.fe.clear_player(0, &mut d.cmds);
        d.frame(MenuInput::default());
        let l = d.fe.layout();
        assert_eq!(l.buttons[l.find(Act::Player(0)).unwrap()].text, "+");
        assert!(l.find(Act::ClearPlayer(0)).is_none());
    }

    #[test]
    fn protected_slots_warn_before_selection_and_after_hand_over() {
        let mut d = four_players();
        d.fe.set_player_saves([true, false, false, true]);
        d.click(Act::Players);
        let l = d.fe.layout();
        assert_no_collisions(l, "protected slots");
        assert_eq!(l.labels.iter().filter(|label| label.text == "NO SAVE").count(), 2);
        for n in [1, 2] {
            assert!(l.find(Act::ClearPlayer(n)).is_none());
            let card = &l.buttons[l.find(Act::Player(n)).unwrap()];
            assert!(card.enabled);
            assert_eq!(card.text, (n + 1).to_string());
        }
        assert_eq!(l.buttons[l.find(Act::Player(3)).unwrap()].text, "+");
        assert!(l.find(Act::ClearPlayer(0)).is_some());

        for (n, text) in [(2, "3 NO SAVE"), (0, "PLAYER 1"), (1, "2 NO SAVE")] {
            d.fe.switch_player(n, &mut d.cmds);
            d.frame(MenuInput::default());
            let l = d.fe.layout();
            assert_no_collisions(l, "save status");
            assert_eq!(l.buttons[l.find(Act::Players).unwrap()].text, text);
        }
        // The host tells every frame: the same news costs no new layout.
        d.fe.set_player_saves([true, false, false, true]);
        assert!(!d.fe.dirty);
        d.fe.set_player_saves([true; players::PLAYERS]);
        assert!(d.fe.dirty);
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
        d.t += crate::menu::held::HOLD_SECS;
        d.frame(hold(bin, false));
        assert_eq!(d.take(), vec![]);
        // Held: once, after its time.
        let t0 = d.t;
        d.frame(hold(bin, true));
        while d.fe.hold.is_some() {
            d.frame(hold(bin, false));
        }
        assert!((d.t - t0 - crate::menu::held::HOLD_SECS).abs() < 0.05, "{}", d.t - t0);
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
    fn browse_crowns_and_challenge_a_rival() {
        let mut d = four_players();
        d.fe.speed_pct = 75;
        d.fe.no_fail = true;
        d.fe.modifier = Modifier::Fade;
        d.fe.profile.insert("glasswork", clear(4_999));
        d.click(Act::Records);
        d.click(Act::Crowns);
        let song = d.fe.songs.iter().position(|s| s.id == "glasswork").unwrap();
        let chart = Act::Record(song, Difficulty::Normal);
        let l = d.fe.layout();
        assert_no_collisions(l, "crowns");
        let cell = |a| &l.buttons[l.find(a).unwrap()];
        assert_eq!(cell(chart).text, "2");
        assert_eq!(cell(chart).accent, players::PLAYER_COLOURS[1].map(|c| c * 0.35));
        assert_eq!(cell(Act::Record(song, Difficulty::Easy)).text, "-");
        assert!(!cell(Act::Record(song, Difficulty::Expert)).enabled);
        let rays = [None, Some(d.ray_at(chart))];
        d.frame(MenuInput { rays, ..Default::default() });
        assert_no_collisions(d.fe.layout(), "crown comparison");
        for text in ["2  5000", "1  4999"] {
            assert!(d.fe.layout().labels.iter().any(|l| l.text == text));
        }
        d.click(Act::Crowns);
        assert!(!d.fe.show_crowns);
        d.click(Act::Crowns);
        d.click(chart);
        assert_eq!((d.fe.speed_pct, d.fe.no_fail, d.fe.modifier), (100, false, Modifier::None));
        assert!(d.fe.layout().labels.iter().any(|l| l.text == "2  5000"));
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
    fn endless_expert_survives_a_tour_that_requires_hard() {
        let mut d = tour_driver();
        d.click(Act::NextTour);
        d.click(Act::Diff(Difficulty::Expert));
        d.click(Act::PrevTour);
        assert_eq!(d.fe.difficulty, Difficulty::Hard);
        d.click(Act::NextTour);
        assert_eq!(d.fe.difficulty, Difficulty::Expert);
        d.click(Act::PrevTour);
        d.click(Act::Back);
        d.click(Act::Play);
        d.click(Act::NextSong);
        d.click(Act::PrevSong);
        assert_eq!(d.fe.difficulty, Difficulty::Hard);
    }

    #[test]
    fn tours_group_songs_in_unlock_order_without_a_lone_last_song() {
        let base = songs()[1];
        let of = |n: usize| -> Vec<usize> {
            let mut v = vec![songs()[0]];
            v.extend((0..n).map(|i| SongInfo { unlock_stars: i as u32, ..base }));
            tour::tours(&v).iter().map(Vec::len).collect()
        };
        assert_eq!((of(0), of(1), of(9), of(10)), (vec![], vec![1], vec![4, 5], vec![4, 4, 2]));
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
        d.hold(Act::QuitSong);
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
    fn twenty_endless_drops_open_the_crown_after_the_diamond() {
        use crate::profile::{SHELL_ENDLESS, SHELL_ENDLESS_RUNS};
        use pulsefire_core::score::ScoreState;
        let (crown, crown_drops) = SHELL_ENDLESS_RUNS[1];
        assert_eq!((SHELLS[crown].0, crown_drops), ("CROWN", 20));
        let mut d = tour_driver();
        d.fe.songs = crate::catalogue::songs();
        d.click(Act::Back);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        let mut score = ScoreState::new(Difficulty::Normal, false);
        let mut run = |d: &mut Driver, drops: u32| {
            d.click(Act::StartTour);
            for n in 1..=drops {
                score.score = u64::from(n) * 100;
                d.fe.endless_cleared(&score, &mut d.cmds);
            }
            d.fe.endless_failed(&score, &mut d.cmds);
            d.frame(MenuInput::default());
        };
        let news = |d: &Driver| d.fe.layout().labels.iter().filter(|l| l.text.starts_with("+ SHELL")).map(|l| l.text.clone()).collect::<Vec<_>>();
        let open = |d: &Driver| (progress::shell_unlocked(&d.fe.profile, SHELL_ENDLESS), progress::shell_unlocked(&d.fe.profile, crown));
        // One run straight past both: the deepest is named, both are open.
        run(&mut d, crown_drops + 1);
        assert_eq!((open(&d), news(&d)), ((true, true), vec!["+ SHELL CROWN".to_string()]));
        assert_no_collisions(d.fe.layout(), "endless with a new crown");
        run(&mut d, crown_drops);
        assert!(news(&d).is_empty(), "told once");
        // From DIAMOND alone, a run that falls one short opens nothing new.
        let mut d = tour_driver();
        d.fe.songs = crate::catalogue::songs();
        d.click(Act::Back);
        d.click(Act::Tour);
        d.click(Act::PrevTour);
        run(&mut d, 12);
        assert_eq!((open(&d), news(&d)), ((true, false), vec!["+ SHELL DIAMOND".to_string()]));
        run(&mut d, crown_drops - 1);
        assert_eq!((open(&d), news(&d)), ((true, false), vec![]));
        // REWARDS asks for the drops while it is locked.
        d.click(Act::Back);
        d.click(Act::Records);
        d.click(Act::Rewards);
        assert_eq!(d.fe.screen(), Screen::Rewards);
        let row = d.fe.layout().buttons.iter().find(|b| b.act == Act::Equip(Key::Shell, crown as u8)).map(|b| (b.text.clone(), b.enabled));
        assert_eq!(row, Some(("CROWN".to_string(), false)));
        assert!(d.fe.layout().labels.iter().any(|l| l.text == crown_drops.to_string()));
        // Saved and read back, the longest run still holds it.
        d.fe.profile.record_tour(crate::profile::TourBest { songs: crate::profile::ENDLESS_KEY.into(), difficulty: Difficulty::Hard, cleared: crown_drops, score: 1, assist: false });
        let back = Profile::parse(&d.fe.profile.to_text()).unwrap();
        assert!(progress::shell_unlocked(&back, crown));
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
        d.hold(Act::QuitSong);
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
    fn thirty_daily_days_unlock_a_second_tracer_after_cobalt() {
        let long = TRACER_STREAKS[1];
        assert_eq!((TRACER_COLOURS[long.0].0, long.1), ("LIME", 30));
        let mut d = tour_driver();
        let mut won = Vec::new();
        for day in 20_000..20_000 + long.1 {
            d.fe.set_day(day);
            let pick = d.fe.profile.daily.clone().unwrap();
            let song = d.fe.songs.iter().position(|s| s.id == pick.song).unwrap();
            let r = RunResult { modifier: pick.modifier, ..run(song, Difficulty::Easy, Grade::B, 8_000, false) };
            d.fe.song_finished(r, &mut d.cmds);
            let news = &d.fe.result().unwrap().1.tracers_unlocked;
            won.push((news.contains(&TRACER_STREAK), news.contains(&long.0)));
            if news.contains(&long.0) {
                assert!(d.fe.results_layout().labels.iter().any(|l| l.text.contains("+ TRACER LIME")), "the news names it");
                assert_no_collisions(&d.fe.results_layout(), "results with LIME");
            }
        }
        let firsts: Vec<_> = won.iter().enumerate().filter(|w| w.1 .0 || w.1 .1).map(|(n, w)| (n + 1, *w)).collect();
        assert_eq!(firsts, [(7, (true, false)), (30, (false, true))]);
        // A missed day keeps it, and REWARDS shows it open.
        d.fe.set_day(20_100);
        assert_eq!(d.fe.profile.daily.as_ref().map(|x| (x.streak, x.best)), Some((0, 30)));
        assert!(progress::tracer_unlocked(&d.fe.profile, long.0));
        assert!(d.fe.reward_rows(Key::TracerColour)[long.0].2);
        // Below thirty it stays locked and asks for the days in a row.
        d.fe.profile.daily.as_mut().unwrap().best = 29;
        let row = &d.fe.reward_rows(Key::TracerColour)[long.0];
        assert_eq!((row.0, row.2, row.3.0, row.3 .1.as_str()), ("LIME", false, Some(Icon::Daily), "30"));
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
        d.click(Act::Records);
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
                d.fe.profile.add_missions(s.id, diff, 7);
            }
        }
        let mut extra = d.fe.profile.records[0].1;
        for id in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            for diff in Difficulty::ALL {
                extra.difficulty = diff;
                d.fe.profile.insert(id, extra);
                d.fe.profile.add_missions(id, diff, 7);
            }
        }
        for i in d.fe.profile.total_missions()..SHELL_MISSIONS[2].1 {
            d.fe.profile.add_missions(&format!("m{i}"), Difficulty::Easy, 1);
        }
        d.fe.profile.record_tour(crate::profile::TourBest { songs: "a".into(), difficulty: Difficulty::Hard, cleared: 1, score: 1, assist: false });
        d.fe.profile.record_tour(crate::profile::TourBest { songs: crate::profile::ENDLESS_KEY.into(), difficulty: Difficulty::Easy, cleared: 20, score: 1, assist: false });
        d.fe.set_day(20_000);
        d.fe.profile.daily.as_mut().unwrap().best = 999;
        d.click(Act::Rewards);
        fits(d.fe.layout(), "all earned");
        assert!(d.fe.layout().buttons.iter().all(|b| b.enabled));
        d.take();
        for (k, n) in [(Key::TracerColour, TRACER_COLOURS.len()), (Key::Shell, SHELLS.len()), (Key::Arena, ARENAS.len()), (Key::Blaster, BLASTERS.len())] {
            d.click(Act::Equip(k, n as u8 - 1));
            assert_eq!(d.take(), vec![Command::SettingChanged(k)]);
            assert_eq!(d.fe.profile.settings.get(k), n as i32 - 1);
        }
        d.frame(MenuInput { back: true, ..Default::default() });
        assert_eq!(d.fe.screen(), Screen::Records);
        assert!(d.take().contains(&Command::SaveProfile));
    }

    #[test]
    fn stick_previews_locked_rewards_without_equipping_or_fighting_a_resting_laser() {
        let mut d = Driver::new();
        d.click(Act::Records);
        d.click(Act::Rewards);
        let rays = [None, Some(d.ray_at(Act::Equip(Key::Shell, 2)))];
        let rest = MenuInput { rays, ..Default::default() };
        d.frame(rest);
        assert_eq!(d.fe.reward_preview().unwrap().shell, 2);
        d.take();
        for stick in [[1., 0.], [0., -1.]] {
            d.frame(MenuInput { stick, ..rest });
            d.frame(rest);
        }
        let r = d.fe.reward_preview().unwrap();
        assert_eq!((r.tracer, r.shell), (1, 0));
        d.frame(MenuInput { confirm: true, ..rest });
        assert_eq!(d.fe.reward_preview().unwrap(), r);
        assert_eq!(d.fe.profile.settings.get(Key::TracerColour), 0);
        assert!(d.take().is_empty());
        // Stay on the same locked row across columns. Arena changes still dwell.
        for _ in 0..2 {
            d.frame(MenuInput { stick: [1., 0.], ..rest });
            d.frame(rest);
        }
        assert_eq!(d.fe.reward_preview().unwrap().arena, None);
        for _ in 0..40 {
            d.frame(rest);
        }
        assert_eq!(d.fe.reward_preview().unwrap().arena, Some(1));
        d.click(Act::Equip(Key::Shell, 3));
        assert_eq!(d.fe.reward_preview().unwrap().shell, 3);
    }

    #[test]
    fn rewards_preview_follows_the_pointer_and_arenas_wait() {
        let mut d = Driver::new();
        assert_eq!(d.fe.reward_preview(), None);
        d.click(Act::Records);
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

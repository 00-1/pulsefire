//! The whole game above the device layer: front-end menus (`pulsefire-game`),
//! song bank, audio transport requests and gameplay (`game::Play`).
//!
//! The XR host gathers one [`Input`] per frame (poses, trigger edges with
//! their monotonic timestamps, buttons, the audio presentation anchor) and
//! implements [`Host`] (post transport requests, dispatch cues, save). All
//! decisions live here so they run identically in Linux tests.
//!
//! Clocks: shots and judgement use song frames from the audio anchor whose
//! request generation matches the running song; drawing uses the song frame
//! at the predicted display time, shifted by the visual offset.

mod clicks;
pub use clicks::EarlyClicks;
mod haptic_sync;
mod metronome;
use metronome::{COUNT_IN_BEATS, CountIn, with_metronome};
#[cfg(test)]
use metronome::{PREVIEW_CLICK_VEL, even};
mod pass;
mod play_space;
mod replay_load;
mod resting;
mod rewards;
mod section_lead;
pub use play_space::{PlaySpace, yaw_of};
use replay_load::Refused;

use pulsefire_core::knobs::{self, Knob};
use pulsefire_core::modifier::Modifier;
use pulsefire_core::pace::PaceLine;
use pulsefire_core::replay::Replay;
use std::sync::Arc;

use pulsefire_audio::mixer::{BossEntrance, FrameEvent, MixerControls};
use pulsefire_audio::synth::Sfx;
use pulsefire_audio::SfxCmd;
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::clock::Anchor;
use pulsefire_core::geom::{Ray, Vec3};
use pulsefire_core::calibration::drawn_frame;
use pulsefire_game::calib::{CalCommand, VerifyResult};
use pulsefire_game::tutorial::{self, Tutorial, Verdict};
use pulsefire_game::{AudioFault, Command, Feedback, FrontEnd, Key, MenuInput, Profile, Quad, RunResult, Screen};

use crate::danger::{self, Danger};
use crate::handloss::HandLoss;
use crate::game::hit_body::{self, Aim, HitPlanner};
use crate::game::{self, swoop, Cue, HandPose, Play, Scene};
use crate::mesh::MeshId;
use crate::title::{self, Title};
use crate::{fireworks, obstacle_audio, reward_preview, runlog};
use crate::songbank::{self, Prepared, SongBank};
use crate::perf::{Perf, ERR_TICKS};
use crate::transport::Request;
use pulsefire_core::judge::{Arena, Judgement, Part};
use pulsefire_core::obstacle::Level;
use pulsefire_game::menu::players::PLAYER_COLOURS;
use pulsefire_game::ui::{self as gui, Align, Label, PanelPose};

/// Seconds of results-free tail after the last note before the run ends.
const TAIL_SECS: f64 = 2.0;
/// First tutorial attempt starts on this bar of the practice track.
const TUTORIAL_FIRST_BAR: u64 = 1;
/// Fail: music sweeps down for this long before the results screen.
const FAIL_SECS: f64 = 1.5;
/// Results open this long after coming back to a run that ended while away.
const BACK_SECS: f64 = 0.3;
/// A run pauses itself when the audio anchor stays missing this long
/// mid-song (shorter gaps hold trigger edges until it returns).
pub const GAP_PAUSE_SECS: f64 = 0.3;
/// Each change of refresh rate can blank the display, so stepping through
/// REFRESH asks only for the value it stops on.
const REFRESH_SETTLE_SECS: f64 = 0.5;
/// The picture keeps moving this far into such a gap, then holds. Longer
/// than a late timestamp or two, short enough that a wrong guess stays small.
pub(crate) const COAST_NS: i64 = 50_000_000;
// More than 300 ms at 120 Hz. Bound storage even before the first anchor.
const MAX_GAP_POLLS: usize = 64;
const MAX_GAP_SHOTS: usize = 2 * MAX_GAP_POLLS;

struct GapPoll {
    ns: i64,
    /// Predicted display time the head and hands were located at.
    display_ns: i64,
    head: HandPose,
    hands: [HandPose; 2],
    held: [bool; 2],
    releases: [Option<i64>; 2],
    shots: std::ops::Range<usize>,
    confirm: Option<i64>,
}

/// A start or resume whose audio never anchors (stalled stream, frozen
/// timestamps and no callbacks) gives up after this long: the host reopens
/// the stream and the run pauses so it can resume on the new one. Covers the
/// slowest normal first anchor (Bluetooth, a few hundred ms) with margin.
pub const ANCHOR_START_SECS: f64 = 1.5;
/// Tutorial step 1 target: distance ahead of the head, metres.
pub const START_TARGET_DIST: f32 = 4.0;
/// Drawn radius of the step 1 target, metres (a song target is ~0.2).
const START_TARGET_SIZE: f32 = 0.32;
/// Hit radius of the step 1 target: untimed and generous, it only teaches
/// pointing (about 10 degrees either side at 4 m).
const START_TARGET_HIT: f32 = 0.7;
/// After the step 1 hit: burst and recentre before the lessons' count-in.
const START_TARGET_SECS: f64 = 0.5;
/// AUTO RECENTRE: how long a start waits for the host to re-face the
/// play space (normally one frame) before it starts unrecentred (no
/// tracked head, or the runtime refused the new space).
pub const START_RECENTRE_WAIT_SECS: f64 = 0.3;

/// AUTO RECENTRE progress for the pending start.
#[derive(Clone, Copy, Debug, PartialEq)]
enum StartFacing {
    Idle,
    /// Recentre asked at this display time; the start waits for it.
    Asked(f64),
    /// The host recentred: the start may run.
    Done,
}

/// Settings rows the Quest host applies, in row order within each tab
/// (`menu::SettingsGroup`: INPUT, VISUAL, COMFORT, AUDIO, SYSTEM; at most
/// `menu::SETTINGS_ROWS` each).
pub const VISIBLE_SETTINGS: [Key; 30] = [
    Key::InputOffset,
    Key::VisualOffset,
    Key::DominantHand,
    Key::OneHand,
    Key::FireButton,
    Key::FirePoint,
    Key::AimAngle,
    Key::Assist,
    Key::ApproachSpeed,
    Key::ShowMs,
    Key::Brightness,
    Key::HandColours,
    Key::TracerColour,
    Key::Arena,
    Key::Shell,
    Key::LargeMenu,
    Key::Seated,
    Key::Obstacles,
    Key::RecentreOnStart,
    Key::ReduceMotion,
    Key::RideSpeed,
    Key::FloorGrid,
    Key::MusicVolume,
    Key::SfxVolume,
    Key::HitVolume,
    Key::WorldVolume,
    Key::Haptics,
    Key::RefreshRate,
    Key::PerfHud,
    Key::JudgeOverlay,
];

/// Gameplay view options from the profile settings, with song `song_id`'s
/// arena palette as chosen by SETTINGS > ARENA (`progress::arena_for`).
pub fn view_of(p: &Profile, song_id: &str) -> game::View {
    let s = &p.settings;
    let tracer = s.get(Key::TracerColour) as usize;
    let (_, left, right) = pulsefire_game::profile::HAND_COLOURS[s.get(Key::HandColours) as usize];
    let v = game::View {
        hands: [left, right],
        brightness: s.get(Key::Brightness) as f32 / 100.0,
        reduce_motion: s.flag(Key::ReduceMotion),
        tracer: (tracer > 0 && pulsefire_game::progress::tracer_unlocked(p, tracer))
            .then(|| pulsefire_game::profile::TRACER_COLOURS[tracer].1),
        show_ms: s.flag(Key::ShowMs),
        overlay: s.flag(Key::JudgeOverlay),
        grid: s.flag(Key::FloorGrid),
        ride: s.get(Key::RideSpeed) as f32 / 100.0,
        shell: pulsefire_game::progress::shell_for(p) as u8,
        blaster: pulsefire_game::progress::blaster_for(p) as u8,
        ..game::View::default()
    };
    in_arena(v, pulsefire_game::progress::arena_for(p, song_id), song_id)
}

/// `v` in song `song_id`'s arena with this (base, accent) palette.
pub fn in_arena(v: game::View, palette: ([f32; 3], [f32; 3]), song_id: &str) -> game::View {
    // MIDNIGHT is the high-contrast arena: the plain moor, a near-black sky.
    let midnight = palette == pulsefire_game::catalogue::arena_palette(3, song_id);
    game::View {
        arena: palette.0,
        sun: palette.1,
        theme: if midnight { 0 } else { pulsefire_game::catalogue::theme(song_id) },
        sky: if midnight { 0.3 } else { 1.0 },
        ..v
    }
}

/// The Pulse lesson always shows the early/late readout (GAME_DESIGN §7:
/// "pulse targets with the early/late meter on"); later lessons follow the
/// player's setting. Each lesson also gets its demonstration (`Stage::demo`).
pub fn tutorial_view(mut v: game::View, stage: tutorial::Stage) -> game::View {
    v.show_ms |= stage == tutorial::Stage::Pulse;
    v.demo = stage.demo();
    v
}

/// A song's modifier stays out of the lessons before it, except the hand.
fn lesson_modifier(t: &Tutorial, m: Modifier) -> Modifier {
    if t.is_warm_up() && m != Modifier::OneHand { Modifier::None } else { m }
}

/// The tutorial's next attempt, from `start_bar`.
fn lesson(t: &Tutorial, start_bar: u64, rate: u32, arena: Arena) -> Play {
    let chart = t.chart(start_bar);
    let mut play = Play::with_arena(&chart, rate, arena);
    play.set_obstacles(t.obstacles(start_bar, rate, arena.seated));
    if let Some(ticks) = t.boss(start_bar) {
        // MIX ends on a boss, as a song's last drop does.
        play.set_boss([ticks.start, ticks.end].map(|tick| chart.tempo.tick_to_frame(tick, rate)));
    }
    if let Some(ticks) = t.swoop(start_bar) {
        // The bars before it swoop in, as a song's drops do.
        let [from, to] = [ticks.start, ticks.end].map(|tick| chart.tempo.tick_to_frame(tick, rate));
        let bars = ((ticks.end - ticks.start) / tutorial::BAR) as u32;
        play.set_drops(std::iter::once(swoop::Drop { from, to, bars }));
    }
    if t.starts_charged() {
        // The OVERDRIVE lesson: the blocks beat and the letter floats from the start.
        play.score.charge = pulsefire_core::score::CHARGE_NOTES;
    }
    play
}

/// Arena for a new run: the player's head, seated grid, note speed and
/// aim assist.
pub fn arena_of(p: &Profile, head: [f32; 3]) -> Arena {
    Arena {
        head: Vec3 { x: head[0], y: head[1], z: head[2] },
        seated: p.settings.flag(Key::Seated),
        obstacles: p.settings.obstacles(),
        assist: p.settings.flag(Key::Assist),
        // The judge applies it on Easy charts only.
        lean: Some(p.settings.dominant_hand()),
        speed_pct: p.settings.get(Key::ApproachSpeed).clamp(1, 1000) as u16,
        ..Arena::default()
    }
}

pub trait Host {
    /// Post a transport request; returns its generation.
    fn post(&mut self, req: Request) -> u32;
    /// Track the next scheduled entrance across pauses. None on a silent host.
    fn next_entrance(&self) -> Option<BossEntrance>;
    /// Update a lesson on the running practice track without a seek.
    fn revise_warnings(&mut self, gen: u32, events: Arc<[FrameEvent]>);
    /// Cues are already scaled. Hosts mixing several pulses must also
    /// bound the sum to this peak for the frame.
    fn haptic_limit(&mut self, _peak: f32) {}
    fn cue(&mut self, cue: Cue);
    /// All of the frame's cues are in, and its picture is not built yet: a
    /// shot is felt without waiting for it.
    fn cues_done(&mut self) {}
    /// Local days since 1970, for DAILY (0 = unknown).
    fn day(&self) -> u32 {
        0
    }
    /// Player slot `player`'s profile and its best-run recordings share one
    /// persistence policy.
    fn saves_allowed(&self, _player: usize) -> bool {
        true
    }
    fn save_profile(&mut self, player: usize, p: &Profile);
    /// Slot `player` is the one to start with next time.
    fn player_changed(&mut self, _player: usize) {}
    /// Delete slot `player`'s profile and replays, also any still being saved.
    fn clear_player(&mut self, _player: usize) {}
    fn volumes(&mut self, music: f32, sfx: f32);
    fn lowpass(&mut self, hz: f32, ms: f32);
    /// End movement prompts while the music continues after a failure.
    fn mute_warnings(&mut self);
    /// The sound of the world around the player: a bed by
    /// `catalogue::theme`, level 0..=1. Called every frame.
    fn ambience(&mut self, _bed: u8, _level: f32) {}
    /// How many of the song's layers play (`pulsefire_audio::heat`). Called
    /// every frame.
    fn heat(&mut self, _heat: u8) {}
    /// The table of hit notes filed for their beat (`game::hit_body`). None
    /// = hits sound when they are judged.
    fn hit_bodies(&self) -> Option<Arc<MixerControls>> {
        None
    }
    /// Request a display refresh rate (the host picks the nearest supported
    /// rate at or below it).
    fn refresh_rate(&mut self, _hz: f32) {}
    /// A run's audio never anchored after a start or resume
    /// (`ANCHOR_START_SECS`): recover the stream (reopen it).
    fn audio_stalled(&mut self) {}
    /// The player pressed RETRY while audio is off (`set_audio_off`): try
    /// to reopen the output, then report the outcome with `set_audio_off`.
    fn retry_audio(&mut self) {}
    /// Write a best-run replay (`FrontEnd::replay_file` name, relative to
    /// the data dir) atomically, off the frame thread.
    /// `encode` builds the bytes: run it on the save worker (encoding a
    /// full song's tracks is too slow for the frame a song ends).
    fn save_replay(&mut self, _name: &str, _encode: ReplayWriter) {}
    /// A reader for a saved replay. The app runs it on a worker thread
    /// (file I/O never runs on the XR frame thread).
    fn replay_reader(&mut self, _name: &str) -> ReplayReader {
        Box::new(|| None)
    }
}

/// Reads one replay file's bytes (`None` if missing or unreadable).
pub type ReplayReader = Box<dyn FnOnce() -> Option<Vec<u8>> + Send>;

/// Encodes one replay's `.pfr` bytes from tracks shared with the app.
pub type ReplayWriter = Box<dyn FnOnce() -> Vec<u8> + Send>;

/// Replay tracks shared between the last run, watches and save workers.
/// `Arc<Vec<_>>` (not `Arc<[_]>`) so a finished run's tracks move in
/// without a copy.
type Inputs = Arc<Vec<pulsefire_core::judge::Input>>;
type Poses = Arc<Vec<pulsefire_core::replay::PoseSample>>;

/// A saved replay decoded off the frame thread, its tracks shared with the
/// watch (no per-watch copies).
struct LoadedReplay {
    header: pulsefire_core::replay::ReplayHeader,
    inputs: Inputs,
    poses: Poses,
}

impl From<pulsefire_core::replay::Replay> for LoadedReplay {
    fn from(r: pulsefire_core::replay::Replay) -> Self {
        LoadedReplay { header: r.header, inputs: Arc::new(r.inputs), poses: Arc::new(r.poses) }
    }
}

/// Song select REPLAY: the saved best being read and decoded on a worker.
struct ReplayLoad {
    song: usize,
    diff: Difficulty,
    prep: Arc<Prepared>,
    name: String,
    /// Autoplay: a flawless run built on the worker, not a file.
    auto: bool,
    rx: std::sync::mpsc::Receiver<Result<LoadedReplay, Refused>>,
}

/// Best pace: the points by song frame of the player's best run of this
/// chart, played back on a worker. `last` (the run just finished, perhaps not
/// on disk yet) is tried before the saved file. None unless a replay scores
/// exactly the recorded best: a stale file would race the wrong run.
fn best_pace(last: Option<Replay>, read: ReplayReader, prep: &Prepared, diff: Difficulty, rate: u32, best: u64) -> Option<PaceLine> {
    let race = |r: Replay| pace_of(r, prep, diff, rate, best);
    last.and_then(race).or_else(|| race(replay_load::decode(&read()?, prep, rate).ok()?))
}

fn pace_of(mut r: Replay, prep: &Prepared, diff: Difficulty, rate: u32, best: u64) -> Option<PaceLine> {
    let chart = prep.replay_chart(diff, &r.header);
    if r.header.rate != rate {
        return None;
    }
    PaceLine::verified(&mut r, &chart, best).ok()
}

/// Performance HUD panel above the left controller (GAME_DESIGN §10).
const HUD_PX: f32 = 0.0016;
const HUD_W: f32 = 0.32;
const HUD_H: f32 = 0.105;
/// Error ticks span +-this many ms (about the Good window).
const HUD_ERR_SPAN_MS: f32 = 100.0;
/// Frame-time graph strip on top of the panel (`frame_graph.rs`).
const GRAPH_H: f32 = 0.036;
const GRAPH_GAP: f32 = 0.004;

#[derive(Clone, Copy, Debug)]
pub struct Shot {
    pub hand: usize,
    /// Aim pose located at the edge time.
    pub pose: HandPose,
    /// Trigger edge on CLOCK_MONOTONIC.
    pub mono_ns: i64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Input<'a> {
    /// Predicted display time, seconds (effects clock).
    pub t: f64,
    pub now_ns: i64,
    pub display_ns: i64,
    /// Time to the next frame.
    pub frame_ns: i64,
    pub head: [f32; 3],
    /// Head orientation (x, y, z, w; all zero reads as not tracked).
    pub head_rot: crate::math::Quat,
    /// The head pose is frozen by a tracking dropout: draw with it, but
    /// judge no dodge on it.
    pub head_lost: bool,
    /// Partial tracking permits only a pointed QUIT on the pause panel.
    pub quit_only: bool,
    pub yaw: f32,
    /// Aim poses at the predicted display time.
    pub hands: [HandPose; 2],
    /// Valid display pose with active orientation tracking. Position may be inferred.
    pub aim_tracked: [bool; 2],
    pub shots: &'a [Shot],
    pub held: [bool; 2],
    /// Trigger release edges on CLOCK_MONOTONIC (hold notes).
    pub releases: [Option<i64>; 2],
    pub stick: [f32; 2],
    /// Latest A/X press since the last frame, CLOCK_MONOTONIC.
    pub confirm: Option<i64>,
    /// A/X down, from either hand.
    pub confirm_held: bool,
    /// Latest B/Y press, likewise.
    pub back: Option<i64>,
    /// Menu button: pause while playing.
    pub menu: bool,
    /// Audio presentation anchor and the request generation being presented.
    pub clock: Option<(Anchor, u32)>,
}

struct Running {
    song: usize,
    /// The hand a 1 HAND run is for ([`App::run_hand`]).
    hand: Hand,
    diff: Difficulty,
    prep: Arc<Prepared>,
    play: Play,
    gen: u32,
    /// Last judgement poll. Live uses INPUT, WATCH follows the ghost poses.
    last_frame: i64,
    /// Last music frame at the poll, without either calibration offset.
    presented: i64,
    /// Last scene, including display lead, VISUAL and any brief coast.
    drawn: i64,
    /// Judgement position saved on pause. The picture freezes at `drawn`.
    paused_frame: Option<i64>,
    /// The music may rewind across an entrance already rendered by the deck.
    entrance: Option<BossEntrance>,
    /// The furthest pause point resumed from: a pause inside the resume
    /// count-in rewinds from here again, not a further 4 beats back.
    resume_from: i64,
    end_t: Option<f64>,
    last_note: i64,
    /// Staged tutorial: `play` is the current attempt over the practice track.
    tutorial: Option<Tutorial>,
    /// Watching a replay: recorded inputs and the next one to feed.
    watch: Option<Watch>,
    gap: Gap,
    /// Section practice: the run loops one section.
    section: Option<SectionLoop>,
    endless: Option<EndlessDrop>,
    hand_loss: HandLoss,
    danger: Danger,
    /// The count-in being played (song start, resume, section loop):
    /// metronome clicks in the schedule and the closing ring on screen.
    count_in: CountIn,
}

/// The title's music: level against a song's own, and its low-pass.
const TITLE_MUSIC_GAIN: f32 = 0.6;
const TITLE_MUSIC_HZ: f32 = 3000.0;

/// Whole songs and section practice share the same boss beats, including
/// at practice tempo. Play counts only targets in the chart being played,
/// so a section outside the last drop has no fight.
fn song_boss(prep: &Prepared, rate: u32) -> [i64; 2] {
    let bars = prep.spec.boss_bars();
    [bars.start, bars.end].map(|b| prep.beat_frame(b as i64 * 4, rate))
}

/// The song's drops, where targets swoop in.
fn song_drops(prep: &Prepared, rate: u32) -> impl Iterator<Item = swoop::Drop> + '_ {
    let mut bar = 0;
    prep.spec.sections.iter().filter_map(move |&(s, bars)| {
        let from = bar;
        bar += bars;
        let at = |b: u32| prep.beat_frame(i64::from(b) * 4, rate);
        (s == pulsefire_audio::song::Section::Drop).then(|| swoop::Drop { from: at(from), to: at(bar), bars })
    })
}

/// Section practice (GAME_DESIGN §10). The deck loops the music from
/// `loop_start` (count-in bars before the section) to `loop_end` (one beat
/// after it); each time the song clock jumps back a fresh pass of the
/// section's notes starts. Always No-Fail; never reaches results.
struct SectionLoop {
    chart: pulsefire_core::chart::Chart,
    loop_start: i64,
    loop_end: i64,
    /// Music fade before the wrap: the tail beat after the section.
    fade: i64,
    /// Passes finished (wraps).
    passes: u32,
    /// Accuracy (basis points) and full combo of the last finished pass.
    last: Option<(u32, bool)>,
    /// Whole bars of count-in before the section, in beats.
    count_in_beats: u32,
    /// The last finished pass improved the section's practice best.
    last_best: bool,
    /// First bar and length of the section (its practice best's key).
    start_bar: u32,
    bars: u32,
}

impl SectionLoop {
    // Both a wrap and a resume reset judgement and feedback, even for
    // obstacles already passed. Keep the plan used by the audio cues.
    fn fresh_pass(&self, previous: &Play, prep: &Prepared, rate: u32) -> Play {
        let mut play = Play::with_arena(&self.chart, rate, previous.judge.arena);
        play.set_obstacles(previous.judge.obstacles().list().to_vec());
        play.view = previous.view;
        play.set_modifier(previous.modifier());
        play.tune(&prep.hit_notes);
        play.set_boss(song_boss(prep, rate));
        play.set_drops(song_drops(prep, rate));
        play.set_no_fail(true);
        play
    }

    /// Loop bounds for section `s` of `prep`: enough whole bars of count-in
    /// (at least one, at most four) for the section's first targets to fly
    /// in from their spawn point and its `obstacles` to come into view, and
    /// one beat of tail so the last note is judged before the wrap.
    fn new(prep: &Prepared, chart: &pulsefire_core::chart::Chart, s: &pulsefire_game::practice::PracticeSection, approach: i64, obstacles: &[pulsefire_core::obstacle::Obstacle], rate: u32) -> SectionLoop {
        let beat = prep.beat_frames(rate);
        let bar_frame = |bar: i64| prep.beat_frame(bar * 4, rate);
        let first = i64::from(s.start_bar);
        let start = bar_frame(first);
        let end = prep.tempo.tick_to_frame(s.end_tick(), rate);
        let seen = section_lead::first_seen(obstacles, start..end, rate).unwrap_or(i64::MAX);
        let mut k = 1;
        while k < 4 && (start - bar_frame(first - k) < approach + beat || seen < bar_frame(first - k)) {
            k += 1;
        }
        let end = prep.tempo.tick_to_frame(s.end_tick() + u64::from(pulsefire_core::tempo::PPQ), rate);
        let fade = end - prep.tempo.tick_to_frame(s.end_tick(), rate);
        SectionLoop { chart: chart.clone(), loop_start: bar_frame(first - k), loop_end: end, fade, passes: 0, last: None, count_in_beats: 4 * k as u32, last_best: false, start_bar: s.start_bar, bars: s.bars }
    }
}

/// The drop of an ENDLESS run being played (`pulsefire_game::menu::endless`):
/// one section, played once. The next one starts when the song clock is past
/// `end`, on the life, score and combo of this one.
struct EndlessDrop {
    /// One beat after the section: every note judged, tails rung out.
    end: i64,
    /// Music events from here on are left out of the schedule, so the drop
    /// ends instead of running into the next section.
    cut: i64,
}

impl EndlessDrop {
    fn request(&self, prep: &Prepared, count_in: &CountIn, rate: u32, warnings: impl Iterator<Item = FrameEvent>) -> Request {
        let events = &prep.events[..prep.events.partition_point(|e| e.frame < self.cut)];
        Request {
            events: Some(count_in.schedule_with(events, warnings)),
            start: count_in.start(),
            playing: true,
            // Never reached (the next drop is posted first). With a loop
            // point the deck's clock runs on after the last voice, where a
            // finished song's would stop short of `end`.
            loop_end: Some(self.end + 8 * prep.beat_frames(rate)),
            loop_fade: 0,
            delay_secs: Some(prep.delay_secs),
            music_trim: Some(prep.music_trim),
        }
    }
}

/// The dominant controller is put away, not just blocked, after this long.
const HAND_AWAY_SECS: f64 = 2.0;

/// What an ENDLESS run takes into its next drop.
struct EndlessCarry {
    score: pulsefire_core::score::ScoreState,
    /// None once the play space moved (while the next song was built).
    arena: Option<Arena>,
    /// A controller that died in the last second is still to be noticed.
    hand_loss: HandLoss,
    /// 1 HAND stays with the hand that started it.
    hand: Hand,
    /// Beats of Overdrive the drop ended before. The next one pays them out.
    overdrive_beats: i64,
}

/// Missing audio anchors during a live run. Trigger edges carry their own
/// CLOCK_MONOTONIC stamps, so they are kept and mapped onto the song clock
/// once the anchor is back (the judge has not advanced meanwhile and settles
/// inputs in time order, so late delivery changes nothing). A gap longer
/// than `GAP_PAUSE_SECS` pauses the run.
#[derive(Default)]
struct Gap {
    shots: Vec<Shot>,
    polls: Vec<GapPoll>,
    /// Display time the anchor went missing; None while anchored.
    since: Option<f64>,
    /// Last visual song frame since start or resume, including display
    /// lead and VISUAL, independently of INPUT.
    last_drawn: Option<i64>,
    /// Display time `last_drawn` was drawn for.
    last_display_ns: i64,
    /// `now_ns` of the run's first live frame since it started or resumed.
    /// Edges stamped at or before it are the menu press (PLAY, RETRY,
    /// RESUME...) that started the run: never judged, not even as strays.
    armed_ns: Option<i64>,
    /// Display time a live start/resume began waiting for its first anchor.
    waiting: Option<f64>,
}

impl Gap {
    fn for_play() -> Self {
        // Reserve at run start. Both XR input modes supply at most one
        // press per hand per poll. A watch never queues live inputs.
        Self {
            shots: Vec::with_capacity(MAX_GAP_SHOTS),
            polls: Vec::with_capacity(MAX_GAP_POLLS),
            ..Self::default()
        }
    }

    /// The song frame to draw at `display_ns`. One late audio timestamp
    /// withholds the anchor for a frame or two: the picture runs on at the
    /// song's own speed for `COAST_NS`, then holds. Judgement waits either way.
    fn drawn(&self, display_ns: i64, rate: u32) -> Option<i64> {
        let on = display_ns.saturating_sub(self.last_display_ns).clamp(0, COAST_NS);
        self.last_drawn.map(|f| f + on * i64::from(rate) / 1_000_000_000)
    }

    fn reset(&mut self) {
        self.shots.clear();
        self.polls.clear();
        self.since = None;
        self.last_drawn = None;
        self.armed_ns = None;
        self.waiting = None;
    }
}

/// Tutorial step 1 (GAME_DESIGN §7 "pointer and recentre"): one big untimed
/// target straight ahead. Shooting it re-faces the arena to where the player
/// looks (`App::take_recentre`) and starts the lessons.
#[derive(Default)]
struct StartTarget {
    /// Centre and facing yaw; None until placed in front of the head (and
    /// again after the host recentres while it waits).
    at: Option<([f32; 3], f32)>,
    /// Display time it was hit.
    hit_t: Option<f64>,
    /// The host re-faced the space after the hit.
    faced: bool,
}

impl StartTarget {
    fn done(&self, t: f64) -> bool {
        self.hit_t.is_some_and(|h| t >= h + START_TARGET_SECS)
    }
}

struct Watch {
    inputs: Inputs,
    next: usize,
    /// Recorded hand poses (ghost blasters); empty for older replays.
    poses: Poses,
    /// Autoplay (marker AUTOPLAY instead of REPLAY).
    auto: bool,
}

/// Calibration step 3: eight Pulse targets judged like a song with the
/// current offsets, over a click track (song frame 0 = first click).
struct VerifyRun {
    play: Play,
    gen: u32,
    period: i64,
    last_frame: i64,
    last_drawn: i64,
    last_note: i64,
    /// False on the frame START was pressed: that trigger is not a shot.
    live: bool,
    result: VerifyResult,
}

/// The latest finished run, kept for Watch Replay on the results screen.
struct LastRun {
    song: usize,
    diff: Difficulty,
    prep: Arc<Prepared>,
    replay: LoadedReplay,
    /// An autoplay run (watched, never a player's run).
    auto: bool,
    /// Only a record winner can stand in for its file while the save is pending.
    new_best: bool,
}

pub struct App {
    pub fe: FrontEnd,
    bank: SongBank,
    rate: u32,
    run: Option<Running>,
    /// RESUME posts new audio, but only a new run starts a timing report.
    run_serial: u32,
    attempts: Attempts,
    endless_carry: Option<EndlessCarry>,
    /// The song and difficulty that last had lessons before them. Until
    /// another chart starts they ask for none again (also after RESTART), so
    /// one left for later (OVERDRIVE) waits for another song.
    warmed_up: Option<(usize, Difficulty)>,
    /// The host holds back a recentre until no run is on.
    recentre_waits: bool,
    last_run: Option<LastRun>,
    /// WatchBest waiting for its file (dropped to cancel).
    replay_load: Option<ReplayLoad>,
    /// A pulse on every calibration click, to time the motors.
    pub haptic_sync: haptic_sync::HapticSync,
    /// The best run's pace for the run in progress, on its way from a worker.
    pace_load: Option<std::sync::mpsc::Receiver<Option<(PaceLine, Option<usize>)>>>,
    preview: Option<(u32, Arc<Prepared>)>,
    cal_gen: Option<u32>,
    /// Taps and check shots waiting for the current step's audio clock.
    cal_shots: Vec<Shot>,
    cal_keep: Vec<Arc<[pulsefire_audio::mixer::FrameEvent]>>,
    verify: Option<VerifyRun>,
    cmds: Vec<Command>,
    /// Trades places with `cmds` while they run, so that neither is made anew.
    spare_cmds: Vec<Command>,
    menu_rotation: crate::math::Quat,
    cues: Vec<Cue>,
    /// Hit notes filed for their beat.
    pub(crate) hits: HitPlanner,
    quads: Vec<Quad>,
    /// Scratch label for per-frame in-play text (replay marker, section loop
    /// counter): its string is reused, so steady play allocates nothing.
    play_lab: Label,
    /// Frame pacing, latency and judgement-error meter; the host feeds frame
    /// and edge samples and calls `perf.tick` once per second.
    pub perf: Perf,
    /// `debug.pulsefire.perfhud on`: the HUD and its frame-time graph are
    /// shown whatever SETTINGS say (set by the host at start).
    pub perf_hud_forced: bool,
    hud: Vec<Label>,
    hud_seq: u32,
    /// A start (StartSong / WatchBest) waiting for its song to be prepared.
    /// The XR thread never blocks on the bank: it draws a loading ring and
    /// runs the command on the first frame the song is ready.
    pending: Option<Command>,
    /// Suspended by the host and not yet back in the foreground.
    away: bool,
    /// The first frame back supplies the new predicted display time.
    just_returned: bool,
    /// Last active tracking, with startup grace and confirmed losses cleared.
    aim_seen: Option<[f64; 2]>,
    /// Which controllers lie still, as on a desk.
    resting: resting::Resting,
    /// The last head position that was a number. A run started on a frame
    /// whose head is not one is placed here, so its arena centre, walls and
    /// replay stay finite (`harness/glitched_head.rs`).
    placed_head: [f32; 3],
    /// No panel yet after gameplay, WATCH or a timing test. Its first
    /// update sets the earliest display time for a new menu pull.
    panel_since_ns: Option<i64>,
    /// The pause panel may first appear on a valid but untracked view.
    pause_needs_pose: bool,
    /// Song select wants this song's preview once it is ready.
    want_preview: Option<usize>,
    /// When to ask the display for a changed REFRESH setting.
    refresh_at: Option<f64>,
    /// `preview` is the title's quiet music, not one the menu asked for.
    pub(crate) title_music: bool,
    /// The name over the first panels, and the shots fired at it.
    title: Title,
    /// Tutorial step 1 target while it waits to be shot (or its hit burst).
    start_target: Option<StartTarget>,
    /// The host should re-face the arena (see `take_recentre`).
    recentre: bool,
    /// The host should drop the game's recentre request (see `take_recentre_cancel`).
    recentre_cancel: bool,
    /// AUTO RECENTRE for the pending start (`Command::StartSong`).
    start_facing: StartFacing,
    /// Display time of the current frame.
    t: f64,
}

impl App {
    pub fn new(profile: Profile, rate: u32) -> App {
        // Built on first use: now, not on the first hit.
        crate::enemies::cells(crate::enemies::ALL[0]);
        let fe = FrontEnd::new(profile, pulsefire_game::catalogue::songs());
        let mut fe = fe;
        fe.set_calibration_enabled(true, rate);
        fe.set_visible_settings(&VISIBLE_SETTINGS);
        let bank = SongBank::spawn(rate, fe.selected_song(), !fe.profile.tutorial_done || fe.profile.untaught != 0);
        App {
            fe,
            bank,
            rate,
            run: None,
            run_serial: 0,
            attempts: Attempts::default(),
            endless_carry: None,
            warmed_up: None,
            recentre_waits: false,
            last_run: None,
            haptic_sync: Default::default(),
            pace_load: None,
            replay_load: None,
            preview: None,
            cal_gen: None,
            cal_shots: Vec::with_capacity(MAX_GAP_SHOTS),
            cal_keep: Vec::new(),
            verify: None,
            cmds: Vec::with_capacity(16),
            spare_cmds: Vec::with_capacity(16),
            menu_rotation: crate::math::QUAT_ID,
            // Reserved: a dense frame's first cue burst must not grow it mid-song.
            cues: Vec::with_capacity(128),
            hits: HitPlanner::new(),
            quads: Vec::with_capacity(512), // Includes the two lines of a lesson verdict.
            play_lab: Label { text: String::with_capacity(32), x: 0.0, y: 0.0, px: 0.02, align: Align::Centre, colour: gui::TEXT, scale: 1.0 },
            perf: Perf::default(),
            perf_hud_forced: false,
            hud: Vec::new(),
            hud_seq: u32::MAX,
            pending: None,
            away: false,
            just_returned: false,
            aim_seen: None,
            resting: Default::default(),
            placed_head: [0.0, 1.6, 0.0],
            panel_since_ns: Some(i64::MIN),
            pause_needs_pose: false,
            want_preview: None,
            refresh_at: None,
            title_music: false,
            title: Title::default(),
            start_target: None,
            recentre: false,
            recentre_cancel: false,
            start_facing: StartFacing::Idle,
            t: 0.0,
        }
    }

    /// Host, once per frame: the player asked to face the arena where they
    /// look (tutorial step 1). The host re-anchors its play space on the
    /// head (yaw and floor position) and calls [`App::recentred`].
    pub fn take_recentre(&mut self) -> bool {
        std::mem::take(&mut self.recentre)
    }

    /// AUTO RECENTRE stopped waiting (gave up, paused, cancelled or
    /// replaced): the host drops the game's request so the space does not
    /// re-face later (on results). The host takes this before
    /// `take_recentre`, so a new request in the same frame still stands.
    pub fn take_recentre_cancel(&mut self) -> bool {
        std::mem::take(&mut self.recentre_cancel)
    }

    /// The pending start no longer waits for its recentre: forget it and
    /// cancel an outstanding request.
    fn drop_start_facing(&mut self) {
        if matches!(self.start_facing, StartFacing::Asked(_)) {
            self.recentre = false;
            self.recentre_cancel = true;
        }
        self.start_facing = StartFacing::Idle;
    }

    /// Whether the play space may move now: never under a run or a
    /// calibration check (their arena is fixed at the head when they start).
    pub fn can_recentre(&self) -> bool {
        self.run.is_none() && self.verify.is_none()
    }

    /// Host, once per frame: a recentre is wanted but not allowed yet. An
    /// ENDLESS run makes room for it at its next change of drop.
    pub fn set_recentre_waits(&mut self, waits: bool) {
        self.recentre_waits = waits;
    }

    /// Host: the play space moved (recentre, or a runtime recentre event).
    /// Menus re-place in front of the head; a waiting step 1 target too.
    pub fn recentred(&mut self) {
        self.resting.moved_space();
        if matches!(self.start_facing, StartFacing::Asked(_)) {
            self.start_facing = StartFacing::Done;
        }
        if let Some(c) = &mut self.endless_carry {
            c.arena = None;
        }
        self.fe.reanchor();
        if let Some(st) = self.start_target.as_mut() {
            if st.hit_t.is_none() {
                st.at = None;
            } else {
                st.faced = true;
            }
        }
    }

    /// Tests and tools: where the tutorial's step 1 target waits to be shot.
    pub fn start_target(&self) -> Option<[f32; 3]> {
        self.start_target.as_ref().filter(|st| st.hit_t.is_none()).and_then(|st| st.at).map(|(c, _)| c)
    }

    /// Tutorial step 1: place the target ahead of the head, then judge
    /// trigger pulls against it (any hand, untimed).
    fn start_target_frame(&mut self, input: &Input) {
        if self.fe.screen() != Screen::Playing || self.run.is_some() {
            return;
        }
        let Some(st) = &mut self.start_target else { return };
        if st.hit_t.is_some() {
            return;
        }
        let Some((c, _)) = st.at else {
            let y = input.yaw;
            let h = input.head;
            st.at = Some(([h[0] - y.sin() * START_TARGET_DIST, h[1] - 0.1, h[2] - y.cos() * START_TARGET_DIST], y));
            return;
        };
        for s in input.shots {
            let pan = if s.hand == 0 { -0.3 } else { 0.3 };
            self.cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Shot, pan, gain: 0.55, variant: Sfx::shot_variant(s.hand, 0) }));
            self.cues.push(Cue::Haptic { hand: s.hand, amplitude: 0.3, ms: 10 });
            if s.pose.valid && ray_hits(s.pose.pos, s.pose.forward(), c, START_TARGET_HIT) {
                st.hit_t = Some(input.t);
                self.recentre = true;
                let pan = game::Listener::new(input.head, input.head_rot).pan(Vec3 { x: c[0], y: c[1], z: c[2] });
                self.cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::HitPerfect, pan, gain: 0.9, variant: 0 }));
                self.cues.push(Cue::Haptic { hand: s.hand, amplitude: 0.7, ms: 40 });
                break;
            }
            self.cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Stray, pan, gain: 0.5, variant: 0 }));
        }
    }

    /// The step 1 target: a big gem with a slow breathing ring and SHOOT
    /// above; once hit, a fast expanding ring straight ahead of the head
    /// (it outlives the recentre, so it follows the head, not the world).
    fn draw_start_target(&self, input: &Input, view: &game::View, scene: &mut Scene, quads: &mut Vec<Quad>) {
        let Some(st) = &self.start_target else { return };
        let white = [0.92, 0.96, 1.0];
        if let Some(h) = st.hit_t {
            // The gem disappearing, sound and haptics still confirm the hit.
            if view.reduce_motion {
                return;
            }
            let k = ((input.t - h) / START_TARGET_SECS).clamp(0.0, 1.0) as f32;
            let y = input.yaw;
            let d = START_TARGET_DIST;
            let c = [input.head[0] - y.sin() * d, input.head[1] - 0.1, input.head[2] - y.cos() * d];
            let rot = crate::math::quat_look([c[0] - input.head[0], c[1] - input.head[1], c[2] - input.head[2]]);
            let r = START_TARGET_SIZE * (1.0 + 4.0 * k);
            scene.push(MeshId::Shock, c, [r, r, r], rot, [white[0], white[1], white[2], crate::shock_tone::level(k)]);
            return;
        }
        let Some((c, yaw)) = st.at else { return };
        let t = if view.reduce_motion { 0.0 } else { input.t };
        let breath = 0.5 + 0.5 * (t * std::f64::consts::TAU * 0.5).sin() as f32;
        let tint = [0.5 * (view.hands[0][0] + view.hands[1][0]), 0.5 * (view.hands[0][1] + view.hands[1][1]), 0.5 * (view.hands[0][2] + view.hands[1][2])];
        let col = [0.5 * (tint[0] + white[0]), 0.5 * (tint[1] + white[1]), 0.5 * (tint[2] + white[2]), 0.75 + 0.25 * breath];
        let rot = crate::math::quat_look([c[0] - input.head[0], c[1] - input.head[1], c[2] - input.head[2]]);
        let s = START_TARGET_SIZE;
        scene.push(MeshId::Gem, c, [s, s, s], crate::math::quat_axis_angle([0.0, 1.0, 0.0], t as f32 * 0.6), col);
        let r = s * (1.45 + 0.15 * breath);
        scene.push(MeshId::Ring, c, [r, r, r], rot, [white[0], white[1], white[2], 0.35 + 0.3 * breath]);
        let pose = PanelPose { centre: Vec3 { x: c[0], y: c[1] + 0.7, z: c[2] }, yaw };
        let lab = Label { text: "SHOOT", x: 0.0, y: 0.0, px: 0.03, align: Align::Centre, colour: white, scale: 1.0 };
        quads.clear();
        gui::text_quads(&pose, &lab, 0.0, quads);
        for q in quads.iter() {
            game::flat(scene, q);
        }
    }

    pub fn screen(&self) -> Screen {
        self.fe.screen()
    }

    /// Where presses go while they are reserved for something other than
    /// panel buttons. A timing test and its review share the same screen.
    pub fn input_capture(&self) -> Option<Screen> {
        let screen = self.screen();
        (matches!(screen, Screen::Playing | Screen::Replay) || self.fe.calibration_running() || self.fe.verifying()).then_some(screen)
    }

    /// Tools and tests: block until every song and the practice track are
    /// prepared (deterministic starts). Never call this on the XR thread.
    #[cfg(any(test, feature = "desktop"))]
    pub fn wait_for_songs(&mut self) {
        self.bank.fill(self.rate);
    }

    /// Lets the song bank's worker finish what it was building.
    #[cfg(test)]
    pub(crate) fn settle_bank(&mut self) {
        self.bank.settle();
    }

    /// The running (or watched) play with its request generation and last
    /// judged song frame, for desktop bots (`harness`).
    pub fn running(&self) -> Option<(&Play, u32, i64)> {
        self.run.as_ref().map(|r| (&r.play, r.gen, r.last_frame))
    }

    /// The calibration check in flight, like `running`; and the running tap
    /// step's stimuli with its generation.
    pub fn checking(&self) -> Option<(&Play, u32, i64)> {
        self.verify.as_ref().map(|v| (&v.play, v.gen, v.last_frame))
    }
    pub fn tap_step(&self) -> Option<(Vec<i64>, u32)> {
        Some((self.fe.calibration_stimuli(), self.cal_gen?)).filter(|s| !s.0.is_empty())
    }

    /// The run on now (WATCH too), to tell runs apart in whole-song frame
    /// timing (`song_perf`).
    pub fn run_key(&self) -> Option<crate::song_perf::RunKey> {
        self.run.as_ref().map(|r| crate::song_perf::RunKey {
            song: r.prep.spec.id,
            diff: r.diff,
            gen: self.run_serial,
        })
    }

    /// Live play owns the controllers even during a short audio gap.
    /// Menu, loading and WATCH inputs need a usable head pose.
    pub fn playing(&self) -> bool {
        self.fe.screen() == Screen::Playing
            && self.run.as_ref().is_some_and(|r| r.watch.is_none() && r.paused_frame.is_none() && r.end_t.is_none())
    }

    /// A trigger press now would be a shot in a running song (not a menu,
    /// pause, watched run, ending or a clock gap): it may click before the
    /// frame that judges it.
    pub fn shot_live(&self) -> bool {
        self.playing() && self.run.as_ref().is_some_and(|r| r.gap.last_drawn.is_some() && r.gap.since.is_none())
    }

    /// Song cards: note count and density per difficulty, once each song's
    /// charts are prepared.
    /// The tutorial card has none: it plays the practice track, not its charts.
    fn feed_chart_stats(&mut self) {
        for i in 0..self.fe.songs.len() {
            if self.fe.songs[i].tutorial || self.fe.chart_stats(i).is_some() {
                continue;
            }
            if let Some(p) = self.bank.get(i) {
                let [full, one_hand] = p.stats;
                self.fe.set_chart_stats(i, full, one_hand);
            }
        }
    }

    pub fn apply_settings(&mut self, host: &mut dyn Host) {
        self.apply_volumes(host);
        self.refresh_at = None;
        host.refresh_rate(self.fe.profile.settings.get(Key::RefreshRate) as f32);
    }

    /// Apply after each audio open. READY handles the display preference
    /// independently, so route changes leave runtime refresh decisions alone.
    pub fn apply_volumes(&self, host: &mut dyn Host) {
        let s = &self.fe.profile.settings;
        host.volumes(s.get(Key::MusicVolume) as f32 / 100.0, s.get(Key::SfxVolume) as f32 / 100.0);
    }

    fn ms_frames(&self, ms: i32) -> i64 {
        i64::from(ms) * i64::from(self.rate) / 1000
    }

    pub fn suspend(&mut self, host: &mut dyn Host) {
        self.away = true;
        host.ambience(0, 0.0);
        self.fe.cancel_holds();
        self.pause(host);
        self.fe.interrupt_calibration(&mut self.cmds);
        // The player may quit from the system menu.
        self.fe.flush_settings(&mut self.cmds);
        self.run_commands(host, [0.0, 1.6, 0.0]);
        if self.fe.daily_unsaved() {
            self.save_profile(host);
        }
        self.preview = None;
        self.want_preview = None;
        self.title_music = false;
        // Also cover preview loops and the fail sweep. Resume reloads
        // gameplay from paused_frame, independent of the stopped deck.
        host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
    }

    /// Host: the audio output after every stream open (offsets are per route).
    pub fn set_audio_route(&mut self, route: Option<pulsefire_core::calibration::AudioRoute>, host: &mut dyn Host) {
        // A new stream plays unfiltered.
        if let Some(r) = &mut self.run {
            r.danger.reopened();
        }
        self.fe.set_audio_route(route, &mut self.cmds);
        self.run_commands(host, [0.0, 1.6, 0.0]);
    }

    /// Host: audio is off (the stream gave up or never opened; the game
    /// runs silent on the display clock) or working again.
    pub fn set_audio_off(&mut self, off: bool) {
        match (off, self.fe.audio_fault()) {
            (true, _) => self.fe.set_audio_fault(AudioFault::Off),
            (false, AudioFault::Off | AudioFault::Retrying) => self.fe.set_audio_fault(AudioFault::None),
            _ => {}
        }
    }

    pub fn foreground(&mut self, host: &mut dyn Host) {
        self.just_returned |= self.away;
        self.away = false;
        let song = match self.fe.screen() {
            Screen::SongSelect | Screen::Tour => self.fe.preview(),
            Screen::Results => self.fe.result().map(|(r, _)| r.song),
            _ => return,
        };
        self.command(Command::Preview(song), host, [0.0, 1.6, 0.0]);
    }

    /// Host: focus lost or the Android activity paused.
    pub fn pause(&mut self, host: &mut dyn Host) {
        if self.fe.screen() == Screen::Replay {
            self.fe.stop_replay(&mut self.cmds);
            self.run_commands(host, [0.0, 1.6, 0.0]);
            return;
        }
        if self.fe.screen() != Screen::Playing {
            log::info!("run not paused: {:?}", self.fe.screen());
            return;
        }
        // The run is ending (fail sweep or the tutorial's closing flash,
        // at most FAIL_SECS): Results follows on its own. Pausing here
        // would show PAUSED over still-playing music and then be replaced
        // by Results, or let QUIT drop a finished attempt.
        if self.run.as_ref().is_some_and(|r| r.end_t.is_some()) {
            log::info!("run not paused: it is ending");
            return;
        }
        self.fe.pause(&mut self.cmds);
        if self.run.as_ref().is_some_and(|r| r.play.sitting()) {
            self.fe.offer_seated_restart();
        }
        self.pause_needs_pose = true;
        self.attempts.snapshot();
        log::info!("run pause");
        if let Some(r) = self.run.as_ref().filter(|r| r.endless.is_some()) {
            self.fe.endless_paused(&r.play.score, &mut self.cmds);
        }
        if let Some(r) = &mut self.run {
            r.gap.reset();
            if r.paused_frame.is_none() {
                r.paused_frame = Some(r.last_frame);
                r.play.replay.record_pause(r.last_frame);
                host.post(Request { events: None, start: r.presented, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
            }
        }
        self.run_commands(host, [0.0, 1.6, 0.0]);
    }

    /// A run paused because its audio clock stopped: the pause screen says
    /// so (unless the host has already given up on audio).
    fn audio_lost(&mut self) {
        // Only a run left on the pause screen says so: a stalled watch
        // returns to a menu, and the run's ending ignores pause; a Lost
        // set there would linger onto the next run's pause panel.
        if self.fe.screen() == Screen::Paused && self.fe.audio_fault() == AudioFault::None {
            self.fe.set_audio_fault(AudioFault::Lost);
        }
    }

    /// Bed and level of the world's sound: full where nothing else plays,
    /// low under menu music, and in a song only where the arena dims (intro,
    /// breaks, the breath before a drop). Silent in calibration, where the
    /// player listens for clicks.
    fn soundscape(&self) -> (u8, f32) {
        let song = self.run.as_ref().map_or(self.fe.selected_song(), |r| r.song);
        let bed = pulsefire_game::catalogue::theme(self.fe.songs[song].id);
        let level = match (&self.run, self.fe.screen()) {
            _ if self.away => 0.0,
            (_, Screen::Calibrate) => 0.0,
            (Some(r), _) if r.paused_frame.is_none() && r.end_t.is_none() => {
                let beat = r.prep.tempo.beat_at_seconds(r.presented as f64 / f64::from(self.rate));
                ((0.9 - r.prep.pulses.show.at(beat).level) * 1.25).clamp(0.0, 0.5)
            }
            _ if self.title_music => 0.6,
            _ if self.preview.is_some() => 0.35,
            _ => 0.8,
        };
        (bed, level)
    }

    /// The menu music's (song select preview or results outro loop) beat
    /// at display time and seconds per beat, once its clock is presented.
    fn preview_beat(&self, input: &Input) -> Option<(f64, f64)> {
        match (&self.preview, input.clock) {
            (Some((g, p)), Some((anc, cg))) if *g == cg => {
                let visual_off = self.ms_frames(self.fe.profile.settings.get(Key::VisualOffset));
                let beat = p.tempo.beat_at_seconds(drawn_frame(anc.song_frame(input.display_ns), visual_off) as f64 / f64::from(self.rate));
                let tick = (beat.max(0.0) * f64::from(pulsefire_core::tempo::PPQ)) as u64;
                Some((beat, 60.0 / p.tempo.bpm_at(tick).max(1.0)))
            }
            _ => None,
        }
    }

    /// START and AUTO use the same chart hand and Easy lane bias.
    /// Only a solo chart follows the controller that is there and held.
    fn run_hand(&self, modifier: Modifier) -> Hand {
        let hand = self.fe.profile.settings.dominant_hand();
        if modifier != Modifier::OneHand {
            return hand;
        }
        let other = if hand == Hand::Left { Hand::Right } else { Hand::Left };
        let away = |h: Hand| {
            let unseen = self.aim_seen.map_or(0.0, |seen| self.t - seen[h as usize]);
            unseen.max(self.resting.secs(h as usize, self.t))
        };
        if away(hand) > HAND_AWAY_SECS && away(other) < HAND_AWAY_SECS / 2.0 {
            other
        } else {
            hand
        }
    }

    fn menu_frame(&mut self, input: &Input, accept_input: bool) {
        // A pull or a button press after sync can still belong to the song
        // on screen. Wait for the first picture of the new panel, even when
        // a pause was requested between frames. WATCH itself still takes
        // stop presses.
        let after = if self.input_capture().is_none() {
            *self.panel_since_ns.get_or_insert(input.display_ns.max(input.now_ns))
        } else {
            i64::MIN
        };
        let presses = input.shots.iter().filter(|s| s.mono_ns > after);
        // A brief dropout need not cause a suspend/foreground pair.
        // Place a newly opened panel on the first usable view once,
        // without moving the arena or following later head motion.
        if !input.head_lost && std::mem::take(&mut self.pause_needs_pose) {
            self.fe.reanchor();
        }
        let mut mi = MenuInput::default().with_hands(&input.hands);
        let quit_only = input.quit_only && input.head_lost && self.away;
        self.fe.set_quit_only(quit_only);
        if self.fe.screen() == Screen::Paused {
            // Valid last-known poses can stay aimed at QUIT after loss.
            // Only live rotation should own a pause pointer.
            for (ray, tracked) in mi.rays.iter_mut().zip(input.aim_tracked) {
                if !tracked {
                    *ray = None;
                }
            }
        }
        if accept_input && !input.head_lost {
            mi.trigger_held = input.held;
            mi.stick = input.stick;
            mi.confirm = input.confirm.is_some_and(|t| t > after);
            mi.confirm_held = input.confirm_held;
            mi.back = input.back.is_some_and(|t| t > after);
            for s in presses.clone() {
                mi.trigger_down[s.hand] = true;
            }
        }
        let head = Vec3 { x: input.head[0], y: input.head[1], z: input.head[2] };
        self.fe.set_music_beat(self.preview_beat(input));
        if self.away {
            self.fe.hold_results();
        }
        self.menu_rotation = input.head_rot;
        let before = self.fe.screen();
        self.fe.update(input.t, head, input.yaw, &mi, &mut self.cmds);
        // A pull past the first panels is a shot. One that opened another
        // screen, or met the panel, is not.
        if accept_input && !input.head_lost && title::shown(before) && self.fe.screen() == before {
            let (pose, layout) = (self.fe.pose(), self.fe.layout());
            let on_panel = |h: usize| {
                let met = mi.rays[h].and_then(|r| pose.hit(r));
                met.is_some_and(|(x, y, _)| x.abs() <= layout.w * 0.5 && y.abs() <= layout.h * 0.5)
            };
            let aim = title::Aim {
                listener: game::Listener::new(input.head, input.head_rot),
                panel_y: pose.centre.y,
                song: self.fe.songs[self.fe.selected_song()].id,
            };
            for s in presses.clone().filter(|s| s.pose.valid && mi.rays[s.hand].is_some() && !on_panel(s.hand)) {
                self.title.fire(s.hand, &s.pose, input.t, &aim, &mut self.cues);
            }
        }
        if accept_input && quit_only {
            for shot in presses {
                if input.aim_tracked[shot.hand] {
                    self.fe.quit_if_pointed(shot.hand, &mut self.cmds);
                }
            }
        }
    }

    pub fn frame(&mut self, input: &Input, host: &mut dyn Host, scene: &mut Scene) {
        let over = scene.over;
        let capture = self.input_capture();
        self.t = input.t;
        if self.refresh_at.is_some_and(|at| input.t >= at || self.fe.screen() != Screen::Settings) {
            self.refresh_at = None;
            host.refresh_rate(self.fe.profile.settings.get(Key::RefreshRate) as f32);
        }
        let seen = self.aim_seen.get_or_insert([input.t; 2]);
        for h in 0..2 {
            if input.aim_tracked[h] {
                seen[h] = input.t;
            }
        }
        self.resting.track(input.t, &input.hands, input.aim_tracked);
        if std::mem::take(&mut self.just_returned) {
            // The runtime may have skipped every frame while suspended.
            if let Some(end) = self.run.as_mut().and_then(|r| r.end_t.as_mut()) {
                *end = end.max(input.t + BACK_SECS);
            }
        }
        self.bank.poll();
        // XR may still render behind the system menu. Skipped dates
        // must not consume offers while the headset is away.
        if matches!(self.fe.screen(), Screen::Title | Screen::SongSelect) && !self.away {
            self.fe.set_day(host.day());
        }
        // A deferred start must not place the arena on a guessed pose
        // just because its worker finished during the dropout, nor on one
        // that is not a number.
        let head_finite = input.head.iter().all(|c| c.is_finite());
        if head_finite {
            self.placed_head = input.head;
        }
        if !input.head_lost && head_finite {
            self.start_target_frame(input);
            self.start_when_ready(host, input.head);
            self.poll_replay_load(host, input.head);
        }
        self.poll_pace_load();
        self.feed_chart_stats();
        if input.menu && matches!(self.fe.screen(), Screen::Playing | Screen::Replay) {
            self.pause(host);
        }

        // Calibration: clock frames every frame, taps without input offset.
        if self.fe.screen() == Screen::Calibrate {
            // Capture before menu commands so START cannot tap or shoot.
            // Keep the original edge time and pose across a brief gap.
            let tapping = self.fe.calibration_running();
            if tapping || self.verify.as_ref().is_some_and(|v| v.live) {
                let room = MAX_GAP_SHOTS - self.cal_shots.len();
                self.cal_shots.extend(input.shots.iter().take(room).copied());
            }
            let anc = input.clock.filter(|(_, g)| Some(*g) == self.cal_gen).map(|(a, _)| a);
            let now = anc.map(|a| a.song_frame(input.now_ns));
            let display = anc.map(|a| a.song_frame(input.display_ns));
            if let (Some(a), true) = (anc, tapping) {
                for s in self.cal_shots.drain(..) {
                    if self.fe.calibration_tap(a.song_frame(s.mono_ns)) {
                        self.cues.push(Cue::Haptic { hand: s.hand, amplitude: 0.3, ms: 10 });
                    }
                }
            }
            if let (Some(a), true, true) = (anc, tapping, self.haptic_sync.on) {
                self.haptic_sync.frame(self.fe.calibration_clicks(), self.cal_gen.unwrap_or(0), &a, input.now_ns, input.frame_ns, &mut self.cues);
            }
            // Settle the last window only after delivering any delayed tap.
            self.fe.calibration_frame(now, display, &mut self.cmds);
        }

        // A lost controller is named until it is back or the run goes on.
        if self.fe.screen() == Screen::Paused {
            if let Some(r) = &mut self.run {
                r.hand_loss.paused(input.aim_tracked);
            }
        }
        if self.fe.hand_lost().is_some_and(|h| input.aim_tracked[h as usize] || self.fe.screen() != Screen::Paused) {
            self.fe.set_hand_lost(None);
        }

        // Menus.
        if self.fe.screen() != Screen::Playing {
            // A pause, the end of WATCH or the last calibration window
            // can expose new buttons after this poll was already taken.
            self.menu_frame(input, capture == self.input_capture());
        }
        self.run_commands(host, self.placed_head);

        // Gameplay.
        let settings = self.fe.profile.settings.clone();
        // Menus wear the selected song's palette.
        let song_id = self.fe.songs[self.fe.selected_song()].id;
        let reward = self.fe.reward_preview();
        let mut menu_view = view_of(&self.fe.profile, song_id);
        if let Some(i) = reward.and_then(|r| r.arena) {
            menu_view = in_arena(menu_view, pulsefire_game::catalogue::arena_palette(i, song_id), song_id);
        }
        // A blaster pointed at in REWARDS is tried on, locked or not.
        if let Some(r) = reward {
            menu_view.blaster = r.blaster as u8;
        }
        let input_off = self.ms_frames(settings.get(Key::InputOffset));
        let visual_off = self.ms_frames(settings.get(Key::VisualOffset));
        let mut finished = None;
        let mut watch_done = false;
        let mut warm = false;
        let mut drop_cleared = false;
        let mut drop_failed = false;
        let mut gap_pause = false;
        let mut hand_lost = None;
        let mut stalled = false;
        let mut save_profile = false;
        // Keep menu feedback on the pointing hand. Snapshot the run before
        // results or an ENDLESS transition can replace it on this frame.
        let gameplay_start = self.cues.len();
        let mut motors = [true; 2];
        let bodies = host.hit_bodies().filter(|_| knobs::get(Knob::HitBody) > 0.5);
        let mut planned = false;
        if let Some(r) = &mut self.run {
            let clock = input.clock.filter(|(_, g)| *g == r.gen).map(|(a, _)| a);
            let screen = if r.watch.is_some() { Screen::Replay } else { Screen::Playing };
            let live = r.paused_frame.is_none() && self.fe.screen() == screen;
            if live {
                if r.watch.is_some() {
                    motors = [false; 2];
                } else if r.play.modifier() == Modifier::OneHand {
                    motors[1 - r.hand as usize] = false;
                }
            }
            // Pauses and missing anchors skip judgement. Observers still
            // read this frame and must not count the last hit again.
            r.play.clear_outcomes();
            // Even in Watch, listen from the viewer, never the recorded head.
            r.play.listener = game::Listener::new(input.head, input.head_rot);
            // A pose that is not a number is untracked: it would pass every
            // later wall and spoil the replay (`harness/glitched_head.rs`).
            let finite = head_finite && input.head_rot.iter().all(|c| c.is_finite());
            let head = HandPose { pos: input.head, rot: input.head_rot, valid: finite && !input.head_lost && input.head_rot.iter().any(|c| *c != 0.0) };
            let armed = if live { *r.gap.armed_ns.get_or_insert(input.now_ns) } else { i64::MAX };
            let shots = input.shots.iter().copied().filter(|s| s.mono_ns > armed);
            // XrHost suppresses an early click only on the frame that
            // consumed the press. Deliver trigger feedback now, even if the
            // clock is missing. Only the trace and judgement need to wait.
            if live && r.watch.is_none() {
                for s in shots.clone() {
                    let seed = clock.map_or(s.mono_ns, |a| a.song_frame(s.mono_ns) - input_off);
                    r.play.trigger_feedback(s.hand, seed, input.t, &mut self.cues);
                }
            }
            if live && r.watch.is_none() && r.end_t.is_none() {
                // In a 1 HAND run the other controller is put down and may sleep.
                let one = r.play.modifier() == Modifier::OneHand;
                let needed = r.hand as usize;
                let fired = [0, 1].map(|h| (!one || h == needed) && shots.clone().any(|s| s.hand == h));
                if one {
                    r.hand_loss.require(needed, input.t);
                }
                hand_lost = r.hand_loss.update(input.t, input.aim_tracked, fired);
            }
            if live && clock.is_none() && r.gap.last_drawn.is_none() && r.end_t.is_none() {
                // This generation has never been presented since the start or resume.
                let since = *r.gap.waiting.get_or_insert(input.t);
                stalled = input.t - since > ANCHOR_START_SECS;
            }
            if live && clock.is_none() {
                // No anchor this frame: keep the stamped edges for when it returns.
                if r.watch.is_none() && r.gap.polls.len() < MAX_GAP_POLLS {
                    let start = r.gap.shots.len();
                    r.gap.shots.extend(shots.clone());
                    r.gap.polls.push(GapPoll {
                        ns: input.now_ns,
                        display_ns: input.display_ns,
                        head,
                        hands: input.hands,
                        held: input.held,
                        releases: input.releases,
                        shots: start..r.gap.shots.len(),
                        confirm: input.confirm.filter(|_| r.end_t.is_none()),
                    });
                }
                if r.gap.last_drawn.is_some() && r.end_t.is_none() {
                    let since = *r.gap.since.get_or_insert(input.t);
                    gap_pause = input.t - since > GAP_PAUSE_SECS;
                }
            }
            if let (Some(anc), None, true) = (clock, r.paused_frame, self.fe.screen() == screen) {
                let presented = anc.song_frame(input.now_ns);
                let display = drawn_frame(anc.song_frame(input.display_ns), visual_off);
                // Recorded edges already have corrected song frames. Reveal
                // them with the ghost hands and targets, independently of
                // the viewer's trigger calibration. Play::watch keeps each
                // edge's own timestamp and the recording's order.
                let now = if r.watch.is_some() { display } else { presented - input_off };
                let confirm = input.confirm.filter(|_| r.end_t.is_none());
                let polls = pass::Polls { input, head, armed, input_off, visual_off, confirm };
                if let Some(l) = &mut r.section {
                    // The deck wrapped back to the count-in: a fresh pass starts.
                    if now < r.last_frame - (l.loop_end - l.loop_start) / 2 {
                        // A clock gap can cover the last judgement. Finish
                        // the outgoing pass before saving its practice best.
                        polls.judge(&mut r.play, &r.gap, anc, pass::Pass::Ending(l), &mut self.cues);
                        for o in r.play.outcomes() {
                            self.attempts.record(o, self.rate);
                        }
                        let sc = &r.play.score;
                        if sc.perfect + sc.great + sc.good + sc.miss > 0 {
                            let (acc, fc) = (sc.accuracy_bp(), sc.full_combo());
                            l.last = Some((acc, fc));
                            // PracticeBest has no assist, speed or clock flags.
                            let id = self.fe.songs[r.song].id;
                            let eligible = r.prep.speed_pct == 100 && !r.play.judge.arena.assist && !self.fe.estimated_run();
                            use pulsefire_game::profile::PracticeUpdate;
                            let update = if eligible {
                                self.fe.profile.finish_practice(id, r.diff, l.start_bar, l.bars, acc, fc)
                            } else {
                                PracticeUpdate::Unchanged
                            };
                            l.last_best = update == PracticeUpdate::Improved;
                            save_profile |= update != PracticeUpdate::Unchanged;
                        }
                        l.passes += 1;
                        let t0 = std::time::Instant::now();
                        r.play = l.fresh_pass(&r.play, &r.prep, self.rate);
                        // On-device wrap cost (Play rebuilt and the old pass dropped, XR thread).
                        log::info!("section wrap {}: play rebuilt in {} us", l.passes, t0.elapsed().as_micros());
                    }
                }
                r.presented = presented;
                r.last_frame = now;
                if let Some(since) = r.gap.since.take() {
                    log::info!("audio anchor back after {:.0} ms, {} held edges", (input.t - since) * 1000.0, r.gap.shots.len());
                }
                r.gap.last_drawn = Some(display);
                r.gap.last_display_ns = input.display_ns;
                if self.fe.audio_fault() == AudioFault::Lost {
                    self.fe.set_audio_fault(AudioFault::None);
                }
                if let Some(w) = &mut r.watch {
                    r.play.watch(&w.inputs, &mut w.next, now, input.t, &mut self.cues);
                } else {
                    polls.judge(&mut r.play, &r.gap, anc, pass::Pass::Current(r.section.as_ref()), &mut self.cues);
                    r.gap.polls.clear();
                    r.gap.shots.clear();
                }
                if let Some(b) = &bodies {
                    let aim = match &r.watch {
                        Some(w) => Aim::Recorded(&w.inputs[w.next..]),
                        None => Aim::Hands(&input.hands, (r.play.modifier() == Modifier::OneHand).then_some(r.hand)),
                    };
                    let gain = settings.get(Key::HitVolume) as f32 / 100.0;
                    let frame = hit_body::Frame { key: (anc.epoch, r.gen), now, aim, gain };
                    self.hits.update(b.bodies(), &r.play, &frame, &mut self.cues, gameplay_start);
                    planned = true;
                }
                // Trigger calibration moves judgement only. The music cursor already
                // suppresses beats heard before a pause, even inside the count-in.
                let cutoff = if r.play.finale.is_some() {
                    r.danger.clear_song()
                } else {
                    let beat = r.danger.presented_beat(&r.prep, &anc, input.now_ns, input.frame_ns + crate::haptics::ahead_ns());
                    r.danger.update(&r.play.score, beat, input.t, r.play.milestone_key, &mut self.cues)
                };
                if let Some(hz) = cutoff {
                    host.lowpass(hz, danger::SWEEP_MS);
                }
                if r.tutorial.is_none() && r.section.is_none() && r.endless.is_none() && r.watch.is_none()
                    && !r.play.score.failed && !r.play.finished()
                {
                    r.danger.drop_pulse(&r.prep, input.t, &mut self.cues);
                }
                for o in r.play.outcomes().iter().filter(|_| r.watch.is_none()) {
                    self.attempts.record(o, self.rate);
                    let hit = matches!(o.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good);
                    if hit && matches!(o.part, Part::Note | Part::TwinHalf | Part::Pip(_)) {
                        self.perf.judgement(o.error as f32 * 1000.0 / self.rate as f32);
                    }
                }
                if let Some(tut) = &mut r.tutorial {
                    // Each crossing as it is decided: the DODGE retry drills a hit one.
                    for o in r.play.outcomes().iter().filter(|o| o.part == Part::Obstacle) {
                        if let Some(ob) = r.play.judge.obstacles().list().iter().find(|ob| ob.frame == o.target_frame) {
                            tut.crossed(ob.kind, o.judgement == Judgement::MineHit);
                        }
                    }
                }
                if let (Some(tut), None) = (&mut r.tutorial, r.end_t) {
                    // Once the last note settles, judge the attempt and
                    // queue the next attempt on a downbeat.
                    let beat = r.prep.beat_frames(self.rate);
                    let short = self.fe.first_lessons() && !tut.is_warm_up();
                    if r.play.finished() && now > r.last_note + if short { beat / 4 } else { beat } {
                        tut.review(&r.play.judge);
                        let v = tut.finish(&r.play.score, input.t);
                        let result = tut.last_verdict().unwrap_or(v);
                        let (sfx, gain) = match result {
                            Verdict::Passed => (Sfx::Milestone, 0.6),
                            Verdict::Retry => (Sfx::Miss, 0.4),
                            Verdict::MovedOn | Verdict::Done => (Sfx::UiSelect, 0.5),
                        };
                        self.cues.push(Cue::Sfx(SfxCmd { sfx, pan: 0.0, gain, variant: r.play.milestone_key }));
                        if result == Verdict::Passed {
                            for hand in 0..2 {
                                self.cues.push(Cue::Haptic { hand, amplitude: 0.5, ms: 40 });
                            }
                        }
                        let bar = 4 * beat;
                        // Keep retries on the next downbeat. Leave time to
                        // watch the example before a new skill starts.
                        let lead = if short && v == Verdict::Retry { beat }
                            else if short { r.play.judge.approach_frames() }
                            else { r.play.judge.approach_frames() + beat };
                        let start_bar = ((now + lead) / bar + 1) as u64;
                        let fits = start_bar + tut.stage().bars() + 1 <= tutorial::practice_bars();
                        if v == Verdict::Done || !fits {
                            r.end_t = Some(input.t + tutorial::FLASH_SECS);
                        } else {
                            let arena = r.play.judge.arena;
                            r.play = lesson(tut, start_bar, self.rate, arena);
                            r.play.set_modifier(lesson_modifier(tut, self.fe.run_modifier()));
                            let rise = r.play.boss_entrance();
                            if !r.play.pending_obstacles().is_empty() || rise.is_some() {
                                if rise.is_some() {
                                    // Taken before the growl is posted, so a
                                    // resume after it does not sound it again.
                                    r.entrance = host.next_entrance();
                                }
                                let warnings = obstacle_audio::cues(&r.prep, &r.play).chain(rise);
                                host.revise_warnings(r.gen, r.count_in.schedule_with(&r.prep.events, warnings));
                            }
                            r.play.view = tutorial_view(view_of(&self.fe.profile, r.prep.spec.id), tut.stage());
                            r.play.tune(&r.prep.hit_notes);
                            r.play.set_no_fail(true);
                            r.last_note = r.play.judge.last_frame();
                        }
                    }
                } else if r.end_t.is_none() && r.section.is_none() {
                    if r.play.score.failed {
                        r.play.quick_loss = now < 20 * i64::from(self.rate);
                        r.end_t = Some(input.t + FAIL_SECS);
                        host.mute_warnings();
                        host.lowpass(pulsefire_audio::mixer::FAIL_SWEEP_HZ, 1500.0);
                    } else if let Some(d) = &r.endless {
                        drop_cleared = r.play.finished() && now > d.end;
                    } else if r.play.finished() && now > r.last_note + (TAIL_SECS * f64::from(self.rate)) as i64
                        // A dropped final poll can record shots beyond the normal tail.
                        // A rewind can put them before the last record in file order.
                        && r.watch.as_ref().is_none_or(|w| w.next == w.inputs.len())
                    {
                        r.end_t = Some(input.t);
                    }
                }
            }
            if let (true, Some(e)) = (self.away, &mut r.end_t) {
                // Behind the system menu: the results, their music and the
                // grade wait for the player to come back.
                *e = e.max(input.t + BACK_SECS);
            }
            if r.end_t.is_some_and(|e| input.t >= e) && r.watch.is_some() {
                watch_done = true;
            } else if r.end_t.is_some_and(|e| input.t >= e) && r.tutorial.as_ref().is_some_and(Tutorial::is_warm_up) {
                warm = true;
            } else if r.end_t.is_some_and(|e| input.t >= e) && r.endless.is_some() {
                drop_failed = true;
            } else if r.end_t.is_some_and(|e| input.t >= e) {
                let h = r.prep.chart_hash(r.diff);
                let hash = u64::from_le_bytes([h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]]);
                // The plain chart's hash, MIRROR or not: records are per chart.
                let mut result = RunResult::from_score(r.song, r.diff, hash, &r.play.score, self.rate);
                result.modifier = r.play.modifier();
                result.speed_pct = r.prep.speed_pct;
                result.assist = r.play.judge.arena.assist;
                result.sections = r.play.section_accuracy();
                result.aim = r.play.aim;
                result.boss = r.play.boss_outcome();
                finished = Some(result);
            }
        }
        if !planned {
            self.hits.clear(bodies.as_ref().map(|b| b.bodies()), &mut self.cues);
        }
        if save_profile {
            self.save_profile(host);
        }
        if stalled {
            log::warn!("audio never anchored {ANCHOR_START_SECS} s after start/resume: reopening the stream, pausing");
            host.audio_stalled();
            self.pause(host);
            self.audio_lost();
        } else if gap_pause {
            log::warn!("audio anchor missing for over {GAP_PAUSE_SECS} s mid-song: pausing");
            self.pause(host);
            self.audio_lost();
        } else if let Some(h) = hand_lost {
            let hand = if h == 0 { Hand::Left } else { Hand::Right };
            log::warn!("{hand:?} controller lost mid-song: pausing");
            self.pause(host);
            // The song may have ended on this very frame.
            if self.fe.screen() == Screen::Paused {
                // RESTART can follow the warning immediately, before
                // the usual two-second absence threshold. RESUME keeps
                // r.hand. A fresh tracked pose restores the preference.
                if let Some(seen) = &mut self.aim_seen {
                    seen[h] = f64::NEG_INFINITY;
                }
                self.fe.set_hand_lost(Some(hand));
            }
        }
        // These interruptions happen after the normal menu update.
        // Show the reason on the first paused frame instead of rendering
        // the layout left over from song select or a previous pause.
        if (stalled || gap_pause || hand_lost.is_some()) && self.fe.screen() == Screen::Paused {
            self.menu_frame(input, false);
            self.run_commands(host, self.placed_head);
        }
        // A pause on this very frame goes first: the song starts after it.
        if warm && self.fe.screen() == Screen::Playing {
            if let Some(start) = self.fe.start_again() {
                self.attempts.snapshot();
                log::info!("run quit");
                self.cmds.push(start);
            }
            self.run_commands(host, self.placed_head);
        }
        if watch_done {
            self.attempts.snapshot();
            log::info!("run quit");
            self.run = None;
            host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
            host.lowpass(20_000.0, 300.0);
            self.fe.replay_finished(&mut self.cmds);
            self.run_commands(host, self.placed_head);
        }
        // A pause on this very frame (a lost controller) goes first: RESUME
        // replays the last beats and the drop clears again.
        if drop_cleared && self.fe.screen() == Screen::Playing {
            // The next drop replaces this run in StartSong, on this frame.
            if let Some(r) = &self.run {
                let score = r.play.score.clone();
                self.attempts.snapshot();
                log::info!("endless drop cleared: score {} life {:.0}", score.score, score.health);
                self.cues.push(Cue::Sfx(SfxCmd { sfx: Sfx::Milestone, pan: 0.0, gain: 0.6, variant: r.play.milestone_key }));
                for hand in 0..2 {
                    self.cues.push(Cue::Haptic { hand, amplitude: 0.5, ms: 40 });
                }
                self.fe.endless_cleared(&score, &mut self.cmds);
                // Both ends are on beats. The tail beat has no targets: one
                // spent there still pays for its whole length and no more.
                let beat = |frame| r.prep.beat_index(frame, self.rate);
                let whole = pulsefire_core::judge::OVERDRIVE_BEATS as i64;
                let overdrive_beats = r.endless.as_ref().map_or(0, |e| (beat(score.overdrive.end) - beat(e.cut)).clamp(0, whole));
                self.endless_carry = Some(EndlessCarry { score, arena: Some(r.play.judge.arena), hand_loss: r.hand_loss, hand: r.hand, overdrive_beats });
            }
            self.run_commands(host, self.placed_head);
        }
        if let Some(r) = self.run.take_if(|_| drop_failed) {
            self.attempts.snapshot();
            log::info!("run quit");
            host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
            host.lowpass(20_000.0, 300.0);
            self.fe.endless_failed(&r.play.score, &mut self.cmds);
            self.run_commands(host, self.placed_head);
        }
        if let Some(result) = finished {
            let r = self.run.take().expect("finished run");
            host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
            host.lowpass(20_000.0, 300.0);
            let song_id = self.fe.songs[r.song].id;
            // Before the end: the log reader closes the run there.
            log::info!("{}", std::mem::take(&mut self.hits.tally).line());
            self.attempts.snapshot();
            log::info!("{}", runlog::end(&result));
            if r.tutorial.is_none() {
                self.fe.track_loss(r.play.quick_loss);
            }
            self.fe.song_finished(result, &mut self.cmds);
            // Keep the run for Watch Replay; the best run per chart goes to disk.
            self.last_run = None;
            if r.tutorial.is_none() {
                let mut replay = LoadedReplay::from(r.play.replay); // moves, no copy
                replay.header.input_offset_ms = settings.get(Key::InputOffset);
                replay.header.visual_offset_ms = settings.get(Key::VisualOffset);
                let new_best = self.fe.result().is_some_and(|(_, p)| p.new_best);
                if host.saves_allowed(self.fe.player()) && new_best {
                    let name = self.fe.replay_file(song_id, r.diff);
                    // Encoded by the host's save worker from the shared tracks.
                    let (header, inputs, poses) = (replay.header, replay.inputs.clone(), replay.poses.clone());
                    host.save_replay(&name, Box::new(move || pulsefire_core::replay::Replay::encode(&header, &inputs, &poses)));
                    self.fe.set_saved_replay(&name);
                }
                self.last_run = Some(LastRun { song: r.song, diff: r.diff, prep: r.prep, replay, auto: false, new_best });
            }
            self.fe.set_replay_available(self.last_run.is_some());
            self.run_commands(host, self.placed_head);
        }

        // Calibration step 3: judged like a song, with both offsets applied.
        let mut verified = None;
        if let Some(v) = &mut self.verify {
            let clock = input.clock.filter(|(_, g)| *g == v.gen).map(|(a, _)| a);
            // CHECK should feel like a song even if the grade has to wait.
            if v.live {
                for s in input.shots {
                    let seed = clock.map_or(s.mono_ns, |a| a.song_frame(s.mono_ns) - input_off);
                    v.play.trigger_feedback(s.hand, seed, input.t, &mut self.cues);
                }
            }
            if let Some(anc) = clock {
                let now = anc.song_frame(input.now_ns) - input_off;
                v.play.listener = game::Listener::new(input.head, input.head_rot);
                v.last_frame = now;
                v.last_drawn = drawn_frame(anc.song_frame(input.display_ns), visual_off);
                for s in self.cal_shots.drain(..) {
                    let hand = if s.hand == 0 { Hand::Left } else { Hand::Right };
                    v.play.queue_shot(anc.song_frame(s.mono_ns) - input_off, hand, s.pose, input.t);
                }
                v.live = true;
                v.play.update(now, input.t, &mut self.cues);
                for o in v.play.outcomes().iter().filter(|o| o.part == Part::Note) {
                    match o.judgement {
                        Judgement::Perfect | Judgement::Great | Judgement::Good => {
                            v.result.errors_ms.push(o.error as f32 * 1000.0 / self.rate as f32)
                        }
                        Judgement::Miss => v.result.misses += 1,
                        _ => {}
                    }
                }
                // Half a beat after the last target, so its hit effects play out.
                if v.play.finished() && now > v.last_note + v.period / 2 {
                    verified = Some(std::mem::take(&mut v.result));
                }
            }
        }
        if let Some(r) = verified {
            self.verify = None;
            self.fe.verify_finished(r, &mut self.cmds);
            self.run_commands(host, self.placed_head);
        }

        let (bed, level) = self.soundscape();
        // The multiplier builds the music up; menus and loops hear it plain.
        // Overdrive adds its own layer for as long as it lasts.
        host.heat(self.run.as_ref().map_or(0, |r| {
            if r.play.overdriven(r.last_frame) { pulsefire_audio::heat::OVERDRIVE } else { pulsefire_audio::heat::for_multiplier(r.play.score.multiplier()) }
        }));
        host.ambience(bed, level * settings.get(Key::WorldVolume) as f32 / 100.0);

        // Feedback, scaled by settings.
        // The motors are timed at full strength, whatever the player likes.
        let timing_motors = self.haptic_sync.on && self.fe.screen() == Screen::Calibrate;
        let haptic_scale = if timing_motors { 1.0 } else { settings.get(Key::Haptics) as f32 / 100.0 };
        host.haptic_limit(haptic_scale);
        let hit_gain = settings.get(Key::HitVolume) as f32 / 100.0;
        for (index, mut c) in self.cues.drain(..).enumerate() {
            match c {
                Cue::Hold { hand, ref mut amplitude, .. } | Cue::Accent { hand, ref mut amplitude } | Cue::Haptic { hand, ref mut amplitude, .. } | Cue::Pulse { hand, ref mut amplitude, .. } => {
                    if haptic_scale > 0.0 && (index < gameplay_start || motors[hand]) {
                        *amplitude = amplitude.clamp(0.0, 1.0) * haptic_scale;
                        host.cue(c);
                    }
                }
                Cue::Sfx(mut cmd) if matches!(cmd.sfx, Sfx::HitPerfect | Sfx::HitGreat | Sfx::HitGood | Sfx::Stroke { .. } | Sfx::Beam { .. } | Sfx::Answer | Sfx::Bullseye | Sfx::Split | Sfx::SlugPop | Sfx::Charge(_) | Sfx::Milestone | Sfx::HoldTick) => {
                    if hit_gain > 0.0 {
                        cmd.gain *= hit_gain;
                        host.cue(Cue::Sfx(cmd));
                    }
                }
                other => host.cue(other),
            }
        }
        host.cues_done();

        // Scene.
        scene.clear();
        match &mut self.run {
            Some(r) => {
                if r.paused_frame.is_none() {
                    r.drawn = r.gap.drawn(input.display_ns, self.rate).unwrap_or(r.presented);
                }
                let frame = r.drawn;
                let beat = r.prep.tempo.beat_at_seconds(frame as f64 / f64::from(self.rate));
                // Watching: the recorded hands (ghost blasters) when the replay has them.
                let ghost = r.watch.as_ref().and_then(|w| game::ghost_hands(&w.poses, frame, self.rate));
                if let (Some(w), None) = (&r.watch, r.paused_frame) {
                    r.play.watch_head(frame, &w.poses, &w.inputs);
                }
                r.play.build_tracked_scene(frame, input.t, beat, &r.prep.pulses, r.paused_frame.is_none(), ghost.as_ref().unwrap_or(&input.hands), input.head, scene);
                if r.tutorial.is_none() && r.watch.is_none() && r.section.is_none() && r.endless.is_none()
                    && r.paused_frame.is_none() && r.end_t.is_none()
                {
                    r.play.hints(frame, &mut self.fe.profile.hints, scene);
                }
                if let (None, Some(b)) = (r.paused_frame, r.count_in.at(frame)) {
                    game::count_in_scene(scene, &r.play.judge.arena, b, r.count_in.beats as u32, r.play.view.reduce_motion);
                }
                if r.watch.as_ref().is_some_and(|w| w.auto) {
                    // Chart preview lane overlay: the lock-point grid, labelled.
                    let arena = &r.play.judge.arena;
                    game::lane_grid_scene(scene, arena, pulsefire_core::judge::lean_deg(r.diff, arena.lean));
                }
                if let Some(head) = r.watch.as_ref().and_then(|w| game::ghost_head(&w.poses, frame, self.rate)) {
                    r.play.gaze_scene(&head, scene);
                }
                if r.watch.is_some() {
                    // Replay marker just above the score, slow blink.
                    let (b, k) = (r.play.hud_base(), r.play.hud_scale());
                    let pose = PanelPose { centre: Vec3 { x: b[0], y: b[1] + (game::HUD_SCORE_TOP + 0.2) * k, z: b[2] }, yaw: 0.0 };
                    let lit = if r.play.view.reduce_motion { 1.0 } else { 0.55 + 0.45 * (input.t * std::f64::consts::PI).cos().abs() as f32 };
                    let c = gui::ACCENT;
                    let lab = &mut self.play_lab;
                    lab.text.clear();
                    let auto = r.watch.as_ref().is_some_and(|w| w.auto);
                    lab.text.push_str(if auto { "AUTOPLAY" } else { "REPLAY" });
                    if auto && beat >= 0.0 {
                        // Chart preview: bar.beat (4/4, from 1) to name a spot in the chart.
                        use std::fmt::Write as _;
                        let _ = write!(lab.text, " {}.{}", (beat / 4.0).floor() as i64 + 1, (beat.rem_euclid(4.0)).floor() as i64 + 1);
                    }
                    (lab.y, lab.px, lab.colour) = (0.0, 0.02 * k, [c[0] * lit, c[1] * lit, c[2] * lit]);
                    self.quads.clear();
                    gui::text_quads(&pose, lab, 0.0, &mut self.quads);
                    for q in &self.quads {
                        game::flat(scene, q);
                    }
                }
                if let Some(l) = &r.section {
                    // Section practice: pass number left of the combo digits, the
                    // last pass's accuracy under it (clear of the score HUD).
                    let (b, k) = (r.play.hud_base(), r.play.hud_scale());
                    let pose = PanelPose { centre: Vec3 { x: b[0] - 1.45 * k, y: b[1] + 0.18 * k, z: b[2] }, yaw: 0.0 };
                    use std::fmt::Write as _;
                    let lab = &mut self.play_lab;
                    self.quads.clear();
                    lab.text.clear();
                    let _ = write!(lab.text, "LOOP {}", l.passes + 1);
                    (lab.y, lab.px, lab.colour) = (0.0, 0.02 * k, gui::ACCENT);
                    gui::text_quads(&pose, lab, 0.0, &mut self.quads);
                    if let Some((bp, fc)) = l.last {
                        let fc = if fc { " FC" } else { "" };
                        lab.text.clear();
                        let _ = write!(lab.text, "{}.{}%{fc}", bp / 100, bp % 100 / 10);
                        // Gold when the pass set a new practice best.
                        let colour = if l.last_best { gui::GOLD } else { gui::TEXT };
                        (lab.y, lab.px, lab.colour) = (-0.19 * k, 0.016 * k, colour);
                        gui::text_quads(&pose, lab, 0.0, &mut self.quads);
                    }
                    for q in &self.quads {
                        game::flat(scene, q);
                    }
                }
                if let (Some(_), Some(e)) = (&r.endless, self.fe.endless_run()) {
                    // ENDLESS: the drop being played, where LOOP n goes.
                    use std::fmt::Write as _;
                    let (b, k) = (r.play.hud_base(), r.play.hud_scale());
                    let pose = PanelPose { centre: Vec3 { x: b[0] - 1.45 * k, y: b[1] + 0.18 * k, z: b[2] }, yaw: 0.0 };
                    let lab = &mut self.play_lab;
                    lab.text.clear();
                    let _ = write!(lab.text, "DROP {}", e.cleared + 1);
                    (lab.y, lab.px, lab.colour) = (0.0, 0.02 * k, gui::ACCENT);
                    self.quads.clear();
                    gui::text_quads(&pose, lab, 0.0, &mut self.quads);
                    for q in &self.quads {
                        game::flat(scene, q);
                    }
                }
                if let (Some(tut), Screen::Playing) = (&r.tutorial, self.fe.screen()) {
                    self.quads.clear();
                    let (b, k) = (r.play.hud_base(), r.play.hud_scale());
                    let below = r.play.judge.arena.head.y - (b[1] - game::HUD_BOTTOM * k);
                    let pitch = (below / (game::HUD_DIST * k)).atan();
                    if let Some((stage, u)) = tut.example(input.t) {
                        r.play.example(stage, r.hand as usize, u, scene);
                    }
                    tut.overlay(r.play.judge.arena.head, 0.0, pitch, input.t, r.play.view.hands, &mut self.quads);
                    pull_above_floor(r.play.judge.arena.head, &mut self.quads);
                    for q in &self.quads {
                        game::flat(scene, q);
                    }
                }
            }
            None if self.verify.is_some() => {
                let v = self.verify.as_ref().expect("verify run");
                let frame = v.last_drawn;
                v.play.build_scene(frame, input.t, frame as f64 / v.period as f64, &input.hands, scene);
            }
            None => {
                // Menu music: flash with its accents and kicks, as in play.
                let pulses = self.preview.as_ref().map(|(_, p)| &p.pulses);
                let beat = self.preview_beat(input).map(|(b, _)| (b, pulses));
                // Tutorial step 1 has no panel and no pointer: the blasters
                // keep their sights so the player can aim at SHOOT.
                let aiming = self.start_target.as_ref().is_some_and(|st| !st.done(input.t)) && self.fe.screen() == Screen::Playing;
                game::menu_scene(scene, input.head, input.t, beat, &input.hands, &menu_view, aiming, self.title.shots());
                if title::shown(self.fe.screen()) {
                    self.title.draw(scene, input.head, input.t, beat.map(|(b, _)| b), self.fe.pose().centre.y, &menu_view);
                }
                let mut quads = std::mem::take(&mut self.quads);
                if aiming {
                    self.draw_start_target(input, &menu_view, scene, &mut quads);
                }
                self.quads = quads;
                let waiting = (self.pending.is_some() && !aiming) || self.replay_load.is_some();
                if waiting && matches!(self.fe.screen(), Screen::Playing | Screen::Replay) {
                    self.loading_ring(input.head, if menu_view.reduce_motion { 0.0 } else { input.t }, scene);
                }
            }
        }
        if self.fe.screen() != Screen::Playing {
            if let Some(r) = &reward {
                reward_preview::draw(scene, input.head, input.t, r, &menu_view);
            }
            fireworks::draw(scene, &self.fe.pose(), self.fe.star_ages(), &menu_view);
            self.quads.clear();
            self.fe.build_in(&pulsefire_game::ui::Rim::of(menu_view.arena, menu_view.sun), &mut self.quads);
            for q in &self.quads {
                game::flat(scene, q);
            }
            for (h, p) in self.fe.pointers().iter().enumerate() {
                if let Some((a, b, over)) = p {
                    let c = menu_view.hands[h];
                    let glow = if *over { 1.0 } else { 0.5 };
                    game::line(scene, [a.x, a.y, a.z], [b.x, b.y, b.z], if *over { 0.006 } else { 0.004 }, [c[0], c[1], c[2], glow]);
                }
            }
        }
        if settings.flag(Key::PerfHud) || self.perf_hud_forced {
            self.draw_hud(input, scene);
        }
        if self.input_capture().is_some() {
            self.panel_since_ns = None;
        }
        // Every screen fits its lists, or parts of it go missing.
        debug_assert_eq!(scene.over, over, "{:?}: {:?}", self.screen(), scene.lists.each_ref().map(Vec::len));
    }

    /// Performance HUD: five short rows of numbers plus the latest judgement
    /// errors as ticks on a line, on a small panel above the left controller
    /// turned towards the head. Text is rebuilt only when the 1 Hz snapshot
    /// changes.
    fn draw_hud(&mut self, input: &Input, scene: &mut Scene) {
        let hand = &input.hands[0];
        if !hand.valid {
            return;
        }
        let snap = &self.perf.snap;
        if self.hud_seq != snap.seq {
            self.hud_seq = snap.seq;
            self.hud.clear();
            let row_h = HUD_PX * 10.0;
            for (i, text) in snap.hud_rows().into_iter().enumerate() {
                self.hud.push(Label {
                    text,
                    x: -HUD_W * 0.5 + 0.008,
                    y: HUD_H * 0.5 - 0.006 - i as f32 * row_h,
                    px: HUD_PX,
                    align: Align::Left,
                    colour: if i == 0 { gui::ACCENT } else { gui::TEXT },
                    scale: 1.0,
                });
            }
        }
        let centre = Vec3 { x: hand.pos[0], y: hand.pos[1] + 0.12, z: hand.pos[2] };
        let pose = PanelPose { centre, yaw: (input.head[0] - centre.x).atan2(input.head[2] - centre.z) };
        let rot = pose.quat();
        scene.push(MeshId::Cube, [centre.x, centre.y, centre.z], [HUD_W, HUD_H, 0.002], rot, [0.015, 0.02, 0.045, 0.0]);
        self.quads.clear();
        for l in &self.hud {
            gui::text_quads(&pose, l, 0.003, &mut self.quads);
        }
        // Error line: centre mark, then one tick per recent judgement (+late right).
        let half = HUD_W * 0.5 - 0.012;
        let y = -HUD_H * 0.5 + 0.008;
        let tick = |x: f32, h: f32, c: [f32; 3], out: &mut Vec<Quad>| {
            let p = pose.to_world(Vec3 { x, y, z: 0.003 });
            out.push(Quad { pos: [p.x, p.y, p.z], size: [0.0018, h, 0.002], rot, colour: [c[0], c[1], c[2], 1.0] });
        };
        let p = pose.to_world(Vec3 { x: 0.0, y, z: 0.002 });
        self.quads.push(Quad { pos: [p.x, p.y, p.z], size: [half * 2.0, 0.0008, 0.002], rot, colour: [0.3, 0.35, 0.45, 0.6] });
        tick(0.0, 0.010, gui::DIM, &mut self.quads);
        for (i, e) in snap.errs.iter().take(snap.n_err.min(ERR_TICKS)).enumerate() {
            let x = (e / HUD_ERR_SPAN_MS).clamp(-1.0, 1.0) * half;
            let fresh = (i + 1) as f32 / snap.n_err as f32;
            let c = if *e > 0.0 { [1.0, 0.55, 0.25] } else { [0.3, 0.8, 1.0] };
            tick(x, 0.004 + 0.004 * fresh, [c[0] * fresh, c[1] * fresh, c[2] * fresh], &mut self.quads);
        }
        // Frame-time graph on a strip above: one bar per frame, newest right.
        let floor = HUD_H * 0.5 + GRAPH_GAP + 0.003;
        let strip = pose.to_world(Vec3 { x: 0.0, y: floor + GRAPH_H * 0.5, z: 0.0 });
        scene.push(MeshId::Cube, [strip.x, strip.y, strip.z], [HUD_W, GRAPH_H + 0.006, 0.002], rot, [0.015, 0.02, 0.045, 0.0]);
        let pitch = half * 2.0 / crate::frame_graph::BARS as f32;
        let rect = |x: f32, y: f32, w: f32, h: f32, c: [f32; 4], out: &mut Vec<Quad>| {
            let p = pose.to_world(Vec3 { x, y, z: 0.003 });
            out.push(Quad { pos: [p.x, p.y, p.z], size: [w, h, 0.002], rot, colour: c });
        };
        let budget = floor + crate::frame_graph::budget_height() * GRAPH_H;
        rect(0.0, budget, half * 2.0, 0.0008, [0.3, 0.35, 0.45, 0.6], &mut self.quads);
        for b in self.perf.graph() {
            let x = -half + (b.col as f32 + 0.5) * pitch;
            let h = b.height * GRAPH_H;
            let c = b.tone.rgb().map(|v| v * b.shade);
            rect(x, floor + h * 0.5, pitch * 0.75, h, [c[0], c[1], c[2], 1.0], &mut self.quads);
            if let Some(g) = b.gpu {
                rect(x, floor + g * GRAPH_H, pitch * 0.75, 0.0012, [0.9 * b.shade, 0.9 * b.shade, 0.95 * b.shade, 1.0], &mut self.quads);
            }
        }
        for q in &self.quads {
            game::flat(scene, q);
        }
    }

    /// Run a deferred start once its song is prepared, if the screen still
    /// wants it (a pause holds it; Quit/Stop cancel it). Also starts a song
    /// select preview that was asked for before its song was ready.
    fn start_when_ready(&mut self, host: &mut dyn Host, head: [f32; 3]) {
        // AUTO RECENTRE belongs to one waiting start on the play screen:
        // any path that drops it (Quit, Stop, a replay, a new start) or holds
        // it (pause) ends the wait; a held start asks again when it resumes.
        if self.start_facing != StartFacing::Idle
            && (!matches!(self.pending, Some(Command::StartSong { .. })) || self.fe.screen() != Screen::Playing)
        {
            self.drop_start_facing();
        }
        let want = match self.pending {
            Some(Command::StartSong { song, speed_pct, .. }) => {
                let tut = pulsefire_audio::song::CATALOGUE.get(song).is_some_and(|s| s.tutorial);
                Some((if tut { songbank::PRACTICE } else { song }, speed_pct, Screen::Playing))
            }
            Some(Command::WatchBest { song, .. } | Command::Autoplay { song, .. }) => Some((song, 100, Screen::Replay)),
            _ => None,
        };
        if let Some((i, speed, screen)) = want {
            if self.bank.get_at(i, speed).is_some() && self.fe.screen() == screen {
                if let Some(c) = self.pending.take() {
                    self.command(c, host, head);
                    self.run_commands(host, head);
                }
            }
        }
        self.play_title_music(host);
        if let Some(i) = self.want_preview {
            if self.bank.get(i).is_some() && matches!(self.fe.screen(), Screen::SongSelect | Screen::Tour) && self.run.is_none() {
                self.command(Command::Preview(Some(i)), host, head);
            }
        }
    }

    /// The selected song's break, quietly, on the screens that ask for no
    /// music of their own. Calibration and runs get silence back.
    fn play_title_music(&mut self, host: &mut dyn Host) {
        let idle = matches!(self.fe.screen(), Screen::Title | Screen::Welcome | Screen::Settings | Screen::Records | Screen::Rewards | Screen::Players)
            && self.run.is_none()
            && self.pending.is_none()
            && !self.away;
        if idle && self.preview.is_none() {
            let Some(p) = self.fe.preview().and_then(|i| self.bank.get(i)) else { return };
            let gen = host.post(Request {
                events: Some(p.events.clone()),
                start: p.calm.0,
                playing: true,
                loop_end: Some(p.calm.1),
                loop_fade: 0,
                delay_secs: Some(p.delay_secs),
                music_trim: Some(p.music_trim * TITLE_MUSIC_GAIN),
            });
            host.lowpass(TITLE_MUSIC_HZ, 200.0);
            self.preview = Some((gen, p));
            self.title_music = true;
        } else if !idle && std::mem::take(&mut self.title_music) {
            // A run or calibration that has started owns the deck already.
            self.preview = None;
            if self.run.is_none() && self.verify.is_none() && self.cal_gen.is_none() {
                host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
            }
        }
    }

    /// Read the run to race and play it back on a worker, for the live
    /// difference beside the score: the crown holder's when this run could
    /// take the crown, else (or if theirs cannot be played) the player's own
    /// best. It lands during the count-in; a run without a usable replay just
    /// has none.
    fn load_pace(&mut self, song: usize, diff: Difficulty, crown: bool, prep: &Arc<Prepared>, host: &mut dyn Host) {
        let id = self.fe.songs[song].id;
        let rival = self.fe.rival(id, diff).filter(|_| crown).map(|r| (r.player, r.score, host.replay_reader(&r.replay)));
        let best = self.fe.profile.record(id, diff).map(|r| r.score).filter(|&s| s > 0);
        if rival.is_none() && best.is_none() {
            return;
        }
        let last = self.last_run.as_ref().filter(|l| l.new_best && l.song == song && l.diff == diff);
        let last = last.map(|l| (l.replay.header.clone(), l.replay.inputs.clone()));
        let read = host.replay_reader(&self.fe.replay_file(id, diff));
        let (prep, rate) = (prep.clone(), self.rate);
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let spawned = std::thread::Builder::new().name("pace-load".into()).spawn(move || {
            let t0 = std::time::Instant::now();
            let theirs = rival.and_then(|(n, score, read)| best_pace(None, read, &prep, diff, rate, score).map(|p| (p, Some(n))));
            let pace = theirs.or_else(|| {
                let last = last.map(|(header, inputs)| Replay { header, inputs: (*inputs).clone(), poses: Vec::new() });
                best_pace(last, read, &prep, diff, rate, best?).map(|p| (p, None))
            });
            let whose = match &pace {
                Some((_, Some(n))) => format!("ready (player {})", n + 1),
                Some(_) => "ready".into(),
                None => "none".into(),
            };
            log::info!("best pace: {} in {:.1} ms", whose, t0.elapsed().as_secs_f64() * 1e3);
            let _ = tx.send(pace);
        });
        match spawned {
            Ok(_) => self.pace_load = Some(rx),
            Err(e) => log::warn!("pace worker: {e}"),
        }
    }

    fn poll_pace_load(&mut self) {
        let Some(rx) = &self.pace_load else { return };
        let got = match rx.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            got => got.ok().flatten(),
        };
        self.pace_load = None;
        // Each start replaces or clears the load: it can only be this run's.
        if let Some(r) = self.run.as_mut().filter(|r| r.watch.is_none()) {
            r.play.finish_pace_load(got.map(|(line, rival)| (line, rival.map(|n| PLAYER_COLOURS[n]))));
        }
    }

    /// A saved replay arrived from its worker: watch it if song select's
    /// REPLAY is still waiting for it (StopReplay drops the load).
    fn poll_replay_load(&mut self, host: &mut dyn Host, head: [f32; 3]) {
        let Some(load) = &self.replay_load else { return };
        let res = match load.rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            // The worker always answers unless it panicked, and the same file
            // would only make it panic again.
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(Refused::Stale("worker panicked".into())),
        };
        let load = self.replay_load.take().expect("load in flight");
        if self.fe.screen() != Screen::Replay {
            return;
        }
        match res {
            // The charter is deterministic; a different hash means the chart changed since.
            Ok(r) if load.prep.matches_replay(load.diff, &r.header) => {
                self.last_run = Some(LastRun { song: load.song, diff: load.diff, prep: load.prep, replay: r, auto: load.auto, new_best: false });
                self.command(Command::WatchReplay, host, head);
            }
            other => {
                let why = other.err().unwrap_or_else(|| Refused::Stale("chart changed".into()));
                log::warn!("replay {} not playable: {:?}", load.name, why);
                // Stop offering it for this session (the file is kept, so the
                // next launch offers it once more). The score stays, and the
                // next best to be saved brings REPLAY back.
                if matches!(why, Refused::Stale(_)) && !load.auto {
                    self.fe.forget_saved_replay(&load.name);
                }
                self.replay_denied();
            }
        }
        self.run_commands(host, head);
    }

    fn replay_denied(&mut self) {
        self.fe.replay_finished(&mut self.cmds);
        self.cmds.push(Command::Feedback { hand: None, kind: Feedback::Denied, source: None });
    }

    /// Waiting for a song: a slow ring of eight cubes 3 m ahead at eye
    /// height, one lit cube circling (no text).
    fn loading_ring(&self, head: [f32; 3], t: f64, scene: &mut Scene) {
        const N: usize = 8;
        let lit = ((t * 8.0) as usize) % N;
        for i in 0..N {
            let a = i as f32 / N as f32 * std::f32::consts::TAU;
            let pos = [head[0] + 0.12 * a.sin(), head[1] + 0.12 * a.cos(), head[2] - 3.0];
            let (size, c) = if i == lit { (0.022, [0.4, 0.9, 1.0, 1.0]) } else { (0.014, [0.2, 0.3, 0.4, 1.0]) };
            scene.push(MeshId::Cube, pos, [size; 3], crate::math::QUAT_ID, c);
        }
    }

    fn save_profile(&mut self, host: &mut dyn Host) {
        if host.saves_allowed(self.fe.player()) {
            host.save_profile(self.fe.player(), &self.fe.profile);
            self.fe.profile_saved();
        }
    }

    fn run_commands(&mut self, host: &mut dyn Host, head: [f32; 3]) {
        let mut guard = 0;
        while !self.cmds.is_empty() && guard < 8 {
            guard += 1;
            let mut batch = std::mem::replace(&mut self.cmds, std::mem::take(&mut self.spare_cmds));
            for c in batch.drain(..) {
                self.command(c, host, head);
            }
            self.spare_cmds = batch;
        }
    }

    /// Lessons `song`'s chart needs, over the practice track. The song
    /// itself starts when they end.
    #[allow(clippy::too_many_arguments)]
    fn start_warm_up(&mut self, t: Tutorial, prep: Arc<Prepared>, hand: Hand, song: usize, diff: Difficulty, host: &mut dyn Host, head: [f32; 3]) {
        self.perf.reset_judgements();
        let arena = Arena { lean: None, obstacles: Level::Off, ..arena_of(&self.fe.profile, head) };
        let mut play = lesson(&t, TUTORIAL_FIRST_BAR, self.rate, arena);
        play.set_no_fail(true);
        play.set_modifier(lesson_modifier(&t, self.fe.run_modifier()));
        play.view = tutorial_view(view_of(&self.fe.profile, prep.spec.id), t.stage());
        play.tune(&prep.hit_notes);
        let last_note = play.judge.last_frame();
        let count_in = CountIn::opening(&prep, self.rate);
        let start = count_in.start();
        let warnings = obstacle_audio::cues(&prep, &play);
        let gen = host.post(Request { events: Some(count_in.schedule_with(&prep.events, warnings)), start, playing: true, loop_end: None, loop_fade: 0, delay_secs: Some(prep.delay_secs), music_trim: Some(prep.music_trim) });
        host.lowpass(20_000.0, 100.0);
        self.preview = None;
        self.pace_load = None;
        self.attempts = Attempts::default();
        log::info!("{}", runlog::start(runlog::Kind::Tutorial, prep.spec.id, Difficulty::Easy, 100, play.modifier(), &self.fe.profile));
        self.run_serial = self.run_serial.wrapping_add(1);
        self.run = Some(Running {
            hand,
            song,
            diff,
            prep,
            play,
            gen,
            last_frame: start,
            presented: start,
            drawn: start,
            paused_frame: None,
            entrance: None,
            resume_from: i64::MIN,
            end_t: None,
            last_note,
            count_in,
            tutorial: Some(t),
            watch: None,
            gap: Gap::for_play(),
            hand_loss: HandLoss::default(),
            danger: Danger::default(),
            section: None,
            endless: None,
        });
    }

    fn command(&mut self, c: Command, host: &mut dyn Host, head: [f32; 3]) {
        match c {
            Command::StartSong { song, difficulty, no_fail, speed_pct, section } => {
                self.pending = None;
                let is_tutorial = pulsefire_audio::song::CATALOGUE.get(song).is_some_and(|s| s.tutorial);
                let speed_pct = if is_tutorial { 100 } else { speed_pct };
                let slot = if is_tutorial { songbank::PRACTICE } else { song };
                if is_tutorial && self.run.is_none() {
                    // From the title (not Restart): step 1 first, while the
                    // practice track builds if it is not ready yet.
                    let st = self.start_target.get_or_insert_with(StartTarget::default);
                    if !st.done(self.t) {
                        if self.bank.get_at(slot, 100).is_none() {
                            self.bank.request(slot, 100);
                        }
                        self.run = None;
                        self.pending = Some(Command::StartSong { song, difficulty, no_fail, speed_pct, section });
                        return;
                    }
                }
                // Step 1's recentre has not happened by now (no usable head
                // pose since the hit): the lessons start in the old space,
                // and the request must not re-face the arena at the
                // tutorial's results.
                if self.start_target.take().is_some_and(|st| st.hit_t.is_some() && !st.faced) {
                    self.recentre = false;
                    self.recentre_cancel = true;
                }
                let Some(ready) = self.bank.get_at(slot, speed_pct) else {
                    // Not prepared yet (the player outran the worker, or a
                    // practice tempo is built on demand): build it next and start later.
                    self.bank.request(slot, speed_pct);
                    if self.run.take_if(|r| r.endless.is_some()).is_some() {
                        // An ENDLESS run waits in silence for its next song.
                        host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
                    }
                    self.run = None;
                    self.pending = Some(Command::StartSong { song, difficulty, no_fail, speed_pct, section });
                    return;
                };
                // AUTO RECENTRE (GAME_DESIGN §7 Comfort): face the arena
                // where the player looks. The host recentres between frames
                // (only with no run), so the start waits a frame or two; the
                // arena below is then built on the new space's head. Only a
                // start from song select: Restart and Retry keep the space.
                let mut face = !is_tutorial && self.run.is_none() && !self.fe.start_is_retry() && self.fe.profile.settings.flag(Key::RecentreOnStart);
                // A recentre the player asked for during an ENDLESS run.
                if self.recentre_waits && self.endless_carry.is_some() && self.fe.endless_active() {
                    if self.run.take().is_some() {
                        host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
                    }
                    face = true;
                }
                if !face {
                    self.drop_start_facing();
                } else {
                    let wait = match self.start_facing {
                        StartFacing::Idle => {
                            self.start_facing = StartFacing::Asked(self.t);
                            self.recentre = true;
                            true
                        }
                        StartFacing::Asked(t0) => self.t - t0 < START_RECENTRE_WAIT_SECS,
                        StartFacing::Done => false,
                    };
                    if wait {
                        self.pending = Some(Command::StartSong { song, difficulty, no_fail, speed_pct, section });
                        return;
                    }
                    if self.start_facing != StartFacing::Done {
                        log::warn!("recentre on start: no recentre after {START_RECENTRE_WAIT_SECS} s; starting as placed");
                        self.drop_start_facing();
                    }
                }
                self.start_facing = StartFacing::Idle;
                if self.warmed_up != Some((song, difficulty)) {
                    self.warmed_up = None;
                }
                if !is_tutorial && section.is_none() && self.endless_carry.is_none() && self.fe.profile.untaught != 0 && self.warmed_up.is_none() {
                    let modifier = self.fe.run_modifier();
                    let hand = self.run_hand(modifier);
                    let solo = (modifier == Modifier::OneHand).then_some(hand);
                    let chart = ready.run_chart(difficulty, modifier, hand);
                    let mut needs = tutorial::needs(&chart);
                    // Slugs are not in the chart: they follow from the settings too.
                    let slug = tutorial::later_bits([tutorial::Stage::Slug]);
                    if self.fe.profile.untaught & slug != 0 {
                        let arena = Arena { lean: Some(hand), ..arena_of(&self.fe.profile, head) };
                        if pulsefire_core::judge::Judge::new(&chart, self.rate, arena).obstacles().list().iter().any(|o| o.is_slug()) {
                            needs |= slug;
                        }
                    }
                    if let Some(t) = Tutorial::warm_up(needs & self.fe.profile.untaught, solo) {
                        let Some(prep) = self.bank.get_at(songbank::PRACTICE, 100) else {
                            self.bank.request(songbank::PRACTICE, 100);
                            self.run = None;
                            // Faced already: do not ask for it again while waiting.
                            self.start_facing = StartFacing::Done;
                            self.pending = Some(Command::StartSong { song, difficulty, no_fail, speed_pct, section });
                            return;
                        };
                        // RESTART during the lessons goes to the song.
                        self.fe.taught(t.teaches());
                        self.warmed_up = Some((song, difficulty));
                        self.start_warm_up(t, prep, hand, song, difficulty, host, head);
                        return;
                    }
                }
                // Retry, restart and tour starts can bypass both menus.
                // Bind DAILY to the new run after loading and recentring.
                if !self.away && !is_tutorial && section.is_none() && speed_pct == 100 {
                    self.fe.set_day(host.day());
                }
                self.perf.reset_judgements();
                let modifier = self.fe.run_modifier();
                let carry = self.endless_carry.take().filter(|_| section.is_some() && self.fe.endless_run().is_some_and(|r| !r.over && r.cleared > 0));
                let hand = carry.as_ref().map_or_else(|| self.run_hand(modifier), |c| c.hand);
                let arena = carry.as_ref().and_then(|c| c.arena).unwrap_or_else(|| Arena {
                    lean: Some(hand),
                    ..arena_of(&self.fe.profile, head)
                });
                // Section practice and ENDLESS: only the section's notes. Cut
                // before the judge is built: ENDLESS starts a drop in mid-run.
                let chart = ready.run_chart(difficulty, modifier, hand);
                let practice = section.filter(|_| !is_tutorial).and_then(|i| pulsefire_game::practice::sections(ready.spec.id).get(usize::from(i)).cloned());
                // Cutting the chart restarts obstacle spacing and direction.
                // Rehearse the actual song, including a dodge on beat one.
                // ENDLESS is its own challenge and keeps its drop-local plan.
                let plan = practice.as_ref().filter(|_| !self.fe.endless_active() && arena.obstacles != Level::Off).map(|s| {
                    let span = chart.tempo.tick_to_frame(s.start_tick(), self.rate)..chart.tempo.tick_to_frame(s.end_tick(), self.rate);
                    let song = pulsefire_core::judge::Judge::new(&chart, self.rate, arena);
                    song.obstacles().list().iter().copied().filter(|o| span.contains(&o.frame)).collect()
                });
                let chart = match &practice {
                    Some(s) => std::borrow::Cow::Owned(pulsefire_game::practice::section_chart(&chart, s)),
                    None => chart,
                };
                let (prep, mut play, tut) = if is_tutorial {
                    let prep = ready.clone();
                    let dodge = self.fe.profile.settings.obstacles() != Level::Off;
                    let t = if self.fe.first_lessons() { Tutorial::first(dodge) } else { Tutorial::new(dodge) };
                    let t = if modifier == Modifier::OneHand {
                        t.one_handed(hand)
                    } else {
                        t
                    };
                    // The lessons are placed by hand: no Easy lane bias, and
                    // obstacles only in their own lesson.
                    let play = lesson(&t, TUTORIAL_FIRST_BAR, self.rate, Arena { lean: None, obstacles: Level::Off, ..arena_of(&self.fe.profile, head) });
                    (prep, play, Some(t))
                } else {
                    let prep = ready.clone();
                    let mut play = Play::with_arena(&chart, self.rate, arena);
                    if let Some(list) = plan {
                        play.set_obstacles(list);
                    }
                    (prep, play, None)
                };
                let section = practice.map(|s| SectionLoop::new(&prep, &chart, &s, play.judge.approach_frames(), play.judge.obstacles().list(), self.rate));
                // ENDLESS plays its section once, with a life bar.
                let (section, endless) = match section {
                    Some(l) if self.fe.endless_active() => (None, Some((EndlessDrop { end: l.loop_end, cut: l.loop_end - l.fade }, l))),
                    s => (s, None),
                };
                let mut hand_loss = HandLoss::default();
                if let Some(c) = carry {
                    play.score = c.score;
                    play.score.difficulty = difficulty;
                    // Its frames belong to the drop that is over: what was
                    // left runs on from this one's first beat. It starts
                    // where a whole one would, so the rim keeps its scale.
                    play.score.overdrive = match &endless {
                        Some((_, l)) if c.overdrive_beats > 0 => {
                            let end = i64::from(l.start_bar) * 4 + c.overdrive_beats;
                            let start = end - pulsefire_core::judge::OVERDRIVE_BEATS as i64;
                            prep.beat_frame(start, self.rate)..prep.beat_frame(end, self.rate)
                        }
                        _ => 0..0,
                    };
                    hand_loss = c.hand_loss;
                }
                if let (Some((drop, l)), Some(run)) = (&endless, self.fe.endless_run()) {
                    use pulsefire_game::menu::endless::STEP;
                    play.score.health_cap = run.stage().life as f32;
                    play.score.health = play.score.health.min(play.score.health_cap);
                    // Close each step of the ramp with a fight, even if
                    // this is the song's first drop. Exclude the tail beat.
                    if run.cleared % STEP == STEP - 1 {
                        let bar = l.start_bar + l.bars.saturating_sub(8);
                        play.set_boss([prep.beat_frame(i64::from(bar) * 4, self.rate), drop.cut]);
                    }
                } else if tut.is_none() {
                    play.set_boss(song_boss(&prep, self.rate));
                }
                if tut.is_none() {
                    play.set_drops(song_drops(&prep, self.rate));
                }
                play.set_no_fail(no_fail || tut.is_some() || section.is_some());
                play.score.spare = endless.is_none() && self.fe.spares(difficulty);
                play.set_modifier(modifier);
                play.view = view_of(&self.fe.profile, prep.spec.id);
                play.tune(&prep.hit_notes);
                if let Some(t) = &tut {
                    play.view = tutorial_view(play.view, t.stage());
                }
                let last_note = play.judge.last_frame();
                play.progress_end = (tut.is_none() && section.is_none() && endless.is_none()).then_some(last_note);
                if play.progress_end.is_some() {
                    let secs = pulsefire_game::practice::sections(prep.spec.id);
                    play.set_sections(secs.iter().map(|s| prep.beat_frame(i64::from(s.start_bar + s.bars) * 4, self.rate)));
                }
                let (count_in, loop_end) = match section.as_ref().or(endless.as_ref().map(|e| &e.1)) {
                    // The deck loops the clicks with the music: every pass counts in.
                    Some(l) => (CountIn::new(&prep, i64::from(l.start_bar) * 4 - i64::from(l.count_in_beats), l.count_in_beats as usize, self.rate), Some(l.loop_end)),
                    None => (CountIn::opening(&prep, self.rate), None),
                };
                let start = count_in.start();
                let loop_fade = section.as_ref().map_or(0, |l| l.fade);
                let endless = endless.map(|e| e.0);
                let rise = play.boss_entrance();
                let entrance = rise.filter(|_| section.is_none()).and_then(|_| host.next_entrance());
                let warnings = obstacle_audio::cues(&prep, &play).chain(rise);
                let gen = host.post(match &endless {
                    Some(e) => e.request(&prep, &count_in, self.rate, warnings),
                    None => Request { events: Some(count_in.schedule_with(&prep.events, warnings)), start, playing: true, loop_end, loop_fade, delay_secs: Some(prep.delay_secs), music_trim: Some(prep.music_trim) },
                });
                host.lowpass(20_000.0, 100.0);
                self.preview = None;
                self.pace_load = None;
                if tut.is_none() && section.is_none() && endless.is_none() && speed_pct == 100 && !self.fe.estimated_run() {
                    let crown = !no_fail && self.fe.profile.settings.get(Key::Assist) == 0;
                    self.load_pace(song, difficulty, crown, &prep, host);
                    if self.pace_load.is_some() {
                        play.begin_pace_load();
                    }
                }
                let kind = match (&tut, &section) {
                    _ if endless.is_some() => runlog::Kind::Endless,
                    (Some(_), _) => runlog::Kind::Tutorial,
                    (_, Some(_)) => runlog::Kind::Section,
                    _ => runlog::Kind::Song,
                };
                self.attempts = Attempts::default();
                log::info!("{}", runlog::start(kind, prep.spec.id, difficulty, speed_pct, modifier, &self.fe.profile));
                self.run_serial = self.run_serial.wrapping_add(1);
                self.hits.tally = Default::default();
                self.run = Some(Running {
                    hand,
                    song,
                    diff: difficulty,
                    prep,
                    play,
                    gen,
                    last_frame: start,
                    presented: start,
                    drawn: start,
                    paused_frame: None,
                    entrance,
                    resume_from: i64::MIN,
                    end_t: None,
                    last_note,
                    count_in,
                    tutorial: tut,
                    watch: None,
                    gap: Gap::for_play(),
                    hand_loss,
                    danger: Danger::default(),
                    section,
                    endless,
                });
            }
            Command::Resume => {
                if let Some(r) = &mut self.run {
                    if let Some(p) = r.paused_frame.take() {
                        log::info!("run resume");
                        r.hand_loss.resume(self.t);
                        if let Some(l) = &r.section {
                            // Section practice: the pass starts over from its count-in.
                            r.play = l.fresh_pass(&r.play, &r.prep, self.rate);
                            let warnings = obstacle_audio::cues(&r.prep, &r.play).chain(r.play.boss_entrance());
                            r.gen = host.post(Request { events: Some(r.count_in.schedule_with(&r.prep.events, warnings)), start: l.loop_start, playing: true, loop_end: Some(l.loop_end), loop_fade: l.fade, delay_secs: Some(r.prep.delay_secs), music_trim: Some(r.prep.music_trim) });
                            r.last_frame = l.loop_start;
                        } else {
                            // Regrip where the judge left off, even after a
                            // different output restored its own INPUT offset.
                            let from = p.max(r.resume_from).max(0);
                            r.resume_from = from;
                            r.play.resume_holds(from);
                            // Count back from the beat that was sounding.
                            // Inside any count-in, repeat that same lead-in.
                            if r.presented >= r.count_in.end() {
                                let first = r.prep.beat_index(r.presented, self.rate) - COUNT_IN_BEATS;
                                r.count_in = CountIn::new(&r.prep, first, COUNT_IN_BEATS as usize, self.rate);
                            }
                            let start = r.count_in.start();
                            // The mixer can be ahead of the last poll or on
                            // another stream by now. Re-arm only a future cue.
                            let rise = r.play.boss_entrance().filter(|_| !r.entrance.as_ref().is_some_and(BossEntrance::reached));
                            if rise.is_some() {
                                r.entrance = host.next_entrance();
                            }
                            let warnings = obstacle_audio::cues(&r.prep, &r.play).chain(rise);
                            r.gen = host.post(match &r.endless {
                                Some(e) => e.request(&r.prep, &r.count_in, self.rate, warnings),
                                None => Request { events: Some(r.count_in.schedule_with(&r.prep.events, warnings)), start, playing: true, loop_end: None, loop_fade: 0, delay_secs: Some(r.prep.delay_secs), music_trim: Some(r.prep.music_trim) },
                            });
                            r.last_frame = start;
                        }
                        r.presented = r.count_in.start();
                        r.drawn = r.presented;
                        r.gap.reset();
                    }
                }
            }
            Command::WatchBest { song, difficulty } => {
                self.pending = None;
                let Some(prep) = self.bank.get(song) else {
                    self.bank.prioritise(song);
                    self.run = None;
                    self.pending = Some(Command::WatchBest { song, difficulty });
                    return;
                };
                // Read and decode on a worker; `poll_replay_load` starts the
                // watch when it arrives (the loading ring shows meanwhile).
                let name = self.fe.replay_file(self.fe.songs[song].id, difficulty);
                let read = host.replay_reader(&name);
                // The profile and file save separately. Even a current
                // file for this chart may still hold the previous best.
                let rate = self.rate;
                let best = self.fe.profile.record(self.fe.songs[song].id, difficulty).map(|r| r.score);
                let worker_prep = prep.clone();
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let spawned = std::thread::Builder::new().name("replay-load".into()).spawn(move || {
                    let r = match read() {
                        Some(b) => replay_load::decode(&b, &worker_prep, rate).and_then(|mut r| {
                            let chart = worker_prep.replay_chart(difficulty, &r.header);
                            r.verify_saved(&chart, best).map_err(|e| Refused::Stale(format!("{e:?}")))?;
                            Ok(LoadedReplay::from(r))
                        }),
                        None => Err(Refused::Retry("not readable".into())),
                    };
                    let _ = tx.send(r);
                });
                match spawned {
                    Ok(_) => self.replay_load = Some(ReplayLoad { song, diff: difficulty, prep, name, auto: false, rx }),
                    Err(e) => {
                        log::error!("replay load worker: {e}");
                        self.replay_denied();
                    }
                }
            }
            Command::Autoplay { song, difficulty } => {
                self.pending = None;
                let Some(prep) = self.bank.get(song) else {
                    self.bank.prioritise(song);
                    self.run = None;
                    self.pending = Some(Command::Autoplay { song, difficulty });
                    return;
                };
                // GAME_DESIGN §10 Autoplay: a flawless run of the chart in the
                // player's arena (seat, speed, lean, assist), built on a worker
                // (a long Expert chart is thousands of inputs and poses) and
                // watched like a saved best. Nothing is recorded.
                let rate = self.rate;
                let worker_prep = prep.clone();
                // MIRROR, FADE and 1 HAND show what the modifier does.
                let modifier = self.fe.chosen_modifier();
                let hand = self.run_hand(modifier);
                // Its aim is dead centre: no assist.
                let arena = Arena { assist: false, lean: Some(hand), ..arena_of(&self.fe.profile, head) };
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let spawned = std::thread::Builder::new().name("autoplay".into()).spawn(move || {
                    let mut replay = pulsefire_core::autoplay::replay(&worker_prep.run_chart(difficulty, modifier, hand), rate, arena);
                    replay.header.flags |= modifier.flag();
                    let _ = tx.send(Ok(LoadedReplay::from(replay)));
                });
                match spawned {
                    Ok(_) => self.replay_load = Some(ReplayLoad { song, diff: difficulty, prep, name: "autoplay".into(), auto: true, rx }),
                    Err(e) => {
                        log::error!("autoplay worker: {e}");
                        self.replay_denied();
                    }
                }
            }
            Command::WatchReplay => {
                if let Some(lr) = &self.last_run {
                    let chart = lr.prep.replay_chart(lr.diff, &lr.replay.header);
                    let mut play = Play::for_watch(&chart, lr.replay.header, !lr.replay.poses.is_empty());
                    if !self.fe.songs[lr.song].tutorial {
                        play.set_boss(song_boss(&lr.prep, self.rate));
                        play.set_drops(song_drops(&lr.prep, self.rate));
                    }
                    let modifier = play.modifier();
                    play.view = view_of(&self.fe.profile, lr.prep.spec.id);
                    play.tune(&lr.prep.hit_notes);
                    let last_note = play.judge.last_frame();
                    play.progress_end = Some(last_note);
                    let count_in = CountIn::opening(&lr.prep, self.rate);
                    let start = count_in.start();
                    // Autoplay doubles as the chart preview: metronome on every beat.
                    let preview = lr.auto.then(|| with_metronome(&lr.prep, self.rate));
                    let song = preview.as_deref().unwrap_or(&lr.prep.events);
                    // Keep the boss on the song clock. Spectators need no dodge prompts.
                    let events = match play.boss_entrance() {
                        Some(rise) => count_in.schedule_with(song, [rise]),
                        None => count_in.schedule(song),
                    };
                    let gen = host.post(Request { events: Some(events), start, playing: true, loop_end: None, loop_fade: 0, delay_secs: Some(lr.prep.delay_secs), music_trim: Some(lr.prep.music_trim) });
                    host.lowpass(20_000.0, 100.0);
                    self.preview = None;
                    let kind = if lr.auto { runlog::Kind::Auto } else { runlog::Kind::Replay };
                    self.attempts = Attempts::default();
                    log::info!("{}", runlog::start(kind, lr.prep.spec.id, lr.diff, lr.prep.speed_pct, modifier, &self.fe.profile));
                    self.run_serial = self.run_serial.wrapping_add(1);
                    self.hits.tally = Default::default();
                    self.run = Some(Running {
                        song: lr.song,
                        hand: self.fe.profile.settings.dominant_hand(),
                        diff: lr.diff,
                        prep: lr.prep.clone(),
                        play,
                        gen,
                        last_frame: start,
                        presented: start,
                        drawn: start,
                        paused_frame: None,
                        entrance: None,
                        resume_from: i64::MIN,
                        end_t: None,
                        last_note,
                        tutorial: None,
                        section: None,
                        endless: None,
                        count_in,
                        watch: Some(Watch { inputs: lr.replay.inputs.clone(), next: 0, poses: lr.replay.poses.clone(), auto: lr.auto }),
                        gap: Gap::default(),
                        hand_loss: HandLoss::default(),
                        danger: Danger::default(),
                    });
                }
            }
            Command::StopReplay => {
                self.attempts.snapshot();
                log::info!("run quit");
                self.run = None;
                self.pending = None;
                self.replay_load = None;
                host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
                host.lowpass(20_000.0, 100.0);
            }
            Command::QuitSong => {
                if self.run.as_ref().is_some_and(|r| r.play.showed_hint()) {
                    self.save_profile(host);
                }
                self.attempts.snapshot();
                log::info!("run quit");
                self.run = None;
                self.pending = None;
                self.drop_start_facing();
                self.start_target = None;
                host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
                host.lowpass(20_000.0, 100.0);
            }
            Command::SaveProfile => self.save_profile(host),
            Command::SwitchPlayer(n) => {
                self.save_profile(host);
                self.fe.switch_player(n, &mut self.cmds);
                self.fe.set_day(host.day());
                log::info!("player {}", self.fe.player() + 1);
                host.player_changed(self.fe.player());
                // The last run was somebody else's.
                self.last_run = None;
                self.apply_settings(host);
                // Whoever takes the headset may face another way.
                self.recentre |= self.can_recentre();
            }
            Command::ClearPlayer(n) => {
                if !host.saves_allowed(n) {
                    self.cmds.push(Command::Feedback { hand: None, kind: Feedback::Denied, source: None });
                    return;
                }
                log::info!("player {} cleared", n + 1);
                self.fe.clear_player(n, &mut self.cmds);
                host.clear_player(n);
                if n == self.fe.player() {
                    self.fe.set_day(host.day());
                    self.last_run = None;
                    self.apply_settings(host);
                }
            }
            Command::RetryAudio => host.retry_audio(),
            Command::Knob { knob, from, to } => {
                let at = self.run.as_ref().map(|r| (r.prep.spec.id, r.prep.beat_index(r.last_frame, self.rate)));
                log::info!("{}", runlog::knob(knob, from, to, at));
            }
            // QUIT can now reach song select while suspended. Foreground
            // will ask for the current preview when full tracking returns.
            Command::Preview(Some(_)) if self.away => {}
            Command::Preview(Some(i)) => {
                self.want_preview = None;
                self.title_music = false;
                if self.bank.get(i).is_none() {
                    self.bank.prioritise(i);
                    self.want_preview = Some(i);
                }
                if let Some(p) = self.bank.get(i) {
                    // A chosen practice section previews its first eight bars.
                    let (start, end) = match self.fe.selected_section().filter(|_| i == self.fe.selected_song()) {
                        Some(s) => {
                            let end = s.end_tick().min(s.start_tick() + pulsefire_game::practice::bar_tick(8));
                            (p.tempo.tick_to_frame(s.start_tick(), self.rate), p.tempo.tick_to_frame(end, self.rate))
                        }
                        None => (p.preview_frame, p.preview_end),
                    };
                    let gen = host.post(Request {
                        events: Some(p.events.clone()),
                        start,
                        playing: true,
                        loop_end: Some(end),
                        loop_fade: 0,
                        delay_secs: Some(p.delay_secs),
                        music_trim: Some(p.music_trim),
                    });
                    host.lowpass(1400.0, 200.0);
                    self.preview = Some((gen, p));
                }
            }
            Command::Preview(None) => {
                self.want_preview = None;
                self.title_music = false;
                if self.run.is_none() {
                    host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
                }
                self.preview = None;
            }
            Command::SettingChanged(k) => {
                match k {
                    Key::MusicVolume | Key::SfxVolume => self.apply_volumes(host),
                    Key::RefreshRate => self.refresh_at = Some(self.t + REFRESH_SETTLE_SECS),
                    _ => {}
                }
                // GAME_DESIGN §7: switching SEATED on recentres forward, so the
                // compressed grid faces where the player now sits. This is never
                // done under a run, because the gate would hold it until results.
                if k == Key::Seated && self.fe.profile.settings.flag(Key::Seated) && self.can_recentre() {
                    self.recentre = true;
                }
            }
            // Pointers can still cross buttons behind a system overlay.
            Command::Feedback { .. } | Command::Tally(_) if self.away => {}
            Command::Tally(t) => {
                if let Some((run, p)) = self.fe.result() {
                    rewards::tally(t, run, p, self.fe.songs[run.song].id, &mut self.cues);
                }
            }
            Command::Feedback { hand, kind, source } => {
                let (sfx, amp, ms, variant) = match kind {
                    Feedback::Hover => (Sfx::UiMove, 0.15, 5, 0),
                    Feedback::Select => (Sfx::UiSelect, 0.45, 15, 0),
                    // Keep 30 ms reserved for the PCM heartbeat.
                    Feedback::Denied => (Sfx::Miss, 0.3, 27, 0),
                    Feedback::Edge => (Sfx::UiMove, 0.15, 5, Sfx::UI_EDGE),
                };
                let pan = match source {
                    Some(pos) => game::Listener::new(head, self.menu_rotation).pan(pos).clamp(-0.75, 0.75),
                    None => match hand {
                        Some(Hand::Left) => -0.4,
                        Some(Hand::Right) => 0.4,
                        None => 0.0,
                    },
                };
                self.cues.push(Cue::Sfx(SfxCmd { sfx, pan, gain: 0.5, variant }));
                if let Some(h) = hand {
                    self.cues.push(Cue::Haptic { hand: h as usize, amplitude: amp, ms });
                }
            }
            Command::Calibration(CalCommand::Start { first, period, count }) => {
                self.cal_shots.clear();
                // Song frame 0 = first rendered sample.
                let events: Arc<[pulsefire_audio::mixer::FrameEvent]> = pulsefire_audio::song::click_track(first, period, count, 4).into();
                // Keep every calibration schedule alive: the callback must never free one.
                self.cal_keep.push(events.clone());
                self.preview = None;
                self.cal_gen = Some(host.post(Request { events: Some(events), start: 0, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None }));
                host.lowpass(20_000.0, 50.0);
            }
            Command::Calibration(CalCommand::Verify { period, count }) => {
                self.cal_shots.clear();
                let chart = pulsefire_core::calibration::verify_chart();
                // Straight-ahead targets: no Easy lane bias in the timing check.
                let mut play = Play::with_arena(&chart, self.rate, Arena { lean: None, obstacles: Level::Off, ..arena_of(&self.fe.profile, head) });
                play.set_no_fail(true);
                // Neutral arena palette: not any song's.
                play.view = view_of(&self.fe.profile, "calibration");
                let events: Arc<[pulsefire_audio::mixer::FrameEvent]> = pulsefire_audio::song::click_track(0, period, count, 4).into();
                self.cal_keep.push(events.clone());
                self.preview = None;
                self.cal_gen = None;
                // Half a second of silence before the first click.
                let start = -i64::from(self.rate) / 2;
                let gen = host.post(Request { events: Some(events), start, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
                host.lowpass(20_000.0, 50.0);
                let last_note = play.judge.last_frame();
                self.verify = Some(VerifyRun { play, gen, period, last_frame: start, last_drawn: start, last_note, live: false, result: VerifyResult::default() });
            }
            Command::Calibration(CalCommand::Stop) => {
                self.cal_shots.clear();
                self.verify = None;
                self.cal_gen = None;
                host.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
            }
        }
    }
}

trait WithHands {
    fn with_hands(self, hands: &[HandPose; 2]) -> Self;
}

impl WithHands for MenuInput {
    fn with_hands(mut self, hands: &[HandPose; 2]) -> Self {
        for (i, h) in hands.iter().enumerate() {
            if h.valid {
                let d = h.forward();
                self.rays[i] = Some(Ray {
                    origin: Vec3 { x: h.pos[0], y: h.pos[1], z: h.pos[2] },
                    dir: Vec3 { x: d[0], y: d[1], z: d[2] },
                });
            }
        }
        self
    }
}

/// Whether a ray from `origin` along unit `dir` passes within `radius` of
/// `c` ahead of the origin.
fn ray_hits(origin: [f32; 3], dir: [f32; 3], c: [f32; 3], radius: f32) -> bool {
    let v = [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]];
    let along = v[0] * dir[0] + v[1] * dir[1] + v[2] * dir[2];
    let d2 = v[0] * v[0] + v[1] * v[1] + v[2] * v[2] - along * along;
    along > 0.0 && d2 <= radius * radius
}

/// Shrinks `quads` about the eye (same angles, same angular size) until
/// their lowest edge is [`game::HUD_FLOOR_CLEAR`] above the floor. The
/// tutorial overlay is laid out 6.5 m away under the HUD, about 27 deg down:
/// at that distance it sat over 1 m inside the floor, cut by the floor grid
/// (CI tutorial screenshot).
fn pull_above_floor(head: Vec3, quads: &mut [Quad]) {
    let low = quads.iter().map(|q| q.pos[1] - q.size[1] / 2.0).fold(f32::INFINITY, f32::min);
    if low >= game::HUD_FLOOR_CLEAR {
        return;
    }
    let f = ((head.y - game::HUD_FLOOR_CLEAR) / (head.y - low)).clamp(0.2, 1.0);
    let h = [head.x, head.y, head.z];
    for q in quads {
        for i in 0..3 {
            q.pos[i] = h[i] + f * (q.pos[i] - h[i]);
            q.size[i] *= f;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math;
    use crate::transport::{Deck, Transport};

    mod clicks;
    mod controller;
    mod panels;
    mod regrip;
    mod lessons;
    mod overdrive_lesson;
    mod tough_lesson;
    mod dodge_lesson;
    mod mix_boss;
    mod mix_swoop;
    mod bosses;
    mod effects;
    mod blaster;
    mod endless_overdrive;
    mod beats;
    mod spending;
    mod splits;
    mod timing;
    mod watch_clock;

    #[test]
    fn tutorial_overlay_is_pulled_above_the_floor_keeping_its_angles() {
        let head = Vec3 { x: 0.0, y: 1.6, z: 0.0 };
        let t = Tutorial::new(true);
        // Below the standing HUD's life bar (about 23 deg down).
        let mut q = Vec::new();
        t.overlay(head, 0.0, 0.40, 0.0, [[0.0, 1.0, 1.0], [1.0, 0.7, 0.2]], &mut q);
        assert!(!q.is_empty());
        let before = q.clone();
        assert!(before.iter().any(|q| q.pos[1] < 0.0), "laid out inside the floor at 6.5 m");
        pull_above_floor(head, &mut q);
        let angle = |p: [f32; 3]| ((p[1] - head.y).atan2(-p[2]), p[0].atan2(-p[2]));
        for (a, b) in before.iter().zip(&q) {
            assert!(b.pos[1] - b.size[1] / 2.0 >= game::HUD_FLOOR_CLEAR - 1e-4, "{:?}", b.pos);
            let (pa, ya) = angle(a.pos);
            let (pb, yb) = angle(b.pos);
            assert!((pa - pb).abs() < 1e-5 && (ya - yb).abs() < 1e-5, "same direction from the eye");
            assert!((a.size[0] / -a.pos[2] - b.size[0] / -b.pos[2]).abs() < 1e-5, "same angular size");
        }
        // Already clear: untouched.
        let mut high = before.clone();
        for q in &mut high {
            q.pos[1] += 3.0;
        }
        let kept = high.clone();
        pull_above_floor(head, &mut high);
        assert_eq!(high, kept);
    }
    use pulsefire_audio::{Mixer, SfxQueue};

    /// Host backed by a real Deck rendered in lock-step (an ideal device:
    /// every rendered frame is presented immediately).
    struct TestHost {
        transport: Arc<Transport>,
        deck: Deck,
        haptic_limit: f32,
        cues: Vec<Cue>,
        /// Hits ring on the beat. Off, the cues show every one.
        bodies: bool,
        read_only: bool,
        day: u32,
        saves: usize,
        /// The last profile saved and its player slot.
        saved: Option<(usize, Profile)>,
        player: Option<usize>,
        cleared: Vec<usize>,
        volume: f32,
        refresh: Vec<f32>,
        replays: Vec<(String, Vec<u8>)>,
        /// When set, replay writers are kept here un-run (a save worker
        /// that has not started yet) instead of encoded at once.
        deferred: Option<Vec<(String, ReplayWriter)>>,
        /// While locked by a test, replay reads block (slow storage).
        read_gate: Option<Arc<std::sync::Mutex<()>>>,
        /// Latest `ambience` call.
        ambience: (u8, f32),
        /// Latest `heat` call.
        heat: u8,
        /// Latest `lowpass` cutoff.
        lowpass: f32,
        /// `audio_stalled` calls.
        stalls: usize,
        /// `retry_audio` calls.
        retries: usize,
    }

    impl Host for TestHost {
        fn hit_bodies(&self) -> Option<Arc<MixerControls>> {
            self.bodies.then(|| self.deck.mixer.controls())
        }
        fn day(&self) -> u32 {
            self.day
        }
        fn next_entrance(&self) -> Option<BossEntrance> {
            Some(self.deck.mixer.controls().next_entrance())
        }
        fn post(&mut self, req: Request) -> u32 {
            self.transport.post(req)
        }
        fn revise_warnings(&mut self, gen: u32, events: Arc<[FrameEvent]>) {
            self.transport.revise_warnings(gen, events);
        }
        fn haptic_limit(&mut self, peak: f32) {
            self.haptic_limit = peak;
        }
        fn cue(&mut self, cue: Cue) {
            self.cues.push(cue);
        }
        fn saves_allowed(&self, _player: usize) -> bool {
            !self.read_only
        }
        fn save_profile(&mut self, player: usize, p: &Profile) {
            self.saves += 1;
            self.saved = Some((player, p.clone()));
        }
        fn refresh_rate(&mut self, hz: f32) {
            self.refresh.push(hz);
        }
        fn volumes(&mut self, m: f32, _s: f32) {
            self.volume = m;
        }
        fn player_changed(&mut self, player: usize) {
            self.player = Some(player);
        }
        fn clear_player(&mut self, player: usize) {
            self.cleared.push(player);
        }
        fn lowpass(&mut self, hz: f32, _ms: f32) {
            self.lowpass = hz;
        }
        fn mute_warnings(&mut self) {
            self.deck.mixer.controls().mute_warnings(true);
        }
        fn ambience(&mut self, bed: u8, level: f32) {
            self.ambience = (bed, level);
        }
        fn heat(&mut self, heat: u8) {
            self.heat = heat;
        }
        fn audio_stalled(&mut self) {
            self.stalls += 1;
        }
        fn retry_audio(&mut self) {
            self.retries += 1;
        }
        fn save_replay(&mut self, name: &str, encode: ReplayWriter) {
            match &mut self.deferred {
                Some(d) => d.push((name.to_string(), encode)),
                None => self.replays.push((name.to_string(), encode())),
            }
        }
        fn replay_reader(&mut self, name: &str) -> ReplayReader {
            let bytes = self.replays.iter().rev().find(|(n, _)| n == name).map(|(_, b)| b.clone());
            let gate = self.read_gate.clone();
            Box::new(move || {
                // A slow storage read: held until the test opens the gate.
                if let Some(g) = gate {
                    drop(g.lock());
                }
                bytes
            })
        }
    }

    const RATE: u32 = 48_000;
    const NS_PER_FRAME: i64 = 1_000_000_000 / RATE as i64; // 20833 (truncated)

    struct Rig {
        app: App,
        host: TestHost,
        scene: Scene,
        t_ns: i64,
        buf: Vec<f32>,
        /// Triggers held this frame (bot holds).
        held: [bool; 2],
        /// Where both tracked hands are (stage space).
        hand_pos: [f32; 3],
        /// Head orientation (stage space).
        head_rot: math::Quat,
        /// Withhold the audio anchor (simulated timestamp gap).
        no_clock: bool,
        /// How long after its frame a picture is seen.
        ahead_ns: i64,
        /// Hands with a usable pose (a dead controller has none).
        tracked: [bool; 2],
        inferred: [bool; 2],
        /// Press A when a lesson hands over a full charge.
        spends: bool,
        /// The head stays put instead of getting out of the way.
        stays: bool,
    }

    impl Rig {
        /// A rig whose song bank has every song ready (deterministic starts).
        fn new() -> Rig {
            let mut rig = Rig::cold();
            rig.app.wait_for_songs();
            rig
        }

        /// A rig straight after launch: the bank is still preparing songs.
        fn cold() -> Rig {
            Self::with_profile(Profile::default())
        }

        fn with_profile(profile: Profile) -> Rig {
            let transport = Arc::new(Transport::default());
            let deck = Deck::new(Mixer::new(RATE, Arc::new(SfxQueue::new())), transport.clone());
            Rig {
                app: App::new(profile, RATE),
                host: TestHost { bodies: false, transport, deck, haptic_limit: 0.0, cues: Vec::new(), read_only: false, day: 0, saves: 0, saved: None, player: None, cleared: Vec::new(), volume: 0.0, refresh: Vec::new(), replays: Vec::new(), deferred: None, read_gate: None, ambience: (0, 0.0), heat: 0, lowpass: 20_000.0, stalls: 0, retries: 0 },
                scene: Scene::default(),
                t_ns: 1_000_000_000,
                buf: vec![0.0; 2 * 533],
                held: [false; 2],
                hand_pos: [0.2, 1.3, -0.3],
                head_rot: math::QUAT_ID,
                no_clock: false,
                ahead_ns: 0,
                tracked: [true; 2],
                inferred: [false; 2],
                spends: true,
                stays: false,
            }
        }

        /// Advance one 90 Hz frame (533 audio frames) and run the app.
        fn step(&mut self, shots: &[Shot], aim: Option<[f32; 3]>, confirm: bool) {
            self.step_edges(shots, aim, confirm, [None; 2]);
        }

        fn step_edges(&mut self, shots: &[Shot], aim: Option<[f32; 3]>, confirm: bool, releases: [Option<i64>; 2]) {
            self.host.deck.render(&mut self.buf);
            self.t_ns += 533 * NS_PER_FRAME;
            let presented = self.host.deck.mixer.stream_frame();
            let clock = self.host.transport.origin_at(presented - 1).filter(|_| !self.no_clock).map(|o| {
                (Anchor { epoch: 1, frame: presented, ns: self.t_ns, origin: o.origin, rate: RATE }, o.gen)
            });
            let dir = aim.unwrap_or([0.0, 0.0, -1.0]);
            let hand = HandPose { pos: self.hand_pos, rot: math::quat_look(dir), valid: true };
            let confirm = confirm
                || self.spends && self.app.run.as_ref().is_some_and(|r| r.tutorial.is_some() && r.play.score.charged());
            let input = Input {
                t: self.t_ns as f64 / 1e9,
                now_ns: self.t_ns,
                display_ns: self.t_ns + self.ahead_ns,
                frame_ns: 533 * NS_PER_FRAME,
                head: self.dodge(),
                head_rot: self.head_rot,
                yaw: 0.0,
                hands: [0, 1].map(|h| HandPose { valid: self.tracked[h] || self.inferred[h], ..hand }),
                aim_tracked: self.tracked,
                shots,
                held: self.held,
                releases,
                confirm: confirm.then_some(self.t_ns),
                clock,
                ..Default::default()
            };
            self.app.frame(&input, &mut self.host, &mut self.scene);
        }
    }

    impl Rig {
        /// Point the right hand at a button of the current screen and pull the trigger.
        fn press(&mut self, act: pulsefire_game::Act) {
            self.step(&[], None, false); // make sure the layout is current
            // A setting row on another settings page: open its tab first.
            if let pulsefire_game::Act::Dec(k) | pulsefire_game::Act::Inc(k) | pulsefire_game::Act::Toggle(k) = act {
                if self.app.fe.layout().find(act).is_none() {
                    if let Some(p) = self.app.fe.settings_page_of(k) {
                        self.press(pulsefire_game::Act::Page(p as u8));
                        self.step(&[], None, false);
                    }
                }
            }
            let fe = &self.app.fe;
            let b = fe.layout().buttons.iter().find(|b| b.act == act).unwrap_or_else(|| panic!("no {act:?} on {:?}", fe.screen()));
            let w = fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 });
            let o = [0.2, 1.3, -0.3];
            let aim = [w.x - o[0], w.y - o[1], w.z - o[2]];
            self.step(&[], Some(aim), false);
            let hand = usize::from(self.tracked[1]);
            let shot = Shot { hand, pose: HandPose { pos: o, rot: math::quat_look(aim), valid: true }, mono_ns: self.t_ns };
            if !act.needs_hold() {
                self.step(&[shot], Some(aim), false);
                return;
            }
            // QUIT goes through once the trigger stays down.
            self.held[hand] = true;
            self.step(&[shot], Some(aim), false);
            for _ in 0..crate::harness::hold_frames() {
                self.step(&[], Some(aim), false);
            }
            self.held[hand] = false;
            self.step(&[], Some(aim), false);
        }

        /// Tutorial step 1: shoot the big target ahead, then wait out its burst.
        fn shoot_start_target(&mut self) {
            self.step(&[], None, false); // placed in front of the head
            let c = self.app.start_target().expect("tutorial step 1 target waiting");
            let o = self.hand_pos;
            let aim = [c[0] - o[0], c[1] - o[1], c[2] - o[2]];
            let shot = Shot {
                hand: usize::from(self.tracked[1]),
                pose: HandPose {
                    pos: o,
                    rot: math::quat_look(aim),
                    valid: true,
                },
                mono_ns: self.t_ns,
            };
            self.step(&[shot], Some(aim), false);
            assert!(self.app.start_target().is_none(), "step 1 target hit");
            // Until the lessons start (the target is dropped then), or the
            // burst is over while the practice track is still building.
            for _ in 0..(START_TARGET_SECS * 90.0) as usize + 2 {
                if self.app.start_target.is_none() {
                    break;
                }
                self.step(&[], None, false);
            }
        }

        /// TUTORIAL on the title, then step 1.
        fn start_tutorial(&mut self) {
            self.press(pulsefire_game::Act::Tutorial);
            self.shoot_start_target();
        }

        /// Like `shots_for_due_notes`, and also keeps the trigger down and
        /// the aim on the cursor while a hold is active.
        /// The head, out of the way of walls and beams.
        fn dodge(&self) -> [f32; 3] {
            let w = self.app.run.as_ref().filter(|_| !self.stays).map_or(Vec3::ZERO, |r| r.play.judge.obstacles().dodge(r.last_frame, RATE));
            [w.x, 1.6 + w.y, w.z]
        }

        fn bot(&mut self) -> (Vec<Shot>, Option<[f32; 3]>) {
            let (shots, mut aim) = self.shots_for_due_notes();
            // A trigger is down on its press frame.
            self.held = [false; 2];
            for s in &shots {
                self.held[s.hand] = true;
            }
            if let Some(r) = self.app.run.as_ref() {
                let j = &r.play.judge;
                for (h, hand) in [Hand::Left, Hand::Right].into_iter().enumerate() {
                    if let Some(i) = j.active_hold(hand) {
                        self.held[h] = true;
                        if aim.is_none() {
                            let c = j.hold_cursor(&j.holds()[i], r.last_frame);
                            aim = Some([c.x - 0.2, c.y - 1.3, c.z + 0.3]);
                        }
                    }
                }
            }
            (shots, aim)
        }

        fn shots_for_due_notes(&self) -> (Vec<Shot>, Option<[f32; 3]>) {
            let r = self.app.run.as_ref().unwrap();
            let presented = self.host.deck.mixer.stream_frame() + 533;
            let Some(o) = self.host.transport.origin_at(presented - 1).filter(|o| o.gen == r.gen) else {
                return (Vec::new(), None);
            };
            let song_now = presented - o.origin;
            let mut shots = Vec::new();
            let mut aim = None;
            for (i, t) in r.play.judge.targets().iter().enumerate() {
                if t.frame <= song_now
                    && t.frame > song_now - 533
                    && r.play.judge.state(i) == pulsefire_core::judge::TargetState::Pending
                    && t.kind != pulsefire_core::chart::NoteKind::Mine
                {
                    let c = r.play.judge.position(t, t.frame);
                    let o3 = [0.2, 1.3, -0.3];
                    let d = [c.x - o3[0], c.y - o3[1], c.z - o3[2]];
                    // The other hand, for either, while the right one holds a beam.
                    let left = match t.kind {
                        pulsefire_core::chart::NoteKind::Left => true,
                        pulsefire_core::chart::NoteKind::Right => false,
                        _ => r.play.judge.active_hold(Hand::Right).is_some(),
                    };
                    let hand = usize::from(!left);
                    let ns = self.t_ns + 533 * NS_PER_FRAME - (song_now - t.frame) * NS_PER_FRAME;
                    shots.push(Shot { hand, pose: HandPose { pos: o3, rot: math::quat_look(d), valid: true }, mono_ns: ns });
                    aim = Some(d);
                }
            }
            (shots, aim)
        }
    }

    #[test]
    fn one_hand_tutorial_with_only_the_dominant_controller() {
        use tutorial::Stage::*;
        for h in 0..2 {
            let mut rig = Rig::new();
            rig.tracked[1 - h] = false;
            rig.app.fe.profile.settings.set(Key::DominantHand, h as i32);
            rig.app.fe.profile.settings.set(Key::Seated, 1);
            rig.app.fe.profile.settings.set(Key::OneHand, 1);
            rig.press(pulsefire_game::Act::TutorialOneHand);
            rig.shoot_start_target();
            let mut seen = Vec::new();
            for _ in 0..90 * 240 {
                let Some(r) = &rig.app.run else { break };
                let t = r.tutorial.as_ref().unwrap();
                assert_eq!(r.play.modifier(), Modifier::OneHand);
                assert_eq!(t.try_no(), 1);
                if seen.last() != Some(&t.stage()) {
                    seen.push(t.stage());
                }
                let (shots, aim) = rig.bot();
                assert!(shots.iter().all(|s| s.hand == h));
                rig.step(&shots, aim, false);
            }
            assert_eq!(seen, [Pulse, Holds, Bursts, Tough, Mines, Dodge, Slug, Overdrive, Mix]);
            assert_eq!(rig.app.screen(), Screen::Results);
            assert!(rig.app.fe.profile.tutorial_done);
            let (r, progress) = rig.app.fe.result().unwrap();
            assert_eq!(r.counts[3], 0);
            assert_eq!(progress.medal, None);
        }
    }

    #[test]
    fn tutorial_from_title_plays_to_results_and_saves() {
        let mut rig = Rig::new();
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Title);
        assert!(rig.scene.len() > 50, "title panel + arena drawn");
        rig.app.fe.profile.settings.set(Key::ShowMs, 0);
        rig.start_tutorial();
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert!(rig.app.run.is_some());
        assert!(rig.app.run.as_ref().unwrap().tutorial.is_some(), "tutorial button starts the staged tutorial");
        let mut saw_targets = false;
        let mut frames = 0;
        let mut stages = Vec::new();
        while rig.app.run.is_some() && frames < 90 * 400 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
            saw_targets |= crate::enemies::bodies(&rig.scene).count() + rig.scene.lists[MeshId::Spike as usize].len() > 0;
            if let Some(r) = rig.app.run.as_ref().filter(|r| r.end_t.is_none()) {
                let t = r.tutorial.as_ref().unwrap();
                assert_eq!(r.play.view.show_ms, t.stage() == tutorial::Stage::Pulse, "early/late readout only forced in the Pulse lesson ({:?})", t.stage());
                assert_eq!(r.play.view.demo, t.stage().demo(), "each lesson gets its demonstration");
            }
            if let Some(t) = rig.app.run.as_ref().and_then(|r| r.tutorial.as_ref()) {
                if stages.last() != Some(&t.stage()) && !t.done() {
                    stages.push(t.stage());
                }
                if t.done() {
                    assert_eq!(t.results, vec![true; tutorial::STAGES.len()], "perfect bot passes every stage first try");
                }
            }
        }
        assert_eq!(stages, tutorial::STAGES.to_vec(), "every stage played once, in order");
        assert!(rig.app.fe.profile.tutorial_done);
        assert!(saw_targets, "targets drawn during the song");
        assert!(rig.app.run.is_none(), "song still running after {frames} frames");
        assert_eq!(rig.app.screen(), Screen::Results);
        assert!(rig.host.saves >= 1, "results saved the profile");
        let (r, _) = rig.app.fe.result().unwrap();
        assert!(r.counts[0] > 10 && r.counts[3] == 0, "perfect play on the audio clock: {:?}", r.counts);
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect)));
    }

    #[test]
    /// DODGE, SLUG, then MIX's walls and slug among its targets
    /// (`tutorial/mix_walls.rs`, `tutorial/mix_slug.rs`).
    fn the_obstacle_lessons_follow_seated_and_the_obstacles_setting() {
        use pulsefire_audio::synth::Patch;
        use pulsefire_core::obstacle::Kind;
        for (seated, level, want) in [(1, 2, vec![Kind::WallLeft, Kind::WallRight, Kind::WallLeft, Kind::Slug { az: 14, el: 12 }, Kind::Slug { az: -14, el: 12 }, Kind::WallLeft, Kind::Slug { az: -28, el: 4 }, Kind::WallRight]), (0, 0, vec![])] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::Seated, seated);
            rig.app.fe.profile.settings.set(Key::Obstacles, level);
            rig.start_tutorial();
            let (mut met, mut last) = (Vec::new(), None);
            let mut check_schedule = false;
            let mut warned = 0;
            for _ in 0..90 * 400 {
                let (shots, aim) = rig.bot();
                rig.step(&shots, aim, false);
                let Some(r) = rig.app.run.as_ref() else { break };
                let t = r.tutorial.as_ref().unwrap();
                assert!(t.results.iter().all(|&ok| ok), "a player who dodges passes: {:?}", t.results);
                assert_eq!(r.play.score.obstacles_hit, 0, "the bot gets past MIX's walls and slug too");
                if check_schedule {
                    // Allow one deck callback to pick up the new lesson.
                    let alerts: Vec<_> = rig.host.deck.mixer.events().iter().copied()
                        .filter(|e| matches!(e.patch, Patch::Sfx(Sfx::Obstacle(_)))).collect();
                    assert_eq!(alerts, obstacle_audio::warnings(&r.prep, &r.play).collect::<Vec<_>>());
                    warned += alerts.len();
                    check_schedule = false;
                }
                // The finished MIX still holds its walls: count each attempt once.
                if last.replace(t.stage_index()) != Some(t.stage_index()) && !t.done() {
                    met.extend(r.play.judge.obstacles().list().iter().map(|o| o.kind));
                    check_schedule = !r.play.pending_obstacles().is_empty();
                }
            }
            assert_eq!(rig.app.screen(), Screen::Results);
            assert_eq!(met, want, "seated {seated}, OBSTACLES {level}");
            assert_eq!(warned, want.len());
        }
    }

    #[test]
    fn starts_wait_for_the_song_bank_without_blocking_the_frame() {
        use pulsefire_game::Act;
        let mut rig = Rig::cold();
        let (bank, tx) = SongBank::manual(rig.app.fe.selected_song(), true);
        rig.app.bank = bank;
        rig.press(Act::Tutorial);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert!(rig.app.run.is_none(), "practice track not prepared: nothing to play yet");
        assert_eq!(rig.app.bank.queued()[0], songbank::PRACTICE, "the requested song is built next");
        // Step 1 runs while the practice track builds; the ring follows it.
        rig.shoot_start_target();
        assert!(rig.app.run.is_none());
        // A scrolling floor line can also cross z = -3. Count only dots on the ring.
        let ring = |rig: &Rig| {
            rig.scene.lists[MeshId::Cube as usize].iter().filter(|i| {
                (i.pos[2] + 3.0).abs() < 1e-4 && (i.pos[0].hypot(i.pos[1] - 1.6) - 0.12).abs() < 1e-4
            }).count()
        };
        assert_eq!(ring(&rig), 8, "loading ring drawn while waiting");
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.is_none());
        assert!(!rig.host.deck.playing(), "silent while loading");

        // A pause while loading holds the start until Resume.
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::Paused);
        tx.send((songbank::PRACTICE, Prepared::build(tutorial::practice_spec(), RATE))).unwrap();
        for _ in 0..3 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.is_none(), "paused: start held");
        rig.press(Act::Resume);
        rig.step(&[], None, false);
        let r = rig.app.run.as_ref().expect("started once ready");
        assert!(r.tutorial.is_some());
        assert_eq!(ring(&rig), 0, "ring gone once playing");
        for _ in 0..90 * 12 {
            let (shots, aim) = rig.shots_for_due_notes();
            rig.step(&shots, aim, false);
        }
        let sc = &rig.app.run.as_ref().unwrap().play.score;
        assert!(sc.perfect > 3 && sc.miss == 0, "deferred start plays on the audio clock: {} perfect, {} miss", sc.perfect, sc.miss);

        // Quit, then song select asks for a preview of a song that is not ready.
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        let sel = rig.app.fe.selected_song();
        assert_eq!(rig.app.want_preview, Some(sel));
        assert!(rig.app.preview.is_none());
        assert_eq!(rig.app.bank.queued()[0], sel);
        tx.send((sel, Prepared::build(pulsefire_audio::song::CATALOGUE[sel], RATE))).unwrap();
        rig.step(&[], None, false);
        assert!(rig.app.preview.is_some(), "preview starts once its song is ready");
        assert_eq!(rig.app.want_preview, None);
        rig.step(&[], None, false);
        assert!(rig.host.deck.playing());
    }

    impl Rig {
        /// Song frame presented by the end of the next step on stream `gen`.
        fn song_now(&self, gen: u32) -> Option<i64> {
            let presented = self.host.deck.mixer.stream_frame() + 533;
            self.host.transport.origin_at(presented - 1).filter(|o| o.gen == gen).map(|o| presented - o.origin)
        }
        /// Trigger edge at song frame `f`, inside the next step.
        fn shot_at(&self, song_now: i64, f: i64, aim: [f32; 3]) -> Shot {
            let ns = self.t_ns + 533 * NS_PER_FRAME - (song_now - f) * NS_PER_FRAME;
            Shot { hand: 1, pose: HandPose { pos: [0.2, 1.3, -0.3], rot: math::quat_look(aim), valid: true }, mono_ns: ns }
        }
    }

    #[test]
    fn daily_date_on_song_select_follows_foreground_visits() {
        use pulsefire_game::Act;
        let mut rig = Rig::cold();
        rig.host.day = 20801;
        rig.press(Act::Daily);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        let song = rig.app.fe.selected_song();
        rig.app.suspend(&mut rig.host);
        rig.host.day += 1;
        rig.step(&[], None, false);
        assert_eq!(rig.app.fe.profile.daily.as_ref().unwrap().day, 20801);
        rig.app.foreground(&mut rig.host);
        rig.host.day += 1;
        rig.step(&[], None, false);
        assert_eq!(rig.app.fe.profile.daily.as_ref().unwrap().day, 20803);
        assert_eq!(rig.app.fe.selected_song(), song);
        rig.app.suspend(&mut rig.host);
        let saved = rig.host.saved.unwrap().1;
        assert_eq!(saved.daily.unwrap().day, 20803);
        assert_eq!(saved.drawn.len(), 1);
    }

    #[test]
    fn daily_date_stays_with_a_run_until_restart() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.host.day = 20801;
        rig.press(Act::Daily);
        rig.press(Act::Start);
        rig.app.pause(&mut rig.host);
        rig.host.day += 1;
        rig.step(&[], None, false);
        assert_eq!(rig.app.fe.profile.daily.as_ref().unwrap().day, 20801);
        rig.press(Act::Restart);
        assert_eq!(rig.app.fe.profile.daily.as_ref().unwrap().day, 20802);
    }

    #[test]
    fn daily_skips_suspended_dates_and_flushes_on_session_loss() {
        use crate::xr_exit::{finish, runtime};
        use openxr::sys::Result as Code;
        let mut rig = Rig::cold();
        rig.host.day = 20801;
        rig.step(&[], None, false);
        rig.app.suspend(&mut rig.host);
        let first = rig.host.saved.take().unwrap().1;
        rig.host.day += 1;
        rig.step(&[], None, false);
        assert_eq!(rig.app.fe.profile.daily, first.daily);
        rig.host.day += 1;
        rig.app.foreground(&mut rig.host);
        rig.step(&[], None, false);
        let loss = Err(Code::ERROR_SESSION_LOST).map_err(runtime("wait frame"));
        finish(loss, &mut rig.app, &mut rig.host).unwrap();
        let last = rig.host.saved.unwrap().1.daily.unwrap();
        assert_eq!(last.day, 20803);
        assert_ne!(last.song, first.daily.unwrap().song);
        assert_eq!(rig.host.saves, 2);
    }

    #[test]
    fn settings_are_saved_when_the_app_goes_away() {
        use pulsefire_game::{Act, Key};
        let mut rig = Rig::new();
        rig.press(Act::Settings);
        let was = rig.app.fe.profile.settings.get(Key::FireButton);
        rig.press(Act::Inc(Key::FireButton));
        let saves = rig.host.saves;
        // Meta button, then Quit: nobody backs out of SETTINGS.
        rig.app.suspend(&mut rig.host);
        assert_eq!(rig.host.saves, saves + 1);
        let saved = rig.host.saved.as_ref().expect("saved").1.settings.get(Key::FireButton);
        assert!(saved != was && saved == rig.app.fe.profile.settings.get(Key::FireButton));
        rig.app.suspend(&mut rig.host);
        assert_eq!(rig.host.saves, saves + 1, "nothing new to save");
    }

    #[test]
    fn a_left_controller_alone_can_start_the_guide_and_reach_the_first_song() {
        left_guide(false);
        left_guide(true);
    }

    fn left_guide(accept: bool) {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.tracked[1] = false;
        rig.app.fe.set_guided(true);
        rig.press(Act::Toggle(Key::OneHand));
        rig.press(Act::Toggle(Key::DominantHand));
        rig.press(Act::Posture(true));
        if accept {
            accept_guide_clicks(&mut rig, 0);
            let (_, saved) = rig.host.saved.as_ref().unwrap();
            let p = Profile::parse(&saved.to_text()).unwrap();
            assert!(p.calibrated && p.settings.flag(Key::OneHand));
            assert_eq!(p.settings.get(Key::DominantHand), 0);
            assert_eq!(p.settings.get(Key::InputOffset), 20);
        } else {
            rig.press(Act::CalSkip);
        }
        rig.shoot_start_target();
        for _ in 0..90 * 240 {
            if rig.app.screen() == Screen::Results {
                break;
            }
            let (shots, aim) = rig.bot();
            assert!(shots.iter().all(|s| s.hand == 0));
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Results);
        rig.press(Act::NextStep);
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert_eq!(rig.app.run.as_ref().unwrap().play.modifier(), Modifier::OneHand);
    }

    fn accept_guide_clicks(rig: &mut Rig, hand: usize) {
        use pulsefire_game::Act;
        rig.press(Act::CalStart);
        let (first, period) = ((1.5 * RATE as f64) as i64, i64::from(RATE) * 60 / 100);
        let late = i64::from(RATE) / 50;
        let mut guard = 0;
        while rig.app.fe.calibration_running() {
            guard += 1;
            assert!(guard < 3000, "clicks never finished");
            let now = rig.app.cal_gen.and_then(|g| rig.song_now(g));
            let shots: Vec<_> = now
                .into_iter()
                .flat_map(|now| (0..24).map(move |i| (now, first + i * period + late)))
                .filter(|&(now, f)| f <= now && f > now - 533)
                .map(|(now, f)| Shot { hand, ..rig.shot_at(now, f, [0.0, 0.0, -1.0]) })
                .collect();
            rig.step(&shots, None, false);
        }
        // Steady taps go on by themselves.
        for _ in 0..90 * 2 {
            if rig.app.screen() != Screen::Calibrate {
                return;
            }
            rig.step(&[], None, false);
        }
        panic!("steady taps were not taken");
    }

    #[test]
    fn first_launch_with_every_attempt_missed() {
        let mut rig = Rig::new();
        rig.app.fe.set_guided(true);
        rig.step(&[], None, false);
        let start = rig.t_ns;
        rig.press(pulsefire_game::Act::Posture(false));
        accept_guide_clicks(&mut rig, 1);
        rig.shoot_start_target();
        for _ in 0..90 * 180 {
            if rig.app.screen() == Screen::Results { break; }
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Results);
        eprintln!("idle guide {} ms", (rig.t_ns - start) / 1_000_000);
        assert!(rig.t_ns - start < 180_000_000_000, "{}", rig.t_ns - start);
    }

    /// A player who does what the panels suggest: STAND, the clicks (tapped
    /// 20 ms late), the lessons, then the first song on Easy.
    #[test]
    fn a_guided_first_launch_reaches_the_results_of_a_first_song() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.app.fe.set_guided(true);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Welcome);
        assert!(rig.scene.len() > 50, "panel and arena drawn");
        for _ in 0..5 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.title_music, "the first panel has the title's music");
        rig.press(Act::Posture(false));
        accept_guide_clicks(&mut rig, 1);
        assert_eq!(rig.app.fe.profile.settings.get(Key::InputOffset), 20);
        // From here on the player is as late as just measured.
        rig.app.fe.profile.settings.set(Key::InputOffset, 0);
        assert!(!rig.host.deck.playing(), "the click stream stopped");
        assert_eq!(rig.app.screen(), Screen::Playing);
        rig.shoot_start_target();
        let play_out = |rig: &mut Rig, secs: usize| {
            for _ in 0..90 * secs {
                if rig.app.screen() == Screen::Results {
                    return;
                }
                let (shots, aim) = rig.bot();
                rig.step(&shots, aim, false);
            }
            panic!("no results after {secs} s");
        };
        play_out(&mut rig, 400);
        assert!(rig.app.fe.profile.tutorial_done && rig.app.fe.profile.calibrated);
        // A/X alone takes the next step.
        rig.step(&[], None, false);
        rig.step(&[], None, true);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Playing);
        play_out(&mut rig, 200);
        let (r, _) = rig.app.fe.result().unwrap();
        assert_eq!((rig.app.fe.songs[r.song].id, r.difficulty), ("glasswork", Difficulty::Easy));
        assert!(r.counts[0] > 10 && r.counts[3] == 0, "{:?}", r.counts);
        assert!(rig.app.fe.layout().find(Act::NextStep).is_some(), "and on from there");
    }

    /// A newcomer's first Easy song cannot throw them out: where health
    /// runs out it becomes No-Fail, saves as such and watches back the
    /// same. One that No-Fail carried without a hit earns no star and leaves
    /// them a newcomer. After a star every song can be failed.
    #[test]
    fn a_first_song_played_badly_goes_on_to_its_end_once() {
        use pulsefire_game::Act;
        let mut rig = Rig::with_profile(Profile { tutorial_done: true, calibrated: true, untaught: 0, ..Profile::default() });
        rig.app.wait_for_songs();
        rig.app.fe.set_guided(true);
        rig.press(Act::Play);
        for (n, first) in [true, true, false].into_iter().enumerate() {
            if n > 0 {
                rig.press(Act::ToSongSelect);
            }
            if !first {
                let star = "pulsefire-profile 1\nbest ember-relay easy 7 900 7000 C 1 0 1 1\n";
                let star = Profile::parse(star).unwrap().record("ember-relay", Difficulty::Easy).copied().unwrap();
                rig.app.fe.profile.insert("ember-relay", star);
            }
            rig.press(Act::Diff(Difficulty::Easy));
            rig.press(Act::Start);
            assert_eq!(rig.app.run.as_ref().unwrap().play.score.spare, first);
            let mut spent = false;
            for _ in 0..90 * 200 {
                if rig.app.screen() == Screen::Results {
                    break;
                }
                // Nothing is shot at all.
                rig.step(&[], None, false);
                if let Some(r) = &rig.app.run {
                    spent |= r.play.score.no_fail;
                    assert_eq!(r.play.score.no_fail, r.play.replay.header.flags & pulsefire_core::replay::FLAG_NO_FAIL != 0);
                }
            }
            assert_eq!(rig.app.screen(), Screen::Results);
            let (r, _) = rig.app.fe.result().expect("results");
            assert_eq!((spent, r.no_fail, r.cleared(), r.won()), (first, first, first, false));
            assert_eq!(rig.app.fe.profile.total_stars(), u32::from(!first), "nothing was hit");
        }
    }

    #[test]
    fn calibration_check_judges_eight_targets_with_the_new_offsets() {
        drive_calibration_check(false, false);
    }

    #[test]
    fn calibration_keeps_taps_and_check_shots_during_clock_gaps() {
        drive_calibration_check(true, false);
    }

    #[test]
    fn check_ignores_incomplete_rays_but_still_clicks() {
        drive_calibration_check(false, true);
        drive_calibration_check(true, true);
    }

    fn drive_calibration_check(gaps: bool, incomplete: bool) {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Calibrate);
        rig.press(Act::CalStart);
        // Step 1: a steady player tapping exactly on the clicks.
        let (first, period) = ((1.5 * RATE as f64) as i64, i64::from(RATE) * 60 / 100);
        let mut guard = 0;
        while rig.app.fe.calibration_running() {
            guard += 1;
            assert!(guard < 3000, "audio step never finished");
            let mut shots = Vec::new();
            if let Some(now) = rig.app.cal_gen.and_then(|g| rig.song_now(g)) {
                for i in 0..24 {
                    let f = first + i * period;
                    if f <= now && f > now - 533 {
                        shots.push(rig.shot_at(now, f, [0.0, 0.0, -1.0]));
                    }
                }
            }
            // Withhold the anchor on every tap. Using delivery time instead
            // of the trigger time would shift the result by a frame.
            rig.no_clock = gaps && !shots.is_empty();
            rig.step(&shots, None, false);
        }
        rig.press(Act::CalAccept);
        assert_eq!(rig.app.fe.profile.settings.get(Key::InputOffset), 0);
        rig.press(Act::CalSkip);
        let gems = |rig: &Rig| crate::enemies::bodies(&rig.scene).count();
        let menu_gems = gems(&rig);
        rig.press(Act::CalStart);
        assert!(rig.app.fe.verifying() && rig.app.verify.is_some());
        // Step 3: hit every target 8 ms late, except the fourth (missed).
        let late = 8 * i64::from(RATE) / 1000;
        let mut guard = 0;
        let mut drew_targets = false;
        while rig.app.fe.verifying() {
            guard += 1;
            assert!(guard < 1500, "check never finished");
            let mut shots = Vec::new();
            let v = rig.app.verify.as_ref().expect("verify run while verifying");
            if let Some(now) = rig.song_now(v.gen) {
                let j = &v.play.judge;
                for (i, t) in j.targets().iter().enumerate() {
                    let f = t.frame + late;
                    if (i != 3 || incomplete) && f <= now && f > now - 533 && j.state(i) == pulsefire_core::judge::TargetState::Pending {
                        let c = j.position(t, t.frame);
                        let mut shot = rig.shot_at(now, f, [c.x - 0.2, c.y - 1.3, c.z + 0.3]);
                        shot.pose.valid = i != 3;
                        shots.push(shot);
                    }
                }
            }
            rig.no_clock = gaps && !shots.is_empty();
            rig.host.cues.clear();
            rig.step(&shots, None, false);
            let clicks = rig.host.cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Shot)).count();
            assert_eq!(clicks, shots.len(), "one CHECK click in the press frame only");
            drew_targets |= rig.app.verify.is_some() && gems(&rig) > menu_gems;
        }
        assert!(drew_targets);
        assert!(rig.app.verify.is_none());
        assert!(!rig.host.deck.playing(), "check stream stopped");
        rig.step(&[], None, false);
        let l = rig.app.fe.layout();
        let shift = l.buttons.iter().find(|b| b.act == Act::CalShift).expect("check review");
        assert_eq!(shift.text, "SHIFT +8 MS");
        assert!(l.labels.iter().any(|x| x.text == "AVG +8 MS   HITS 7/8"), "{:?}", l.labels.iter().map(|x| &x.text).collect::<Vec<_>>());
        rig.press(Act::CalShift);
        assert_eq!(rig.app.fe.profile.settings.get(Key::InputOffset), 8);
        let saves = rig.host.saves;
        rig.press(Act::CalAccept);
        rig.press(Act::CalDone);
        assert_eq!(rig.app.screen(), Screen::Title);
        assert!(rig.host.saves > saves);
    }

    #[test]
    fn the_multiplier_builds_the_music_up_and_a_miss_strips_it() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        rig.step(&[], None, false);
        assert_eq!(rig.host.heat, 0, "a run starts plain");
        rig.app.run.as_mut().unwrap().play.score.streak = 30;
        rig.step(&[], None, false);
        assert_eq!(rig.host.heat, 2, "x4");
        rig.app.run.as_mut().unwrap().play.score.streak = 0;
        rig.step(&[], None, false);
        assert_eq!(rig.host.heat, 0);
        rig.app.run.as_mut().unwrap().play.score.streak = 60;
        rig.step(&[], None, false);
        assert_eq!(rig.host.heat, 3);
        rig.app.run = None;
        rig.step(&[], None, false);
        assert_eq!(rig.host.heat, 0, "menus play the plain song");
    }

    #[test]
    fn the_world_sounds_in_menus_and_pauses_but_not_in_calibration_or_away() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.step(&[], None, false);
        rig.step(&[], None, false);
        assert_eq!(rig.host.ambience.1, 0.6, "over the title's quiet music");
        rig.press(Act::Play);
        rig.step(&[], None, false);
        assert!(rig.app.preview.is_some());
        let song = rig.app.fe.selected_song();
        assert_eq!(rig.host.ambience, (pulsefire_game::catalogue::theme(rig.app.fe.songs[song].id), 0.35), "under the preview");
        rig.app.suspend(&mut rig.host);
        assert_eq!(rig.host.ambience.1, 0.0);
        rig.step(&[], None, false);
        assert_eq!(rig.host.ambience.1, 0.0, "still away");

        let mut rig = Rig::new();
        rig.press(Act::Calibrate);
        rig.press(Act::CalStart);
        rig.step(&[], None, false);
        assert_eq!(rig.host.ambience.1, 0.0, "only the clicks");

        let mut rig = Rig::new();
        rig.start_tutorial();
        for _ in 0..90 {
            rig.step(&[], None, false);
        }
        assert!(rig.host.ambience.1 <= 0.5, "under the music");
        rig.app.pause(&mut rig.host);
        rig.step(&[], None, false);
        assert_eq!(rig.host.ambience.1, 0.8, "paused");
    }

    #[test]
    fn interruption_stops_preview_and_discards_partial_calibration() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.step(&[], None, false);
        assert!(rig.host.deck.playing());
        rig.app.suspend(&mut rig.host);
        rig.step(&[], None, false);
        assert!(!rig.host.deck.playing());
        rig.app.foreground(&mut rig.host);
        rig.step(&[], None, false);
        assert!(rig.host.deck.playing());

        let mut rig = Rig::new();
        rig.press(Act::Calibrate);
        rig.press(Act::CalStart);
        assert!(rig.app.fe.calibration_running());
        rig.no_clock = true;
        let tap = rig.shot_at(0, 0, [0.0, 0.0, -1.0]);
        rig.step(&[tap], None, false);
        assert_eq!(rig.app.cal_shots.len(), 1);
        rig.app.suspend(&mut rig.host);
        assert!(rig.app.cal_shots.is_empty());
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Title);
        assert!(rig.app.cal_gen.is_none());
        assert!(!rig.host.deck.playing());
    }

    #[test]
    fn song_cards_get_chart_stats_as_the_bank_prepares_songs() {
        let mut rig = Rig::new();
        let mut tries = 0;
        while rig.app.fe.chart_stats(1).is_none() {
            tries += 1;
            assert!(tries < 6000, "song 1 never prepared");
            std::thread::sleep(std::time::Duration::from_millis(10));
            rig.step(&[], None, false);
        }
        let s = rig.app.fe.chart_stats(1).copied().unwrap();
        assert!(s.windows(2).all(|w| w[0].nps <= w[1].nps && w[0].notes <= w[1].notes), "{s:?}");
        assert!(rig.app.fe.chart_stats(0).is_none(), "tutorial card plays the practice track");
    }

    #[test]
    fn a_controller_that_dies_as_an_endless_drop_ends_still_pauses() {
        use pulsefire_game::Act;
        // Frames before the drop's end at which the right controller goes:
        // noticed in the next drop, on the very frame of the change, before.
        for before in [45, 87, 88, 89, 90, 91, 92, 93, 120] {
            let mut rig = Rig::new();
            rig.press(Act::Tour);
            rig.press(Act::PrevTour);
            rig.press(Act::StartTour);
            rig.step(&[], None, false);
            let left = |rig: &Rig| {
                let r = rig.app.run.as_ref().expect("a drop");
                (r.endless.as_ref().unwrap().end - r.last_frame) / 533
            };
            rig.app.run.as_mut().unwrap().play.set_no_fail(true);
            while left(&rig) > before + 60 {
                rig.step(&[], None, false);
            }
            let pose = HandPose { pos: rig.hand_pos, rot: math::QUAT_ID, valid: true };
            let shot = Shot { hand: 1, pose, mono_ns: rig.t_ns };
            rig.step(&[shot], None, false);
            while left(&rig) > before {
                rig.step(&[], None, false);
            }
            rig.tracked[1] = false;
            let n = (0..180).take_while(|_| {
                rig.step(&[], None, false);
                rig.app.screen() == Screen::Playing
            });
            let n = n.count();
            assert!((85..100).contains(&n), "{before}: paused after {n} frames");
            assert_eq!(rig.app.fe.hand_lost(), Some(Hand::Right), "{before}");
            assert!(rig.app.run.as_ref().unwrap().paused_frame.is_some(), "{before}");
        }
    }

    /// `served`: the host recentres when it may; else it has no usable head.
    fn endless_change_with_a_recentre_waiting(served: bool) {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        // Nothing may score: walls passed would.
        rig.app.fe.profile.settings.set(Key::Obstacles, 0);
        rig.press(Act::Tour);
        rig.press(Act::PrevTour);
        rig.press(Act::StartTour);
        rig.step(&[], None, false);
        let r = rig.app.run.as_mut().unwrap();
        r.play.set_no_fail(true);
        let here = r.play.judge.arena.head;
        let old = Vec3 { x: here.x + 3.0, ..here };
        r.play.judge.arena.head = old;
        r.play.score.score = 777;
        rig.app.set_recentre_waits(true);
        rig.step(&[], None, false);
        assert!(rig.app.run.is_some(), "never in mid-drop");
        for _ in 0..90 * 90 {
            rig.step(&[], None, false);
            if rig.app.run.is_none() {
                break;
            }
        }
        assert!(rig.app.can_recentre() && rig.app.take_recentre() && rig.app.screen() == Screen::Playing);
        if served {
            rig.app.recentred();
            rig.app.set_recentre_waits(false);
        }
        let n = (0..90).take_while(|_| {
            rig.step(&[], None, false);
            rig.app.run.is_none()
        });
        let n = n.count();
        assert!(n <= if served { 2 } else { 30 }, "the next drop starts: {n} frames");
        let play = &rig.app.run.as_ref().unwrap().play;
        assert_eq!(play.judge.arena.head, if served { here } else { old });
        assert_eq!((play.score.score, rig.app.fe.endless_run().unwrap().cleared), (777, 1), "the run goes on");
    }

    #[test]
    fn a_waiting_recentre_happens_between_endless_drops() {
        endless_change_with_a_recentre_waiting(true);
        endless_change_with_a_recentre_waiting(false);
    }

    #[test]
    fn perf_hud_shows_judgement_errors_above_the_left_hand() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        for _ in 0..90 * 12 {
            let (shots, aim) = rig.shots_for_due_notes();
            rig.step(&shots, aim, false);
        }
        let snap = *rig.app.perf.tick(None);
        assert!(snap.n_err > 3, "hits recorded: {}", snap.n_err);
        assert!(snap.err_mean.abs() < 1.0 && snap.err_sd < 1.0, "bot shots are on time: {snap:?}");
        rig.step(&[], None, false);
        let without = rig.scene.len();
        rig.app.fe.profile.settings.set(Key::PerfHud, 1);
        rig.step(&[], None, false);
        let with_hud = rig.scene.len();
        assert!(with_hud > without + 100, "HUD text drawn: {without} -> {with_hud}");
        // The property shows the HUD with SETTINGS off, and the frame-time
        // graph adds a bar (and a GPU mark) per frame the host timed.
        rig.app.fe.profile.settings.set(Key::PerfHud, 0);
        rig.app.perf_hud_forced = true;
        rig.step(&[], None, false);
        let forced = rig.scene.len();
        assert_eq!(forced, with_hud, "same HUD whichever turned it on");
        for i in 0..60 {
            rig.app.perf.frame(i * 11_111_111, 11_111_111, 3_000_000);
            rig.app.perf.gpu(6_000_000);
        }
        rig.step(&[], None, false);
        let bars = crate::frame_graph::BARS;
        assert_eq!(rig.scene.len(), forced + 2 * bars, "a bar and a GPU mark for each of {bars} frames");
        rig.app.perf_hud_forced = false;
        // New run, fresh error ticks.
        rig.app.pause(&mut rig.host);
        rig.press(pulsefire_game::Act::Restart);
        assert_eq!(rig.app.perf.tick(None).n_err, 0);
    }

    #[test]
    fn tutorial_step_1_keeps_its_recentre_once_the_host_has_faced() {
        let mut rig = Rig::new();
        rig.press(pulsefire_game::Act::Tutorial);
        rig.step(&[], None, false);
        let c = rig.app.start_target().expect("step 1 target");
        let o = rig.hand_pos;
        let aim = [c[0] - o[0], c[1] - o[1], c[2] - o[2]];
        let hit = Shot { hand: 1, pose: HandPose { pos: o, rot: math::quat_look(aim), valid: true }, mono_ns: rig.t_ns };
        rig.step(&[hit], Some(aim), false);
        assert!(rig.app.take_recentre());
        rig.app.recentred();
        for _ in 0..(START_TARGET_SECS * 90.0) as usize + 2 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.is_some(), "lessons started");
        assert!(!rig.app.take_recentre_cancel(), "nothing to drop");
    }

    #[test]
    fn a_failing_run_is_heard_and_felt_before_it_ends() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let mut low = 20_000.0f32;
        let mut beats = 0;
        let fails = |cues: &[Cue]| cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Fail)).count();
        for n in 0.. {
            assert!(n < 90 * 300, "never failed");
            rig.host.cues.clear();
            rig.step(&[], None, false);
            let Some(r) = rig.app.run.as_ref() else { continue };
            let health = r.play.score.health;
            if r.play.score.failed {
                break;
            }
            assert_eq!(fails(&rig.host.cues), 0);
            let beat = rig.host.cues.iter().any(|c| matches!(c, Cue::Pulse { ms: 30, .. }));
            if health >= danger::LOW {
                assert!(!beat && rig.host.lowpass == 20_000.0, "calm at {health}");
            } else {
                assert!(rig.host.lowpass <= 18_000.0, "{health}: {}", rig.host.lowpass);
                low = low.min(rig.host.lowpass);
            }
            beats += usize::from(beat);
        }
        assert!(low < 5_000.0, "the music closed in to {low}");
        assert!(beats >= 2, "{beats} heartbeats");
        assert_eq!(fails(&rig.host.cues), 1);
        assert_eq!(rig.host.lowpass, 150.0, "then the fail sweep");
        for _ in 0..(90.0 * (FAIL_SECS + 0.5)) as usize {
            rig.step(&[], None, false);
            assert!(rig.app.screen() == Screen::Results || rig.host.lowpass == 150.0);
        }
        assert!(rig.host.lowpass > 1_000.0, "the results loop is heard again");
    }

    #[test]
    fn a_pause_during_the_fail_sweep_is_ignored_and_results_follow() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let mut n = 0;
        while rig.app.run.as_ref().is_some_and(|r| r.end_t.is_none()) {
            rig.step(&[], None, false);
            n += 1;
            assert!(n < 90 * 300, "never failed");
        }
        assert!(rig.app.run.as_ref().unwrap().play.score.failed);
        assert!(rig.host.deck.mixer.controls().warnings_muted());
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::Playing, "no PAUSED over the fail sweep");
        assert!(rig.app.run.as_ref().unwrap().paused_frame.is_none());
        for _ in 0..(90.0 * (FAIL_SECS + 0.5)) as usize {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Results);
    }

    #[test]
    fn results_wait_while_the_system_menu_is_open() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let mut n = 0;
        while rig.app.run.as_ref().is_some_and(|r| r.end_t.is_none()) {
            rig.step(&[], None, false);
            n += 1;
            assert!(n < 90 * 300, "never failed");
        }
        rig.app.suspend(&mut rig.host);
        for _ in 0..90 * 5 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing, "no results behind the system menu");
        assert!(rig.app.preview.is_none(), "and no music");
        // No drawable views for another five seconds. The delayed
        // transition must start on the first frame with focus again.
        rig.t_ns += 5_000_000_000;
        rig.app.foreground(&mut rig.host);
        for _ in 0..20 {
            rig.step(&[], None, false);
            assert_eq!(rig.app.screen(), Screen::Playing);
            assert!(rig.app.preview.is_none());
        }
        for _ in 0..70 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Results);
        assert!(rig.app.run.is_none());
    }

    #[test]
    fn new_audio_route_mid_song_pauses_with_a_calibrate_prompt() {
        use pulsefire_core::calibration::AudioRoute;
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.app.set_audio_route(Some(AudioRoute::BuiltIn), &mut rig.host);
        rig.press(Act::Play);
        rig.press(Act::Start);
        for _ in 0..90 * 6 {
            let (shots, aim) = rig.shots_for_due_notes();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing);
        // Headphones plugged: the stream disconnects, the host suspends,
        // reopens on the new device and reports its route.
        rig.app.suspend(&mut rig.host);
        rig.app.set_audio_route(Some(AudioRoute::Wired), &mut rig.host);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Paused);
        assert!(rig.app.fe.layout().labels.iter().any(|l| l.text == "NEW AUDIO"));
        rig.press(Act::Calibrate);
        assert_eq!(rig.app.screen(), Screen::Calibrate);
        assert!(rig.app.run.is_none(), "calibrating ends the run");
        rig.press(Act::Back);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        // A known route mid-song: offsets swap, no prompt, resume works.
        rig.press(Act::Start);
        for _ in 0..90 * 6 {
            rig.step(&[], None, false);
        }
        rig.app.suspend(&mut rig.host);
        rig.app.set_audio_route(Some(AudioRoute::BuiltIn), &mut rig.host);
        rig.step(&[], None, false);
        assert!(rig.app.fe.layout().find(Act::Calibrate).is_none());
        rig.press(Act::Resume);
        assert_eq!(rig.app.screen(), Screen::Playing);
    }

    #[test]
    fn recentre_on_start_waits_for_the_host_then_starts_on_the_new_space() {
        use pulsefire_game::Act;
        // Off (default): the song starts at once and asks for no recentre.
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        assert!(rig.app.run.is_some());
        assert!(!rig.app.take_recentre());
        assert_eq!(rig.app.run.as_ref().unwrap().play.judge.arena.lean, Some(Hand::Right), "DOMINANT HAND reaches the judge");
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);

        // On: the start asks once, waits, and runs the frame after the host recentres.
        rig.app.fe.profile.settings.set(Key::RecentreOnStart, 1);
        rig.app.fe.profile.settings.set(Key::DominantHand, 0);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        rig.press(Act::Start);
        assert!(rig.app.run.is_none(), "waits for the recentre");
        assert!(rig.app.take_recentre());
        assert!(rig.app.can_recentre());
        rig.step(&[], None, false);
        assert!(rig.app.run.is_none() && !rig.app.take_recentre(), "asked once");
        rig.app.recentred();
        // The host can lose tracking between creating the new space
        // and locating the first view in it. Wait for a real origin.
        let guessed = Input {
            t: rig.t_ns as f64 / 1e9,
            now_ns: rig.t_ns,
            display_ns: rig.t_ns,
            head: [0.4, 1.4, 0.2],
            head_rot: math::QUAT_ID,
            head_lost: true,
            ..Default::default()
        };
        rig.app.frame(&guessed, &mut rig.host, &mut rig.scene);
        assert!(rig.app.run.is_none(), "no arena on a guessed pose");
        rig.step(&[], None, false);
        let r = rig.app.run.as_ref().expect("started after the recentre");
        assert_eq!(r.play.judge.arena.head, Vec3 { x: 0.0, y: 1.6, z: 0.0 });
        assert_eq!(r.play.judge.arena.lean, Some(Hand::Left));
        assert_eq!(rig.app.start_facing, StartFacing::Idle);
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);

        // No recentre arrives (no tracked head): the start goes ahead after the wait.
        rig.step(&[], None, false);
        rig.press(Act::Start);
        assert!(rig.app.take_recentre());
        let mut frames = 0;
        while rig.app.run.is_none() {
            rig.step(&[], None, false);
            frames += 1;
            assert!(frames < 90, "start never ran");
        }
        assert!(frames as f64 >= START_RECENTRE_WAIT_SECS * 90.0 * 0.8, "waited {frames} frames");
        assert_eq!(rig.app.start_facing, StartFacing::Idle);
        // Giving up cancels the request, so the space does not re-face on results.
        assert!(rig.app.take_recentre_cancel(), "give-up cancels the request");
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        assert!(!rig.app.take_recentre_cancel(), "nothing was waiting");
    }

    #[test]
    fn pause_panel_clears_the_play_hud_on_every_difficulty() {
        // CI screenshot: at the menus' 0.25 m drop the pause panel's bottom
        // edge covered the top of the score under the target grid.
        use pulsefire_core::chart::Difficulty;
        use pulsefire_core::judge::Arena;
        let mut rig = Rig::new();
        rig.press(pulsefire_game::Act::Play);
        rig.press(pulsefire_game::Act::Start);
        for _ in 0..3 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.is_some());
        rig.app.pause(&mut rig.host);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Paused);
        let fe = &rig.app.fe;
        let bottom = fe.pose().to_world(Vec3 { x: 0.0, y: -fe.layout().h / 2.0, z: 0.0 });
        let head = [0.0f32, 1.6, 0.0];
        let below = |y: f32, dist: f32| ((head[1] - y) / dist).atan().to_degrees();
        let panel = below(bottom.y, -bottom.z);
        for seated in [false, true] {
            for d in Difficulty::ALL {
                let arena = Arena { seated, ..Arena::default() };
                let (b, k) = (crate::game::hud_base(&arena, d.target_radius()), crate::game::hud_scale(&arena, d.target_radius()));
                let hud_top = below(b[1] + crate::game::HUD_SCORE_TOP * k, crate::game::HUD_DIST * k);
                assert!(hud_top - panel >= 0.5, "{d:?} seated {seated}: panel bottom {panel:.1} deg vs HUD top {hud_top:.1} deg");
            }
        }
        // Other menus keep their usual height.
        rig.press(pulsefire_game::Act::QuitSong);
        rig.step(&[], None, false);
        assert!(rig.app.fe.pose().centre.y < bottom.y + rig.app.fe.layout().h / 2.0 - 0.1, "song select stays lower");
    }

    #[test]
    fn recentre_on_start_ends_when_the_start_stops_waiting_and_skips_restarts() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::RecentreOnStart, 1);
        rig.press(Act::Play);

        // Paused during the wait: the request is cancelled; RESUME asks again.
        rig.press(Act::Start);
        assert!(rig.app.take_recentre());
        rig.app.pause(&mut rig.host);
        rig.step(&[], None, false);
        assert!(rig.app.run.is_none());
        assert!(rig.app.take_recentre_cancel(), "a held start stops waiting");
        assert_eq!(rig.app.start_facing, StartFacing::Idle);
        rig.press(Act::Resume);
        rig.step(&[], None, false);
        assert!(rig.app.take_recentre(), "a resumed start asks again");
        assert!(!rig.app.take_recentre_cancel());
        rig.app.recentred();
        rig.step(&[], None, false);
        assert!(rig.app.run.is_some(), "started after the recentre");

        // RESTART from pause during the wait: starts at once, no recentre.
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        rig.step(&[], None, false);
        rig.press(Act::Start);
        assert!(rig.app.take_recentre());
        rig.app.pause(&mut rig.host);
        rig.press(Act::Restart);
        assert!(rig.app.run.is_some(), "restart does not wait");
        assert!(!rig.app.take_recentre());
        assert!(rig.app.take_recentre_cancel(), "the first start's request is dropped");
        assert_eq!(rig.app.start_facing, StartFacing::Idle);

        // A start dropped by another path (here a replay load) leaves no
        // stale wait: the next start asks afresh instead of starting unrecentred.
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        rig.step(&[], None, false);
        rig.press(Act::Start);
        assert!(rig.app.take_recentre());
        let held = rig.app.pending.take();
        assert!(matches!(held, Some(Command::StartSong { .. })));
        rig.step(&[], None, false);
        assert!(rig.app.take_recentre_cancel());
        assert_eq!(rig.app.start_facing, StartFacing::Idle);
        rig.app.pending = held;
        rig.step(&[], None, false);
        assert!(rig.app.run.is_none(), "waits again");
        assert!(rig.app.take_recentre(), "asked afresh");
    }

    #[test]
    fn song_start_counts_in_with_clicks_and_ring() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        let r = rig.app.run.as_ref().unwrap();
        let beat = r.prep.beat_frames(RATE);
        assert_eq!(r.count_in, even(-COUNT_IN_BEATS * beat, beat, COUNT_IN_BEATS as usize));
        assert_eq!(r.count_in.at(-1), Some(COUNT_IN_BEATS as f64 - 1.0 / beat as f64));
        assert_eq!(r.count_in.at(0), None);
    }

    #[test]
    fn live_music_gets_the_runs_warnings_without_changing_the_preview() {
        use pulsefire_audio::synth::Patch;
        let mut rig = Rig::new();
        let song = pulsefire_audio::song::CATALOGUE.iter().position(|s| s.id == "glasswork").unwrap();
        let alerts = |events: &[FrameEvent]| {
            events.iter().copied().filter(|e| matches!(e.patch, Patch::Sfx(Sfx::Obstacle(_)))).collect::<Vec<_>>()
        };
        rig.app.fe.profile.settings.set(Key::RecentreOnStart, 0);
        for level in [2, 1, 0] {
            rig.app.fe.profile.settings.set(Key::Obstacles, level);
            let start = Command::StartSong { song, difficulty: Difficulty::Normal, no_fail: true, speed_pct: 100, section: None };
            rig.app.command(start, &mut rig.host, [0.0, 1.6, 0.0]);
            rig.host.deck.render(&mut rig.buf);
            let r = rig.app.run.as_ref().unwrap();
            let events = alerts(rig.host.deck.mixer.events());
            assert_eq!(events.is_empty(), level == 0);
            assert_eq!(events, obstacle_audio::warnings(&r.prep, &r.play).collect::<Vec<_>>());
            assert!(alerts(&r.prep.events).is_empty());
        }
    }

    #[test]
    fn a_pause_during_brief_loss_faces_the_first_tracked_pose_once() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let arena = rig.app.running().unwrap().0.judge.arena.head;
        let mut view = |k: i64, x, yaw, lost| {
            let ns = rig.t_ns + k * 11_000_000i64;
            let input = Input {
                t: ns as f64 / 1e9,
                now_ns: ns,
                display_ns: ns,
                head: [x, 1.6, 0.0],
                head_rot: math::quat_axis_angle([0.0, 1.0, 0.0], yaw),
                yaw,
                head_lost: lost,
                menu: k == 1,
                ..Default::default()
            };
            rig.app.frame(&input, &mut rig.host, &mut rig.scene);
            assert_eq!(rig.app.screen(), Screen::Paused);
            assert_eq!(rig.app.running().unwrap().0.judge.arena.head, arena);
            rig.app.fe.pose()
        };
        view(1, -0.15, 0.3, true);
        view(2, -0.15, 0.3, true);
        let back = view(3, 0.2, 0.0, false);
        assert_eq!((back.centre.x, back.yaw), (0.2, 0.0));
        assert_eq!(view(4, 0.1, 0.1, false), back, "keep the panel still");
    }

    #[test]
    fn partial_tracking_only_accepts_a_tracked_pull_on_quit() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        rig.app.suspend(&mut rig.host);
        let mut input = Input { head_lost: true, head: [0.0, 1.6, 0.0], ..Default::default() };
        rig.host.cues.clear();
        for (act, enabled, tracked) in [
            (None, false, false),
            (Some(Act::QuitSong), false, true),
            (Some(Act::Resume), true, true),
            (Some(Act::Restart), true, true),
            (Some(Act::QuitSong), true, false),
            (None, false, false),
            (Some(Act::QuitSong), true, true),
        ] {
            assert_eq!(rig.app.screen(), Screen::Paused);
            rig.t_ns += 11_000_000;
            input.t = rig.t_ns as f64 / 1e9;
            input.quit_only = enabled;
            input.aim_tracked[1] = tracked;
            if let Some(act) = act {
                let fe = &rig.app.fe;
                let b = fe.layout().buttons[fe.layout().find(act).unwrap()].rect;
                let p = fe.pose().to_world(Vec3 { x: b.x, y: b.y, z: 0.0 });
                let [x, y, z] = rig.hand_pos;
                input.hands[1] = HandPose { pos: rig.hand_pos, rot: math::quat_look([p.x - x, p.y - y, p.z - z]), valid: true };
            }
            let shot = Shot { hand: 1, pose: input.hands[1], mono_ns: rig.t_ns };
            let frame = Input { shots: &[shot], back: Some(rig.t_ns), confirm: Some(rig.t_ns), ..input };
            rig.app.frame(&frame, &mut rig.host, &mut rig.scene);
            assert!(rig.host.cues.is_empty());
            if rig.app.screen() == Screen::Paused {
                let layout = rig.app.fe.layout();
                assert_eq!(layout.buttons[layout.find(Act::Resume).unwrap()].enabled, !enabled);
                assert!(layout.buttons[layout.find(Act::QuitSong).unwrap()].enabled);
            }
        }
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.away && rig.app.run.is_none());
        assert!(rig.app.preview.is_none() && rig.app.want_preview.is_none());
        rig.app.foreground(&mut rig.host);
        assert!(rig.app.preview.is_some() || rig.app.want_preview.is_some());
    }

    #[test]
    fn a_button_pressed_before_the_pause_picture_cannot_undo_the_pause() {
        use pulsefire_game::Act;
        const MS: i64 = 1_000_000;
        // B/Y and A/X, each just before, at and just after the first picture.
        for back in [true, false] {
            let mut rig = Rig::new();
            rig.press(Act::Play);
            rig.press(Act::Start);
            rig.step(&[], None, false);
            let t0 = rig.t_ns;
            let mut frame = |k: i64, menu: bool, press: Option<i64>| {
                let now = t0 + k * 11 * MS;
                let press = press.map(|ms| t0 + ms * MS);
                let input = Input {
                    t: now as f64 / 1e9,
                    now_ns: now,
                    // Each picture is due 11 ms after its sync.
                    display_ns: now + 11 * MS,
                    head: [0.0, 1.6, 0.0],
                    menu,
                    back: press.filter(|_| back),
                    confirm: press.filter(|_| !back),
                    ..Default::default()
                };
                rig.app.frame(&input, &mut rig.host, &mut rig.scene);
                rig.app.screen()
            };
            assert_eq!(frame(1, true, None), Screen::Paused);
            // Seen by the next sync, but made while the song was on screen.
            assert_eq!(frame(2, false, Some(16)), Screen::Paused, "back {back}");
            assert_eq!(frame(3, false, Some(22)), Screen::Paused, "back {back}");
            assert_eq!(frame(4, false, None), Screen::Paused);
            assert_eq!(frame(5, false, Some(50)), Screen::Playing, "a fresh press, back {back}");
        }
    }

    #[test]
    fn opening_pause_cannot_select_resume_or_quit_in_the_same_frame() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        rig.step(&[], None, false);
        let pause = Input {
            t: rig.t_ns as f64 / 1e9,
            now_ns: rig.t_ns,
            display_ns: rig.t_ns,
            head: [0.0, 1.6, 0.0],
            head_rot: math::QUAT_ID,
            menu: true,
            ..Default::default()
        };
        // A B/Y edge in the same sync used to undo the pause.
        let at = rig.app.running().unwrap().2;
        rig.app.frame(&Input { back: Some(rig.t_ns), ..pause }, &mut rig.host, &mut rig.scene);
        assert_eq!(rig.app.screen(), Screen::Paused);
        assert_eq!(rig.app.run.as_ref().unwrap().paused_frame, Some(at));
        let fe = &rig.app.fe;
        let quit = fe.layout().buttons.iter().find(|b| b.act == Act::QuitSong).unwrap().rect;
        let p = fe.pose().to_world(Vec3 { x: quit.x, y: quit.y, z: 0.0 });
        rig.press(Act::Resume);
        assert!(rig.app.playing());

        // A shot over QUIT may point at it but must leave the run intact.
        let [x, y, z] = rig.hand_pos;
        let hand = HandPose { pos: rig.hand_pos, rot: math::quat_look([p.x - x, p.y - y, p.z - z]), valid: true };
        let shot = Shot { hand: 1, pose: hand, mono_ns: rig.t_ns };
        let next = Input {
            t: rig.t_ns as f64 / 1e9,
            now_ns: rig.t_ns,
            display_ns: rig.t_ns,
            hands: [HandPose::default(), hand],
            aim_tracked: [false, true],
            shots: &[shot],
            ..pause
        };
        rig.app.frame(&next, &mut rig.host, &mut rig.scene);
        assert_eq!(rig.app.screen(), Screen::Paused);
        assert!(rig.app.fe.pointers()[1].is_some_and(|(_, _, over)| over));
        assert!(rig.app.running().is_some());
        rig.press(Act::QuitSong);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.running().is_none());
    }

    #[test]
    fn a_pause_in_the_start_count_in_replays_it_into_frame_0() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        let beat = rig.app.run.as_ref().unwrap().prep.beat_frames(RATE);
        for _ in 0..20 {
            rig.step(&[], None, false);
        }
        let at = rig.app.run.as_ref().unwrap().last_frame;
        assert!(at < 0, "still in the start count-in");
        rig.app.pause(&mut rig.host);
        rig.press(pulsefire_game::Act::Resume);
        let r = rig.app.run.as_ref().unwrap();
        assert_eq!(r.count_in, even(-COUNT_IN_BEATS * beat, beat, COUNT_IN_BEATS as usize), "clicks lead straight into the song");
        assert_eq!(r.last_frame, -COUNT_IN_BEATS * beat);
    }

    fn moving_hold_chart() -> pulsefire_core::chart::Chart {
        pulsefire_core::chart::Chart::parse(
            "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\nhold 3840 1 R d2 dur=960 path=d2>f2\n"
        ).unwrap()
    }

    #[test]
    fn regrip_waits_for_the_display_to_reach_the_hold() {
        use pulsefire_core::judge::InputKind;
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let chart = moving_hold_chart();
        rig.app.run.as_mut().unwrap().play = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
        let hold = &rig.app.run.as_ref().unwrap().play.judge.holds()[0];
        let pause_at = hold.start + i64::from(RATE) / 2;
        for _ in 0..900 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            if rig.app.run.as_ref().unwrap().last_frame >= pause_at {
                break;
            }
        }
        let r = rig.app.run.as_ref().unwrap();
        assert!(r.play.judge.active_hold(Hand::Right).is_some());
        let at = r.last_frame;
        rig.app.pause(&mut rig.host);
        rig.app.fe.profile.settings.set(Key::VisualOffset, -250);
        rig.held = [false; 2];
        rig.press(Act::Resume);
        let start = rig.app.run.as_ref().unwrap().play.replay.inputs.len();
        // Regrip during the count-in, then follow the displayed cursor
        // precisely from re-entry. Before that the hand is off target.
        rig.held[1] = true;
        for _ in 0..360 {
            let r = rig.app.run.as_ref().unwrap();
            let shown = r.last_frame + 533 - i64::from(RATE) / 4;
            let aim = if shown < at {
                [1.0, 0.0, 0.0]
            } else {
                let j = &r.play.judge;
                let c = j.hold_cursor(&j.holds()[0], shown);
                [c.x - 0.2, c.y - 1.3, c.z + 0.3]
            };
            rig.step(&[], Some(aim), false);
        }
        let play = &rig.app.run.as_ref().unwrap().play;
        assert_eq!(play.score.holds_broken, 0);
        assert_eq!(play.score.ticks_held as usize, play.judge.holds()[0].ticks.len());
        let (back, _) = play.replay.play_back(&chart).unwrap();
        assert_eq!(back.score, play.score.score);
        assert!(play.replay.inputs[start..].iter().any(|i| i.kind == InputKind::Aim && i.frame >= at));
    }

    #[test]
    fn song_timing_spans_resume_but_starts_over_on_restart() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let key = rig.app.run_key().unwrap();
        for _ in 0..2 {
            let gen = rig.app.running().unwrap().1;
            rig.app.pause(&mut rig.host);
            assert_eq!(rig.app.run_key(), Some(key));
            rig.press(Act::Resume);
            assert!(rig.app.playing());
            assert_ne!(rig.app.running().unwrap().1, gen, "the audio was posted again");
            assert_eq!(rig.app.run_key(), Some(key));
        }
        rig.app.pause(&mut rig.host);
        rig.press(Act::Restart);
        let restarted = rig.app.run_key().unwrap();
        assert_eq!((restarted.song, restarted.diff), (key.song, key.diff));
        assert_ne!(restarted.gen, key.gen);
    }

    #[test]
    fn pause_freezes_and_resume_rewinds_into_a_count_in() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        for _ in 0..90 * 12 {
            let (shots, aim) = rig.shots_for_due_notes();
            rig.step(&shots, aim, false);
        }
        let at = rig.app.run.as_ref().unwrap().last_frame;
        assert!(at > 0);
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::Paused);
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.run.as_ref().unwrap().paused_frame, Some(at), "frozen while paused");
        rig.press(pulsefire_game::Act::Resume);
        assert_eq!(rig.app.screen(), Screen::Playing);
        let r = rig.app.run.as_ref().unwrap();
        assert!(r.paused_frame.is_none());
        assert!(r.last_frame < at, "resume rewinds before the pause point");
        let beat = r.prep.beat_frames(RATE);
        let start = r.last_frame;
        assert_eq!(start.rem_euclid(beat), 0, "count-in starts on a beat");
        assert!(at - start >= COUNT_IN_BEATS * beat && at - start < (COUNT_IN_BEATS + 1) * beat);
        assert_eq!(r.count_in, even(start, beat, COUNT_IN_BEATS as usize), "clicks and ring over the resume count-in");
        assert_eq!(r.count_in.at(start), Some(0.0));
        assert_eq!(r.count_in.at(start + COUNT_IN_BEATS * beat), None, "gone once play resumes");
        // Pausing again inside the count-in resumes from the same place,
        // not a further four beats back (twice over).
        for _ in 0..2 {
            for _ in 0..45 {
                rig.step(&[], None, false);
            }
            assert!(rig.app.run.as_ref().unwrap().last_frame < at, "still in the count-in");
            rig.app.pause(&mut rig.host);
            rig.press(pulsefire_game::Act::Resume);
            assert_eq!(rig.app.run.as_ref().unwrap().last_frame, start);
        }
        let misses_before = rig.app.run.as_ref().unwrap().play.score.miss;
        for _ in 0..90 * 4 {
            let (shots, aim) = rig.shots_for_due_notes();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.run.as_ref().unwrap().play.score.miss, misses_before, "no notes lost across pause");
    }

    #[test]
    fn audio_changes_leave_the_runtime_refresh_rate_alone() {
        let mut rig = Rig::new();
        rig.app.apply_volumes(&mut rig.host);
        assert!(rig.host.volume > 0.0);
        for k in [Key::MusicVolume, Key::SfxVolume] {
            rig.app.command(Command::SettingChanged(k), &mut rig.host, [0.0; 3]);
        }
        assert!(rig.host.refresh.is_empty());
        rig.app.fe.profile.settings.step(Key::RefreshRate, 1);
        rig.app.command(Command::SettingChanged(Key::RefreshRate), &mut rig.host, [0.0; 3]);
        assert!(rig.host.refresh.is_empty(), "wait for the value to settle");
        // Not on SETTINGS (any more): the next frame applies it, once.
        for _ in 0..3 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.host.refresh, [120.0]);
    }

    #[test]
    fn settings_screen_lists_and_runs_apply_view_and_arena_settings() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Settings);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Settings);
        let mut acts: Vec<Act> = Vec::new();
        for p in 0..rig.app.fe.settings_pages() {
            rig.press(Act::Page(p as u8));
            rig.step(&[], None, false);
            acts.extend(rig.app.fe.layout().buttons.iter().map(|b| b.act));
        }
        assert_eq!(rig.app.fe.settings_pages(), 5, "INPUT, VISUAL, COMFORT, AUDIO, SYSTEM");
        for k in VISIBLE_SETTINGS {
            assert!(acts.contains(&Act::Toggle(k)) || acts.contains(&Act::Inc(k)), "{k:?} row missing");
        }
        rig.press(Act::Inc(Key::ApproachSpeed));
        rig.press(Act::Inc(Key::ApproachSpeed));
        let _ = rig.app.take_recentre();
        rig.press(Act::Toggle(Key::Seated));
        assert!(rig.app.take_recentre(), "SEATED on recentres forward (GAME_DESIGN §7)");
        rig.press(Act::Toggle(Key::Seated));
        assert!(!rig.app.take_recentre(), "switching it off does not");
        rig.press(Act::Toggle(Key::Seated));
        assert!(rig.app.take_recentre());
        rig.press(Act::Toggle(Key::ReduceMotion));
        rig.press(Act::Toggle(Key::Assist));
        rig.press(Act::Dec(Key::Brightness));
        rig.press(Act::Inc(Key::FireButton));
        assert_eq!(rig.app.fe.profile.settings.get(Key::FireButton), 1, "FIRE row steps to GRIP");
        let s = &rig.app.fe.profile.settings;
        assert_eq!((s.get(Key::ApproachSpeed), s.flag(Key::Seated), s.get(Key::Brightness)), (110, true, 90));
        // Tracer colour 1 is locked at 0 stars: hand colours stay.
        rig.app.fe.profile.settings.set(Key::TracerColour, 1);
        rig.press(Act::Back);
        let base = Play::new(&Tutorial::new(true).chart(TUTORIAL_FIRST_BAR), RATE, [0.0, 1.6, 0.0]).judge.approach_frames();
        rig.start_tutorial();
        rig.step(&[], None, false); // Let Deck consume the song request before checking its delay.
        let r = rig.app.run.as_ref().unwrap();
        assert_eq!(r.play.judge.arena.speed_pct, 110);
        assert!(r.play.judge.arena.seated);
        assert!(r.play.judge.arena.assist, "AIM ASSIST reaches the judge");
        assert_ne!(r.play.replay.header.flags & pulsefire_core::replay::FLAG_ASSIST, 0, "and the replay header");
        assert!(r.play.judge.approach_frames() < base, "faster notes arrive sooner");
        assert_eq!(r.play.replay.header.speed_pct, 110, "replay keeps the speed");
        let v = r.play.view;
        assert_eq!((v.brightness, v.reduce_motion, v.tracer, v.show_ms), (0.9, true, None, true));
        assert_eq!(v.hands, [game::LEFT_COLOUR, game::RIGHT_COLOUR]);
        assert_eq!((v.arena, v.sun), (pulsefire_game::catalogue::arena_colour("first-light"), pulsefire_game::catalogue::accent("first-light")));
        let mut p = Profile::default();
        p.settings.set(Key::HandColours, 3);
        let mono = view_of(&p, "ember-relay");
        assert_eq!(mono.hands[0], mono.hands[1], "MONO: one colour, shapes tell hands apart");
        assert_ne!(mono.arena, v.arena, "songs differ in palette");
        // ARENA: a locked or not-yet-earned choice shows the song's own palette;
        // PURE applies to songs with a full combo.
        p.settings.set(Key::Arena, pulsefire_game::profile::ARENA_PURE as i32);
        assert_eq!(view_of(&p, "ember-relay").arena, pulsefire_game::catalogue::arena_colour("ember-relay"));
        p.insert(
            "ember-relay",
            pulsefire_game::profile::Record {
                difficulty: Difficulty::Normal,
                chart_hash: 1,
                score: 1,
                acc_bp: 10_000,
                grade: pulsefire_core::score::Grade::SPlus,
                full_combo: true,
                no_fail: false,
                plays: 1,
                stars: 3,
                assist: false,
            },
        );
        assert_eq!((view_of(&p, "ember-relay").theme, view_of(&p, "ember-relay").sky), (pulsefire_game::catalogue::theme("ember-relay"), 1.0));
        let pure = pulsefire_game::catalogue::arena_palette(pulsefire_game::profile::ARENA_PURE, "ember-relay");
        assert_eq!((view_of(&p, "ember-relay").arena, view_of(&p, "ember-relay").sun), pure);
        assert_eq!(view_of(&p, "glasswork").arena, pulsefire_game::catalogue::arena_colour("glasswork"));
        assert!(r.prep.delay_secs > 0.1 && rig.host.deck.delay_secs() == r.prep.delay_secs, "song delay time applied");
        // The perfect bot still clears the seated, faster tutorial.
        // (Each tutorial attempt is a fresh Play, so check every frame.)
        rig.host.cues.clear();
        for _ in 0..90 * 20 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.play.score.miss, 0, "{:?}", r.play.score);
            assert_eq!(r.play.judge.arena.speed_pct, 110, "later attempts keep the speed");
        }
        let perfect = rig.host.cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect)).count();
        assert!(rig.host.cues.iter().all(|c| !matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect && Sfx::tuned_hz(s.variant) < 400.0)), "hits ring in the song's key");
        assert!(perfect > 5, "{perfect} perfect hits");
    }

    #[test]
    fn a_pull_past_the_title_panel_shoots_the_name() {
        let mut rig = Rig::new();
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Title);
        let count = |rig: &Rig, sfx: Sfx| rig.host.cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == sfx)).count();
        let pull = |rig: &mut Rig, w: [f32; 3]| {
            rig.host.cues.clear();
            let aim = [0, 1, 2].map(|i| w[i] - rig.hand_pos[i]);
            rig.step(&[], Some(aim), false);
            let pose = HandPose { pos: rig.hand_pos, rot: math::quat_look(aim), valid: true };
            rig.step(&[Shot { hand: 1, pose, mono_ns: rig.t_ns + 1 }], Some(aim), false);
        };
        let pose = rig.app.fe.pose();
        pull(&mut rig, title::letter(pose.centre.y, 4));
        assert_eq!((count(&rig, Sfx::Shot), count(&rig, Sfx::HitPerfect)), (1, 1));
        // Between the buttons and the rim: the panel stops it.
        let c = pose.to_world(Vec3 { x: 0.66, y: 0.3, z: 0.0 });
        pull(&mut rig, [c.x, c.y, c.z]);
        assert_eq!((count(&rig, Sfx::Shot), rig.app.screen()), (0, Screen::Title));
        // A button press is not a shot, nor is a pull on other screens.
        rig.host.cues.clear();
        rig.press(pulsefire_game::Act::Settings);
        assert_eq!((count(&rig, Sfx::Shot), rig.app.screen()), (0, Screen::Settings));
        pull(&mut rig, title::letter(pose.centre.y, 4));
        assert_eq!(count(&rig, Sfx::Shot), 0);
    }

    #[test]
    fn menu_sounds_follow_the_button_while_the_right_hand_selects() {
        for side in [-1.0, 1.0] {
            let mut rig = Rig::new();
            rig.head_rot = math::quat_look([side, 0.0, 0.0]);
            rig.host.cues.clear();
            rig.press(pulsefire_game::Act::Settings);
            for kind in [Sfx::UiMove, Sfx::UiSelect] {
                assert!(rig.host.cues.iter().any(|c| matches!(c,
                    Cue::Sfx(s) if s.sfx == kind && s.pan * side == -0.75)));
            }
            assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { hand: 1, ms: 15, .. })));
        }
    }

    #[test]
    fn turning_moves_the_hit_but_keeps_the_trigger_click_in_hand() {
        for side in [-1.0, 1.0] {
            let mut rig = Rig::new();
            rig.press(pulsefire_game::Act::Play);
            rig.press(pulsefire_game::Act::Start);
            rig.head_rot = math::quat_look([side, 0.0, 0.0]);
            rig.host.cues.clear();
            for _ in 0..90 * 20 {
                let (shots, aim) = rig.bot();
                rig.step(&shots, aim, false);
                if rig.app.run.as_ref().unwrap().play.score.perfect > 0 {
                    break;
                }
            }
            let pan = |kind| rig.host.cues.iter().find_map(|c| match c {
                Cue::Sfx(s) if s.sfx == kind => Some(s.pan),
                _ => None,
            }).unwrap();
            assert!(pan(Sfx::HitPerfect) * side < -0.7);
            assert_eq!(pan(Sfx::Shot).abs(), 0.5);
        }
    }

    /// 24 s of a song with the bot; with `gaps`, every second the anchor
    /// drops out for 20 frames (222 ms) while the bot keeps shooting on time
    /// and keeps its triggers down (a player holding through the gap).
    /// Returns the rig, the score and how many shots fell inside gaps.
    fn play_with_gaps(gaps: bool) -> (Rig, pulsefire_core::score::ScoreState, usize) {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        assert_eq!(rig.app.screen(), Screen::Playing);
        let mut gap_shots = 0;
        let mut was = [false; 2];
        for f in 0..90 * 24 {
            let gap = gaps && f > 90 * 4 && f % 90 < 20;
            let after = rig.no_clock && !gap;
            let (shots, aim) = rig.bot();
            if gap {
                gap_shots += shots.len();
            }
            // The judge only learns of a hold head once the anchor is back, so
            // the bot cannot see it: keep triggers down through the gap and
            // one frame after, as a player holding would.
            if gap || after {
                for h in 0..2 {
                    rig.held[h] |= was[h];
                }
            }
            was = rig.held;
            rig.no_clock = gap;
            rig.step(&shots, aim, false);
            assert_eq!(rig.app.screen(), Screen::Playing, "brief gaps never pause (frame {f})");
        }
        rig.no_clock = false;
        for _ in 0..3 {
            rig.step(&[], None, false);
        }
        let sc = rig.app.run.as_ref().unwrap().play.score.clone();
        (rig, sc, gap_shots)
    }

    /// A controller that dies mid-song pauses the run and is named on the
    /// pause panel; without it the run can go on, and when it is back the
    /// name goes.
    #[test]
    fn a_controller_lost_in_use_pauses_the_run_once() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.start_tutorial();
        let play = |rig: &mut Rig, secs: f64| {
            for _ in 0..(secs * 90.0) as usize {
                let (shots, aim) = rig.bot();
                rig.step(&shots, aim, false);
            }
        };
        // Every shot comes from one hand or the other: find one in use.
        let mut fired = None;
        for _ in 0..90 * 30 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            fired = shots.first().map(|s| s.hand).or(fired);
            if fired.is_some() && rig.app.run.as_ref().is_some_and(|r| r.last_frame > 0) {
                break;
            }
        }
        let h = fired.expect("the bot fires");
        let hand = if h == 0 { Hand::Left } else { Hand::Right };
        rig.tracked[h] = false;
        for _ in 0..60 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing, "a short gap plays on");
        for _ in 0..60 {
            rig.step(&[], None, false);
        }
        assert_eq!((rig.app.screen(), rig.app.fe.hand_lost()), (Screen::Paused, Some(hand)));
        // On with the other hand alone.
        rig.press(Act::Resume);
        for _ in 0..90 * 4 {
            rig.step(&[], None, false);
        }
        assert_eq!((rig.app.screen(), rig.app.fe.hand_lost()), (Screen::Playing, None));
        // Back, in use, lost again, and back while paused.
        rig.tracked[h] = true;
        play(&mut rig, 12.0);
        rig.tracked[h] = false;
        rig.inferred[h] = true; // Last-known pose stays valid through loss and pause.
        for _ in 0..120 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.fe.hand_lost(), Some(hand));
        rig.step(&[], None, false);
        assert_eq!(rig.app.fe.hand_lost(), Some(hand), "inferred aim cannot dismiss the warning");
        rig.tracked[h] = true;
        rig.step(&[], None, false);
        assert_eq!((rig.app.screen(), rig.app.fe.hand_lost()), (Screen::Paused, None));
    }

    #[test]
    fn a_clock_gap_does_not_publish_the_last_hit_again() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        for _ in 0..90 * 30 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            if !rig.app.run.as_ref().unwrap().play.outcomes().is_empty() {
                rig.no_clock = true;
                rig.step(&[], None, false);
                assert!(rig.app.run.as_ref().unwrap().play.outcomes().is_empty());
                return;
            }
        }
        panic!("expected a tutorial judgement");
    }

    #[test]
    fn a_pre_start_press_does_not_arm_controller_loss() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        let pose = HandPose { valid: true, ..Default::default() };
        rig.step(&[], None, false);
        let mono_ns = rig.app.run.as_ref().unwrap().gap.armed_ns.unwrap();
        rig.step(&[Shot { hand: 0, pose, mono_ns }], None, false);
        rig.tracked[0] = false;
        for _ in 0..120 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing);
    }

    #[test]
    fn simultaneous_triggers_respect_hand_and_strength() {
        for dominant in [0, 1] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::DominantHand, dominant);
            rig.start_tutorial();
            rig.step(&[], None, false);
            let pose = HandPose { pos: rig.hand_pos, rot: math::QUAT_ID, valid: true };
            for (one, strength) in [(false, 70), (true, 20), (true, 0)] {
                if one {
                    rig.app.run.as_mut().unwrap().play.set_modifier(Modifier::OneHand);
                }
                rig.app.fe.profile.settings.set(Key::Haptics, strength);
                rig.host.cues.clear();
                let shots = [0, 1].map(|hand| Shot { hand, pose, mono_ns: rig.t_ns });
                rig.step(&shots, None, false);
                assert_eq!(rig.host.haptic_limit, strength as f32 / 100.0);
                for hand in 0..2 {
                    let pulse = rig.host.cues.iter().find_map(|cue| match *cue {
                        Cue::Haptic { hand: h, amplitude, ms: 10 } if h == hand => Some(amplitude),
                        _ => None,
                    });
                    let active = strength > 0 && (!one || hand == dominant as usize);
                    assert_eq!(pulse, active.then_some(0.3 * (strength as f32 / 100.0)));
                }
            }
        }
    }

    /// In a 1 HAND run only the dominant controller pauses when lost, even
    /// right after a stray shot from the other one.
    #[test]
    fn one_hand_runs_pause_for_the_dominant_controller_only() {
        for (dominant, h, pauses) in [(1, 0, false), (1, 1, true), (0, 1, false), (0, 0, true)] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::DominantHand, dominant);
            rig.start_tutorial();
            rig.step(&[], None, false);
            rig.app.run.as_mut().unwrap().play.set_modifier(Modifier::OneHand);
            let pose = HandPose { pos: rig.hand_pos, rot: math::quat_look([0.0, 1.0, 0.0]), valid: true };
            let mono_ns = rig.app.run.as_ref().unwrap().gap.armed_ns.unwrap() + 1;
            rig.step(&[Shot { hand: h, pose, mono_ns }], None, false);
            rig.tracked[h] = false;
            for _ in 0..120 {
                rig.step(&[], None, false);
            }
            let want = if pauses { Screen::Paused } else { Screen::Playing };
            assert_eq!(rig.app.screen(), want, "dominant {dominant}, lost {h}");
        }
    }

    /// Only the other controller is on: every shot would miss its colour, so
    /// the run names the missing hand. RESUME then plays on without asking again.
    #[test]
    fn a_one_hand_run_without_its_controller_says_so_once() {
        use pulsefire_game::Act;
        for dominant in [0, 1] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::DominantHand, dominant);
            rig.tracked[dominant as usize] = false;
            rig.app.fe.profile.settings.set(Key::OneHand, 1);
            rig.press(Act::TutorialOneHand);
            rig.shoot_start_target();
            for _ in 0..120 {
                rig.step(&[], None, false);
                if rig.app.screen() == Screen::Paused {
                    break;
                }
            }
            let message = if dominant == 0 { "LEFT LOST" } else { "RIGHT LOST" };
            assert!(rig.app.fe.layout().labels.iter().any(|l| l.text == message), "first paused frame");
            let hand = if dominant == 0 { Hand::Left } else { Hand::Right };
            assert_eq!((rig.app.screen(), rig.app.fe.hand_lost()), (Screen::Paused, Some(hand)));
            rig.press(Act::Resume);
            for _ in 0..180 {
                rig.step(&[], None, false);
            }
            assert_eq!(rig.app.screen(), Screen::Playing);
        }
    }

    /// One controller to play with, and not the dominant one: 1 HAND is for
    /// the hand that is there. RESTART switches too.
    #[test]
    fn one_hand_plays_with_the_only_controller_that_is_on() {
        use pulsefire_core::chart::NoteKind;
        use pulsefire_game::Act;
        for dominant in [0usize, 1] {
            let other = 1 - dominant;
            let want = if other == 0 { NoteKind::Left } else { NoteKind::Right };
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::DominantHand, dominant as i32);
            let start = |rig: &mut Rig| {
                rig.press(Act::Play);
                while rig.app.fe.chosen_modifier() != Modifier::OneHand {
                    rig.press(Act::Mods);
                }
                rig.press(Act::Start);
                assert!(rig.app.run.is_some());
            };
            let for_hand = |rig: &Rig, kind: NoteKind| rig.app.run.as_ref().unwrap().play.judge.targets().iter().all(|t| t.kind == kind || t.kind == NoteKind::Mine);
            // Lost in mid-run: named, and RESTART is for the one still on.
            start(&mut rig);
            assert!(!for_hand(&rig, want));
            rig.step(&[], None, false);
            rig.tracked[dominant] = false;
            for _ in 0..120 {
                rig.step(&[], None, false);
            }
            assert_eq!(rig.app.screen(), Screen::Paused);
            for _ in 0..120 {
                rig.step(&[], None, false);
            }
            rig.press(Act::Restart);
            assert!(for_hand(&rig, want));
            let mut frames = 0;
            while rig.app.run.is_some() && frames < 90 * 240 {
                assert_eq!(rig.app.screen(), Screen::Playing, "never asks for the missing one");
                let (shots, aim) = rig.bot();
                rig.step(&shots, aim, false);
                frames += 1;
            }
            assert!(rig.app.fe.result().unwrap().0.full_combo);
            assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { hand, .. } if *hand == other)));
            // The setting has not moved: back on, the dominant hand plays again.
            rig.tracked[dominant] = true;
            rig.press(Act::Retry);
            assert!(!for_hand(&rig, want));
        }
    }

    /// A polled shot from before the pause arrives a frame late: it must not
    /// press what is under the pointer.
    #[test]
    fn a_shot_from_before_the_pause_presses_nothing() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.start_tutorial();
        rig.step(&[], None, false);
        let fired = rig.t_ns + 1;
        rig.app.pause(&mut rig.host);
        rig.step(&[], None, false);
        rig.step(&[], None, false);
        let b = rig.app.fe.layout().buttons.iter().find(|b| b.act == Act::QuitSong).unwrap().rect;
        let w = rig.app.fe.pose().to_world(Vec3 { x: b.x, y: b.y, z: 0.0 });
        let o = [0.2, 1.3, -0.3];
        let aim = [w.x - o[0], w.y - o[1], w.z - o[2]];
        rig.step(&[], Some(aim), false);
        let shot = |mono_ns| Shot { hand: 1, pose: HandPose { pos: o, rot: math::quat_look(aim), valid: true }, mono_ns };
        // QUIT goes through once held: hold each pull long enough.
        rig.held[1] = true;
        rig.step(&[shot(fired - 1)], Some(aim), false);
        for _ in 0..crate::harness::hold_frames() {
            rig.step(&[], Some(aim), false);
        }
        assert_eq!(rig.app.screen(), Screen::Paused);
        assert!(rig.app.run.is_some());
        rig.step(&[shot(rig.t_ns)], Some(aim), false);
        for _ in 0..crate::harness::hold_frames() {
            rig.step(&[], Some(aim), false);
        }
        assert_ne!(rig.app.screen(), Screen::Paused, "a fresh press works");
    }

    #[test]
    fn one_hand_recovery_in_the_pause_menu_protects_the_next_count_in() {
        use pulsefire_game::Act;
        for (h, hand) in [(0, Hand::Left), (1, Hand::Right)] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::DominantHand, h as i32);
            rig.tracked[h] = false;
            rig.app.fe.profile.settings.set(Key::OneHand, 1);
            rig.press(Act::TutorialOneHand);
            rig.shoot_start_target();
            for _ in 0..120 {
                rig.step(&[], None, false);
            }
            assert_eq!(rig.app.fe.hand_lost(), Some(hand));
            rig.tracked[h] = true;
            for _ in 0..180 {
                rig.step(&[], None, false);
            }
            assert_eq!((rig.app.screen(), rig.app.fe.hand_lost()), (Screen::Paused, None));
            // The other controller resumes. A frozen pose isn't tracking.
            rig.tracked[h] = false;
            rig.inferred[h] = true;
            rig.press(Act::Resume);
            for _ in 0..60 {
                rig.step(&[], None, false);
            }
            assert_eq!(rig.app.screen(), Screen::Playing);
            for _ in 0..60 {
                rig.step(&[], None, false);
            }
            assert_eq!((rig.app.screen(), rig.app.fe.hand_lost()), (Screen::Paused, Some(hand)));
        }
    }

    /// A start whose audio never anchors (stalled stream) asks the host to
    /// reopen the stream once and pauses; resuming on a working stream
    /// plays on, and a slow first anchor (1 s) is not a stall.
    #[test]
    fn a_start_that_never_anchors_reopens_audio_and_pauses() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.no_clock = true;
        rig.start_tutorial();
        assert_eq!(rig.app.screen(), Screen::Playing);
        let mut frames = 0;
        while rig.app.screen() == Screen::Playing && frames < 400 {
            rig.step(&[], None, false);
            frames += 1;
        }
        assert_eq!(rig.app.screen(), Screen::Paused);
        assert_eq!(rig.host.stalls, 1);
        // The pause screen names the reason.
        assert_eq!(rig.app.fe.audio_fault(), AudioFault::Lost);
        let limit = (ANCHOR_START_SECS * 90.0).ceil() as i32;
        assert!(frames >= limit - 2 && frames <= limit + 3, "stalled after {frames} frames");
        for _ in 0..180 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.host.stalls, 1, "paused runs do not stall again");

        rig.no_clock = false;
        rig.press(Act::Resume);
        let at = rig.app.run.as_ref().unwrap().last_frame;
        for _ in 0..90 * 3 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert!(rig.app.run.as_ref().unwrap().last_frame > at + 2 * RATE as i64, "song clock runs after resume");
        assert_eq!(rig.app.fe.audio_fault(), AudioFault::None, "cleared once the clock returns");

        // The host gives up (silent display clock): the pause screen offers
        // RETRY, which asks the host to reopen; its answer clears the marker.
        rig.app.pause(&mut rig.host);
        rig.app.set_audio_off(true);
        assert_eq!(rig.app.fe.audio_fault(), AudioFault::Off);
        rig.press(Act::RetryAudio);
        assert_eq!(rig.host.retries, 1);
        assert_eq!(rig.app.fe.audio_fault(), AudioFault::Retrying);
        rig.app.set_audio_off(true);
        assert_eq!(rig.app.fe.audio_fault(), AudioFault::Off, "a failed reopen is still off");
        rig.app.set_audio_off(false);
        assert_eq!(rig.app.fe.audio_fault(), AudioFault::None);
        assert_eq!(rig.app.screen(), Screen::Paused);
        rig.press(Act::Resume);
        for _ in 0..90 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing);

        rig.app.pause(&mut rig.host);
        rig.no_clock = true;
        rig.press(Act::Resume);
        for _ in 0..90 {
            rig.step(&[], None, false);
        }
        rig.no_clock = false;
        for _ in 0..90 * 2 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert_eq!(rig.host.stalls, 1, "a 1 s first anchor is slow, not stalled");
    }

    #[test]
    fn a_late_audio_output_draws_the_song_later() {
        use pulsefire_game::Act;
        for offset in [-200, 0, 40] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::VisualOffset, offset);
            rig.press(Act::Play);
            rig.press(Act::Start);
            for _ in 0..400 {
                rig.step(&[], None, false);
            }
            // The pose track is stamped with the drawn song frame.
            let run = rig.app.run.as_ref().unwrap();
            let drawn = run.play.replay.poses.last().expect("poses recorded").frame;
            let now = rig.song_now(run.gen).unwrap();
            let ahead_ms = (drawn - now) as f64 * 1e3 / f64::from(RATE);
            assert!((ahead_ms - f64::from(offset)).abs() < 35.0, "offset {offset}: drawn {ahead_ms:.0} ms ahead");
        }
    }

    #[test]
    fn a_clock_gap_preserves_dodges_collisions_and_replay_poses() {
        use crate::lifecycle::{Lifecycle, XrState};
        use pulsefire_core::judge::InputKind;
        use pulsefire_game::Act;
        let chart = pulsefire_core::chart::Chart::parse(
            "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 120.0\ntap 960 1 any d2\ntap 9600 2 any d2\n"
        ).unwrap();
        let drive = |gap: bool, dodge: bool| {
            let mut rig = Rig::new();
            rig.press(Act::Play);
            rig.press(Act::Start);
            let run = rig.app.run.as_mut().unwrap();
            let arena = Arena { obstacles: Level::Full, ..run.play.judge.arena };
            run.play = Play::with_arena(&chart, RATE, arena);
            let gen = run.gen;
            let obstacle = *run.play.judge.obstacles().current().unwrap();
            let beat = Anchor { epoch: 1, frame: obstacle.frame, ns: rig.t_ns + 200_000_000, rate: RATE, origin: 0 };
            // 10 ms display lead. Lose the last three polls of a narrow
            // escape, or the entire window when the player stays put.
            let missing = if dodge { 0..=2 } else { -8..=2 };
            let mut lc = Lifecycle::default();
            lc.resume();
            lc.session(XrState::Ready);
            lc.session(XrState::Focused);
            for k in -10..=15 {
                let display_ns = beat.ns + k * 10_000_000;
                // A missing orientation and a valid but untracked pose
                // must both be ignored, even when buffered for the clock.
                assert!(lc.view_input(true, k != 0, display_ns, rig.app.playing()));
                let clear = k == -3 || k == 0 || (dodge && k == 1);
                let pos = arena.head + if clear { obstacle.way_out() } else { Vec3::ZERO };
                let input = Input {
                    t: display_ns as f64 / 1e9,
                    now_ns: display_ns - 10_000_000,
                    display_ns,
                    clock: (!(gap && missing.contains(&k))).then_some((beat, gen)),
                    head: [pos.x, pos.y, pos.z],
                    head_rot: if k == -3 { [0.0; 4] } else { math::QUAT_ID },
                    head_lost: lc.head_lost(),
                    aim_tracked: [true; 2],
                    ..Default::default()
                };
                rig.app.frame(&input, &mut rig.host, &mut rig.scene);
            }
            let play = &rig.app.run.as_ref().unwrap().play;
            let (back, _) = play.replay.play_back(&chart).unwrap();
            for score in [&play.score, &back] {
                assert_eq!((score.obstacles_hit, score.obstacles_passed), if dodge { (0, 1) } else { (1, 0) });
            }
            let heads: Vec<_> = play.replay.inputs.iter().copied().filter(|i| i.kind == InputKind::Head).collect();
            assert!(!heads.is_empty());
            assert!(heads.iter().all(|i| i.frame != obstacle.frame));
            (heads, play.replay.poses.clone())
        };
        for dodge in [false, true] {
            assert_eq!(drive(true, dodge), drive(false, dodge));
        }
    }

    #[test]
    fn incomplete_shot_clicks_without_scoring_or_entering_the_replay() {
        use pulsefire_core::judge::InputKind;
        for gap in [false, true] {
            let mut rig = Rig::new();
            rig.start_tutorial();
            let (mut shots, aim) = (0..90 * 12).find_map(|_| {
                let (shots, aim) = rig.shots_for_due_notes();
                if !shots.is_empty() {
                    return Some((shots, aim));
                }
                rig.step(&[], aim, false);
                None
            }).expect("first tutorial shot");
            let hand = shots[0].hand;
            rig.tracked[hand] = false;
            shots[0].pose.valid = false;
            rig.host.cues.clear();
            rig.no_clock = gap;
            rig.step(&shots, aim, false);
            assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { hand: h, ms: 10, .. } if *h == hand)));
            rig.no_clock = false;
            for _ in 0..6 {
                rig.step(&[], aim, false);
            }
            assert_eq!(rig.host.cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Shot)).count(), 1);
            let play = &rig.app.run.as_ref().unwrap().play;
            assert_eq!(play.score.perfect, 0);
            assert!(!play.replay.inputs.iter().any(|i| i.kind == InputKind::Press));
            // The edge still identifies a controller in use.
            for _ in 0..120 {
                rig.step(&[], None, false);
            }
            assert_eq!(rig.app.fe.hand_lost(), Some(if hand == 0 { Hand::Left } else { Hand::Right }));
        }
    }

    #[test]
    fn a_clock_gap_delays_the_grade_but_never_repeats_the_click() {
        let mut rig = Rig::new();
        rig.start_tutorial();
        let clicks = |r: &Rig| r.host.cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Shot)).count();
        for _ in 0..90 * 12 {
            let (shots, aim) = rig.shots_for_due_notes();
            if shots.is_empty() {
                rig.step(&shots, aim, false);
                continue;
            }
            assert_eq!(shots.len(), 1);
            rig.host.cues.clear();
            rig.no_clock = true;
            rig.step(&shots, aim, false);
            assert_eq!(clicks(&rig), 1, "the poller's early click can only be matched on this frame");
            assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { hand, ms: 10, .. } if *hand == shots[0].hand)));
            assert!(rig.app.run.as_ref().unwrap().play.outcomes().is_empty());
            rig.no_clock = false;
            rig.step(&[], aim, false);
            assert_eq!(clicks(&rig), 1);
            assert_eq!(rig.app.run.as_ref().unwrap().play.score.perfect, 1);
            return;
        }
        panic!("no tutorial shot");
    }

    #[test]
    fn reduced_motion_keeps_the_tutorial_target_and_count_in_steady() {
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::ReduceMotion, 1);
        rig.press(pulsefire_game::Act::Tutorial);
        rig.step(&[], None, false);
        let gem = rig.scene.lists[MeshId::Gem as usize][0];
        for _ in 0..20 {
            rig.step(&[], None, false);
            assert_eq!(rig.scene.lists[MeshId::Gem as usize][0], gem);
        }
        rig.shoot_start_target();
        let ring = |r: &Rig| *r.scene.lists[MeshId::Ring as usize].iter()
            .find(|i| i.scale[0] == game::COUNT_IN_RING_M.1 && i.color[..3] == game::COUNT_IN_COLOUR).unwrap();
        rig.step(&[], None, false);
        let first = ring(&rig);
        for _ in 0..60 {
            rig.step(&[], None, false);
            assert_eq!(ring(&rig), first);
        }
    }

    #[test]
    fn a_clock_gap_coasts_the_visible_ring_then_holds_it() {
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::InputOffset, 80);
        rig.app.fe.profile.settings.set(Key::VisualOffset, -40);
        rig.start_tutorial();
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        let run = rig.app.run.as_ref().unwrap();
        let z = run.play.judge.arena.head.z - run.play.judge.arena.strike - game::GAZE_BEHIND_M;
        let radius = |r: &Rig| {
            r.scene.lists[crate::mesh::MeshId::Ring as usize].iter()
                .find(|i| i.pos[2] == z && i.scale[0] >= game::COUNT_IN_RING_M.1)
                .expect("visible count-in ring").scale[0]
        };
        assert_eq!(run.gap.last_drawn, Some(run.last_frame + 40 * i64::from(RATE) / 1000));
        assert!(run.gap.shots.capacity() >= 2 * MAX_GAP_POLLS);
        assert!(run.gap.polls.capacity() >= MAX_GAP_POLLS);
        let (mut before, start) = (radius(&rig), run.gap.last_drawn.unwrap());
        rig.no_clock = true;
        for k in 1..=4 {
            rig.step(&[], None, false);
            let drawn = rig.app.run.as_ref().unwrap().gap.drawn(rig.t_ns, RATE).unwrap();
            assert!((drawn - start - k * 533).abs() <= 1, "frame {k}: at the song's own speed");
            assert!(radius(&rig) < before, "frame {k} moves");
            before = radius(&rig);
        }
        // Past the limit the picture holds, and nothing was judged.
        rig.step(&[], None, false);
        before = radius(&rig);
        for _ in 0..3 {
            rig.step(&[], None, false);
            assert_eq!(radius(&rig), before);
        }
        assert_eq!(rig.app.run.as_ref().unwrap().gap.last_drawn, Some(start));
        rig.no_clock = false;
        rig.step(&[], None, false);
        assert!(radius(&rig) < before);
        rig.app.pause(&mut rig.host);
        rig.no_clock = true;
        rig.press(pulsefire_game::Act::Resume);
        let gap = &rig.app.run.as_ref().unwrap().gap;
        assert!(gap.last_drawn.is_none(), "never reuse a pre-rewind frame");
        assert!(gap.shots.capacity() >= 2 * MAX_GAP_POLLS);
        assert!(gap.polls.capacity() >= MAX_GAP_POLLS);
    }

    #[test]
    fn release_press_release_survives_a_gap_after_rewind() {
        use pulsefire_game::Act;
        let drive = |gap: bool, offset: i32| {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::InputOffset, offset);
            rig.press(Act::Play);
            rig.press(Act::Start);
            let chart = moving_hold_chart();
            rig.app.run.as_mut().unwrap().play = Play::new(&chart, RATE, [0.0, 1.6, 0.0]);
            for _ in 0..360 {
                rig.step(&[], None, false);
            }
            rig.app.pause(&mut rig.host);
            rig.press(Act::Resume);
            let run = rig.app.run.as_ref().unwrap();
            let gen = run.gen;
            let judge = &run.play.judge;
            let head = judge.holds()[0].start;
            let c = judge.position(&judge.targets()[0], head);
            let aim = [c.x - 0.2, c.y - 1.3, c.z + 0.3];
            // Land the second press on the hold head after the count-in.
            for _ in 0..900 {
                if rig.song_now(gen).is_some_and(|f| f - i64::from(offset) * 48 + 9 * 533 >= head) {
                    break;
                }
                rig.step(&[], None, false);
            }
            let run = rig.app.run.as_ref().unwrap();
            let start = run.play.replay.inputs.len();
            let expected = rig.song_now(gen).unwrap() - i64::from(offset) * 48;
            for n in 0..26 {
                // 18 missing polls at 90 Hz, with the first press before the gap.
                rig.no_clock = gap && (1..=18).contains(&n);
                let mut shots = Vec::new();
                let mut releases = [None; 2];
                if n == 0 || n == 9 {
                    rig.held[1] = true;
                    shots.push(rig.shot_at(0, 0, if n == 0 { [1.0, 0.0, 0.0] } else { aim }));
                } else if n == 3 || n == 16 {
                    rig.held[1] = false;
                    releases[1] = Some(rig.t_ns + 533 * NS_PER_FRAME);
                }
                rig.step_edges(&shots, None, false, releases);
            }
            let play = &rig.app.run.as_ref().unwrap().play;
            use pulsefire_core::judge::InputKind::{Press, Release};
            let edges: Vec<_> = play.replay.inputs[start..].iter().filter(|e| matches!(e.kind, Press | Release)).collect();
            assert_eq!(edges.iter().map(|e| e.kind).collect::<Vec<_>>(), [Press, Release, Press, Release]);
            for (edge, n) in edges.iter().zip([0, 3, 9, 16]) {
                assert_eq!(edge.frame, expected + n * 533);
            }
            let sc = &play.score;
            assert_eq!((sc.perfect, sc.holds_broken), (1, 1));
            let (back, _) = play.replay.play_back(&chart).unwrap();
            assert_eq!((back.score, back.holds_broken, back.stray), (sc.score, sc.holds_broken, sc.stray));
            (play.replay.inputs.clone(), sc.score, sc.stray, sc.miss, sc.holds_broken, sc.ticks_dropped)
        };
        for offset in [-35, 40] {
            assert_eq!(drive(true, offset), drive(false, offset));
        }
    }

    #[test]
    fn anchor_gaps_keep_trigger_edges_and_a_long_gap_pauses() {
        use pulsefire_game::Act;
        let (_, base, _) = play_with_gaps(false);
        let (mut rig, sc, gap_shots) = play_with_gaps(true);
        assert!(gap_shots >= 4, "the bot fired inside gaps: {gap_shots}");
        assert!(sc.perfect + sc.great >= 15, "{} perfect, {} great", sc.perfect, sc.great);
        let stats = |s: &pulsefire_core::score::ScoreState| (s.miss, s.stray, s.perfect + s.great + s.good, s.ticks_dropped);
        assert_eq!(stats(&sc), stats(&base), "edges held over gaps are judged as if there was none");

        // A sustained loss pauses the run once it passes GAP_PAUSE_SECS.
        rig.no_clock = true;
        let mut frames = 0;
        while rig.app.screen() == Screen::Playing && frames < 90 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        assert_eq!(rig.app.screen(), Screen::Paused);
        let limit = (GAP_PAUSE_SECS * 90.0).ceil() as i32;
        assert!(frames >= limit && frames <= limit + 3, "paused after {frames} frames");
        let r = rig.app.run.as_ref().unwrap();
        assert!(r.gap.polls.is_empty() && r.gap.shots.is_empty() && r.gap.since.is_none(), "pause drops held edges");

        // Resume with the anchor back: play carries on cleanly.
        rig.no_clock = false;
        rig.press(Act::Resume);
        for _ in 0..90 * 8 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Playing);
        let after = &rig.app.run.as_ref().unwrap().play.score;
        assert!(after.perfect > sc.perfect, "play resumed");
    }

    #[test]
    fn assisted_section_passes_set_no_practice_best() {
        use pulsefire_game::{practice, Act};
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::Assist, 1);
        rig.press(Act::Play);
        let song = rig.app.fe.selected_song();
        let prep = rig.app.bank.get(song).unwrap();
        let (idx, sec) = rig.app.fe.sections(song)
            .iter()
            .enumerate()
            .filter(|(_, s)| practice::section_chart(prep.chart(Difficulty::Normal), s).notes.len() >= 8)
            .min_by_key(|(_, s)| s.bars)
            .map(|(i, s)| (i, s.clone()))
            .expect("a section with notes");
        for _ in 0..=idx {
            rig.press(Act::Section);
        }
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        rig.press(Act::Start);
        let (loop_start, loop_end) = {
            let r = rig.app.run.as_ref().expect("song ready: starts at once");
            assert!(r.play.judge.arena.assist, "AIM ASSIST reaches the loop");
            let l = r.section.as_ref().expect("section loop");
            (l.loop_start, l.loop_end)
        };
        for _ in 0..(loop_end - loop_start) / 533 + 30 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        let r = rig.app.run.as_ref().unwrap();
        let l = r.section.as_ref().unwrap();
        assert!(l.passes >= 1 && l.last.is_some(), "a pass ended and was scored");
        assert!(!l.last_best);
        let id = rig.app.fe.songs[song].id;
        assert_eq!(rig.app.fe.profile.practice_best(id, Difficulty::Normal, sec.start_bar, sec.bars), None, "assisted passes keep no best");
    }

    #[test]
    fn section_practice_loops_one_section_with_fresh_passes_and_keeps_only_a_practice_best() {
        use pulsefire_game::{practice, Act};
        let mut rig = Rig::new();
        rig.press(Act::Play);
        let song = rig.app.fe.selected_song();
        let secs = rig.app.fe.sections(song);
        // The shortest section with something to shoot keeps the test quick.
        let prep = rig.app.bank.get(song).unwrap();
        let (idx, sec) = secs
            .iter()
            .enumerate()
            .filter(|(_, s)| practice::section_chart(prep.chart(Difficulty::Normal), s).notes.len() >= 8)
            .min_by_key(|(_, s)| s.bars)
            .map(|(i, s)| (i, s.clone()))
            .expect("a section with notes");
        for _ in 0..=idx {
            rig.press(Act::Section);
        }
        // Song select previews the chosen section.
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        let (from, to) = (prep.tempo.tick_to_frame(sec.start_tick(), RATE), prep.tempo.tick_to_frame(sec.end_tick(), RATE));
        let at = rig.host.deck.mixer.frame();
        assert!(at >= from && at < to, "preview plays the section: {at} not in {from}..{to}");
        rig.press(Act::Start);
        let before = rig.app.fe.profile.clone();
        let (loop_start, loop_end, sec_start, sec_end) = {
            let r = rig.app.run.as_ref().expect("song ready: starts at once");
            let l = r.section.as_ref().expect("section loop");
            let sec_start = prep.tempo.tick_to_frame(sec.start_tick(), RATE);
            let sec_end = prep.tempo.tick_to_frame(sec.end_tick(), RATE);
            assert!(r.play.score.no_fail, "section practice is No-Fail");
            let t = r.play.judge.targets();
            assert!(!t.is_empty() && t.iter().all(|t| t.frame >= sec_start && t.frame < sec_end), "only the section's notes");
            assert!(l.loop_start <= sec_start - r.play.judge.approach_frames(), "count-in long enough for the first targets to fly in");
            assert!(l.loop_end > sec_end && r.last_frame == l.loop_start);
            (l.loop_start, l.loop_end, sec_start, sec_end)
        };
        // The music fades over the tail beat after the section, then the deck seeks back.
        rig.step(&[], None, false);
        assert_eq!(rig.host.deck.fade(), Some((sec_end, loop_end)), "tail beat fades");
        let saves = rig.host.saves;
        eprintln!("section {} bars {}: loop {loop_start}..{loop_end}, section {sec_start}..{sec_end}", sec.label, sec.bars);
        // Three passes with the two-handed bot: the music wraps on the deck,
        // each pass is a fresh, perfect run of the section.
        let per_pass = (loop_end - loop_start) / 533 + 1;
        let mut passes_seen = 0;
        for f in 0..per_pass * 3 + 30 {
            let (mut shots, aim) = rig.bot();
            let next = rig.host.deck.mixer.frame() + 533;
            if next > loop_end {
                // The next poll sees the new count-in. The press happened
                // one sample before the wrap and belongs to the retired pass.
                shots.push(rig.shot_at(next, loop_end - 1, [0.0, 0.0, -1.0]));
            }
            rig.step(&shots, aim, false);
            assert_eq!(rig.app.screen(), Screen::Playing, "never ends (frame {f})");
            let r = rig.app.run.as_ref().unwrap();
            let l = r.section.as_ref().unwrap();
            assert!(r.last_frame >= loop_start - 533 && r.last_frame <= loop_end + 533, "song clock stays in the loop: {}", r.last_frame);
            if l.passes != passes_seen {
                passes_seen = l.passes;
                assert_eq!(l.last, Some((10_000, true)), "pass {passes_seen}: perfect bot, {:?}", r.play.score);
                assert_eq!(l.last_best, passes_seen == 1, "only the first perfect pass is a new practice best");
                assert!(r.last_frame < sec_start, "a new pass starts in the count-in");
                assert_eq!(r.play.score.perfect, 0, "fresh pass");
            }
            assert_eq!(r.play.score.stray, 0, "no strays across wraps (frame {f})");
        }
        assert_eq!(passes_seen, 3, "three wraps");
        let id = rig.app.fe.songs[song].id;
        assert_eq!(rig.app.fe.profile.practice_best(id, Difficulty::Normal, sec.start_bar, sec.bars), Some((10_000, true)));
        assert_eq!(rig.host.saves, saves + 1, "one profile save, for the new practice best");
        // Pause mid-pass; Resume starts the pass over from its count-in (no wrap counted).
        for _ in 0..per_pass / 2 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::Paused);
        rig.press(Act::Resume);
        rig.step(&[], None, false);
        {
            let r = rig.app.run.as_ref().unwrap();
            assert!(r.last_frame < loop_start + 3 * 533, "resume restarts the pass: {}", r.last_frame);
            assert_eq!(r.section.as_ref().unwrap().passes, 3);
            assert_eq!(r.play.score.perfect + r.play.score.miss, 0, "fresh pass after resume");
        }
        // Quit: nothing recorded.
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.run.is_none());
        assert!(!matches!(rig.app.fe.profile.record(id, Difficulty::Normal), Some(rec) if rec.plays > 0), "no record from section practice");
        assert_eq!(rig.app.fe.profile.total_stars(), before.total_stars());
        assert!(rig.host.replays.is_empty(), "no replay saved from section practice");
    }

    #[test]
    fn a_section_wrap_settles_the_last_miss_and_buffered_release_before_saving() {
        use pulsefire_game::Act;
        for (notes, hold, expected) in [
            ("tap 1439 1 R d2\ntap 1800 2 R d2", false, (5_000, false)),
            ("hold 1439 1 R d2 dur=480", true, (3_333, false)),
        ] {
            let mut rig = Rig::new();
            rig.app.fe.profile.settings.set(Key::InputOffset, 250);
            rig.app.fe.profile.settings.set(Key::VisualOffset, -250);
            rig.press(Act::Play);
            rig.press(Act::Section);
            rig.press(Act::Start);
            // A fast bar and a beat of tail. The first shot is perfect.
            // The second tap is missed, or the hold released just before
            // its first tick. Both decisions fall in the clock gap.
            let run = rig.app.run.as_mut().unwrap();
            let section = run.section.as_mut().unwrap();
            section.chart = pulsefire_core::chart::Chart::parse(&format!(
                "pulsefire-chart 1\nsong t\nseed 0x1\ndifficulty normal\nppq 480\ntempo 0 174.0\n{notes}"
            )).unwrap();
            let end = section.chart.tempo.tick_to_frame(2400, RATE);
            section.loop_end = end;
            run.play = Play::with_arena(&section.chart, RATE, run.play.judge.arena);
            let (gen, song, diff) = (run.gen, run.song, run.diff);
            let (bar, bars) = (section.start_bar, section.bars);
            let old = Anchor { epoch: 1, frame: end, ns: rig.t_ns + 1_000_000_000, rate: RATE, origin: 0 };
            let new = Anchor { origin: end - section.loop_start, ..old };
            let target = run.play.judge.targets()[0];
            let pos = run.play.judge.position(&target, target.frame);
            let pose = HandPose { pos: [0.0, 1.6, 0.0], rot: math::quat_look([pos.x, pos.y - 1.6, pos.z]), valid: true };
            let shot = Shot { hand: 1, pose, mono_ns: old.ns_for_song_frame(target.frame + 250 * 48) };
            for ms in (-500..=10).step_by(10) {
                let ns = old.ns + ms * 1_000_000;
                let fired = (ns - 10_000_000..ns).contains(&shot.mono_ns);
                let input = Input {
                    t: ns as f64 / 1e9, now_ns: ns, display_ns: ns,
                    clock: (!(-280..10).contains(&ms)).then_some((if ms < 0 { old } else { new }, gen)),
                    head: [0.0, 1.6, 0.0], head_rot: math::QUAT_ID,
                    hands: [pose; 2], aim_tracked: [true; 2],
                    held: [false, fired || (hold && ns > shot.mono_ns && ms < -280)],
                    releases: [None, (hold && ms == -280).then_some(ns)],
                    shots: if fired { std::slice::from_ref(&shot) } else { &[] },
                    ..Default::default()
                };
                rig.app.frame(&input, &mut rig.host, &mut rig.scene);
            }
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.section.as_ref().unwrap().last, Some(expected), "{notes}");
            assert_eq!(rig.app.attempts.hands[1], [0, 0, 1, 0, 0]);
            assert_eq!(rig.app.attempts.faults[if hold { 3 } else { 0 }], 1);
            let id = rig.app.fe.songs[song].id;
            assert_eq!(rig.app.fe.profile.practice_best(id, diff, bar, bars), Some(expected));
            assert_eq!((r.play.score.score, r.play.score.stray, r.play.score.miss), (0, 0, 0));
        }
    }

    /// A shot heard just before a section loop wraps is judged in the pass
    /// that ended (review claude-w2 15:30 #3), not as a stray in the new
    /// pass's count-in; a pre-wrap edge that arrives a frame late is dropped.
    #[test]
    fn a_shot_just_before_a_section_wrap_belongs_to_the_ending_pass() {
        use pulsefire_game::{practice, Act};
        let mut rig = Rig::new();
        rig.press(Act::Play);
        let song = rig.app.fe.selected_song();
        let prep = rig.app.bank.get(song).unwrap();
        let idx = rig.app.fe.sections(song)
            .iter()
            .enumerate()
            .filter(|(_, s)| !practice::section_chart(prep.chart(Difficulty::Normal), s).notes.is_empty())
            .min_by_key(|(_, s)| s.bars)
            .map(|(i, _)| i)
            .expect("a section with notes");
        for _ in 0..=idx {
            rig.press(Act::Section);
        }
        rig.press(Act::Start);
        let loop_end = rig.app.run.as_ref().unwrap().section.as_ref().expect("section loop").loop_end;
        // Run (no shots) up to the frame whose render crosses the wrap.
        while rig.host.deck.mixer.frame() + 533 < loop_end {
            rig.step(&[], None, false);
            assert_eq!(rig.app.run.as_ref().unwrap().section.as_ref().unwrap().passes, 0);
        }
        let up = [0.0, 1.0, 0.0];
        let pose = HandPose { pos: rig.hand_pos, rot: math::quat_look(up), valid: true };
        // The wrap reaches the speaker this many frames before the frame's anchor.
        let after = 533 - (loop_end - rig.host.deck.mixer.frame());
        let wrap_ns = rig.t_ns + 533 * NS_PER_FRAME - after * NS_PER_FRAME;
        let early = Shot { hand: 1, pose, mono_ns: wrap_ns - 100 * NS_PER_FRAME };
        rig.host.cues.clear();
        rig.step(&[early], Some(up), false);
        {
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.section.as_ref().unwrap().passes, 1, "this frame wrapped");
            assert_eq!(r.play.score.stray, 0, "the pre-wrap shot is not a stray in the new pass");
        }
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)), "the ending pass judged it (stray clink)");
        // A pre-wrap edge delivered a frame late: dropped, not judged in the count-in.
        rig.host.cues.clear();
        rig.step(&[early], Some(up), false);
        let r = rig.app.run.as_ref().unwrap();
        assert_eq!(r.play.score.stray, 0, "late pre-wrap edge dropped");
        assert!(!rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)));
        // A post-wrap shot in the count-in is still a stray of the new pass.
        let now = Shot { hand: 1, pose, mono_ns: rig.t_ns };
        rig.step(&[now], Some(up), false);
        assert_eq!(rig.app.run.as_ref().unwrap().play.score.stray, 1, "count-in shots still count");
    }

    #[test]
    fn practice_tempo_builds_on_demand_plays_on_the_audio_clock_and_saves_nothing() {
        let mut rig = Rig::new();
        rig.press(pulsefire_game::Act::Play);
        rig.press(pulsefire_game::Act::Tempo);
        rig.press(pulsefire_game::Act::Tempo);
        rig.press(pulsefire_game::Act::Start);
        assert_eq!(rig.app.screen(), Screen::Playing);
        // Not built yet: a pending start (loading ring) until the worker has it.
        assert!(rig.app.run.is_none() && rig.app.pending.is_some());
        let t0 = std::time::Instant::now();
        while rig.app.run.is_none() {
            assert!(t0.elapsed().as_secs() < 60, "practice build never arrived");
            std::thread::sleep(std::time::Duration::from_millis(5));
            rig.step(&[], None, false);
        }
        let (song, diff, full_bpm) = {
            let r = rig.app.run.as_ref().unwrap();
            assert_eq!(r.prep.speed_pct, 75);
            (r.song, r.diff, rig.app.bank.get(r.song).unwrap().bpm)
        };
        assert!((rig.app.run.as_ref().unwrap().prep.bpm - 0.75 * full_bpm).abs() < 1e-9);
        let before = rig.app.fe.profile.clone();
        let mut frames = 0;
        while rig.app.run.is_some() && frames < 90 * 300 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        assert_eq!(rig.app.screen(), Screen::Results, "song ended after {frames} frames");
        let r = rig.app.fe.result().unwrap().0.clone();
        assert_eq!(r.speed_pct, 75);
        assert!(r.counts[0] > 20 && r.counts[3] == 0, "perfect play at 0.75x on the audio clock: {:?}", r.counts);
        let id = rig.app.fe.songs[song].id;
        assert!(!matches!(rig.app.fe.profile.record(id, diff), Some(rec) if rec.plays > 0), "no record from practice");
        assert_eq!(rig.app.fe.profile.total_stars(), before.total_stars());
        assert!(rig.host.replays.is_empty(), "no replay saved from practice");
        rig.app.suspend(&mut rig.host);
        rig.step(&[], None, false);
        assert!(!rig.host.deck.playing());
        rig.app.foreground(&mut rig.host);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Results);
        assert!(rig.host.deck.playing(), "results outro resumes with focus");
    }

    #[test]
    fn daily_slot_handover_uses_the_return_date() {
        use pulsefire_game::Act;
        let mut rig = Rig::cold();
        rig.app.fe.set_players(0, std::array::from_fn(|_| Profile::default()));
        rig.host.day = 20801;
        rig.press(Act::Players);
        rig.app.suspend(&mut rig.host);
        rig.host.day = 20802;
        rig.app.foreground(&mut rig.host);
        rig.press(Act::Player(1));
        rig.step(&[], None, false);
        rig.app.suspend(&mut rig.host);
        let (slot, saved) = rig.host.saved.unwrap();
        assert_eq!(slot, 1);
        assert_eq!(saved.daily.unwrap().day, 20802);
        assert!(saved.drawn.is_empty(), "the new player never visited yesterday");
    }

    #[test]
    fn title_only_visits_save_each_daily_offer_once() {
        use pulsefire_core::calibration::AudioRoute;
        let route = Some(AudioRoute::BuiltIn);
        let mut profile = Profile::default();
        profile.route = route;
        for (day, writes) in [(20801, 1), (20801, 0), (0, 0), (20802, 1), (20801, 0)] {
            let mut rig = Rig::with_profile(profile.clone());
            rig.host.day = day;
            rig.app.set_audio_route(route, &mut rig.host);
            for _ in 0..3 {
                rig.step(&[], None, false);
            }
            assert_eq!(rig.app.screen(), Screen::Title);
            assert_eq!(rig.host.saves, 0);
            rig.app.suspend(&mut rig.host);
            rig.app.suspend(&mut rig.host);
            assert_eq!(rig.host.saves, writes, "day {day}");
            if let Some((slot, saved)) = rig.host.saved {
                assert_eq!(slot, 0);
                let next = Profile::parse(&saved.to_text()).unwrap();
                let offer = next.daily.as_ref().unwrap();
                assert_eq!(offer.day, day);
                if let Some(old) = profile.daily {
                    assert_ne!(offer.song, old.song);
                    assert!(next.drawn.contains(&old.song));
                }
                profile = next;
            }
        }
    }

    #[test]
    fn daily_uses_the_next_allowed_profile_write() {
        use pulsefire_core::calibration::AudioRoute;
        let mut rig = Rig::cold();
        rig.host.day = 20801;
        rig.host.read_only = true;
        rig.step(&[], None, false);
        rig.app.suspend(&mut rig.host);
        assert_eq!(rig.host.saves, 0);
        assert!(rig.app.fe.daily_unsaved());

        rig.host.read_only = false;
        rig.app.foreground(&mut rig.host);
        rig.app.set_audio_route(Some(AudioRoute::BuiltIn), &mut rig.host);
        assert_eq!(rig.host.saved.as_ref().unwrap().1.daily.as_ref().unwrap().day, 20801);
        rig.app.suspend(&mut rig.host);
        assert_eq!(rig.host.saves, 1);
    }

    #[test]
    fn the_title_plays_a_songs_break_and_hands_the_deck_over() {
        let mut rig = Rig::new();
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Title);
        for _ in 0..4 {
            rig.step(&[], None, false);
        }
        assert!(rig.host.deck.playing() && rig.app.title_music);
        let calm = rig.app.bank.get(rig.app.fe.selected_song()).unwrap().calm;
        let presented = rig.host.deck.mixer.stream_frame();
        let at = presented - rig.host.transport.origin_at(presented - 1).unwrap().origin;
        assert!((calm.0..calm.1).contains(&at), "{at} outside {calm:?}");
        // Away: silent. Back: it plays again.
        rig.app.suspend(&mut rig.host);
        rig.step(&[], None, false);
        assert!(!rig.host.deck.playing() && !rig.app.title_music);
        rig.app.foreground(&mut rig.host);
        rig.step(&[], None, false);
        rig.step(&[], None, false);
        assert!(rig.host.deck.playing() && rig.app.title_music);
        // Song select brings its own music; a song owns the deck.
        rig.app.command(Command::Preview(Some(2)), &mut rig.host, [0.0, 1.6, 0.0]);
        assert!(!rig.app.title_music && rig.app.preview.is_some());
        rig.app.command(Command::Preview(None), &mut rig.host, [0.0, 1.6, 0.0]);
        assert!(rig.app.preview.is_none());
    }

    #[test]
    fn switching_player_saves_the_old_one_and_starts_on_the_new() {
        use pulsefire_game::menu::players::PLAYERS;
        let mut rig = Rig::new();
        let mut slots = [(); PLAYERS].map(|_| Profile::default());
        slots[2].settings.set(Key::MusicVolume, 30);
        rig.app.fe.set_players(0, slots);
        rig.app.fe.profile.settings.set(Key::MusicVolume, 70);
        rig.app.command(Command::SwitchPlayer(2), &mut rig.host, [0.0, 1.6, 0.0]);
        let (slot, saved) = rig.host.saved.clone().expect("saved");
        assert_eq!((slot, saved.settings.get(Key::MusicVolume)), (0, 70));
        assert_eq!((rig.host.player, rig.host.volume), (Some(2), 0.3), "remembered, and their volume applied");
        rig.app.command(Command::SaveProfile, &mut rig.host, [0.0, 1.6, 0.0]);
        let (slot, saved) = rig.host.saved.clone().expect("saved");
        assert_eq!((slot, saved.settings.get(Key::MusicVolume)), (2, 30));
        // A slot that must not be saved over is left alone.
        rig.host.read_only = true;
        rig.app.command(Command::SwitchPlayer(0), &mut rig.host, [0.0, 1.6, 0.0]);
        assert_eq!(rig.host.saved.as_ref().unwrap().0, 2);
        assert_eq!(rig.app.fe.profile.settings.get(Key::MusicVolume), 70);
    }

    #[test]
    fn clearing_the_player_in_the_headset_starts_them_over() {
        use pulsefire_game::menu::players::PLAYERS;
        let mut rig = Rig::new();
        let mut slots = [(); PLAYERS].map(|_| Profile::default());
        slots[2].settings.set(Key::MusicVolume, 30);
        rig.app.fe.set_players(0, slots);
        rig.app.fe.profile.settings.set(Key::MusicVolume, 70);
        rig.app.command(Command::ClearPlayer(2), &mut rig.host, [0.0, 1.6, 0.0]);
        assert_eq!(rig.app.fe.profile.settings.get(Key::MusicVolume), 70, "somebody else's slot");
        rig.app.command(Command::ClearPlayer(0), &mut rig.host, [0.0, 1.6, 0.0]);
        assert_eq!(rig.host.cleared, [2, 0]);
        assert_eq!((rig.app.fe.player(), &rig.app.fe.profile.settings), (0, &Profile::default().settings));
        assert_eq!(rig.app.screen(), Screen::Title);
        rig.host.read_only = true;
        rig.app.command(Command::ClearPlayer(0), &mut rig.host, [0.0, 1.6, 0.0]);
        assert_eq!(rig.host.cleared, [2, 0], "a slot that must not be saved over");
    }

    #[test]
    fn a_run_that_can_take_the_crown_races_its_holder() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.app.fe.set_players(0, [(); 4].map(|_| Profile::default()));
        rig.press(Act::Play);
        rig.press(Act::Start);
        let mut frames = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        let best = rig.app.fe.result().unwrap().0.score;
        rig.held = [false; 2];
        // The second player, who has played but not this chart.
        rig.app.command(Command::SwitchPlayer(1), &mut rig.host, [0.0, 1.6, 0.0]);
        rig.app.fe.profile.tutorial_done = true;
        let (song, difficulty) = (rig.app.fe.selected_song(), Difficulty::Normal);
        let rival = rig.app.fe.rival(rig.app.fe.songs[song].id, difficulty).expect("a crown to take");
        assert_eq!((rival.player, rival.score), (0, best));
        for (no_fail, broken, races) in [(false, false, true), (true, false, false), (false, true, false)] {
            if broken {
                rig.host.replays.iter_mut().for_each(|r| r.1.truncate(9));
            }
            let start = Command::StartSong { song, difficulty, no_fail, speed_pct: 100, section: None };
            rig.app.command(start, &mut rig.host, [0.0, 1.6, 0.0]);
            let pace = rig.app.pace_load.as_ref().and_then(|rx| rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap());
            assert_eq!(pace.map(|(p, n)| (p.total(), n)), races.then_some((best, Some(0))), "no_fail {no_fail}, broken {broken}");
        }
    }

    #[test]
    fn kept_profile_preserves_best_recording_but_allows_instant_replay() {
        let mut rig = Rig::new();
        rig.host.read_only = true;
        let saves = rig.host.saves;
        rig.press(pulsefire_game::Act::Play);
        rig.press(pulsefire_game::Act::Start);
        for _ in 0..90 * 240 {
            if rig.app.run.is_none() {
                break;
            }
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        assert_eq!(rig.app.screen(), Screen::Results);
        assert!(rig.app.fe.result().unwrap().1.new_best);
        assert!(rig.app.last_run.is_some());
        assert_eq!(rig.host.saves, saves);
        assert!(rig.host.replays.is_empty());
    }

    /// The frame a song ends only hands the host a writer over the run's
    /// shared tracks (no encode, no track copy on the XR thread). A save
    /// worker that runs late, after RETRY started a new run, still writes
    /// the finished run exactly.
    #[test]
    fn best_run_replay_is_encoded_by_the_save_worker_from_shared_tracks() {
        let mut rig = Rig::new();
        rig.host.deferred = Some(Vec::new());
        rig.press(pulsefire_game::Act::Play);
        rig.press(pulsefire_game::Act::Start);
        let (song, diff) = { let r = rig.app.run.as_ref().unwrap(); (r.song, r.diff) };
        let mut frames = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        assert_eq!(rig.app.screen(), Screen::Results, "song ended after {frames} frames");
        let played = rig.app.fe.result().unwrap().0.clone();
        assert!(rig.host.replays.is_empty(), "nothing encoded in the frame the song ended");
        let mut writers = rig.host.deferred.take().unwrap();
        assert_eq!(writers.len(), 1, "one best-run writer");
        let (name, encode) = writers.pop().unwrap();
        assert_eq!(name, pulsefire_game::profile::replay_file(rig.app.fe.songs[song].id, diff));
        {
            // The writer shares the last run's tracks (moved in, not copied).
            let lr = &rig.app.last_run.as_ref().unwrap().replay;
            assert_eq!(Arc::strong_count(&lr.inputs), 2);
            assert_eq!(Arc::strong_count(&lr.poses), 2);
            assert!(lr.inputs.len() > 20 && lr.poses.len() > 100);
        }
        let (inputs, poses, header) = {
            let lr = &rig.app.last_run.as_ref().unwrap().replay;
            (lr.inputs.to_vec(), lr.poses.to_vec(), lr.header)
        };

        // The count, the grade, the stars and the unlock, each sounded once.
        let mut waited = 0;
        while !rig.app.fe.results_settled() && waited < 90 * 6 {
            rig.step(&[], None, false);
            waited += 1;
        }
        let heard = |reward| rig.host.cues.iter().filter(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Reward(reward)
            && s.variant == SfxCmd::milestone_key(rig.app.fe.songs[song].id))).count();
        use pulsefire_audio::synth::Reward;
        assert_eq!([Reward::Grade, Reward::Star(0), Reward::Star(2), Reward::Unlock].map(heard), [1; 4]);

        // RETRY and play on before the worker runs.
        rig.press(pulsefire_game::Act::Retry);
        assert_eq!(rig.app.screen(), Screen::Playing);
        for _ in 0..90 * 10 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
        }
        let bytes = std::thread::spawn(encode).join().unwrap();
        assert!(bytes == Replay::encode(&header, &inputs, &poses), "the late writer encodes the finished run, untouched by RETRY");
        let chart = rig.app.bank.get(song).expect("song ready").chart(diff).clone();
        let (score, _) = Replay::from_bytes(&bytes).unwrap().play_back(&chart).expect("replay matches its chart");
        assert_eq!(score.score, played.score, "late-encoded replay plays back to the result");
    }

    #[test]
    fn a_mirror_clear_earns_its_medal_and_its_saved_replay_watches_to_the_same_score() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Mods);
        assert_eq!(rig.app.fe.chosen_modifier(), Modifier::Mirror);
        rig.press(Act::Start);
        let (song, diff) = { let r = rig.app.run.as_ref().unwrap(); (r.song, r.diff) };
        {
            let r = rig.app.run.as_ref().unwrap();
            let want = Play::new(&r.prep.chart(diff).mirrored(), RATE, [0.0, 1.6, 0.0]);
            assert!(r.play.judge.targets().iter().map(|t| (t.frame, t.kind)).eq(want.judge.targets().iter().map(|t| (t.frame, t.kind))));
        }
        let mut frames = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        let (played, progress) = rig.app.fe.result().unwrap().clone();
        assert!(played.cleared() && played.modifier == Modifier::Mirror);
        assert_eq!(progress.medal, Some(Modifier::Mirror));
        let id = rig.app.fe.songs[song].id;
        assert_eq!(rig.app.fe.profile.medals(id, diff), Modifier::Mirror.medal_bit());

        // Song select's REPLAY of that best: the file is for the mirrored chart.
        rig.press(Act::ToSongSelect);
        rig.press(Act::WatchBest);
        let mut watched = None;
        frames = 0;
        while rig.app.screen() == Screen::Replay && frames < 90 * 240 {
            rig.held = [false; 2];
            rig.step(&[], None, false);
            if rig.app.run.is_none() {
                // The file is read on a worker thread.
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            frames += 1;
            watched = rig.app.run.as_ref().map(|r| r.play.score.score).or(watched);
        }
        assert_eq!(watched, Some(played.score));
    }

    #[test]
    fn one_hand_plays_the_dominant_hand_alone_and_watches_after_it_changes() {
        use pulsefire_core::chart::NoteKind;
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::DominantHand, 0);
        rig.press(Act::Play);
        while rig.app.fe.chosen_modifier() != Modifier::OneHand {
            rig.press(Act::Mods);
        }
        rig.press(Act::Start);
        let kinds = |rig: &Rig| rig.app.run.as_ref().unwrap().play.judge.targets().iter().map(|t| t.kind).collect::<Vec<_>>();
        assert!(kinds(&rig).iter().all(|&k| matches!(k, NoteKind::Left | NoteKind::Mine)));
        rig.host.cues.clear();
        let mut frames = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { hand: 0, .. })));
        assert!(!rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { hand: 1, .. } | Cue::Hold { hand: 1, .. } | Cue::Accent { hand: 1, .. })));
        let (played, progress) = rig.app.fe.result().unwrap().clone();
        assert!(played.cleared() && played.full_combo, "{played:?}");
        assert_eq!(progress.medal, Some(Modifier::OneHand));
        // The saved run is the left hand's, also once the setting is RIGHT.
        rig.press(Act::ToSongSelect);
        rig.app.fe.profile.settings.set(Key::DominantHand, 1);
        rig.press(Act::WatchBest);
        rig.host.cues.clear();
        let mut watched = None;
        frames = 0;
        while rig.app.screen() == Screen::Replay && frames < 90 * 240 {
            rig.held = [false; 2];
            rig.step(&[], None, false);
            if rig.app.run.is_none() {
                // The file is read on a worker thread.
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            frames += 1;
            watched = rig.app.run.as_ref().map(|r| r.play.score.score).or(watched);
        }
        assert_eq!(watched, Some(played.score));
        assert!(!rig.host.cues.iter().any(|c| matches!(c, Cue::Haptic { .. } | Cue::Hold { .. } | Cue::Accent { .. })));
    }

    #[test]
    fn one_life_fails_on_the_first_miss_and_a_retry_keeps_it() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        for _ in 0..3 {
            rig.press(Act::Mods);
        }
        rig.press(Act::Start);
        for _ in 0..2 {
            let mut n = 0;
            while rig.app.run.is_some() {
                assert_eq!(rig.app.run.as_ref().unwrap().play.modifier(), Modifier::OneLife);
                rig.step(&[], None, false);
                n += 1;
                assert!(n < 90 * 60, "the first miss ends it");
            }
            let (r, p) = rig.app.fe.result().unwrap().clone();
            assert!(!r.cleared() && r.counts[3] >= 1 && p.medal.is_none(), "{r:?}");
            rig.press(Act::Retry);
        }
        // Pause menu RESTART keeps it too.
        rig.step(&[], None, false);
        rig.app.pause(&mut rig.host);
        rig.press(Act::Restart);
        assert_eq!(rig.app.run.as_ref().unwrap().play.modifier(), Modifier::OneLife);
    }

    #[test]
    fn section_practice_keeps_the_modifier_over_a_wrap_and_a_resume() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Mods);
        rig.press(Act::Mods);
        rig.press(Act::Section);
        rig.press(Act::Start);
        let mut n = 0;
        while rig.app.run.as_ref().unwrap().section.as_ref().unwrap().passes == 0 {
            rig.step(&[], None, false);
            n += 1;
            assert!(n < 90 * 120, "never wrapped");
        }
        assert_eq!(rig.app.run.as_ref().unwrap().play.modifier(), Modifier::Fade);
        rig.app.pause(&mut rig.host);
        rig.press(Act::Resume);
        assert_eq!(rig.app.run.as_ref().unwrap().play.modifier(), Modifier::Fade);
    }

    #[test]
    fn tied_retry_cannot_substitute_for_an_unreadable_best() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let mut best = None;
        for first in [true, false] {
            for _ in 0..90 * 240 {
                if rig.app.run.is_none() {
                    break;
                }
                let (shots, aim) = rig.bot();
                rig.step(&shots, aim, false);
            }
            let (result, progress) = rig.app.fe.result().unwrap();
            assert_eq!(progress.new_best, first);
            assert_eq!(*best.get_or_insert(result.score), result.score);
            // Neither retry can read a file. Only the first follows the
            // actual winner, whose input track is still in memory.
            rig.host.replays.clear();
            rig.held = [false; 2];
            rig.press(Act::Retry);
            let rx = rig.app.pace_load.take().unwrap();
            assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(60)).unwrap().is_some(), first);
        }
    }

    #[test]
    fn a_retry_races_the_best_run_and_a_failed_one_falls_behind() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Start);
        let mut frames = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            assert_eq!(rig.app.run.as_ref().unwrap().play.pace_delta(), None, "a first run races nobody");
            let (shots, aim) = rig.bot();
            rig.step(&shots, aim, false);
            frames += 1;
        }
        let result = rig.app.fe.result().unwrap().0.clone();
        let best = result.score;
        assert!(result.sections.len() >= 5 && result.sections.iter().all(|s| s.judged == 0 || s.acc_bp > 9_900), "{:?}", result.sections);
        assert_eq!(result.weakest_section(), None, "a perfect run has none");
        rig.held = [false; 2];
        rig.press(Act::Retry);
        // The worker plays the best back during the count-in.
        let t0 = std::time::Instant::now();
        while rig.app.pace_load.is_some() && t0.elapsed().as_secs() < 60 {
            rig.app.poll_pace_load();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut last = None;
        while rig.app.run.is_some() {
            rig.step(&[], None, false);
            last = rig.app.run.as_ref().and_then(|r| r.play.pace_delta()).or(last);
        }
        assert!(last.is_some_and(|d| d < 0 && d >= -(best as i64)), "{last:?} against {best}");
        // It failed early: the sections never reached hold nothing, and one
        // press loops the one that went wrong.
        let sections = rig.app.fe.result().unwrap().0.sections.clone();
        assert!(sections.iter().any(|s| s.judged > 0 && s.acc_bp == 0) && sections.last().unwrap().judged == 0, "{sections:?}");
        rig.press(Act::Weakest);
        assert!(rig.app.run.as_ref().is_some_and(|r| r.section.is_some()));
        rig.app.pause(&mut rig.host);
        rig.step(&[], None, false);
        rig.press(Act::QuitSong);
        // Practice tempo has another timeline: no race.
        rig.press(Act::Tempo);
        rig.press(Act::Start);
        assert!(rig.app.pace_load.is_none());
    }

    #[test]
    fn best_run_saves_its_replay_and_watch_replay_reproduces_the_score() {
        let mut rig = Rig::new();
        // Keep the head position fixed so the recorded gaze can be checked.
        rig.app.fe.profile.settings.set(Key::Obstacles, 0);
        rig.press(pulsefire_game::Act::Play);
        // START precedes the first audio anchor. Give that buffered pose a
        // distinct rotation to catch replacing it with the next live pose.
        let start_look = math::quat_axis_angle([0.0, 1.0, 0.0], 0.18);
        rig.head_rot = start_look;
        rig.press(pulsefire_game::Act::Start);
        let look = math::quat_axis_angle([0.0, 1.0, 0.0], -0.35);
        rig.head_rot = look;
        assert_eq!(rig.app.screen(), Screen::Playing);
        let (song, diff) = { let r = rig.app.run.as_ref().unwrap(); (r.song, r.diff) };
        // An imperfect player: every fifth frame with a due note is missed.
        let mut frames = 0;
        let mut due = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            let (mut shots, aim) = rig.bot();
            if !shots.is_empty() {
                due += 1;
                if due % 5 == 0 {
                    shots.clear();
                    rig.held = [false; 2];
                }
            }
            // Hands sway left and right (recorded for the ghost blasters).
            rig.hand_pos = [0.2 + 0.1 * (frames as f32 * 0.05).sin(), 1.3, -0.3];
            rig.step(&shots, aim, false);
            frames += 1;
        }
        assert_eq!(rig.app.screen(), Screen::Results, "song ended after {frames} frames");
        // `press` aims from here; the sway would miss a narrow button.
        rig.hand_pos = [0.2, 1.3, -0.3];
        let played = rig.app.fe.result().unwrap().0.clone();
        assert!(played.counts[0] > 20 && played.counts[3] > 3, "mixed run: {:?}", played.counts);

        // New best: one replay on disk under the chart's name; it plays back to the same score.
        let id = rig.app.fe.songs[song].id;
        assert_eq!(rig.host.replays.len(), 1);
        let (name, bytes) = &rig.host.replays[0];
        assert_eq!(*name, pulsefire_game::profile::replay_file(id, diff));
        let saved = Replay::from_bytes(bytes).expect("replay parses");
        let chart = rig.app.last_run.as_ref().unwrap().prep.chart(diff).clone();
        let (score, _) = saved.play_back(&chart).expect("replay matches its chart");
        assert_eq!(score.score, played.score, "saved replay plays back to the result");
        // Pose track: both hands about every 20 ms (every other 533-frame step), sorted, swaying.
        assert!(saved.poses.len() as i64 > i64::from(frames) / 2 - 30, "{} poses for {frames} frames", saved.poses.len());
        assert!(saved.poses.windows(2).all(|w| (960..=1600).contains(&(w[1].frame - w[0].frame))));
        let xs: Vec<f32> = saved.poses.iter().map(|p| p.hands[0].expect("tracked").pos.x).collect();
        assert!(xs.iter().all(|x| (0.099..=0.301).contains(x)) && xs.iter().any(|x| *x < 0.15) && xs.iter().any(|x| *x > 0.25));
        // The head is recorded with every sample. The first is from the START
        // press, held until the clock came, before the player looked right.
        assert!(saved.poses[0].head.is_some_and(|h| (h.pos.y - 1.6).abs() < 1e-3 && (h.rot[1] - start_look[1]).abs() < 1e-3));
        assert!(saved.poses[1..].iter().all(|p| p.head.is_some_and(|h| (h.pos.y - 1.6).abs() < 1e-3 && (h.rot[1] - look[1]).abs() < 1e-3)));
        rig.head_rot = math::QUAT_ID; // the viewer looks straight ahead
        let gaze_at = [7.5 * 0.35f32.sin(), 1.6, -7.5 * 0.35f32.cos()];
        let mut gazes = 0;

        // Watch it: same outcomes on the live audio clock, no profile change.
        rig.press(pulsefire_game::Act::WatchReplay);
        assert_eq!(rig.app.screen(), Screen::Replay);
        let mut watched = None;
        rig.host.cues.clear();
        frames = 0;
        // The viewer's own hands are elsewhere: the blasters drawn are the recorded ones.
        rig.hand_pos = [3.0, 3.0, 3.0];
        let mut ghosts = 0;
        while rig.app.run.is_some() && frames < 90 * 240 {
            rig.held = [false; 2];
            rig.step(&[], None, false);
            frames += 1;
            if let Some(r) = rig.app.run.as_ref() {
                watched = Some(r.play.score.clone());
                let bodies: Vec<[f32; 4]> = rig.scene.lists[MeshId::Cube as usize].iter().filter(|i| i.scale[..3] == [game::GUN_VOXEL; 3]).map(|i| i.pos).collect();
                assert!(bodies.iter().all(|p| p[0] < 1.0), "viewer's hands are not drawn: {bodies:?}");
                if r.last_frame > 0 && frames % 50 == 0 {
                    assert_eq!(bodies.len(), 2 * game::gun_voxels(), "two ghost blasters at frame {}", r.last_frame);
                    assert!(bodies.iter().all(|p| (p[0] - 0.2).abs() < 0.35 && (p[1] - 1.3).abs() < 0.25), "{bodies:?}");
                    ghosts += 1;
                    // The recorded gaze, not the viewer's, just behind the strike shell.
                    let rings: Vec<[f32; 4]> = rig.scene.lists[MeshId::Ring as usize].iter().filter(|i| i.color == game::GAZE_COLOUR).map(|i| i.pos).collect();
                    assert_eq!(rings.len(), 1, "one gaze ring");
                    assert!((0..3).all(|k| (rings[0][k] - gaze_at[k]).abs() < 0.01), "gaze at {:?}, want {gaze_at:?}", rings[0]);
                    gazes += 1;
                }
            }
        }
        assert!(ghosts > 20 && gazes == ghosts, "{ghosts} {gazes}");
        rig.hand_pos = [0.2, 1.3, -0.3]; // menus point from the hands again
        assert_eq!(rig.app.screen(), Screen::Results, "replay ended after {frames} frames");
        let w = RunResult::from_score(song, diff, played.chart_hash, &watched.expect("replay ran"), RATE);
        assert_eq!((w.score, w.acc_bp, w.counts, w.max_combo, w.grade), (played.score, played.acc_bp, played.counts, played.max_combo, played.grade));
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Shot)), "replayed shots click");
        assert!(!rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if matches!(s.sfx, Sfx::Reward(_)))), "watching cannot earn rewards");
        assert_eq!(rig.app.fe.profile.record(id, diff).unwrap().plays, 1, "watching does not count as a play");
        assert_eq!(rig.host.replays.len(), 1);

        // A trigger cuts a replay short.
        rig.press(pulsefire_game::Act::WatchReplay);
        for _ in 0..90 * 3 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.as_ref().is_some_and(|r| r.watch.as_ref().is_some_and(|w| w.next > 0)), "inputs fed");
        let shot = Shot { hand: 0, pose: HandPose { pos: [0.0, 1.3, -0.3], rot: math::QUAT_ID, valid: true }, mono_ns: rig.t_ns };
        rig.step(&[shot], None, false);
        assert_eq!(rig.app.screen(), Screen::Results);
        assert!(rig.app.run.is_none());

        // A watch tolerates brief loss but exits on sustained clock loss.
        rig.press(pulsefire_game::Act::WatchReplay);
        for _ in 0..90 {
            rig.step(&[], None, false);
        }
        rig.no_clock = true;
        for _ in 0..10 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Replay);
        assert!(rig.app.run.as_ref().unwrap().gap.polls.is_empty());
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Results);
        assert!(rig.app.run.is_none());
        rig.no_clock = false;

        // A worse run is not saved over the best one.
        rig.press(pulsefire_game::Act::Retry);
        for _ in 0..90 * 2 {
            rig.step(&[], None, false);
        }
        rig.app.pause(&mut rig.host);
        rig.press(pulsefire_game::Act::QuitSong);
        assert_eq!(rig.host.replays.len(), 1);

        // Song select plays the saved best from disk and returns there.
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert_eq!((rig.app.fe.selected_song(), rig.app.last_run.as_ref().map(|l| l.diff)), (song, Some(diff)));
        rig.app.last_run = None;
        rig.press(pulsefire_game::Act::WatchBest);
        assert_eq!(rig.app.screen(), Screen::Replay);
        for _ in 0..90 * 30 {
            rig.step(&[], None, false);
            // Simulated frames can outrun the disk replay worker under load.
            if rig.app.replay_load.is_some() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            if rig.app.run.as_ref().is_some_and(|r| r.play.score.perfect > 0) {
                break;
            }
        }
        let r = rig.app.run.as_ref().expect("watching the saved best");
        assert!(r.watch.as_ref().is_some_and(|w| w.next > 0) && r.play.score.perfect > 0, "{:?}", r.play.score);
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::SongSelect, "menu button stops the replay");
        assert!(rig.app.run.is_none());
    }

    #[test]
    fn reduced_motion_keeps_the_autoplay_label_lit_as_the_beat_advances() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.app.fe.profile.settings.set(Key::ReduceMotion, 1);
        rig.press(Act::Play);
        rig.press(Act::Autoplay);
        for _ in 0..2000 {
            if rig.app.run.is_some() {
                break;
            }
            rig.step(&[], None, false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let mut labels = std::collections::HashSet::new();
        for _ in 0..90 * 6 {
            rig.step(&[], None, false);
            let lab = &rig.app.play_lab;
            assert_eq!(lab.colour, gui::ACCENT);
            if lab.text.starts_with("AUTOPLAY ") {
                labels.insert(lab.text.clone());
            }
        }
        assert!(labels.len() >= 2);
    }

    #[test]
    fn autoplay_plays_flawlessly_off_a_worker_and_records_nothing() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Diff(Difficulty::Normal));
        let song = rig.app.fe.selected_song();
        let id = rig.app.fe.songs[song].id;
        rig.press(Act::Autoplay);
        assert_eq!(rig.app.screen(), Screen::Replay);
        for _ in 0..2000 {
            if rig.app.run.is_some() {
                break;
            }
            rig.step(&[], None, false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(rig.app.last_run.as_ref().is_some_and(|l| l.auto && l.diff == Difficulty::Normal));
        for _ in 0..90 * 25 {
            rig.step(&[], None, false);
        }
        let r = rig.app.run.as_ref().expect("autoplay running");
        assert!(r.watch.as_ref().is_some_and(|w| w.auto && w.next > 0));
        // Chart preview (GAME_DESIGN §10): the labelled lane grid is drawn.
        let lane_rings = rig.scene.lists[MeshId::Ring as usize].iter().filter(|i| i.color == game::LANE_COLOUR).count();
        assert_eq!(lane_rings, 28, "7x4 lock points");
        assert!(rig.scene.lists[MeshId::Tile as usize].iter().any(|i| i.color == game::LANE_COLOUR), "cell labels");
        // ... and its schedule carries a metronome click on every beat.
        let prep = rig.app.bank.get(song).expect("prepared");
        let m = with_metronome(&prep, RATE);
        let clicks: Vec<_> = m.iter().filter(|e| matches!(e.patch, pulsefire_audio::synth::Patch::Sfx(Sfx::Metronome)) && e.vel == PREVIEW_CLICK_VEL).collect();
        assert_eq!(m.len(), prep.events.len() + clicks.len());
        assert!(m.windows(2).all(|w| w[0].frame <= w[1].frame), "frame order");
        assert!(clicks.len() > 100);
        for (k, c) in clicks.iter().enumerate() {
            assert_eq!(c.frame, prep.tempo.tick_to_frame(k as u64 * u64::from(pulsefire_core::tempo::PPQ), RATE));
            assert_eq!(c.var, if k % 4 == 0 { 1.0 } else { 0.0 }, "bar accents");
        }
        assert!(clicks.last().unwrap().frame < prep.end_frame);
        let sc = &r.play.score;
        assert!(sc.perfect > 4, "{sc:?}");
        assert_eq!((sc.great, sc.good, sc.miss, sc.stray, sc.mine_hit, sc.holds_broken, sc.ticks_dropped), (0, 0, 0, 0, 0, 0, 0), "{sc:?}");
        // The menu button stops it; nothing was recorded.
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.run.is_none());
        assert!(rig.app.fe.profile.record(id, Difficulty::Normal).is_none_or(|r| r.plays == 0));
        assert!(rig.host.replays.is_empty());
    }

    fn rig_with_saved_replay() -> (Rig, String, pulsefire_core::replay::Replay) {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.press(Act::Play);
        rig.press(Act::Diff(Difficulty::Normal));
        let song = rig.app.fe.selected_song();
        let prep = rig.app.bank.get(song).expect("prepared");
        let name = pulsefire_game::profile::replay_file(rig.app.fe.songs[song].id, Difficulty::Normal);
        let mut replay = Replay::new(prep.chart(Difficulty::Normal), RATE, &Arena::default(), false);
        replay.record_pose(0, [None, None], None, 1);
        rig.host.replays.push((name.clone(), replay.to_bytes()));
        rig.app.fe.set_saved_replay(&name);
        (rig, name, replay)
    }

    #[test]
    fn stalled_playback_leaves_the_next_pause_free_of_audio_warnings() {
        use pulsefire_game::Act;
        for action in [Act::WatchBest, Act::Autoplay] {
            for missing_at_start in [true, false] {
                let (mut rig, _, _) = rig_with_saved_replay();
                rig.no_clock = missing_at_start;
                rig.press(action);
                for _ in 0..2000 {
                    if rig.app.run.is_some() {
                        break;
                    }
                    rig.step(&[], None, false);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                assert_eq!(rig.app.screen(), Screen::Replay);
                if !missing_at_start {
                    for _ in 0..90 {
                        rig.step(&[], None, false);
                    }
                }
                let run = rig.app.run.as_ref().expect("playback loaded");
                assert_eq!(run.watch.as_ref().unwrap().auto, action == Act::Autoplay);
                assert_eq!(run.gap.last_drawn.is_some(), !missing_at_start);

                rig.no_clock = true;
                for _ in 0..400 {
                    rig.step(&[], None, false);
                    if rig.app.screen() != Screen::Replay {
                        break;
                    }
                }
                assert_eq!(rig.host.stalls, usize::from(missing_at_start));
                assert_eq!(rig.app.screen(), Screen::SongSelect);
                assert!(rig.app.run.is_none());
                assert_eq!(rig.app.fe.audio_fault(), AudioFault::None);

                rig.no_clock = false;
                rig.press(Act::Start);
                assert_eq!(rig.app.screen(), Screen::Playing);
                rig.app.pause(&mut rig.host);
                rig.step(&[], None, false);
                assert_eq!(rig.app.screen(), Screen::Paused);
                assert_eq!(rig.app.fe.audio_fault(), AudioFault::None);
                assert!(!rig.app.fe.layout().labels.iter().any(|l| l.text == "AUDIO LOST"));
            }
        }
    }

    #[test]
    fn watch_best_reads_off_the_frame_thread_and_cancels_cleanly() {
        use pulsefire_game::Act;
        let (mut rig, name, replay) = rig_with_saved_replay();
        let song = rig.app.fe.selected_song();
        // Slow storage: the read blocks until the gate opens.
        let gate = Arc::new(std::sync::Mutex::new(()));
        rig.host.read_gate = Some(gate.clone());
        let held = gate.lock().unwrap();
        rig.press(Act::WatchBest);
        for _ in 0..30 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.screen(), Screen::Replay, "frames keep running while the read is stuck");
        assert!(rig.app.run.is_none() && rig.app.replay_load.is_some());
        // The menu button cancels the load; the late answer changes nothing.
        rig.app.pause(&mut rig.host);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.replay_load.is_none());
        drop(held);
        for _ in 0..30 {
            rig.step(&[], None, false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(rig.app.run.is_none());
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        // A cold load completes: the watch starts when the worker answers,
        // sharing the loaded tracks (no copy).
        rig.press(Act::WatchBest);
        for _ in 0..2000 {
            if rig.app.run.is_some() {
                break;
            }
            rig.step(&[], None, false);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let r = rig.app.run.as_ref().expect("watching after the load");
        let (w, lr) = (r.watch.as_ref().expect("a watch"), rig.app.last_run.as_ref().unwrap());
        assert!(Arc::ptr_eq(&w.poses, &lr.replay.poses) && Arc::ptr_eq(&w.inputs, &lr.replay.inputs));
        assert_eq!(rig.app.screen(), Screen::Replay);
        rig.app.pause(&mut rig.host);
        // A replay of an older chart, or of another output rate, is refused
        // once it arrives.
        let mut older = replay.clone();
        older.header.chart_hash[0] ^= 1;
        let mut slower = replay.clone();
        slower.header.rate = 44_100;
        for stale in [older, slower] {
            rig.host.replays.push((name.clone(), stale.to_bytes()));
            rig.app.last_run = None;
            rig.press(Act::WatchBest);
            for _ in 0..2000 {
                if rig.app.screen() != Screen::Replay {
                    break;
                }
                rig.step(&[], None, false);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            assert_eq!(rig.app.screen(), Screen::SongSelect);
            assert!(rig.app.run.is_none() && rig.app.last_run.is_none());
            // It is not offered again until another best replaces it.
            assert!(rig.app.fe.layout().find(Act::WatchBest).is_none());
            rig.app.fe.set_saved_replay(&name);
            rig.step(&[], None, false);
            assert!(rig.app.fe.layout().find(Act::WatchBest).is_some());
        }

        // A v4 file (no rules field) of the same run: watched only once its
        // rules resolve against the saved best's score.
        let v5 = replay.to_bytes();
        let rules_at = 4 + 2 + 32 + 4 + 4 + 4 + 4 + 12 + 2;
        let mut v4 = v5[..rules_at].to_vec();
        v4[4..6].copy_from_slice(&4u16.to_le_bytes());
        v4.extend_from_slice(&v5[rules_at + 2..]);
        let watch = |rig: &mut Rig| {
            rig.app.last_run = None;
            rig.app.fe.set_saved_replay(&name);
            rig.step(&[], None, false);
            rig.press(Act::WatchBest);
            for _ in 0..2000 {
                if rig.app.screen() != Screen::Replay || rig.app.run.is_some() {
                    break;
                }
                rig.step(&[], None, false);
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        };
        let id = rig.app.fe.songs[song].id;
        let record = |score| pulsefire_game::profile::Record {
            difficulty: Difficulty::Normal,
            chart_hash: 1,
            score,
            acc_bp: 0,
            grade: pulsefire_core::score::Grade::F,
            full_combo: false,
            no_fail: false,
            plays: 1,
            stars: 0,
            assist: false,
        };
        // A one-frame shift of the ghost track is structurally valid and
        // scores exactly the same. Neither worker should accept the damage.
        let mut bytes = Replay::encode(&replay.header, &replay.inputs, &replay.poses);
        let prep = rig.app.bank.get(song).unwrap();
        let good = bytes.clone();
        assert!(best_pace(None, Box::new(move || Some(good)), &prep, Difficulty::Normal, RATE, 0).is_some());
        let pose = bytes.len() - 4 - 53;
        bytes[pose] ^= 1;
        rig.host.replays.push((name.clone(), bytes.clone()));
        assert!(best_pace(None, Box::new(move || Some(bytes)), &prep, Difficulty::Normal, RATE, 0).is_none());
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.run.is_none() && rig.app.last_run.is_none());

        // Even without a profile record, never start a watch with an
        // impossible wait. The same file cannot supply a zero-point pace.
        let mut damaged = replay.clone();
        damaged.record_pause(0);
        damaged.inputs[0].kind = pulsefire_core::judge::InputKind::DodgeWait;
        let bytes = damaged.to_bytes();
        rig.host.replays.push((name.clone(), bytes.clone()));
        let prep = rig.app.bank.get(song).unwrap();
        assert!(best_pace(None, Box::new(move || Some(bytes)), &prep, Difficulty::Normal, RATE, 0).is_none());
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.run.is_none() && rig.app.last_run.is_none());

        rig.host.replays.push((name.clone(), v4));
        // No record to check against: refused.
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::SongSelect, "unresolvable v4 replay refused");
        // A record this run cannot have scored: refused.
        rig.app.fe.profile.insert(id, record(1234));
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::SongSelect, "v4 replay beside a different best refused");
        // The run's own score (no shots: 0) resolves to the newest rules a
        // v4 file can have been recorded under.
        rig.app.fe.profile.insert(id, record(0));
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::Replay);
        let lr = rig.app.last_run.as_ref().expect("v4 replay loaded");
        assert_eq!(lr.replay.header.rules, pulsefire_core::judge::RULES_LEGACY_MAX);
        assert_eq!(rig.app.run.as_ref().expect("watching").play.judge.arena.rules, pulsefire_core::judge::RULES_LEGACY_MAX);

        // Even a score match cannot admit a burst hidden behind a rewind.
        rig.app.pause(&mut rig.host);
        let prep = rig.app.bank.get(song).unwrap();
        let mut flood = replay.clone();
        flood.record_pause(0);
        for frame in -5000..0 {
            flood.record_pause(frame);
        }
        flood.verify_best(prep.chart(Difficulty::Normal), 0).unwrap();
        let bytes = flood.to_bytes();
        rig.host.replays.push((name.clone(), bytes.clone()));
        assert!(best_pace(None, Box::new(move || Some(bytes)), &prep, Difficulty::Normal, RATE, 0).is_none());
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.run.is_none() && rig.app.last_run.is_none());

        // Same chart, explicit rules, stale file after a new best.
        rig.host.replays.push((name.clone(), v5));
        rig.app.fe.profile.insert(id, record(1234));
        watch(&mut rig);
        assert_eq!(rig.app.screen(), Screen::SongSelect);
        assert!(rig.app.run.is_none() && rig.app.last_run.is_none());
        rig.app.fe.profile.insert(id, record(0));
        watch(&mut rig);
        assert_eq!(rig.app.run.as_ref().expect("matching best").play.judge.arena.rules, pulsefire_core::judge::RULES);
    }

    #[test]
    fn tutorial_step_one_target_recentres_then_starts_the_lessons() {
        use pulsefire_game::Act;
        let mut rig = Rig::new();
        rig.step(&[], None, false);
        // Free laser sights (6 m long, 2.5 mm thick): none on the title (the
        // menu pointer is the only ray), one per hand at step 1, which has
        // no panel or pointer to aim with.
        let sights = |rig: &Rig| rig.scene.lists[MeshId::Cube as usize].iter().filter(|c| (c.scale[2] - 6.0).abs() < 1e-6 && (c.scale[0] - 0.0025).abs() < 1e-6).count();
        assert_eq!(sights(&rig), 0, "title: no free sights");
        rig.press(Act::Tutorial);
        rig.step(&[], None, false);
        assert_eq!(rig.app.screen(), Screen::Playing);
        assert!(rig.app.run.is_none(), "no lessons before step 1");
        assert_eq!(sights(&rig), 2, "step 1: both blasters draw a sight to aim at SHOOT");
        let c = rig.app.start_target().expect("step 1 target");
        assert!((c[0]).abs() < 1e-4 && (c[2] + START_TARGET_DIST).abs() < 1e-4, "straight ahead of the head: {c:?}");
        let gems = |rig: &Rig| rig.scene.lists[MeshId::Gem as usize].len();
        assert_eq!(gems(&rig), 1, "one big target drawn");
        assert!(!rig.app.take_recentre());

        // Untimed: waiting changes nothing; a shot that misses clinks.
        for _ in 0..90 * 3 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.is_none() && rig.app.start_target().is_some());
        let o = rig.hand_pos;
        let away = [1.0, 0.0, -1.0];
        let miss = Shot { hand: 0, pose: HandPose { pos: o, rot: math::quat_look(away), valid: true }, mono_ns: rig.t_ns };
        rig.host.cues.clear();
        rig.step(&[miss], Some(away), false);
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Stray)), "miss clinks");
        assert!(rig.app.start_target().is_some() && !rig.app.take_recentre());

        // A host recentre while waiting re-places the target ahead of the head.
        rig.app.recentred();
        rig.step(&[], None, false);
        assert_eq!(rig.app.start_target(), Some(c));

        // Hit: recentre asked for once, the lessons start after the burst.
        let aim = [c[0] - o[0], c[1] - o[1], c[2] - o[2]];
        let hit = Shot { hand: 1, pose: HandPose { pos: o, rot: math::quat_look(aim), valid: true }, mono_ns: rig.t_ns };
        rig.host.cues.clear();
        rig.step(&[hit], Some(aim), false);
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect)));
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::Shot && s.pan > 0.0)), "right trigger");
        assert!(rig.host.cues.iter().any(|c| matches!(c, Cue::Sfx(s) if s.sfx == Sfx::HitPerfect && s.pan.abs() < 1e-5)), "centre gem");
        assert!(rig.app.take_recentre(), "hit asks the host to recentre");
        assert!(!rig.app.take_recentre(), "once");
        assert!(rig.app.can_recentre(), "no run yet: the play space may move");
        rig.step(&[], None, false);
        assert!(rig.app.run.is_none(), "burst first");
        for _ in 0..(START_TARGET_SECS * 90.0) as usize + 1 {
            rig.step(&[], None, false);
        }
        let r = rig.app.run.as_ref().expect("lessons started");
        assert!(r.tutorial.is_some());
        assert!(!rig.app.can_recentre(), "the arena is fixed during a run");
        assert!(rig.app.take_recentre_cancel(), "never re-faced by the start: the request is dropped, not kept for results");
        // The hit is not judged by the run (it predates the run's first frame).
        for _ in 0..90 * 3 {
            rig.step(&[], None, false);
        }
        assert_eq!(rig.app.run.as_ref().unwrap().play.score.stray, 0);

        // Restart keeps the arena: no step 1 again.
        rig.app.pause(&mut rig.host);
        rig.press(Act::Restart);
        rig.step(&[], None, false);
        assert!(rig.app.run.is_some() && rig.app.start_target().is_none());

        // Quit drops it; TUTORIAL from the title asks again; quitting from
        // step 1 leaves nothing behind.
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        rig.step(&[], None, false);
        while rig.app.screen() != Screen::Title {
            rig.press(Act::Back);
        }
        rig.press(Act::Tutorial);
        rig.step(&[], None, false);
        assert!(rig.app.run.is_none() && rig.app.start_target().is_some());
        rig.app.pause(&mut rig.host);
        rig.press(Act::QuitSong);
        for _ in 0..90 {
            rig.step(&[], None, false);
        }
        assert!(rig.app.run.is_none() && rig.app.start_target().is_none() && rig.app.pending.is_none());
    }
}

/// Cumulative over live attempts, including retries inside one lesson or section.
#[derive(Default)]
struct Attempts {
    hands: [[u32; 5]; 2],
    faults: [u32; 8],
    pending: u32,
}

impl Attempts {
    fn record(&mut self, o: &pulsefire_core::judge::Outcome, rate: u32) {
        use Judgement::*;
        match (o.judgement, o.part) {
            (Perfect | Great | Good, Part::Note | Part::TwinHalf | Part::Pip(_)) => {
                let Some(hand) = o.hand else { return };
                // The second Twin's grade carries the worse half's error.
                // Use this trigger's actual frame for both hands.
                let delta = (i128::from(o.frame) - i128::from(o.target_frame)) * 1000;
                let bin = [-60, -20, 20, 60].partition_point(|&ms| delta >= ms * i128::from(rate));
                self.hands[hand as usize][bin] += 1;
            }
            (Miss, Part::Note) => self.faults[usize::from(o.hand.is_some())] += 1,
            (Miss, Part::Pip(_)) => self.faults[2] += 1,
            (Miss, Part::Break) => self.faults[3] += 1,
            (Miss, Part::Tick(_)) => self.faults[4] += 1,
            (MineHit, Part::Note) => self.faults[5] += 1,
            (MineHit, Part::Obstacle) => self.faults[6] += 1,
            (Stray, _) => self.faults[7] += 1,
            _ => return,
        }
        self.pending += 1;
        if self.pending >= 64 {
            self.snapshot();
        }
    }

    fn snapshot(&mut self) {
        log::info!("attempts L {:?} R {:?} faults {:?}", self.hands[0], self.hands[1], self.faults);
        self.pending = 0;
    }
}

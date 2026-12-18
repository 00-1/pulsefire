//! A scripted player for Monado's `remote` driver: it holds the simulated
//! headset and controllers over TCP, so every pose and trigger pull reaches
//! the game through a real OpenXR runtime.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::{Duration, Instant};

use pulsefire_core::chart::{Difficulty, Hand, NoteKind};
use pulsefire_core::clock::Anchor;
use pulsefire_core::geom::Vec3;
use pulsefire_core::judge::{Judgement, TargetState};
use pulsefire_game::{Act, Screen};

use super::android::{AndroidApp, MainEvent};
use crate::app::{App, PlaySpace};
use crate::audio_out::mono_now_ns;
use crate::harness::RATE;
use crate::math;

/// Port of Monado's `remote` driver.
const PORT: u16 = 4242;
/// How long a hand stays on its target after a shot: the game reads the aim
/// on its next frame, and Monado's null compositor runs at 20 Hz.
const FOLLOW_NS: i64 = 110_000_000;
const PULL_NS: i64 = 45_000_000;
const MS: i64 = 1_000_000;

// `r_remote_data` of Monado 25.0 (drivers/remote/r_interface.h).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Pose {
    rot: [f32; 4],
    pos: [f32; 3],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Controller {
    pose: Pose,
    velocity: [[f32; 3]; 2],
    curl: [f32; 5],
    trigger: f32,
    squeeze: [f32; 2],
    stick: [f32; 2],
    trackpad: [f32; 3],
    hand_tracking: u8,
    active: u8,
    /// system, a, b, trigger, thumbstick: click and touch each.
    buttons: [[u8; 2]; 5],
    pad: [u8; 4],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Packet {
    header: [u8; 8],
    views: [[f32; 12]; 2],
    head: Pose,
    head_flags: [u8; 4],
    hands: [Controller; 2],
}
const SIZE: usize = std::mem::size_of::<Packet>();
const _: () = assert!(SIZE == 376);

/// A target still to be shot.
#[derive(Clone, Copy, Debug)]
struct Mark {
    key: (u32, u8),
    frame: i64,
    /// Where it is on its beat, in the runtime's root space.
    at: [f32; 3],
    kind: NoteKind,
}

/// What a player perceives in one frame, with positions in root space.
#[derive(Clone, Default)]
pub struct Observed {
    screen: Option<Screen>,
    clock: Option<Anchor>,
    running: bool,
    marks: Vec<Mark>,
    /// Per hand: the active hold's cursor over the next frames.
    holds: [Vec<(i64, [f32; 3])>; 2],
    buttons: Vec<(Act, [f32; 3])>,
    /// Play space origin and yaw in the root space.
    space: ([f32; 3], f32),
    /// Signed error of every hit judged this session, song frames.
    errors: Vec<i64>,
    misses: u32,
    strays: u32,
    ticks: [u32; 2],
}

impl Observed {
    pub fn of(app: &App, clock: Option<(Anchor, u32)>, space: &PlaySpace) -> Observed {
        let root = |p: Vec3| space.to_root([p.x, p.y, p.z]);
        let mut o = Observed { screen: Some(app.screen()), clock: clock.map(|c| c.0), space: (space.pos, space.yaw), ..Default::default() };
        let fe = &app.fe;
        if o.screen != Some(Screen::Playing) {
            let pose = fe.pose();
            o.buttons = fe.layout().buttons.iter().map(|b| (b.act, root(pose.to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 })))).collect();
        }
        if let Some((play, gen, last)) = app.running() {
            o.running = clock.is_some_and(|c| c.1 == gen) && app.shot_live();
            let j = &play.judge;
            let soon = last + i64::from(RATE);
            o.marks = j
                .targets()
                .iter()
                .enumerate()
                .filter(|(i, t)| t.frame < soon && t.kind != NoteKind::Mine && j.state(*i) == TargetState::Pending)
                .map(|(_, t)| Mark { key: (t.id, t.sub), frame: t.frame, at: root(j.position(t, t.frame)), kind: t.kind })
                .collect();
            for (h, hand) in [Hand::Left, Hand::Right].into_iter().enumerate() {
                if let Some(i) = j.active_hold(hand) {
                    let hold = &j.holds()[i];
                    let step = i64::from(RATE) / 50;
                    o.holds[h] = (0..12).map(|k| last + k * step).map(|f| (f, root(j.hold_cursor(hold, f)))).collect();
                }
            }
            // This frame's; `update` collects them.
            o.errors = play
                .outcomes()
                .iter()
                .filter(|x| matches!(x.judgement, Judgement::Perfect | Judgement::Great | Judgement::Good) && x.note_id.is_some())
                .map(|x| x.error)
                .collect();
            (o.misses, o.strays, o.ticks) = (play.score.miss, play.score.stray, [play.score.ticks_held, play.score.ticks_dropped]);
        }
        o
    }

    /// Replaces this with a newer frame, keeping the hits so far.
    pub fn update(&mut self, mut new: Observed) {
        self.errors.append(&mut new.errors);
        new.errors = std::mem::take(&mut self.errors);
        *self = new;
    }
}

/// What the session showed.
#[derive(Debug, Default)]
pub struct Report {
    pub hits: usize,
    /// Up to the controller loss at the end.
    pub misses: u32,
    pub strays: u32,
    /// Hold ticks held and dropped.
    pub ticks: [u32; 2],
    /// Middle timing error (a busy machine can delay single pulls).
    pub median_ms: f64,
    pub worst_ms: f64,
    /// Play space yaw after the start-of-song recentre, degrees.
    pub yaw_deg: f32,
    /// Biggest |song clock - time since the last look| in a run, ms.
    pub clock_step_ms: f64,
}

pub struct Player {
    app: AndroidApp,
    net: TcpStream,
    packet: Packet,
    /// Per hand: aim and trigger are fixed until (pulled until, aim kept until).
    busy: [(i64, i64); 2],
    /// Shots planned per hand.
    plan: [Vec<Mark>; 2],
    shot: Vec<(u32, u8)>,
    clock_step_ms: f64,
    last_clock: Option<(Anchor, i64)>,
}

/// The player's head in the root space: off-centre, and turned between the
/// menus and the song, so a recentre that gets a sign or an order wrong
/// cannot go unnoticed.
pub const HEAD: [f32; 3] = [0.4, 1.6, 0.3];
pub const HEAD_YAW_DEG: f32 = 30.0;
/// The profile's AIM ANGLE: the blaster points this much above the controller.
pub const AIM_ANGLE_DEG: f32 = 20.0;

fn yaw_quat(deg: f32) -> [f32; 4] {
    let (s, c) = (0.5 * deg.to_radians()).sin_cos();
    [0.0, s, 0.0, c]
}

impl Player {
    /// Connects once the runtime has made its devices (the game's first
    /// OpenXR calls do that).
    pub fn connect(app: AndroidApp) -> Result<Player, String> {
        let t0 = Instant::now();
        let mut net = loop {
            match TcpStream::connect(("127.0.0.1", PORT)) {
                Ok(s) => break s,
                Err(e) if t0.elapsed() > Duration::from_secs(20) => return Err(format!("Monado remote driver on port {PORT}: {e}")),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        net.set_nodelay(true).map_err(|e| e.to_string())?;
        net.set_read_timeout(Some(Duration::from_secs(5))).map_err(|e| e.to_string())?;
        // The driver greets with its reset pose and its latest one.
        let mut hello = [0u8; 2 * SIZE];
        net.read_exact(&mut hello).map_err(|e| format!("remote driver greeting (packet layout changed?): {e}"))?;
        let f = |at: usize| f32::from_ne_bytes(hello[at..at + 4].try_into().unwrap());
        let head_y = f(std::mem::offset_of!(Packet, head) + std::mem::offset_of!(Pose, pos) + 4);
        if (head_y - 1.6).abs() > 1e-3 {
            return Err(format!("remote driver packet layout changed (head height reads {head_y})"));
        }
        let packet = Packet { header: *b"mndrmt3\0", ..Default::default() };
        let mut p = Player { app, net, packet, busy: [(0, 0); 2], plan: Default::default(), shot: Vec::new(), clock_step_ms: 0.0, last_clock: None };
        p.face(0.0);
        p.send()?;
        Ok(p)
    }

    /// Stands at `HEAD` facing `deg`, hands in front.
    fn face(&mut self, deg: f32) {
        let rot = yaw_quat(deg);
        self.packet.head = Pose { rot, pos: HEAD };
        for (hand, side) in self.packet.hands.iter_mut().zip([-0.2f32, 0.2]) {
            let at = math::quat_rotate(rot, [side, 0.0, -0.3]);
            hand.active = 1;
            hand.pose = Pose { rot, pos: [HEAD[0] + at[0], 1.3, HEAD[2] + at[2]] };
        }
    }

    fn send(&mut self) -> Result<(), String> {
        // SAFETY: `Packet` is `repr(C)`, plain numbers, with no padding (376 bytes of fields).
        let bytes = unsafe { std::slice::from_raw_parts((&self.packet as *const Packet).cast::<u8>(), SIZE) };
        self.net.write_all(bytes).map_err(|e| format!("remote driver: {e}"))
    }

    fn aim(&mut self, hand: usize, at: [f32; 3]) {
        let p = &mut self.packet.hands[hand].pose;
        let look = math::quat_look([at[0] - p.pos[0], at[1] - p.pos[1], at[2] - p.pos[2]]);
        // The wrist makes up for the AIM ANGLE setting.
        p.rot = math::quat_mul(look, math::quat_axis_angle([1.0, 0.0, 0.0], -AIM_ANGLE_DEG.to_radians()));
    }

    fn wait(&mut self, ms: u64) -> Result<(), String> {
        self.send()?;
        std::thread::sleep(Duration::from_millis(ms));
        Ok(())
    }

    /// Waits for `screen` with its buttons laid out.
    fn reach(&mut self, screen: Screen) -> Result<Observed, String> {
        let t0 = Instant::now();
        loop {
            let seen = self.app.seen();
            if seen.screen == Some(screen) {
                return Ok(seen);
            }
            if t0.elapsed() > Duration::from_secs(20) {
                return Err(format!("never reached {screen:?}, still on {:?}", seen.screen));
            }
            self.wait(10)?;
        }
    }

    /// Points the right hand at a button and pulls the trigger.
    fn press(&mut self, screen: Screen, act: Act) -> Result<(), String> {
        self.reach(screen)?;
        self.wait(300)?; // panel placed, laser settled
        let seen = self.app.seen();
        let at = seen.buttons.iter().find(|b| b.0 == act).ok_or_else(|| format!("no {act:?} on {screen:?}"))?.1;
        self.aim(1, at);
        self.wait(200)?;
        self.packet.hands[1].trigger = 1.0;
        self.wait(120)?;
        self.packet.hands[1].trigger = 0.0;
        self.wait(120)
    }

    /// Plays for `secs` of running song.
    fn play(&mut self, secs: f64) -> Result<(), String> {
        self.plan = Default::default();
        self.last_clock = None;
        let t0 = Instant::now();
        let mut first = None;
        loop {
            let seen = self.app.seen();
            let now = mono_now_ns();
            if t0.elapsed().as_secs_f64() > secs + 20.0 {
                return Err(format!("song did not run for {secs} s (screen {:?}, clock {:?})", seen.screen, seen.clock));
            }
            let clock = seen.clock.filter(|_| seen.running);
            if let Some(c) = clock {
                if let Some((was, _)) = self.last_clock.filter(|l| l.0.epoch == c.epoch && l.0.origin == c.origin) {
                    let step = (c.song_frame(now) - was.song_frame(now)) as f64 * 1e3 / f64::from(RATE);
                    self.clock_step_ms = self.clock_step_ms.max(step.abs());
                }
                self.last_clock = Some((c, now));
                let from = *first.get_or_insert(now);
                self.hands(&seen, &c, now);
                if (now - from) as f64 / 1e9 > secs {
                    break;
                }
            }
            self.send()?;
            std::thread::sleep(Duration::from_millis(1));
        }
        for h in &mut self.packet.hands {
            h.trigger = 0.0;
        }
        self.wait(100)
    }

    /// Both hands at `now`: shoot what is due, aim at what comes next.
    fn hands(&mut self, seen: &Observed, clock: &Anchor, now: i64) {
        let ahead = clock.song_frame(now + 500 * MS);
        for m in &seen.marks {
            let late = clock.ns_for_song_frame(m.frame) < now - 20 * MS;
            if m.frame > ahead || late || self.shot.contains(&m.key) || self.plan.iter().flatten().any(|p| p.key == m.key) {
                continue;
            }
            // Free time each hand would have before this shot.
            let gap = |h: usize| self.plan[h].iter().map(|p| p.frame).max().map_or(i64::MAX, |f| m.frame - f);
            let h = match m.kind {
                NoteKind::Left => 0,
                NoteKind::Right => 1,
                _ if !seen.holds[0].is_empty() => 1,
                _ if !seen.holds[1].is_empty() => 0,
                _ => usize::from(gap(1) >= gap(0)),
            };
            self.plan[h].push(*m);
            self.plan[h].sort_by_key(|p| p.frame);
        }
        for h in 0..2 {
            let held = !seen.holds[h].is_empty();
            if let Some(m) = self.plan[h].first().copied() {
                if clock.ns_for_song_frame(m.frame) <= now {
                    self.aim(h, m.at);
                    self.packet.hands[h].trigger = 1.0;
                    self.busy[h] = (now + PULL_NS, now + FOLLOW_NS);
                    self.shot.push(m.key);
                    self.plan[h].remove(0);
                    continue;
                }
            }
            let follow = now < self.busy[h].1;
            if held && !follow {
                let frame = clock.song_frame(now);
                let i = seen.holds[h].partition_point(|p| p.0 <= frame).saturating_sub(1);
                self.aim(h, seen.holds[h][i].1);
                continue;
            }
            // A hold's head keeps the trigger down until the game shows the hold.
            if !held && now >= self.busy[h].0 && !(follow && self.packet.hands[h].trigger > 0.0 && self.keeps(seen, h)) {
                self.packet.hands[h].trigger = 0.0;
            }
            if !follow {
                if let Some(m) = self.plan[h].first().copied() {
                    self.aim(h, m.at);
                }
            }
        }
    }

    /// Whether `hand` just shot something the game has not judged yet.
    fn keeps(&self, seen: &Observed, _hand: usize) -> bool {
        self.shot.last().is_some_and(|k| seen.marks.iter().any(|m| m.key == *k))
    }

    /// Title to song, the menu button, the system taking focus, and out.
    pub fn session(&mut self, diff: Difficulty) -> Result<Report, String> {
        self.press(Screen::Title, Act::Play)?;
        self.press(Screen::SongSelect, Act::Diff(diff))?;
        self.face(HEAD_YAW_DEG);
        self.press(Screen::SongSelect, Act::Start)?;
        self.reach(Screen::Playing)?;
        self.play(14.0)?;
        let yaw_deg = self.app.seen().space.1.to_degrees();

        // The menu button pauses; RESUME counts back in.
        self.packet.hands[0].buttons[0][0] = 1;
        self.wait(150)?;
        self.packet.hands[0].buttons[0][0] = 0;
        self.press(Screen::Paused, Act::Resume)?;
        self.play(5.0)?;

        // Home button: Android pauses the activity, then brings it back.
        self.app.post(MainEvent::Pause);
        self.reach(Screen::Paused)?;
        self.wait(400)?;
        self.app.post(MainEvent::Resume {});
        self.press(Screen::Paused, Act::Resume)?;
        self.play(5.0)?;

        // Headphones out: the audio stream dies and is reopened on a worker.
        let epoch = self.app.seen().clock.map(|c| c.epoch);
        super::audio::unplug();
        self.press(Screen::Paused, Act::Resume)?;
        self.play(5.0)?;
        if self.app.seen().clock.map(|c| c.epoch) == epoch {
            return Err("the audio stream was not reopened".into());
        }

        // The right controller's battery gives out, and is changed. Its notes
        // of the second before the pause are missed: not the player's fault.
        let misses = self.app.seen().misses;
        self.packet.hands[1].active = 0;
        self.reach(Screen::Paused)?;
        self.packet.hands[1].active = 1;
        self.press(Screen::Paused, Act::Resume)?;
        self.play(3.0)?;

        let seen = self.app.seen();
        let mut ms: Vec<f64> = seen.errors.iter().map(|&e| e as f64 * 1e3 / f64::from(RATE)).collect();
        ms.sort_by(f64::total_cmp);
        Ok(Report {
            hits: ms.len(),
            misses,
            strays: seen.strays,
            ticks: seen.ticks,
            median_ms: ms.get(ms.len() / 2).copied().unwrap_or(0.0),
            worst_ms: ms.iter().fold(0.0, |w, e| if e.abs() > f64::abs(w) { *e } else { w }),
            yaw_deg,
            clock_step_ms: self.clock_step_ms,
        })
    }
}

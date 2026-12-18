//! Desktop driver for the whole [`App`]: an ideal audio device (a real
//! `Deck` rendered in lock-step, every frame presented at once), a 90 Hz
//! frame clock, a pointer that presses menu buttons and a perfect bot.
//!
//! Used by the `screenshot` binary to reach every screen through the real
//! menus and gameplay; it has no device dependencies and runs anywhere.

use std::sync::Arc;

use pulsefire_audio::{Mixer, SfxQueue};
use pulsefire_core::chart::{Hand, NoteKind};
use pulsefire_core::clock::Anchor;
use pulsefire_core::geom::Vec3;
use pulsefire_core::judge::TargetState;
use pulsefire_game::{Act, Profile, Screen};

use crate::app::{App, Host, Input, Shot};
use crate::game::{Cue, HandPose, Scene};
use crate::math;
use crate::transport::{Deck, Request, Transport};

pub const RATE: u32 = 48_000;
/// Audio frames per 90 Hz display frame.
pub const STEP: i64 = 533;
const NS_PER_FRAME: i64 = 1_000_000_000 / RATE as i64;
/// Right blaster position (it drives the menus).
pub const HAND: [f32; 3] = [0.2, 1.3, -0.3];
/// Left and right blaster positions.
pub const HANDS: [[f32; 3]; 2] = [[-0.2, 1.3, -0.3], HAND];
pub const HEAD: [f32; 3] = [0.0, 1.6, 0.0];

/// Host with an in-process deck; profile and replay saves stay in memory.
pub struct SimHost {
    pub transport: Arc<Transport>,
    pub deck: Deck,
    pub cues: usize,
    pub replays: Vec<(String, Vec<u8>)>,
}

impl Host for SimHost {
    fn post(&mut self, req: Request) -> u32 {
        self.transport.post(req)
    }
    fn cue(&mut self, _cue: Cue) {
        self.cues += 1;
    }
    fn save_profile(&mut self, _p: &Profile) {}
    fn volumes(&mut self, _m: f32, _s: f32) {}
    fn lowpass(&mut self, _hz: f32, _ms: f32) {}
    fn save_replay(&mut self, name: &str, encode: crate::app::ReplayWriter) {
        self.replays.push((name.to_string(), encode()));
    }
    fn replay_reader(&mut self, name: &str) -> crate::app::ReplayReader {
        let bytes = self.replays.iter().rev().find(|(n, _)| n == name).map(|(_, b)| b.clone());
        Box::new(move || bytes)
    }
}

pub struct Driver {
    pub app: App,
    pub host: SimHost,
    pub scene: Scene,
    /// Display clock, CLOCK_MONOTONIC-like nanoseconds.
    pub t_ns: i64,
    /// Per-hand aim directions used for the last frame (the right one
    /// points at menus).
    pub aim: [[f32; 3]; 2],
    held: [bool; 2],
    buf: Vec<f32>,
    /// Bot shots judged Stray, with the targets around them (diagnostics).
    pub strays: Vec<String>,
    /// Holds the bot broke, with the hold and the shots of that frame.
    pub breaks: Vec<String>,
}

impl Driver {
    /// A driver whose song bank has every song ready.
    pub fn new(profile: Profile) -> Driver {
        let transport = Arc::new(Transport::default());
        let deck = Deck::new(Mixer::new(RATE, Arc::new(SfxQueue::new())), transport.clone());
        let mut app = App::new(profile, RATE);
        app.wait_for_songs();
        Driver {
            app,
            host: SimHost { transport, deck, cues: 0, replays: Vec::new() },
            scene: Scene::default(),
            t_ns: 1_000_000_000,
            aim: [[0.0, -0.1, -1.0]; 2],
            held: [false; 2],
            buf: vec![0.0; 2 * STEP as usize],
            strays: Vec::new(),
            breaks: Vec::new(),
        }
    }

    pub fn screen(&self) -> Screen {
        self.app.screen()
    }

    /// Advance one 90 Hz frame and run the app; `aim` moves the right hand
    /// (the left keeps its last aim).
    pub fn step(&mut self, shots: &[Shot], aim: Option<[f32; 3]>) {
        self.step_hands(shots, [None, aim]);
    }

    /// Advance one 90 Hz frame with per-hand aims (None keeps the last one).
    pub fn step_hands(&mut self, shots: &[Shot], aim: [Option<[f32; 3]>; 2]) {
        self.host.deck.render(&mut self.buf);
        self.t_ns += STEP * NS_PER_FRAME;
        let presented = self.host.deck.mixer.stream_frame();
        let clock = self
            .host
            .transport
            .origin_at(presented - 1)
            .map(|o| (Anchor { epoch: 1, frame: presented, ns: self.t_ns, origin: o.origin, rate: RATE }, o.gen));
        for h in 0..2 {
            if let Some(a) = aim[h] {
                self.aim[h] = a;
            }
        }
        let hands = [0, 1].map(|h| HandPose { pos: HANDS[h], rot: math::quat_look(self.aim[h]), valid: true });
        let input = Input {
            t: self.t_ns as f64 / 1e9,
            now_ns: self.t_ns,
            display_ns: self.t_ns,
            head: HEAD,
            yaw: 0.0,
            hands,
            shots,
            held: self.held,
            clock,
            ..Default::default()
        };
        self.app.frame(&input, &mut self.host, &mut self.scene);
    }

    /// Idle `frames` display frames, aim unchanged.
    pub fn idle(&mut self, frames: usize) {
        for _ in 0..frames {
            self.step(&[], None);
        }
    }

    /// Aim at button `act` of the current screen (hover only).
    pub fn point(&mut self, act: Act) -> [f32; 3] {
        self.step(&[], None); // layout current
        let fe = &self.app.fe;
        let b = fe
            .layout()
            .buttons
            .iter()
            .find(|b| b.act == act)
            .unwrap_or_else(|| panic!("no {act:?} on {:?}", fe.screen()));
        let w = fe.pose().to_world(Vec3 { x: b.rect.x, y: b.rect.y, z: 0.0 });
        let aim = [w.x - HAND[0], w.y - HAND[1], w.z - HAND[2]];
        self.step(&[], Some(aim));
        aim
    }

    /// Point at button `act` and pull the right trigger.
    pub fn press(&mut self, act: Act) {
        let aim = self.point(act);
        let shot = Shot { hand: 1, pose: HandPose { pos: HAND, rot: math::quat_look(aim), valid: true }, mono_ns: self.t_ns };
        self.step(&[shot], Some(aim));
    }

    /// Tutorial step 1: shoot the big target ahead, then wait out its burst
    /// (the lessons start right after).
    pub fn shoot_start_target(&mut self) {
        self.step(&[], None); // placed in front of the head
        let Some(c) = self.app.start_target() else { return };
        let aim = [c[0] - HAND[0], c[1] - HAND[1], c[2] - HAND[2]];
        let shot = Shot { hand: 1, pose: HandPose { pos: HAND, rot: math::quat_look(aim), valid: true }, mono_ns: self.t_ns };
        self.step(&[shot], Some(aim));
        self.idle(50);
    }

    /// One frame of a perfect player: shoots every note due this frame at
    /// its exact time (pulse notes with a free hand), keeps holds pressed and each
    /// hand's aim on its own hold cursor.
    pub fn bot_step(&mut self) {
        let mut shots = Vec::new();
        let mut why: Vec<String> = Vec::new();
        let mut aim = [None; 2];
        self.held = [false; 2];
        if let Some((play, gen, _)) = self.app.running() {
            let presented = self.host.deck.mixer.stream_frame() + STEP;
            if let Some(o) = self.host.transport.origin_at(presented - 1).filter(|o| o.gen == gen) {
                let now = presented - o.origin;
                let j = &play.judge;
                // Hands busy this frame: holding, or already shooting.
                let mut busy = [Hand::Left, Hand::Right].map(|h| j.active_hold(h).is_some());
                for (i, t) in j.targets().iter().enumerate() {
                    if t.frame <= now && t.frame > now - STEP && j.state(i) == TargetState::Pending && t.kind != NoteKind::Mine {
                        let c = j.position(t, t.frame);
                        // Pulse (Any) notes go to a free hand, right first.
                        let hand = match t.kind {
                            NoteKind::Left => 0,
                            NoteKind::Right => 1,
                            _ if busy[1] && !busy[0] => 0,
                            _ => 1,
                        };
                        why.push(format!("hand{hand} <- #{} {:?} {:?} @{} (busy {busy:?})", t.id, t.kind, t.role, t.frame));
                        busy[hand] = true;
                        let o = HANDS[hand];
                        let d = [c.x - o[0], c.y - o[1], c.z - o[2]];
                        let ns = self.t_ns + STEP * NS_PER_FRAME - (now - t.frame) * NS_PER_FRAME;
                        shots.push(Shot { hand, pose: HandPose { pos: o, rot: math::quat_look(d), valid: true }, mono_ns: ns });
                        self.held[hand] = true;
                        aim[hand] = Some(d);
                    }
                }
                for (h, hand) in [Hand::Left, Hand::Right].into_iter().enumerate() {
                    if let Some(i) = j.active_hold(hand) {
                        self.held[h] = true;
                        if aim[h].is_none() {
                            let c = j.hold_cursor(&j.holds()[i], now);
                            let o = HANDS[h];
                            aim[h] = Some([c.x - o[0], c.y - o[1], c.z - o[2]]);
                        }
                    }
                }
            }
        }
        self.step_hands(&shots, aim);
        // A perfect bot should never stray: log context for any that happen.
        if let Some((play, _, _)) = self.app.running() {
            for o in play.outcomes().iter().filter(|o| o.judgement == pulsefire_core::judge::Judgement::Stray) {
                let near: Vec<String> = play
                    .judge
                    .targets()
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| (t.frame - o.frame).abs() < i64::from(RATE) / 4)
                    .map(|(i, t)| format!("#{} {:?} {:?} sub{} @{} {:?}", t.id, t.kind, t.role, t.sub, t.frame - o.frame, play.judge.state(i)))
                    .collect();
                let mine: Vec<String> = shots.iter().map(|s| format!("hand{} @{}", s.hand, s.mono_ns)).collect();
                self.strays.push(format!("stray {:?} at {} shots {mine:?} near {near:?}", o.hand, o.frame));
            }
            for o in play.outcomes().iter().filter(|o| o.part == pulsefire_core::judge::Part::Break) {
                let hold = play.judge.holds().iter().find(|h| Some(h.id) == o.note_id);
                let span = hold.map(|h| format!("start {} release_ok {} end {}", h.start, h.release_ok, h.end));
                self.breaks.push(format!("break #{:?} {:?} at {} ({span:?}); shots {why:?}", o.note_id, o.hand, o.frame));
            }
        }
    }

    /// Run the bot until `done` holds or `max_frames` pass; returns frames run.
    pub fn bot_until(&mut self, max_frames: usize, mut done: impl FnMut(&Driver) -> bool) -> usize {
        let mut n = 0;
        while n < max_frames && !done(self) {
            self.bot_step();
            n += 1;
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn driver_reaches_menus_and_the_bot_plays_without_misses() {
        let mut d = Driver::new(Profile::default());
        d.idle(5);
        assert_eq!(d.screen(), Screen::Title);
        d.press(Act::Settings);
        assert_eq!(d.screen(), Screen::Settings);
        d.press(Act::Back);
        assert_eq!(d.screen(), Screen::Title);
        d.press(Act::Tutorial);
        d.shoot_start_target();
        assert_eq!(d.screen(), Screen::Playing);
        // Attempts replace the play, so track the best and worst seen.
        let (mut perfect, mut miss) = (0, 0);
        d.bot_until(90 * 15, |d| {
            if let Some((p, _, _)) = d.app.running() {
                perfect = perfect.max(p.score.perfect);
                miss = miss.max(p.score.miss);
            }
            false
        });
        assert!(perfect > 0, "bot hit the first lesson targets");
        assert_eq!(miss, 0, "perfect bot misses nothing");
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    /// The trigger pull that presses PLAY/TUTORIAL/RETRY belongs to the menu:
    /// it must not be judged (as a stray) by the run it starts.
    #[test]
    fn the_button_press_that_starts_a_run_is_not_a_stray() {
        let mut d = Driver::new(Profile::default());
        d.idle(5);
        d.press(Act::Tutorial);
        d.shoot_start_target();
        let mut first = None;
        for f in 0..90 * 3 {
            if let Some((p, gen, last)) = d.app.running() {
                if p.score.stray > 0 && first.is_none() {
                    first = Some((f, gen, last, p.outcomes().to_vec()));
                }
            }
            d.idle(1);
        }
        assert!(first.is_none(), "stray after the start press: {first:?}");
    }
}

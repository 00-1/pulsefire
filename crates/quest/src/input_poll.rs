//! Trigger polling faster than the display (experiment, off by default).
//!
//! The frame loop syncs OpenXR actions once per frame, so a press waits up to
//! a frame (11 ms at 90 Hz) before anything can answer it. With
//! `adb shell setprop debug.pulsefire.input poll4` (or `poll2`) a thread owns
//! `xrSyncActions` and every button read, syncs each 4 (2) ms, answers a live
//! shot with its click at once and hands the timed edges to the next frame,
//! which judges each edge at its converted time or, in practice without
//! clock conversion, at the sync that observed it.
//!
//! Whether the Quest runtime refreshes button state between frames is not
//! documented. Compare press phases with poll coverage and edge->sync
//! timings (docs/research/astra-20261218-2000.md).
//!
//! This module is the pure part: per-hand gates and edge queues behind a
//! mutex the thread never holds across a runtime call.

use std::collections::VecDeque;

#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
use crate::game::HandPose;
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
use openxr::SpaceLocationFlags as Flags;
use crate::trigger::{Edges, FireMode, Sample, Trigger};
use pulsefire_game::Screen;

/// Edges kept per hand while no frame drains them.
const MAX_EVENTS: usize = 32;
/// Frame phase bins for the fresh/latched check.
pub const PHASES: usize = 8;

/// `debug.pulsefire.input`: the sync period in ms, or None for one sync per
/// frame (unset or anything else).
pub fn period_ms(value: &[u8]) -> Option<u64> {
    match value {
        b"poll2" => Some(2),
        b"poll4" => Some(4),
        _ => None,
    }
}

/// What the frame loop wants from the thread this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Config {
    /// Input counts (focused, resumed, headset on).
    pub live: bool,
    pub fire: FireMode,
    /// Our own fire point (SETTINGS > PULL); the thread applies it.
    pub point: Option<f32>,
    /// A press now is a shot in a running song: click at once.
    pub click: bool,
    pub xr_to_mono: Option<i64>,
}

/// Capture the clock mapping before entering xrSyncActions. The frame
/// thread can refresh it while the runtime call is in flight.
#[derive(Clone, Copy)]
pub struct Poll {
    pub config: Config,
    pub epoch: u32,
}

/// One hand's action states after one sync.
#[derive(Clone, Copy, Default)]
pub struct Raw {
    pub trigger: Option<Sample>,
    pub grip: Option<Sample>,
    /// Pressed since the last sync: when, in raw XrTime.
    pub confirm: Option<i64>,
    pub confirm_down: bool,
    pub back: Option<i64>,
    pub menu: bool,
    pub stick: [f32; 2],
}

/// A press in raw XrTime, when the thread saw it (monotonic ns) and whether
/// it has already clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press {
    pub edge: i64,
    pub seen_ns: i64,
    pub clicked: bool,
    pub xr_to_mono: Option<i64>,
}

/// Whether a located pose is made of numbers, whatever its flags say. One
/// that is not would fire a shot nobody can judge and leave a replay that
/// never loads.
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
pub(crate) fn usable(p: HandPose) -> bool {
    p.pos.iter().chain(&p.rot).all(|c| c.is_finite()) && p.rot.iter().any(|c| *c != 0.0)
}

impl Press {
    /// Prefer the edge. If history is missing, try one closer observation
    /// before using the predicted hand. Use the offset from this poll even
    /// if the frame thread has since acquired a different clock mapping.
    /// Rotation and position can lose validity independently. Take each
    /// from the earliest valid sample, including inferred (untracked) data.
    #[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
    pub(crate) fn aim(self, display: i64, predicted: (HandPose, Flags), locate: impl FnMut(i64) -> Option<(HandPose, Flags)>) -> HandPose {
        let sync = self.xr_to_mono.and_then(|o| self.seen_ns.checked_sub(o));
        let times = [Some(self.edge), sync.filter(|&t| t > self.edge && t < display)];
        let history = times.into_iter().flatten().filter(|&t| t > 0).filter_map(locate);
        let (mut pos, mut rot) = (None, None);
        for (pose, flags) in history.chain([predicted]) {
            if flags.contains(Flags::POSITION_VALID) {
                pos.get_or_insert(pose.pos);
            }
            if flags.contains(Flags::ORIENTATION_VALID) {
                rot.get_or_insert(pose.rot);
            }
            if let (Some(pos), Some(rot)) = (pos, rot) {
                return HandPose { pos, rot, valid: true };
            }
        }
        HandPose { pos: pos.unwrap_or_default(), rot: rot.unwrap_or(crate::math::QUAT_ID), valid: false }
    }

    pub fn mono_ns(self) -> i64 {
        crate::xr_clock::mono_ns(self.edge, self.xr_to_mono, self.seen_ns)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    Press(Press),
    Release(i64),
}

/// One frame's input: at most one press and one later release per hand.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameInput {
    pub press: [Option<Press>; 2],
    /// CLOCK_MONOTONIC at release, resolved before queueing.
    pub release: [Option<i64>; 2],
    pub held: [bool; 2],
    pub confirm_held: bool,
    pub synced_ns: i64,
    /// A trigger disappeared while down, possibly between frames.
    pub lost_hold: bool,
    /// Latest press since the last frame, CLOCK_MONOTONIC. The frame decides
    /// whether its panel was already on screen.
    pub confirm: Option<i64>,
    pub back: Option<i64>,
    pub menu: bool,
    pub stick: [f32; 2],
    /// Edge times moved by [`Edges::sane`].
    pub clamped: u32,
}

/// Counters since the last report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub rejected: u32,
    pub syncs: u32,
    pub sync_us_max: u32,
    pub sync_us_sum: u64,
    /// Live syncs and observed presses per eighth of a frame, all session.
    pub polls: [u32; PHASES],
    pub phase: [u32; PHASES],
}

#[derive(Default)]
struct HandState {
    gate: Trigger,
    rejected_until_up: bool,
    events: VecDeque<Event>,
    /// State after the last event a frame took.
    held: bool,
}

/// State shared by the poll thread and the frame loop.
#[derive(Default)]
pub struct Shared {
    cfg: Config,
    /// Bumps whenever the gates reset: a sync started before is discarded.
    epoch: u32,
    hands: [HandState; 2],
    buttons: FrameInput,
    confirm: crate::lifecycle::ConfirmHold,
    last_sync_xr: Option<i64>,
    frame_ns: i64,
    period_ns: i64,
    report: Report,
}

impl Shared {
    /// Frame loop, once per frame before [`Shared::take`]. `reset` asks for a
    /// release before the next press, as a focus change does.
    pub fn configure(&mut self, cfg: Config, reset: bool, frame_ns: i64, period_ns: i64) {
        if reset || cfg.live != self.cfg.live || cfg.fire != self.cfg.fire || cfg.point != self.cfg.point {
            self.epoch = self.epoch.wrapping_add(1);
            for h in &mut self.hands {
                h.gate.reset();
                h.rejected_until_up = false;
                h.events.clear();
                h.held = false;
            }
            self.buttons = FrameInput::default();
            self.confirm = Default::default();
            self.last_sync_xr = None;
        }
        self.cfg = cfg;
        self.frame_ns = frame_ns;
        self.period_ns = period_ns;
    }

    /// Stop polling before the main thread blocks in xrWaitFrame.
    /// Invalidate queued presses and reads already inside xrSyncActions.
    pub fn suspend(&mut self) {
        self.configure(Config::default(), true, 0, 0);
    }

    /// A trigger waiting behind a release belongs to the old capture
    /// (play, WATCH or a calibration test). Its menu may share the screen.
    /// Invalidate even a poll still inside xrSyncActions. The next frame
    /// re-enables polling with fresh gates, just as after a focus change.
    /// A clock gap only silences early clicks and keeps every timed edge.
    pub fn finish_frame(&mut self, before: Option<Screen>, after: Option<Screen>, click: bool) {
        if before.is_some() && before != after {
            self.suspend();
        } else {
            self.cfg.click = click;
        }
    }

    /// Poll thread: what to read, and the epoch to hand back to `apply`.
    pub fn start(&self) -> Poll {
        Poll { config: self.cfg, epoch: self.epoch }
    }

    /// Poll thread: one sync's states, read at `synced_ns`. `click(hand)`
    /// runs for each press that should sound now and returns whether it did.
    pub fn apply(&mut self, poll: Poll, raw: [Raw; 2], synced_ns: i64, sync_us: u32, mut click: impl FnMut(usize) -> bool) {
        self.report.syncs += 1;
        self.report.sync_us_max = self.report.sync_us_max.max(sync_us);
        self.report.sync_us_sum += u64::from(sync_us);
        if poll.epoch != self.epoch || !self.cfg.live {
            return;
        }
        self.buttons.synced_ns = synced_ns;
        let phase = (self.period_ns > 0).then(|| {
            let p = (synced_ns - self.frame_ns).rem_euclid(self.period_ns);
            let bin = ((p * PHASES as i64) / self.period_ns) as usize;
            self.report.polls[bin] += 1;
            bin
        });
        let xr_to_mono = poll.config.xr_to_mono;
        let sync_xr = xr_to_mono.map(|o| synced_ns - o);
        // Either hand can pause. Match the frame path's menu check even
        // if the shot is on the first hand and Menu on the second.
        // The frame thread can still be stuck inside xrWaitFrame. Once
        // the stall limit passes, leave the decision to that thread.
        let click_live = self.cfg.click && synced_ns.saturating_sub(self.frame_ns) <= crate::lifecycle::STALL_NS
            && !self.buttons.menu && !raw.iter().any(|r| r.menu);
        let mut stick = [0.0f32; 2];
        for (h, r) in raw.iter().enumerate() {
            let hand = &mut self.hands[h];
            let sample = self.cfg.fire.sample(r.trigger, r.grip, hand.gate.down());
            self.buttons.lost_hold |= sample.is_none() && hand.gate.down();
            if hand.rejected_until_up && sample.is_some_and(|s| !s.down) {
                hand.rejected_until_up = false;
            }
            let mut e: Edges = hand.gate.sync_edges(sample);
            if hand.rejected_until_up {
                hand.gate.reset();
                e = Edges::default();
            }
            if let Some(now) = sync_xr {
                let (sane, moved) = e.sane(self.last_sync_xr, now);
                self.buttons.clamped += moved;
                e = sane;
            }
            // One sync reports one change, so at most one of these is set.
            if let Some(edge) = e.press {
                // Reserve room for the release even if the frame loop stalls.
                if hand.events.len() + 2 <= MAX_EVENTS {
                    let clicked = click_live && click(h);
                    hand.events.push_back(Event::Press(Press { edge, seen_ns: synced_ns, clicked, xr_to_mono }));
                } else {
                    self.report.rejected += 1;
                    hand.rejected_until_up = true;
                    hand.gate.reset();
                }
                if let Some(bin) = phase {
                    self.report.phase[bin] += 1;
                }
            }
            if let Some(edge) = e.release {
                if hand.events.len() < MAX_EVENTS {
                    hand.events.push_back(Event::Release(crate::xr_clock::mono_ns(edge, xr_to_mono, synced_ns)));
                }
            }
            self.confirm.sync(h, r.confirm.is_some(), r.confirm_down);
            let pressed = |t| crate::trigger::press_ns(t, xr_to_mono, self.last_sync_xr, synced_ns);
            self.buttons.confirm = self.buttons.confirm.max(r.confirm.map(pressed));
            self.buttons.back = self.buttons.back.max(r.back.map(pressed));
            self.buttons.menu |= r.menu;
            if r.stick[0].hypot(r.stick[1]) > stick[0].hypot(stick[1]) {
                stick = r.stick;
            }
        }
        self.buttons.stick = stick;
        self.last_sync_xr = sync_xr;
    }

    /// Frame loop: this frame's input. Per hand a press and then a release
    /// may come together (a tap inside one frame). A press after a release
    /// waits for the next frame, since the game settles a frame's press
    /// before its release; its edge time is kept, so it is judged the same.
    pub fn take(&mut self) -> FrameInput {
        let mut out = self.buttons;
        if out.menu {
            self.cfg.click = false;
        }
        out.confirm_held = self.confirm.held();
        self.buttons = FrameInput { synced_ns: out.synced_ns, stick: out.stick, ..FrameInput::default() };
        for (h, hand) in self.hands.iter_mut().enumerate() {
            if let Some(&Event::Press(p)) = hand.events.front() {
                hand.events.pop_front();
                out.press[h] = Some(p);
                hand.held = true;
            }
            if let Some(&Event::Release(r)) = hand.events.front() {
                hand.events.pop_front();
                out.release[h] = Some(r);
                hand.held = false;
            }
            if hand.events.is_empty() {
                // Also covers a hand that went inactive without an edge.
                hand.held = hand.gate.down();
            }
            out.held[h] = hand.held;
        }
        out
    }

    /// Sync counters since the last call; the phase counts accumulate.
    pub fn report(&mut self) -> Report {
        let r = self.report;
        self.report = Report { polls: r.polls, phase: r.phase, ..Report::default() };
        r
    }
}

impl Report {
    pub fn log_line(&self, period_ms: u64) -> String {
        let mean = self.sync_us_sum / u64::from(self.syncs.max(1));
        format!(
            "input poll {period_ms} ms: syncs {} sync mean {mean} max {} us | presses by frame phase {:?} | polls {:?} | rejected {}",
            self.syncs, self.sync_us_max, self.phase, self.polls, self.rejected
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn complete(pose: HandPose) -> (HandPose, Flags) {
        (pose, Flags::POSITION_VALID | Flags::ORIENTATION_VALID)
    }

    const MS: i64 = 1_000_000;
    const UP: Sample = Sample { down: false, changed: false, last_change_time: 0 };

    #[test]
    fn a_hand_located_nowhere_is_not_usable() {
        let good = HandPose { pos: [0.2, 1.3, -0.3], rot: [0.0, 0.0, 0.0, 1.0], valid: true };
        assert!(usable(good));
        for bad in [f32::NAN, f32::INFINITY] {
            for i in 0..7 {
                let mut p = good;
                if i < 3 { p.pos[i] = bad } else { p.rot[i - 3] = bad }
                assert!(!usable(p), "{i}");
            }
        }
        assert!(!usable(HandPose { rot: [0.0; 4], ..good }), "turned no way at all");
    }

    #[test]
    fn missing_history_on_a_500_degree_per_second_swing() {
        let hand = |t| HandPose {
            valid: true,
            rot: crate::math::quat_axis_angle([0., 1., 0.], ((t - 100 * MS) as f32 * 5e-7).to_radians()),
            ..HandPose::default()
        };
        let press = Press { edge: 100 * MS, seen_ns: 604 * MS, xr_to_mono: Some(500 * MS), clicked: false };
        let display = 120 * MS;
        let predicted = hand(display);
        let error = |p: HandPose| p.forward()[0].abs().asin().to_degrees();
        assert!((error(predicted) - 10.).abs() < 0.001);
        let recovered = press.aim(display, complete(predicted), |t| (t > press.edge).then(|| complete(hand(t))));
        assert!((error(recovered) - 2.).abs() < 0.001);
        let exact = press.aim(display, complete(predicted), |t| {
            assert_eq!(t, press.edge);
            Some(complete(hand(t)))
        });
        assert_eq!(error(exact), 0.);
    }

    #[test]
    fn failed_locates_never_repeat_or_guess_an_epoch() {
        let p = Press { edge: 100, seen_ns: 604, xr_to_mono: Some(500), clicked: false };
        for (offset, calls) in [(None, 1), (Some(504), 1), (Some(484), 1), (Some(500), 2)] {
            let mut n = 0;
            let pose = Press { xr_to_mono: offset, ..p }.aim(120, complete(HandPose { valid: true, ..HandPose::default() }), |_| {
                n += 1;
                Some(Default::default())
            });
            assert!(pose.valid);
            assert_eq!(n, calls);
        }
    }

    #[test]
    fn edge_rotation_survives_position_loss_without_creating_a_shot_from_nothing() {
        let p = Press { edge: 100, seen_ns: 104, xr_to_mono: Some(0), clicked: false };
        let edge = HandPose { rot: [0., 0., 0., 1.], ..HandPose::default() };
        let sync = HandPose { valid: true, pos: [1., 2., 3.], ..edge.tilted(10.) };
        let display = HandPose { pos: [2., 3., 4.], ..sync.tilted(10.) };
        let edge_only = (edge, Flags::ORIENTATION_VALID);
        let ray = p.aim(120, complete(display), |t| Some(if t == 100 { edge_only } else { complete(sync) }));
        assert_eq!((ray.valid, ray.pos, ray.rot), (true, sync.pos, edge.rot));
        let ray = p.aim(120, complete(display), |_| Some(edge_only));
        assert_eq!((ray.pos, ray.rot), (display.pos, edge.rot));
        assert!(!p.aim(120, Default::default(), |_| Some(edge_only)).valid);

        let origin = (HandPose { valid: false, ..sync }, Flags::POSITION_VALID);
        let ray = p.aim(120, origin, |_| Some(edge_only));
        assert_eq!((ray.valid, ray.pos, ray.rot), (true, sync.pos, edge.rot));
        let ray = p.aim(120, complete(display), |t| Some(if t == 100 { origin } else { edge_only }));
        assert_eq!((ray.valid, ray.pos, ray.rot), (true, sync.pos, edge.rot));
        assert!(!p.aim(120, origin, |_| Some(origin)).valid);
    }

    fn cfg() -> Config {
        Config { live: true, fire: FireMode::Trigger, point: None, click: true, xr_to_mono: Some(0) }
    }

    fn left(s: Sample) -> [Raw; 2] {
        [Raw { trigger: Some(s), ..Raw::default() }, Raw { trigger: Some(UP), ..Raw::default() }]
    }

    fn edge(down: bool, t: i64) -> [Raw; 2] {
        left(Sample { down, changed: true, last_change_time: t })
    }

    /// Live, armed, at 1000 ms.
    fn armed() -> Shared {
        let mut s = Shared::default();
        s.configure(cfg(), false, 1000 * MS, 8 * MS);
        let e = s.start();
        s.apply(e, left(UP), 1000 * MS, 50, |_| panic!("no press"));
        s
    }

    #[test]
    fn delayed_both_uses_first_crossing_for_aim_and_clicks_once_on_receipt() {
        use crate::trigger::{Analog, FireReader};

        let mut s = Shared::default();
        let cfg = Config { fire: FireMode::Both, point: Some(0.25), xr_to_mono: Some(30 * MS), ..cfg() };
        s.configure(cfg, false, 1030 * MS, 8 * MS);
        let epoch = s.start();
        let mut reader = FireReader::default();
        let mut clicks = 0;
        // Trigger crosses at 1004, grip at 1005. Their final readings
        // arrive together in reverse timestamp order, after a repeat.
        for (now, value, stamps) in [
            (1000, 0.0, [990, 990]),
            (1006, 0.125, [1000, 1003]),
            (1008, 0.125, [1000, 1003]),
            (1010, 0.375, [1008, 1007]),
            (1012, 0.375, [1008, 1007]),
            // Both pass 15% halfway through their falling segments.
            // Grip crosses last (1021), though trigger reports later.
            (1020, 0.225, [1016, 1019]),
            (1024, 0.225, [1016, 1019]),
            (1026, 0.075, [1024, 1023]),
        ] {
            let analog = stamps.map(|t| Some(Analog { value, last_change_time: t * MS }));
            let ([trigger, grip], _) = reader.read(cfg.point, [None; 2], analog, Some(now * MS));
            let raw = Raw { trigger, grip, ..Raw::default() };
            s.apply(epoch, [raw, Raw::default()], (now + 30) * MS, 50, |hand| {
                assert_eq!((hand, now), (0, 1010));
                clicks += 1;
                true
            });
        }
        let input = s.take();
        let press = input.press[0].unwrap();
        assert_eq!((press.edge, press.seen_ns), (1004 * MS, 1040 * MS));
        assert_eq!((clicks, press.clicked, input.clamped), (1, true, 0));
        assert!((input.release[0].unwrap() - 1051 * MS).abs() < 10);
        assert!(s.take().press[0].is_none());
    }

    #[test]
    fn every_queued_edge_keeps_its_sync_across_clock_recovery() {
        for offset in [None, Some(-9_000 * MS)] {
            let mut s = Shared::default();
            s.configure(Config { xr_to_mono: offset, ..cfg() }, false, 1000 * MS, 11 * MS);
            let poll = s.start();
            s.apply(poll, left(UP), 1000 * MS, 50, |_| panic!("up"));
            s.apply(poll, edge(true, 10_001 * MS), 1004 * MS, 50, |_| true);
            // The frame thread acquires a mapping while the release
            // is in flight. Even the queued press still uses its own.
            s.configure(Config { xr_to_mono: Some(-8_999 * MS), ..cfg() }, false, 1006 * MS, 11 * MS);
            s.apply(poll, edge(false, 10_005 * MS), 1008 * MS, 50, |_| panic!("up"));
            s.apply(s.start(), edge(true, 10_009 * MS), 1012 * MS, 50, |_| true);
            let first = s.take();
            let p = first.press[0].unwrap();
            assert_eq!(p.edge, 10_001 * MS, "raw XR pose time");
            assert_eq!(p.mono_ns(), if offset.is_some() { 1001 * MS } else { 1004 * MS });
            assert_eq!(first.release[0], Some(if offset.is_some() { 1005 * MS } else { 1008 * MS }));
            assert!(!first.held[0] && p.clicked);
            assert_eq!(s.take().press[0].unwrap().mono_ns(), 1010 * MS);
            assert!(s.take().press[0].is_none());
        }
    }

    #[test]
    fn missing_anchor_silences_early_clicks_without_losing_shots() {
        let mut s = armed();
        let epoch = s.start();
        s.finish_frame(Some(Screen::Playing), Some(Screen::Playing), false);
        s.apply(epoch, edge(true, 1002 * MS), 1004 * MS, 50, |_| panic!("gap"));
        assert!(!s.take().press[0].unwrap().clicked);
    }

    #[test]
    fn menu_on_either_hand_silences_shots_until_the_frame_decides() {
        for hand in 0..2 {
            let mut s = armed();
            let p = s.start();
            let mut raw = edge(true, 1002 * MS);
            raw[hand].menu = true;
            s.apply(p, raw, 1004 * MS, 50, |_| panic!("Menu and fire"));
            s.apply(p, edge(false, 1006 * MS), 1008 * MS, 50, |_| false);
            s.apply(p, edge(true, 1010 * MS), 1012 * MS, 50, |_| panic!("pending Menu"));
            let f = s.take();
            assert!(f.menu && !f.press[0].unwrap().clicked);
            assert!(!s.start().config.click);
        }
    }

    #[test]
    fn buffered_and_in_flight_shots_cannot_select_a_new_panel() {
        for before in [Screen::Playing, Screen::Replay, Screen::Calibrate] {
            let mut s = armed();
            let p = s.start();
            for (t, down) in [(1004, true), (1008, false), (1012, true)] {
                s.apply(p, edge(down, t * MS), t * MS, 50, |_| true);
            }
            let first = s.take();
            assert!(first.press[0].unwrap().clicked && first.release[0].is_some());
            // Includes an automatic pause, without a Menu button edge.
            s.finish_frame(Some(before), None, false);
            let menu = Config { click: false, ..cfg() };
            s.configure(menu, false, 1015 * MS, 11 * MS);
            let mut stale = edge(false, 1016 * MS);
            stale[1].back = Some(1016 * MS);
            s.apply(p, stale, 1016 * MS, 50, |_| panic!("old poll"));
            let fresh = s.start();
            s.apply(fresh, edge(true, 1012 * MS), 1020 * MS, 50, |_| panic!("held"));
            let f = s.take();
            assert!(f.press[0].is_none() && f.back.is_none());
            s.apply(fresh, edge(false, 1023 * MS), 1024 * MS, 50, |_| false);
            assert!(s.take().press[0].is_none());
            s.apply(fresh, edge(true, 1027 * MS), 1028 * MS, 50, |_| panic!("menu click"));
            assert_eq!(s.take().press[0].unwrap().edge, 1027 * MS);
        }
    }

    #[test]
    fn overflow_keeps_complete_taps_and_rejects_silent_press_until_release() {
        let mut s = armed();
        let epoch = s.start();
        for i in 1..=MAX_EVENTS {
            let t = (1000 + i as i64) * MS;
            s.apply(epoch, edge(i % 2 == 1, t), t, 50, |_| true);
        }
        let t = (1001 + MAX_EVENTS as i64) * MS;
        s.apply(epoch, edge(true, t), t, 50, |_| panic!("overflow"));
        assert_eq!(s.report().rejected, 1);
        for _ in 0..MAX_EVENTS / 2 {
            let f = s.take();
            assert!(f.press[0].unwrap().clicked && f.release[0].is_some());
        }
        s.apply(epoch, left(Sample { down: true, changed: false, last_change_time: t }), t + MS / 2, 50, |_| panic!("held"));
        assert!(!s.take().held[0]);
        s.apply(epoch, edge(false, t + MS), t + MS, 50, |_| panic!("release"));
        s.apply(epoch, edge(true, t + 2 * MS), t + 2 * MS, 50, |_| true);
        assert!(s.take().press[0].unwrap().clicked);
    }

    #[test]
    fn property_values() {
        assert_eq!(period_ms(b"poll4"), Some(4));
        assert_eq!(period_ms(b"poll2"), Some(2));
        for v in [&b""[..], b"frame", b"poll", b"poll0", b"poll4 "] {
            assert_eq!(period_ms(v), None);
        }
    }

    #[test]
    fn stale_frame_leaves_the_click_to_the_next_frame() {
        let mut s = armed();
        let t = 1000 * MS + crate::lifecycle::STALL_NS + 1;
        s.apply(s.start(), edge(true, t), t, 50, |_| panic!("click during a display stall"));
        assert!(!s.take().press[0].unwrap().clicked);
    }

    #[test]
    fn press_clicks_at_once_and_reaches_the_next_frame_once() {
        let mut s = armed();
        let e = s.start();
        let mut clicks = vec![];
        s.apply(e, edge(true, 1002 * MS), 1004 * MS, 50, |h| {
            clicks.push(h);
            true
        });
        // Still down on the next sync: no second edge.
        s.apply(e, left(Sample { down: true, changed: false, last_change_time: 1002 * MS }), 1008 * MS, 50, |_| panic!("one click"));
        assert_eq!(clicks, [0]);
        let f = s.take();
        assert_eq!(f.press, [Some(Press { edge: 1002 * MS, seen_ns: 1004 * MS, clicked: true, xr_to_mono: Some(0) }), None]);
        assert_eq!((f.release, f.held), ([None; 2], [true, false]));
        let f = s.take();
        assert_eq!((f.press, f.held), ([None; 2], [true, false]));
    }

    #[test]
    fn no_click_outside_a_song_and_a_full_queue_says_so() {
        let mut s = armed();
        s.configure(Config { click: false, ..cfg() }, false, 1000 * MS, 8 * MS);
        let e = s.start();
        s.apply(e, edge(true, 1002 * MS), 1004 * MS, 50, |_| panic!("menu press"));
        assert!(!s.take().press[0].unwrap().clicked);
        s.configure(cfg(), false, 1000 * MS, 8 * MS);
        s.apply(e, edge(false, 1005 * MS), 1006 * MS, 50, |_| panic!("release"));
        s.apply(e, edge(true, 1007 * MS), 1008 * MS, 50, |_| false);
        assert_eq!(s.take().release[0], Some(1005 * MS));
        assert!(!s.take().press[0].unwrap().clicked, "the frame clicks instead");
    }

    #[test]
    fn tap_inside_a_frame_is_whole_and_a_quick_second_press_waits() {
        let mut s = armed();
        let e = s.start();
        s.apply(e, edge(true, 1001 * MS), 1002 * MS, 50, |_| true);
        s.apply(e, edge(false, 1003 * MS), 1004 * MS, 50, |_| true);
        s.apply(e, edge(true, 1005 * MS), 1006 * MS, 50, |_| true);
        let f = s.take();
        assert_eq!((f.press[0].map(|p| p.edge), f.release[0], f.held[0]), (Some(1001 * MS), Some(1003 * MS), false));
        let f = s.take();
        assert_eq!((f.press[0].map(|p| p.edge), f.release[0], f.held[0]), (Some(1005 * MS), None, true));
    }

    #[test]
    fn reset_drops_queued_edges_and_syncs_in_flight_and_needs_a_release() {
        let mut s = armed();
        let e = s.start();
        s.apply(e, edge(true, 1001 * MS), 1002 * MS, 50, |_| true);
        s.configure(cfg(), true, 1008 * MS, 8 * MS);
        assert_eq!(s.take(), FrameInput::default());
        // A sync begun before the reset lands after it.
        s.apply(e, edge(true, 1009 * MS), 1010 * MS, 50, |_| panic!("stale"));
        assert_eq!(s.take(), FrameInput::default());
        // Held through the reset: not a press until released.
        let e = s.start();
        s.apply(e, edge(true, 1009 * MS), 1011 * MS, 50, |_| panic!("held"));
        assert_eq!(s.take().press, [None; 2]);
        s.apply(e, edge(false, 1012 * MS), 1013 * MS, 50, |_| panic!("release"));
        s.apply(e, edge(true, 1014 * MS), 1015 * MS, 50, |_| true);
        assert_eq!(s.take().release[0], Some(1012 * MS));
        assert!(s.take().press[0].is_some());
    }

    #[test]
    fn suspend_silences_the_wait_and_discards_reads_across_resume() {
        let mut s = armed();
        let old = s.start();
        s.suspend();
        assert!(!s.start().config.live);
        s.apply(old, edge(true, 1001 * MS), 1002 * MS, 50, |_| panic!("paused click"));
        s.configure(cfg(), false, 1008 * MS, 8 * MS);
        s.apply(old, edge(true, 1009 * MS), 1010 * MS, 50, |_| panic!("late click"));
        assert_eq!(s.take(), FrameInput::default());
        let fresh = s.start();
        s.apply(fresh, edge(true, 1011 * MS), 1012 * MS, 50, |_| panic!("held"));
        assert_eq!(s.take().press, [None; 2]);
    }

    #[test]
    fn not_live_delivers_nothing() {
        let mut s = armed();
        s.configure(Config { live: false, ..cfg() }, false, 1008 * MS, 8 * MS);
        let e = s.start();
        s.apply(e, edge(true, 1009 * MS), 1010 * MS, 50, |_| panic!("not live"));
        assert_eq!(s.take(), FrameInput::default());
    }

    #[test]
    fn trigger_disappearing_between_frames_breaks_menu_holds() {
        let mut s = armed();
        let e = s.start();
        s.apply(e, edge(true, 1001 * MS), 1002 * MS, 10, |_| true);
        assert!(!s.take().lost_hold);
        s.apply(e, [Raw::default(); 2], 1003 * MS, 10, |_| false);
        s.apply(e, edge(true, 1004 * MS), 1005 * MS, 10, |_| panic!("held"));
        assert!(s.take().lost_hold);
        let next = s.take();
        assert!(!next.lost_hold);
        assert_eq!(next.synced_ns, 1005 * MS);
    }

    #[test]
    fn controller_swap_cannot_resume_from_a_buffered_press_or_a_held_replacement() {
        let mut lc = crate::lifecycle::Lifecycle::default();
        let mut s = armed();
        let old = s.start();
        let mut raw = edge(true, 1001 * MS);
        raw[1].back = Some(1001 * MS);
        raw[1].confirm = Some(1001 * MS);
        raw[1].confirm_down = true;
        raw[1].stick = [1.0, 0.0];
        s.apply(old, raw, 1002 * MS, 10, |_| false);

        lc.bindings_changed(false);
        s.configure(cfg(), lc.take_gate_reset(), 1003 * MS, 8 * MS);
        s.apply(old, raw, 1004 * MS, 10, |_| panic!("stale sync"));
        assert_eq!(s.take(), FrameInput::default());

        let new = s.start();
        s.apply(new, edge(true, 1005 * MS), 1006 * MS, 10, |_| panic!("already down"));
        let f = s.take();
        assert!(!f.confirm_held && f.press == [None; 2]);
        s.apply(new, edge(false, 1007 * MS), 1008 * MS, 10, |_| false);
        s.take();
        s.apply(new, edge(true, 1009 * MS), 1010 * MS, 10, |_| false);
        assert_eq!(s.take().press[0].unwrap().edge, 1009 * MS);
    }

    #[test]
    fn confirm_hold_breaks_even_if_the_controller_returns_between_frames() {
        let mut s = armed();
        let e = s.start();
        let mut raw = [Raw::default(); 2];
        raw[0].confirm = Some(1001 * MS);
        raw[0].confirm_down = true;
        raw[1].confirm_down = true; // already held before focus
        s.apply(e, raw, 1001 * MS, 10, |_| false);
        let f = s.take();
        assert!(f.confirm == Some(1001 * MS) && f.confirm_held);
        assert!(s.take().confirm_held, "no intervening sync");

        raw[0].confirm = None;
        raw[0].confirm_down = false;
        s.apply(e, raw, 1002 * MS, 10, |_| false);
        raw[0].confirm_down = true;
        s.apply(e, raw, 1003 * MS, 10, |_| false);
        assert!(!s.take().confirm_held);

        raw[1].confirm = Some(1004 * MS);
        s.apply(e, raw, 1004 * MS, 10, |_| false);
        assert!(s.take().confirm_held);
        s.configure(cfg(), true, 1005 * MS, 8 * MS);
        s.apply(e, raw, 1006 * MS, 10, |_| false);
        assert_eq!(s.take(), FrameInput::default());
    }

    #[test]
    fn button_presses_keep_the_latest_time_on_the_song_clock() {
        // The XR clock runs 500 ms behind ours.
        let mut s = Shared::default();
        s.configure(Config { xr_to_mono: Some(500 * MS), ..cfg() }, false, 1000 * MS, 11 * MS);
        let e = s.start();
        let raw = |back, confirm| [Raw { back, ..Raw::default() }, Raw { confirm, ..Raw::default() }];
        s.apply(e, raw(None, None), 1000 * MS, 10, |_| false);
        s.apply(e, raw(Some(502 * MS), None), 1004 * MS, 10, |_| false);
        // An unset time becomes the sync before the one that saw the press.
        s.apply(e, raw(Some(506 * MS), Some(0)), 1008 * MS, 10, |_| false);
        let f = s.take();
        assert_eq!((f.back, f.confirm), (Some(1006 * MS), Some(1004 * MS)));
        let f = s.take();
        assert_eq!((f.back, f.confirm), (None, None));
    }

    #[test]
    fn buttons_stick_until_taken_and_phase_counts_where_presses_were_seen() {
        let mut s = armed();
        let e = s.start();
        let mut raw = edge(true, 1003 * MS);
        raw[1].menu = true;
        raw[1].stick = [0.0, 0.8];
        s.apply(e, raw, 1005 * MS, 70, |_| true);
        s.apply(e, left(Sample { down: true, changed: false, last_change_time: 0 }), 1006 * MS, 30, |_| true);
        let f = s.take();
        assert!(f.menu && f.confirm.is_none() && f.back.is_none());
        assert_eq!(f.stick, [0.0; 2], "the stick is its latest value");
        assert!(!s.take().menu);
        let r = s.report();
        assert_eq!(r.phase, [0, 0, 0, 0, 0, 1, 0, 0]);
        assert_eq!((r.syncs, r.sync_us_max, r.sync_us_sum), (3, 70, 150));
        assert_eq!((s.report().syncs, s.report().phase), (0, r.phase));
    }

    #[test]
    fn four_ms_polls_can_sample_only_two_phases() {
        let mut s = armed();
        let e = s.start();
        for i in 1..=4 {
            let t = (1000 + 4 * i) * MS;
            let hand = edge(i % 2 == 1, t - MS)[0];
            s.apply(e, [hand; 2], t, 20, |_| true);
        }
        let r = s.report();
        assert_eq!(r.polls, [3, 0, 0, 0, 2, 0, 0, 0]);
        assert_eq!(r.phase, [0, 0, 0, 0, 4, 0, 0, 0]);
        assert_eq!(s.report().polls, r.polls);
    }
}

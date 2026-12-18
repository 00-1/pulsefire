//! Song transport between the game thread and the audio callback.
//!
//! * The game thread posts a [`Request`] (load a schedule at a song frame,
//!   play/stop, optional loop point) into a single slot.
//! * The audio callback owns a [`Deck`] (the mixer). Once per callback it
//!   polls the slot with `try_lock` — it never waits; if the game thread
//!   happens to hold the lock it simply picks the request up next callback.
//!   Applying a request only swaps an `Arc` the transport still holds: every
//!   schedule ever posted (and the mixer's initial empty one) stays in the
//!   slot's keep list until the mixer has let go of it, and is then freed by
//!   the game thread in [`Transport::post`]. Nothing is allocated or freed
//!   on the audio thread (`tests/callback_rt.rs` checks this with a counting
//!   allocator), whatever the caller does with its own handles.
//! * Every load/seek publishes an origin record (stream frame where the new
//!   material starts, stream frame of song frame zero, request generation)
//!   into a two-slot seqlocked log, so the game thread can map an AAudio
//!   presentation timestamp to the song actually reaching the speaker even
//!   while the previous material is still queued.

use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::Mixer;

#[derive(Clone, Debug, Default)]
pub struct Request {
    pub events: Option<Arc<[FrameEvent]>>,
    /// Song frame of the first rendered sample (negative = count-in).
    pub start: i64,
    pub playing: bool,
    /// Exclusive song frame at which previews return to start.
    pub loop_end: Option<i64>,
    /// Frames before `loop_end` over which the music fades to silence; the
    /// deck then seeks back (cutting tails and echo, silent by then) rather
    /// than wrapping with tails ringing. 0 = plain wrap (previews).
    pub loop_fade: i64,
    /// Echo delay time for this material (`Song::delay_secs`); None keeps
    /// the current one. Applied only when it changes (clears the delay line).
    pub delay_secs: Option<f32>,
    /// Per-song music level trim (`SongSpec::music_trim`) for new `events`;
    /// None with new events means 1.0 (calibration, metronome). Ignored
    /// when `events` is None (a seek keeps the current trim).
    pub music_trim: Option<f32>,
}

#[derive(Default)]
struct Slot {
    gen: u32,
    req: Request,
    /// Schedules the mixer may still hold (replaced requests, the mixer's
    /// initial schedule). Freed on the game thread once only this list
    /// holds them.
    keep: Vec<Arc<[FrameEvent]>>,
}

/// Where material from request `gen` starts on the stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Origin {
    /// Stream frame of the first sample of this material.
    pub begin: i64,
    /// Stream frame corresponding to song frame zero.
    pub origin: i64,
    pub gen: u32,
}

struct LogSlot {
    seq: AtomicU32,
    begin: AtomicI64,
    origin: AtomicI64,
    gen: AtomicU32,
}

impl LogSlot {
    fn new() -> Self {
        LogSlot { seq: AtomicU32::new(0), begin: AtomicI64::new(-1), origin: AtomicI64::new(0), gen: AtomicU32::new(0) }
    }
    /// Single writer (audio callback).
    fn write(&self, o: Origin) {
        let s = self.seq.load(Ordering::Relaxed);
        self.seq.store(s.wrapping_add(1), Ordering::Relaxed); // odd: writing
        std::sync::atomic::fence(Ordering::Release);
        self.begin.store(o.begin, Ordering::Relaxed);
        self.origin.store(o.origin, Ordering::Relaxed);
        self.gen.store(o.gen, Ordering::Relaxed);
        self.seq.store(s.wrapping_add(2), Ordering::Release);
    }
    fn read(&self) -> Option<Origin> {
        for _ in 0..4 {
            let s0 = self.seq.load(Ordering::Acquire);
            if s0 % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let o = Origin {
                begin: self.begin.load(Ordering::Relaxed),
                origin: self.origin.load(Ordering::Relaxed),
                gen: self.gen.load(Ordering::Relaxed),
            };
            std::sync::atomic::fence(Ordering::Acquire);
            if self.seq.load(Ordering::Relaxed) == s0 {
                return (o.begin >= 0).then_some(o);
            }
        }
        None
    }
}

/// Shared between the game thread and the callback.
pub struct Transport {
    slot: Mutex<Slot>,
    applied: AtomicU32,
    log: [LogSlot; 2],
    next_log: AtomicU32,
}

impl Default for Transport {
    fn default() -> Self {
        Transport { slot: Mutex::new(Slot::default()), applied: AtomicU32::new(0), log: [LogSlot::new(), LogSlot::new()], next_log: AtomicU32::new(0) }
    }
}

impl Transport {
    /// Game thread: replace any pending request. Returns its generation.
    pub fn post(&self, req: Request) -> u32 {
        let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        s.gen = s.gen.wrapping_add(1);
        let old = std::mem::replace(&mut s.req, req);
        if let Some(ev) = old.events {
            // Bank schedules are posted again and again: keep one handle each.
            if !s.keep.iter().any(|k| Arc::ptr_eq(k, &ev)) {
                s.keep.push(ev);
            }
        }
        // A kept schedule with no other owner is not the mixer's (the
        // callback only clones from `req`, under this lock), so it can never
        // be picked up again: free it here, after unlocking.
        let (free, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut s.keep).into_iter().partition(|a| Arc::strong_count(a) == 1);
        s.keep = keep;
        let gen = s.gen;
        drop(s);
        drop(free);
        gen
    }

    /// Game thread: hold `events` until the mixer stops using them (the
    /// mixer's initial schedule; [`Deck::new`] calls this).
    fn adopt(&self, events: Arc<[FrameEvent]>) {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).keep.push(events);
    }

    /// Schedules held for the mixer besides the current request (tests).
    pub fn kept(&self) -> usize {
        self.slot.lock().unwrap_or_else(|e| e.into_inner()).keep.len()
    }

    /// Generation the callback has applied most recently.
    pub fn applied(&self) -> u32 {
        self.applied.load(Ordering::Acquire)
    }

    /// Origin of the material being presented at stream frame `presented`.
    pub fn origin_at(&self, presented: i64) -> Option<Origin> {
        self.log
            .iter()
            .filter_map(LogSlot::read)
            .filter(|o| o.begin <= presented)
            .max_by_key(|o| o.begin)
    }

    fn publish(&self, o: Origin) {
        // Single writer: alternate slots, so the previous record survives
        // while its tail is still queued on the device.
        let i = self.next_log.load(Ordering::Relaxed);
        self.log[(i % 2) as usize].write(o);
        self.next_log.store(i.wrapping_add(1), Ordering::Relaxed);
    }
}

/// Audio-callback side: owns the mixer.
pub struct Deck {
    pub mixer: Mixer,
    transport: Arc<Transport>,
    gen: u32,
    preview: Option<(i64, i64)>,
    /// Music fade-out before the loop point (song frames from, to).
    fade: Option<(i64, i64)>,
    /// Delay time last applied to the mixer (0 = mixer default).
    delay_secs: f32,
}

impl Deck {
    /// Call on the game thread (it hands the mixer's current schedule to
    /// the transport so the first load does not free it in the callback).
    pub fn new(mixer: Mixer, transport: Arc<Transport>) -> Deck {
        transport.adopt(mixer.events().clone());
        Deck { mixer, transport, gen: 0, preview: None, fade: None, delay_secs: 0.0 }
    }

    /// Real-time safe: no blocking, no allocation, no deallocation (the
    /// transport keeps every schedule the mixer may drop alive).
    pub fn render(&mut self, out: &mut [f32]) {
        if let Ok(slot) = self.transport.slot.try_lock() {
            if slot.gen != self.gen {
                self.gen = slot.gen;
                if let Some(d) = slot.req.delay_secs.filter(|&d| d != self.delay_secs) {
                    self.mixer.set_delay(d);
                    self.delay_secs = d;
                }
                if let Some(ev) = &slot.req.events {
                    self.mixer.set_trim(slot.req.music_trim.unwrap_or(1.0));
                    self.mixer.load(ev.clone(), slot.req.start);
                } else {
                    self.mixer.seek(slot.req.start);
                }
                self.mixer.set_playing(slot.req.playing);
                self.preview = slot.req.loop_end
                    .filter(|&end| slot.req.playing && end > slot.req.start)
                    .map(|end| (slot.req.start, end));
                self.fade = match self.preview {
                    Some((start, end)) if slot.req.loop_fade > 0 => Some((end - slot.req.loop_fade.min(end - start), end)),
                    _ => None,
                };
                self.mixer.set_music_fade(self.fade);
                drop(slot);
                self.mark();
                self.transport.applied.store(self.gen, Ordering::Release);
            }
        }
        if let Some((start, end)) = self.preview {
            // AAudio may ask for samples on both sides of the loop point.
            let mut remaining = out;
            while !remaining.is_empty() {
                let frames = (end - self.mixer.frame()) as usize;
                if frames > remaining.len() / 2 {
                    self.mixer.render(remaining);
                    break;
                }
                let (before, after) = remaining.split_at_mut(frames * 2);
                self.mixer.render(before);
                if self.fade.is_some() {
                    // Faded to silence: cut the tails so none come back at full level.
                    self.mixer.seek(start);
                } else {
                    // Tails ring through the wrap: a seek would cut every voice
                    // and the echo mid-sample (a click each repeat).
                    self.mixer.wrap(start);
                }
                self.mark();
                remaining = after;
            }
        } else {
            self.mixer.render(out);
            if self.mixer.playing() && self.mixer.song_done() {
                self.mixer.set_playing(false);
            }
        }
    }

    /// Music fade before the loop point (song frames from, to), if any.
    pub fn fade(&self) -> Option<(i64, i64)> {
        self.fade
    }

    /// Echo delay time last applied (0 = mixer default).
    pub fn delay_secs(&self) -> f32 {
        self.delay_secs
    }

    fn mark(&self) {
        let begin = self.mixer.stream_frame();
        self.transport.publish(Origin { begin, origin: begin - self.mixer.frame(), gen: self.gen });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulsefire_audio::synth::{Instr, Patch};
    use pulsefire_audio::SfxQueue;

    fn schedule(n: i64, every: i64) -> Arc<[FrameEvent]> {
        (0..n)
            .map(|i| FrameEvent { frame: i * every, patch: Patch::Instr(Instr::Kick), freq: 50.0, vel: 0.8, gate: 0.01, pan: 0.0, var: 0.0 })
            .collect::<Vec<_>>()
            .into()
    }

    fn deck() -> (Deck, Arc<Transport>) {
        let t = Arc::new(Transport::default());
        (Deck::new(Mixer::new(48_000, Arc::new(SfxQueue::new())), t.clone()), t)
    }

    #[test]
    fn load_publishes_origin_and_generation() {
        let (mut d, t) = deck();
        let mut buf = vec![0.0f32; 2 * 256];
        d.render(&mut buf); // idle: 256 stream frames
        assert_eq!(t.applied(), 0);
        let g = t.post(Request { events: Some(schedule(4, 4800)), start: -1000, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
        d.render(&mut buf);
        assert_eq!(t.applied(), g);
        // Material begins at stream frame 256; song frame 0 lands 1000 frames later.
        let o = t.origin_at(300).unwrap();
        assert_eq!(o, Origin { begin: 256, origin: 1256, gen: g });
        assert!(t.origin_at(100).is_none());
        assert!(buf.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn previous_origin_survives_until_new_material_is_presented() {
        let (mut d, t) = deck();
        let mut buf = vec![0.0f32; 2 * 512];
        let g1 = t.post(Request { events: Some(schedule(8, 4800)), start: 0, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
        d.render(&mut buf);
        d.render(&mut buf);
        let g2 = t.post(Request { events: Some(schedule(8, 2400)), start: -480, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
        d.render(&mut buf);
        // Frames before 1024 still belong to the first load.
        assert_eq!(t.origin_at(1000).unwrap().gen, g1);
        assert_eq!(t.origin_at(1000).unwrap().origin, 0);
        let o = t.origin_at(1100).unwrap();
        assert_eq!((o.gen, o.begin, o.origin), (g2, 1024, 1024 + 480));
    }

    #[test]
    fn loops_back_and_stops_at_end_without_loop() {
        let (mut d, t) = deck();
        let mut buf = vec![0.0f32; 2 * 4096];
        t.post(Request { events: Some(schedule(2, 1000)), start: -200, playing: true, loop_end: Some(800), loop_fade: 0, delay_secs: None, music_trim: None });
        for _ in 0..30 {
            d.render(&mut buf);
        }
        assert!(d.mixer.playing(), "preview keeps looping");
        let o = t.origin_at(d.mixer.stream_frame()).unwrap();
        assert_eq!(o.begin, 122_000);
        assert_eq!(d.mixer.frame(), 680);
        assert_eq!(t.origin_at(121_999).unwrap().begin, 121_000);
        assert_eq!(t.origin_at(122_000).unwrap().begin, 122_000);
        d.render(&mut buf[..120 * 2]);
        assert_eq!(d.mixer.frame(), -200);
        assert_eq!(t.origin_at(123_000).unwrap().begin, 123_000);
        assert_eq!(o.origin - o.begin, 200);
        t.post(Request { events: Some(schedule(2, 1000)), start: 0, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
        for _ in 0..30 {
            d.render(&mut buf);
        }
        assert!(!d.mixer.playing(), "song stops at its end");
    }

    #[test]
    fn preview_wrap_lets_tails_ring_instead_of_cutting_them() {
        let (mut d, t) = deck();
        // One long pad note at frame 0; the loop wraps to -200, so the
        // first 200 frames after each wrap have no new note.
        let pad: Arc<[FrameEvent]> = vec![FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 220.0, vel: 0.8, gate: 2.0, pan: 0.0, var: 0.0 }].into();
        t.post(Request { events: Some(pad), start: -200, playing: true, loop_end: Some(24_000), loop_fade: 0, delay_secs: None, music_trim: None });
        // 0.5 s: past the pad's 0.35 s attack; the buffer ends exactly at the wrap.
        let mut buf = vec![0.0f32; 2 * 24_200];
        d.render(&mut buf);
        let mut after = vec![0.0f32; 2 * 150];
        d.render(&mut after);
        assert!(d.mixer.frame() < 0, "wrapped: {}", d.mixer.frame());
        let rms = (after.iter().map(|s| s * s).sum::<f32>() / after.len() as f32).sqrt();
        assert!(rms > 1e-3, "the pad still sounds after the wrap: rms {rms}");
        let last = buf[buf.len() - 2];
        assert!((after[0] - last).abs() < 0.05, "no step at the wrap: {last} -> {}", after[0]);
    }

    #[test]
    fn faded_loop_goes_silent_before_the_wrap_and_restarts_clean() {
        let (mut d, t) = deck();
        let rms = |b: &[f32]| (b.iter().map(|s| s * s).sum::<f32>() / b.len().max(1) as f32).sqrt();
        // A held pad from frame 0; the loop runs -200..24_000 and fades over its last 4800 frames.
        let pad: Arc<[FrameEvent]> = vec![FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 220.0, vel: 0.8, gate: 2.0, pan: 0.0, var: 0.0 }].into();
        let request = Request { events: Some(pad), start: -200, playing: true, loop_end: Some(24_000), loop_fade: 4800, delay_secs: Some(0.3), music_trim: None };
        // The pad changes level as it plays. Compare each window with the
        // same frames from an otherwise identical render without the fade.
        let (mut reference, control) = deck();
        control.post(Request { loop_fade: 0, ..request.clone() });
        t.post(request);
        let mut buf = vec![0.0f32; 2 * 24_200];
        let mut dry = vec![0.0f32; buf.len()];
        reference.render(&mut dry);
        d.render(&mut buf);
        assert_eq!(d.fade(), Some((19_200, 24_000)));
        let gain = |frame: usize, count: usize| {
            let start = 2 * (frame + 200);
            let range = start..start + 2 * count;
            let full = rms(&dry[range.clone()]);
            assert!(full > 1e-3, "reference pad at {frame}: {full}");
            rms(&buf[range]) / full
        };
        let before = gain(18_000, 1000);
        assert!((before - 1.0).abs() < 0.01, "before fade: {before}");
        let mid = gain(21_500, 200);
        assert!((mid - 0.5).abs() < 0.05, "half way down: {mid}");
        let end = gain(23_900, 100);
        assert!(end < 0.03, "silent at the loop point: {end}");
        // After the seek back: no tail of the pad or its echo before the pad's next note.
        let mut after = vec![0.0f32; 2 * 150];
        d.render(&mut after);
        assert!(d.mixer.frame() < 0, "wrapped: {}", d.mixer.frame());
        assert!(rms(&after) < 1e-4, "tails cut at the silent wrap: {}", rms(&after));
        // A plain preview loop (no fade) clears the fade.
        t.post(Request { events: None, start: 0, playing: true, loop_end: Some(1000), loop_fade: 0, delay_secs: None, music_trim: None });
        d.render(&mut after);
        assert_eq!(d.fade(), None);
    }

    #[test]
    fn replaced_schedules_are_freed_on_the_game_thread_once_the_mixer_lets_go() {
        let (mut d, t) = deck();
        let mut buf = vec![0.0f32; 2 * 256];
        let bank = schedule(4, 4800);
        // The same bank schedule posted many times is kept once.
        for _ in 0..50 {
            t.post(Request { events: Some(bank.clone()), start: 0, playing: true, ..Default::default() });
            d.render(&mut buf);
        }
        assert!(t.kept() <= 2, "initial + bank: {}", t.kept());
        // A one-off schedule dropped by the caller right after posting.
        let once = schedule(2, 100);
        let weak = Arc::downgrade(&once);
        t.post(Request { events: Some(once), start: 0, playing: true, ..Default::default() });
        d.render(&mut buf);
        assert!(weak.upgrade().is_some(), "the mixer is playing it");
        t.post(Request { events: None, start: 0, playing: false, ..Default::default() });
        d.render(&mut buf);
        assert!(weak.upgrade().is_some(), "a stop leaves it loaded");
        t.post(Request { events: Some(bank.clone()), start: 0, playing: true, ..Default::default() });
        d.render(&mut buf); // the mixer drops its handle: not the last one
        assert!(weak.upgrade().is_some());
        t.post(Request::default());
        assert!(weak.upgrade().is_none(), "freed by the next post");
        assert_eq!(t.kept(), 1, "only the bank schedule");
    }

    #[test]
    fn contended_slot_is_skipped_not_waited_for() {
        let (mut d, t) = deck();
        let mut buf = vec![0.0f32; 2 * 64];
        let g = t.post(Request { events: Some(schedule(1, 10)), start: 0, playing: true, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
        {
            let _held = t.slot.lock().unwrap();
            d.render(&mut buf);
            assert_eq!(t.applied(), 0);
        }
        d.render(&mut buf);
        assert_eq!(t.applied(), g);
    }

    #[test]
    fn delay_time_follows_requests() {
        let (mut d, t) = deck();
        assert_eq!(d.delay_secs, 0.0);
        let mut buf = vec![0.0f32; 2 * 256];
        t.post(Request { events: Some(schedule(1, 10)), start: 0, playing: true, loop_end: None, loop_fade: 0, delay_secs: Some(0.3), music_trim: None });
        d.render(&mut buf);
        assert_eq!(d.delay_secs, 0.3);
        // None keeps the current time.
        t.post(Request { events: None, start: 0, playing: false, loop_end: None, loop_fade: 0, delay_secs: None, music_trim: None });
        d.render(&mut buf);
        assert_eq!(d.delay_secs, 0.3);
    }

    #[test]
    fn music_trim_comes_with_new_events_and_survives_seeks() {
        let (mut d, t) = deck();
        let mut buf = vec![0.0f32; 2 * 256];
        t.post(Request { events: Some(schedule(1, 10)), start: 0, playing: true, music_trim: Some(0.5), ..Default::default() });
        d.render(&mut buf);
        assert_eq!(d.mixer.trim(), 0.5);
        // A seek (no events) keeps the song's trim.
        t.post(Request { events: None, start: 100, playing: true, music_trim: Some(2.0), ..Default::default() });
        d.render(&mut buf);
        assert_eq!(d.mixer.trim(), 0.5);
        // New events without a trim (calibration clicks) play untrimmed.
        t.post(Request { events: Some(schedule(1, 10)), start: 0, playing: true, ..Default::default() });
        d.render(&mut buf);
        assert_eq!(d.mixer.trim(), 1.0);
    }
}

/// Silent playback uses the same exclusive loop end as the audio deck.
#[cfg(any(test, target_os = "android"))]
#[derive(Default)]
pub(crate) struct FakeClock {
    gen: u32,
    start: Option<pulsefire_core::clock::Anchor>,
    period: Option<i64>,
}

#[cfg(any(test, target_os = "android"))]
impl FakeClock {
    pub(crate) fn post(&mut self, req: &Request, now_ns: i64, rate: u32) -> u32 {
        self.gen = self.gen.wrapping_add(1);
        self.start = req.playing.then_some(pulsefire_core::clock::Anchor {
            epoch: 0, frame: req.start, ns: now_ns, origin: 0, rate,
        });
        self.period = req.loop_end.filter(|&end| end > req.start).map(|end| end - req.start);
        self.gen
    }

    pub(crate) fn anchor(&self, now_ns: i64) -> Option<(pulsefire_core::clock::Anchor, u32)> {
        let mut a = self.start?;
        if let Some(period) = self.period {
            // Keep the original ns reference so fractional frames never accumulate.
            let elapsed = (a.song_frame(now_ns) - a.frame).max(0);
            a.origin = elapsed / period * period;
        }
        Some((a, self.gen))
    }
}

#[test]
fn silent_clock_wraps_count_in_without_drift_and_stops() {
    let mut clock = FakeClock::default();
    let req = Request { playing: true, start: -48, loop_end: Some(49), ..Request::default() };
    let gen = clock.post(&req, 0, 48_000);
    let (base, _) = clock.anchor(0).unwrap();
    for pass in [1, 2, 1000] {
        let wrap = base.ns_for_song_frame(-48 + pass * 97);
        for (ns, expected) in [(wrap - 1, 48), (wrap, -48)] {
            let (a, g) = clock.anchor(ns).unwrap();
            assert_eq!((a.song_frame(ns), g), (expected, gen));
        }
    }
    clock.post(&Request::default(), 0, 48_000);
    assert!(clock.anchor(0).is_none());
}

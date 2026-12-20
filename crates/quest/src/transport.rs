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
//! * A stop (no new events, `playing: false`) over sounding music fades it
//!   out over [`STOP_FADE_SECS`] first (GAME_DESIGN §7 Pause), then seeks.
//!   Loads never wait for the fade.
//! * Every load/seek publishes an origin record (stream frame where the new
//!   material starts, stream frame of song frame zero, request generation)
//!   into a two-slot seqlocked log, so the game thread can map an AAudio
//!   presentation timestamp to the song actually reaching the speaker even
//!   while the previous material is still queued.

use std::sync::atomic::{AtomicI64, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use pulsefire_audio::mixer::FrameEvent;
use pulsefire_audio::Mixer;

/// Music fade-out on a stop request (GAME_DESIGN §7 Pause).
pub const STOP_FADE_SECS: f64 = 0.1;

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
    revised: bool,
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

/// Changes of material that may still be queued on the device, with the one
/// being heard: over Bluetooth a load, a pause and a resume can all be.
const LOG_SLOTS: usize = 4;

/// Shared between the game thread and the callback.
pub struct Transport {
    slot: Mutex<Slot>,
    applied: AtomicU32,
    log: [LogSlot; LOG_SLOTS],
    next_log: AtomicU32,
}

impl Default for Transport {
    fn default() -> Self {
        Transport { slot: Mutex::new(Slot::default()), applied: AtomicU32::new(0), log: std::array::from_fn(|_| LogSlot::new()), next_log: AtomicU32::new(0) }
    }
}

impl Transport {
    /// Game thread: replace any pending request. Returns its generation.
    pub fn post(&self, req: Request) -> u32 {
        // The callback only tries this lock: while it is held, a request
        // waits for the next burst. Sort the old schedules out unlocked.
        let (gen, old, mut keep) = {
            let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
            s.gen = s.gen.wrapping_add(1);
            s.revised = false;
            (s.gen, std::mem::replace(&mut s.req, req), std::mem::take(&mut s.keep))
        };
        if let Some(ev) = old.events {
            // Bank schedules are posted again and again: keep one handle each.
            if !keep.iter().any(|k| Arc::ptr_eq(k, &ev)) {
                keep.push(ev);
            }
        }
        // A kept schedule with no other owner is not the mixer's (the
        // callback only clones from `req`, under the lock), so it can never
        // be picked up again: free it here.
        keep.retain(|a| Arc::strong_count(a) > 1);
        let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if s.keep.is_empty() {
            s.keep = keep;
        } else {
            s.keep.append(&mut keep);
        }
        gen
    }

    /// An attempt in the tutorial is chosen while its backing track plays.
    /// Swap only its future warnings. A pause or a new track wins the race.
    pub fn revise_warnings(&self, gen: u32, events: Arc<[FrameEvent]>) {
        let mut s = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if s.gen == gen && s.req.playing {
            if let Some(current) = &mut s.req.events {
                let old = std::mem::replace(current, events);
                s.keep.push(old);
                s.revised = true;
            }
        }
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
            // A request can arrive on the very frame a preview wrapped.
            .max_by_key(|o| (o.begin, o.gen))
    }

    fn publish(&self, o: Origin) {
        // Single writer: take the slots in turn, so the records before this
        // one survive while their tails are still queued on the device.
        let i = self.next_log.load(Ordering::Relaxed);
        self.log[i as usize % LOG_SLOTS].write(o);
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
    /// A stop is fading out: song frame where the fade ends, and the frame
    /// to park at then.
    stopping: Option<(i64, i64)>,
    /// Delay time last applied to the mixer (0 = mixer default).
    delay_secs: f32,
}

impl Deck {
    /// Call on the game thread (it hands the mixer's current schedule to
    /// the transport so the first load does not free it in the callback).
    pub fn new(mixer: Mixer, transport: Arc<Transport>) -> Deck {
        transport.adopt(mixer.events().clone());
        Deck { mixer, transport, gen: 0, preview: None, fade: None, stopping: None, delay_secs: 0.0 }
    }

    /// Real-time safe: no blocking, no allocation, no deallocation (the
    /// transport keeps every schedule the mixer may drop alive).
    pub fn render(&mut self, out: &mut [f32]) {
        let mut stop = None;
        if let Ok(mut slot) = self.transport.slot.try_lock() {
            let revised = std::mem::take(&mut slot.revised);
            if slot.gen != self.gen {
                self.gen = slot.gen;
                let req = &slot.req;
                if req.events.is_none() && !req.playing && self.mixer.playing() {
                    stop = Some(req.start);
                    drop(slot);
                } else {
                    self.stopping = None;
                    if let Some(d) = req.delay_secs.filter(|&d| d != self.delay_secs) {
                        self.mixer.set_delay(d);
                        self.delay_secs = d;
                    }
                    if let Some(ev) = &req.events {
                        self.mixer.set_trim(req.music_trim.unwrap_or(1.0));
                        self.mixer.load(ev.clone(), req.start);
                    } else {
                        self.mixer.seek(req.start);
                    }
                    self.mixer.set_playing(req.playing);
                    self.preview = req.loop_end
                        .filter(|&end| req.playing && end > req.start)
                        .map(|end| (req.start, end));
                    self.fade = match self.preview {
                        Some((start, end)) if req.loop_fade > 0 => Some((end - req.loop_fade.min(end - start), end)),
                        _ => None,
                    };
                    self.mixer.set_music_fade(self.fade);
                    drop(slot);
                    self.mark();
                }
                self.transport.applied.store(self.gen, Ordering::Release);
            } else if revised {
                if let Some(events) = &slot.req.events {
                    self.mixer.revise_warnings(events.clone());
                }
            }
        }
        if let Some(start) = stop {
            self.begin_stop(start);
        }
        let out = self.render_stop(out);
        // During a stop the fade owns the clock, even past the last voice.
        // Natural song completion would freeze it before we publish the park.
        if out.is_empty() {
            return;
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

    /// Music is playing and not on its way out (a stop request's fade).
    pub fn playing(&self) -> bool {
        self.mixer.playing() && self.stopping.is_none()
    }

    /// Start (or keep) fading the playing music out; park at `start` after.
    fn begin_stop(&mut self, start: i64) {
        let end = match self.stopping {
            Some((end, _)) => end,
            None => {
                let now = self.mixer.frame();
                let len = (f64::from(self.mixer.rate()) * STOP_FADE_SECS) as i64;
                // A section loop may already be fading: go on from its level.
                let done = match self.fade {
                    Some((from, to)) if now > from => ((now - from) as f64 / (to - from) as f64).min(1.0),
                    _ => 0.0,
                };
                let from = now - (done * len as f64) as i64;
                self.mixer.set_music_fade(Some((from, from + len)));
                from + len
            }
        };
        self.stopping = Some((end, start));
        self.preview = None;
        self.fade = None;
    }

    /// Render the part of `out` that belongs to a stop's fade, parking the
    /// deck at its end. Returns the rest of the block.
    fn render_stop<'a>(&mut self, out: &'a mut [f32]) -> &'a mut [f32] {
        let Some((end, start)) = self.stopping else { return out };
        let frames = (end - self.mixer.frame()).max(0) as usize;
        let (fading, rest) = out.split_at_mut((2 * frames).min(out.len()));
        self.mixer.render(fading);
        if self.mixer.frame() >= end {
            self.stopping = None;
            self.mixer.set_playing(false);
            self.mixer.set_music_fade(None);
            self.mixer.seek(start);
            self.mark();
        }
        rest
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
            .map(|i| FrameEvent { frame: i * every, patch: Patch::Instr(Instr::Kick), freq: 50.0, vel: 0.8, gate: 0.01, pan: 0.0, var: 0.0, layer: 0 })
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
    fn lesson_warnings_keep_the_origin_and_cannot_cross_to_another_song() {
        use pulsefire_audio::synth::ObstacleCue;
        let (mut d, t) = deck();
        let play = || Request { events: Some(schedule(3, 4800)), playing: true, ..Request::default() };
        let gen = t.post(play());
        d.render(&mut [0.0; 384]);
        let before = t.origin_at(191);
        let old = Arc::downgrade(d.mixer.events());
        let mut lesson = d.mixer.events().to_vec();
        lesson.insert(1, FrameEvent::obstacle(960, ObstacleCue::Left));
        let lesson: Arc<[FrameEvent]> = lesson.into();
        t.revise_warnings(gen, lesson.clone());
        d.render(&mut [0.0; 384]);
        assert_eq!(d.mixer.frame(), 384);
        assert_eq!(t.origin_at(383), before);
        assert!(Arc::ptr_eq(d.mixer.events(), &lesson));
        assert!(old.upgrade().is_some(), "the callback did not free the old schedule");
        let next = t.post(play());
        assert!(old.upgrade().is_none(), "the game thread released the old schedule");
        t.revise_warnings(gen, lesson);
        d.render(&mut [0.0; 384]);
        assert_eq!(t.applied(), next);
        assert_eq!(d.mixer.events().len(), 3);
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
    fn three_quick_changes_leave_the_one_being_heard_on_record() {
        let t = Transport::default();
        let at = |n: u32| Origin { begin: 1_000 * i64::from(n), origin: 0, gen: n };
        for n in 1..=4 {
            t.publish(at(n));
        }
        for n in 1..=4 {
            assert_eq!(t.origin_at(1_000 * i64::from(n) + 500), Some(at(n)));
        }
    }

    #[test]
    fn a_request_on_the_frame_of_a_wrap_wins_whichever_slot_it_gets() {
        for before in 0..LOG_SLOTS as u32 {
            let t = Transport::default();
            for n in 0..=before {
                t.publish(Origin { begin: i64::from(n), origin: 0, gen: 1 });
            }
            let begin = i64::from(before);
            t.publish(Origin { begin, origin: 7, gen: 2 });
            assert_eq!(t.origin_at(begin).unwrap().gen, 2, "after {before}");
        }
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
        let pad: Arc<[FrameEvent]> = vec![FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 220.0, vel: 0.8, gate: 2.0, pan: 0.0, var: 0.0, layer: 0 }].into();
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
        let pad: Arc<[FrameEvent]> = vec![FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 220.0, vel: 0.8, gate: 2.0, pan: 0.0, var: 0.0, layer: 0 }].into();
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
    fn stop_in_a_silent_loop_tail_still_parks_on_time() {
        let (mut d, t) = deck();
        let play = t.post(Request { events: Some(schedule(1, 1)), playing: true, loop_end: Some(96_000), ..Default::default() });
        d.render(&mut vec![0.0; 2 * 48_000]);
        assert!(d.mixer.song_done() && d.playing());
        let stop = t.post(Request { start: 123, ..Default::default() });
        for _ in 0..25 {
            d.render(&mut [0.0; 2 * 192]);
        }
        assert_eq!(t.origin_at(52_799).unwrap().gen, play);
        assert_eq!(t.origin_at(52_800).unwrap().gen, stop);
        assert_eq!(d.mixer.frame(), 123);
        assert!(!d.mixer.playing());
    }

    #[test]
    fn stop_fades_the_music_over_100_ms_then_parks() {
        let pad: Arc<[FrameEvent]> = vec![FrameEvent { frame: 0, patch: Patch::Instr(Instr::Pad), freq: 220.0, vel: 0.8, gate: 4.0, pan: 0.0, var: 0.0, layer: 0 }].into();
        let rms = |b: &[f32]| (b.iter().map(|s| s * s).sum::<f32>() / b.len().max(1) as f32).sqrt();
        let play = Request { events: Some(pad), playing: true, ..Default::default() };
        let stop = |start| Request { start, ..Default::default() };
        for block in [192usize, 533, 8192] {
            let (mut d, t) = deck();
            let (mut dry, dry_t) = deck();
            let g1 = t.post(play.clone());
            dry_t.post(play.clone());
            let mut lead = vec![0.0f32; 2 * 24_000];
            d.render(&mut lead);
            dry.render(&mut lead);
            let g2 = t.post(stop(20_000));
            let (mut out, mut full) = (vec![0.0f32; 2 * 9_600], vec![0.0f32; 2 * 9_600]);
            for (i, c) in out.chunks_mut(2 * block).enumerate() {
                d.render(c);
                if i == 0 {
                    assert_eq!(t.applied(), g2);
                    // A second stop (pause, then suspend) moves the parking
                    // frame without restarting the fade.
                    t.post(stop(12_345));
                }
            }
            dry.render(&mut full);
            let gain = |at: usize| rms(&out[2 * at..2 * (at + 200)]) / rms(&full[2 * at..2 * (at + 200)]);
            assert!((gain(0) - 0.98).abs() < 0.02, "block {block}: starts at {}", gain(0));
            assert!((gain(2_300) - 0.5).abs() < 0.03, "block {block}: half way {}", gain(2_300));
            assert!(out[2 * 6_000..].iter().all(|&s| s == 0.0), "block {block}: silent after the fade");
            assert!(!d.mixer.playing());
            assert_eq!(d.mixer.frame(), 12_345);
            // The clock keeps the song's origin until the fade has ended.
            // (One block past the fade, the second stop is its own record.)
            if block < 4_800 {
                assert_eq!(t.origin_at(24_000 + 4_799).unwrap().gen, g1);
                assert!(t.origin_at(24_000 + 4_800).unwrap().gen != g1);
            }
        }
    }

    #[test]
    fn stop_continues_a_loop_fade_and_a_load_interrupts_it() {
        let (mut d, t) = deck();
        let g = t.post(Request { events: Some(schedule(8, 4800)), playing: true, loop_end: Some(20_000), loop_fade: 10_000, ..Default::default() });
        let mut buf = vec![0.0f32; 2 * 15_000];
        d.render(&mut buf); // half way down the loop fade
        assert_eq!(t.applied(), g);
        t.post(Request::default());
        d.render(&mut buf[..2 * 100]);
        assert!(d.mixer.playing(), "still fading");
        // Half the level is left, so half the 100 ms.
        d.render(&mut buf[..2 * 2_300]);
        assert!(!d.mixer.playing(), "parked after 50 ms");
        // A start during a fade plays at once and at full level.
        t.post(Request { events: Some(schedule(8, 4800)), playing: true, ..Default::default() });
        d.render(&mut buf[..2 * 100]);
        t.post(Request::default());
        d.render(&mut buf[..2 * 100]);
        let g = t.post(Request { events: Some(schedule(8, 4800)), start: -480, playing: true, ..Default::default() });
        let begin = d.mixer.stream_frame();
        d.render(&mut buf[..2 * 9_600]);
        assert_eq!(t.origin_at(begin).unwrap(), Origin { begin, origin: begin + 480, gen: g });
        assert!(d.mixer.playing());
        assert_eq!(d.mixer.frame(), 9_120);
        let peak = buf[2 * 5_280..2 * 9_600].iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.1, "the old fade is gone: {peak}");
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
#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
#[derive(Default)]
pub(crate) struct FakeClock {
    gen: u32,
    start: Option<pulsefire_core::clock::Anchor>,
    period: Option<i64>,
}

#[cfg(any(test, target_os = "android", feature = "xr-desktop"))]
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

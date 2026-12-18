//! Real-time mixer: scheduled music + immediate feedback one-shots.

use crate::queue::SfxQueue;
use crate::synth::{midi_to_hz, Patch, Sfx, Voice};
use std::sync::Arc;

pub const MUSIC_VOICES: usize = 32;
pub const SFX_VOICES: usize = 16;
/// Music is rendered in chunks of at most this many frames (send scratch size).
pub const MAX_CHUNK: usize = 1024;
/// Longest supported delay time, seconds.
pub const MAX_DELAY_SECS: f32 = 2.0;

/// A sequencer event compiled to an absolute song frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameEvent {
    pub frame: i64,
    pub patch: Patch,
    pub freq: f32,
    pub vel: f32,
    pub gate: f32,
    pub pan: f32,
    pub var: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MixerStats {
    pub music_steals: u32,
    pub sfx_dropped_voices: u32,
}

pub struct Mixer {
    rate: u32,
    dt: f32,
    events: Arc<[FrameEvent]>,
    next: usize,
    /// Song frame of the next sample to be rendered (negative during pre-roll).
    frame: i64,
    playing: bool,
    /// Total frames rendered since creation (the device stream position).
    stream: i64,
    music: Box<[Voice]>,
    sfx: Box<[Voice]>,
    serial: u64,
    queue: Arc<SfxQueue>,
    send: Box<[f32]>,
    delay: Delay,
    pub music_gain: f32,
    pub sfx_gain: f32,
    pub stats: MixerStats,
}

/// Ping-pong stereo delay fed by per-instrument sends.
struct Delay {
    l: Box<[f32]>,
    r: Box<[f32]>,
    len: usize,
    pos: usize,
    feedback: f32,
    wet: f32,
    damp: f32,
}

impl Delay {
    fn new(rate: u32) -> Self {
        let cap = (rate as f32 * MAX_DELAY_SECS) as usize + 1;
        Delay {
            l: vec![0.0; cap].into_boxed_slice(),
            r: vec![0.0; cap].into_boxed_slice(),
            len: (rate as f32 * 0.375) as usize,
            pos: 0,
            feedback: 0.38,
            wet: 0.55,
            damp: 0.0,
        }
    }

    fn clear(&mut self) {
        self.l.fill(0.0);
        self.r.fill(0.0);
        self.damp = 0.0;
    }

    /// Adds the echoes of `send` into `out`.
    #[inline]
    fn process(&mut self, send: &[f32], out: &mut [f32]) {
        for (s, o) in send.chunks_exact(2).zip(out.chunks_exact_mut(2)) {
            let yl = self.l[self.pos];
            let yr = self.r[self.pos];
            // Darken repeats so they sit behind the dry signal.
            self.damp += (yr - self.damp) * 0.35;
            self.l[self.pos] = (s[0] + s[1]) * 0.5 + self.damp * self.feedback;
            self.r[self.pos] = yl;
            o[0] += yl * self.wet;
            o[1] += yr * self.wet;
            self.pos += 1;
            if self.pos >= self.len {
                self.pos = 0;
            }
        }
    }
}

impl Mixer {
    pub fn new(rate: u32, queue: Arc<SfxQueue>) -> Self {
        Mixer {
            rate,
            dt: 1.0 / rate as f32,
            events: Arc::from(Vec::new()),
            next: 0,
            frame: 0,
            playing: false,
            stream: 0,
            music: vec![Voice::default(); MUSIC_VOICES].into_boxed_slice(),
            sfx: vec![Voice::default(); SFX_VOICES].into_boxed_slice(),
            serial: 0,
            queue,
            send: vec![0.0; 2 * MAX_CHUNK].into_boxed_slice(),
            delay: Delay::new(rate),
            music_gain: 0.8,
            sfx_gain: 0.9,
            stats: MixerStats::default(),
        }
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Delay time in seconds (e.g. `Song::delay_secs`, a dotted eighth).
    pub fn set_delay(&mut self, secs: f32) {
        let len = (secs.clamp(0.01, MAX_DELAY_SECS) * self.rate as f32) as usize;
        self.delay.len = len.clamp(1, self.delay.l.len());
        self.delay.pos = 0;
        self.delay.clear();
    }

    /// Install a compiled song schedule (built off the audio thread) and
    /// position the cursor at `start_frame` (negative = count-in pre-roll).
    /// Load off the callback thread. Replacing the last Arc may free the old schedule.
    pub fn load(&mut self, events: Arc<[FrameEvent]>, start_frame: i64) {
        self.events = events;
        self.seek(start_frame);
    }

    pub fn seek(&mut self, frame: i64) {
        self.frame = frame;
        self.next = self.events.partition_point(|e| e.frame < frame);
        for v in self.music.iter_mut() {
            v.active = false;
        }
        self.delay.clear();
    }

    pub fn set_playing(&mut self, p: bool) {
        self.playing = p;
    }
    pub fn playing(&self) -> bool {
        self.playing
    }
    /// Song frame of the next sample `render` will write.
    pub fn frame(&self) -> i64 {
        self.frame
    }
    /// Frames rendered since creation; matches the device stream frame
    /// position if the mixer feeds the stream from its first callback.
    pub fn stream_frame(&self) -> i64 {
        self.stream
    }
    /// Stream frame corresponding to song frame zero, valid while playing
    /// (changes on pause/seek). Published with presentation anchors so input
    /// timestamps map to song frames (see `pulsefire_core::clock`).
    pub fn song_origin(&self) -> i64 {
        self.stream - self.frame
    }
    pub fn song_done(&self) -> bool {
        self.next >= self.events.len() && self.music.iter().all(|v| !v.active)
    }

    fn start_music(&mut self, e: FrameEvent) {
        self.serial += 1;
        if let Patch::Instr(i) = e.patch {
            if i.mono() {
                if let Some(v) = self.music.iter_mut().find(|v| v.active && v.patch_is(e.patch)) {
                    v.retrigger(e.freq, e.vel, e.gate, self.serial);
                    return;
                }
            }
        }
        let slot = match self.music.iter().position(|v| !v.active) {
            Some(i) => i,
            None => {
                self.stats.music_steals += 1;
                (0..MUSIC_VOICES).min_by_key(|&i| self.music[i].serial).unwrap_or(0)
            }
        };
        self.music[slot].start(e.patch, e.freq, e.vel, e.gate, e.pan, e.var, self.serial);
    }

    fn drain_sfx(&mut self) {
        // Concurrent refills cannot extend callback work indefinitely.
        for _ in 0..crate::queue::CAPACITY {
            let Some(c) = self.queue.pop() else { break };
            let Some(slot) = self.sfx.iter().position(|v| !v.active) else {
                self.stats.sfx_dropped_voices += 1;
                self.queue.count_drop();
                continue;
            };
            self.serial += 1;
            let var = (c.variant.wrapping_mul(2_654_435_761) >> 8) as f32 / (1u32 << 24) as f32;
            let freq = match c.sfx {
                Sfx::Milestone => midi_to_hz(69.0 + 2.0 * (c.variant % 6) as f32),
                _ => 0.0,
            };
            let var = if c.sfx == Sfx::Metronome { if c.variant == 1 { 1.0 } else { 0.0 } } else { var };
            self.sfx[slot].start(Patch::Sfx(c.sfx), freq, c.gain * self.sfx_gain, 0.0, c.pan, var, self.serial);
        }
    }

    /// Render interleaved stereo into `out` (len = 2 * frames). Real-time
    /// safe: no allocation, locking or I/O.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        self.drain_sfx();
        let frames = (out.len() / 2) as i64;
        let mut pos = 0i64;
        if self.playing {
            while pos < frames {
                let block_end = self.frame + (frames - pos);
                let split = match self.events.get(self.next) {
                    Some(e) if e.frame < block_end => e.frame.max(self.frame),
                    _ => block_end,
                };
                let n = (split - self.frame).min(MAX_CHUNK as i64);
                if n > 0 {
                    let seg = &mut out[(2 * pos) as usize..(2 * (pos + n)) as usize];
                    let send = &mut self.send[..2 * n as usize];
                    send.fill(0.0);
                    for v in self.music.iter_mut() {
                        v.render_add_send(seg, send, self.dt);
                    }
                    self.delay.process(send, seg);
                    pos += n;
                    self.frame += n;
                }
                while let Some(&e) = self.events.get(self.next) {
                    if e.frame > self.frame {
                        break;
                    }
                    self.next += 1;
                    self.start_music(e);
                }
            }
            let g = self.music_gain;
            out.iter_mut().for_each(|s| *s *= g);
        }
        // Feedback rides on top, unaffected by pause (gain applied at start).
        for v in self.sfx.iter_mut() {
            v.render_add(out, self.dt);
        }
        self.stream += frames;
        for s in out.iter_mut() {
            *s = soft_clip(*s);
        }
    }
}

/// Smooth limiter (rational tanh approximation), unity slope at zero.
#[inline]
pub fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queue::SfxCmd;
    use crate::synth::Instr;

    fn kick(frame: i64) -> FrameEvent {
        FrameEvent { frame, patch: Patch::Instr(Instr::Kick), freq: 0.0, vel: 1.0, gate: 0.1, pan: 0.0, var: 0.5 }
    }

    fn render_all(m: &mut Mixer, total: usize, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; total * 2];
        for c in out.chunks_mut(block * 2) {
            m.render(c);
        }
        out
    }

    fn onset(buf: &[f32]) -> usize {
        buf.chunks(2).position(|f| f[0].abs() > 1e-6).unwrap()
    }

    #[test]
    fn events_are_sample_accurate_for_any_block_size() {
        let events: Arc<[FrameEvent]> = Arc::from(vec![kick(1000), kick(5003)]);
        let mut reference = None;
        for block in [1usize, 37, 64, 192, 480, 4096] {
            let mut m = Mixer::new(48_000, Arc::new(SfxQueue::new()));
            m.load(events.clone(), -200);
            m.set_playing(true);
            let out = render_all(&mut m, 8192, block);
            // Song frame 1000 = buffer frame 1200 (pre-roll of 200).
            assert_eq!(onset(&out), 1200, "block {block}");
            match &reference {
                None => reference = Some(out),
                Some(r) => {
                    let diff = r.iter().zip(&out).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
                    assert!(diff < 1e-6, "block {block} differs by {diff}");
                }
            }
        }
    }

    #[test]
    fn seek_skips_past_events_and_sfx_play_while_paused() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        m.load(Arc::from(vec![kick(10), kick(20_000)]), 15_000);
        m.set_playing(true);
        let out = render_all(&mut m, 8000, 256);
        assert_eq!(onset(&out), 5000);
        m.set_playing(false);
        q.push(SfxCmd { sfx: Sfx::Shot, pan: -1.0, gain: 1.0, variant: 3 });
        let frame_before = m.frame();
        let mut buf = vec![0.0; 512];
        m.render(&mut buf);
        assert_eq!(m.frame(), frame_before, "paused song does not advance");
        let left: f32 = buf.chunks(2).map(|f| f[0].abs()).sum();
        let right: f32 = buf.chunks(2).map(|f| f[1].abs()).sum();
        assert!(left > 1.0 && right < 1e-4, "hard-left pan: {left} {right}");
        assert_eq!(m.stream_frame(), 8000 + 256);
    }

    #[test]
    fn sfx_overflow_is_counted_not_blocking() {
        let q = Arc::new(SfxQueue::new());
        let mut m = Mixer::new(48_000, q.clone());
        for i in 0..40 {
            q.push(SfxCmd { sfx: Sfx::HitPerfect, pan: 0.0, gain: 1.0, variant: i });
        }
        let mut buf = vec![0.0; 256];
        m.render(&mut buf);
        assert_eq!(m.stats.sfx_dropped_voices, 40 - SFX_VOICES as u32);
        assert_eq!(q.dropped(), 40 - SFX_VOICES as u32);
        assert!(buf.iter().all(|s| s.abs() <= 1.0));
    }

    #[test]
    fn soft_clip_is_bounded_monotonic() {
        let mut prev = -2.0;
        for i in -400..=400 {
            let y = soft_clip(i as f32 / 50.0);
            assert!(y >= prev && y.abs() <= 1.0001);
            prev = y;
        }
    }
}

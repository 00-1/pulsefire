//! AAudio low-latency output driving the device-free `pulsefire_audio::Mixer`.
//!
//! * The data callback owns the mixer: no allocation, locks, logging or I/O.
//!   At each seek it publishes the next count-in start, retaining the
//!   previous loop while its final samples are still queued.
//! * The game thread calls [`AudioOut::anchor`] once per frame: it reads the
//!   AAudio presentation timestamp (stream frame F presented at monotonic T)
//!   and pairs it with the corresponding loop origin -> `pulsefire_core::clock::Anchor`.
//! * Feedback one-shots go through the mixer's bounded SPSC queue.
//!
//! The bring-up song loops forever with a one-bar count-in.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

use crate::loop_clock::LoopClock;
use ndk::audio::{
    AudioCallbackResult, AudioContentType, AudioDirection, AudioFormat, AudioPerformanceMode,
    AudioSharingMode, AudioStream, AudioStreamBuilder, AudioStreamState, AudioUsage, Clockid,
};
use pulsefire_audio::{Mixer, SfxCmd, SfxQueue, Song, SongSpec};
use pulsefire_core::clock::Anchor;
use pulsefire_core::TempoMap;

/// Mixer rate. Quest's native output rate is 48 kHz; requesting it keeps
/// AAudio on the MMAP fast path (a mismatched rate forces a resampler).
pub const RATE: u32 = 48_000;

// Each opened stream has its own frame counter, even after a route change.
static NEXT_EPOCH: AtomicU32 = AtomicU32::new(1);

struct Shared {
    loops: LoopClock,
    epoch: u32,
    disconnected: AtomicBool,
}

pub struct AudioOut {
    stream: AudioStream,
    shared: Arc<Shared>,
    queue: Arc<SfxQueue>,
    pub tempo: TempoMap,
    pub bpm: f64,
    pub title: &'static str,
}

impl AudioOut {
    pub fn start(spec: SongSpec) -> Result<AudioOut, String> {
        let song = Song::generate(spec);
        let tempo = song.tempo.clone();
        let bpm = spec.bpm_milli as f64 / 1000.0;
        let events: Arc<[_]> = Arc::from(song.compile(RATE));
        // One bar of count-in before song frame 0.
        let count_in = -((4.0 * 60.0 / bpm) * RATE as f64) as i64;

        let queue = Arc::new(SfxQueue::new());
        let mut mixer = Mixer::new(RATE, queue.clone());
        mixer.load(events, count_in);
        mixer.set_playing(true);

        let shared = Arc::new(Shared {
            loops: LoopClock::new(-count_in),
            epoch: NEXT_EPOCH.fetch_add(1, Ordering::Relaxed),
            disconnected: AtomicBool::new(false),
        });
        let cb_shared = shared.clone();
        let err_shared = shared.clone();

        let stream = AudioStreamBuilder::new()
            .map_err(|e| format!("AAudio builder: {e:?}"))?
            .direction(AudioDirection::Output)
            .performance_mode(AudioPerformanceMode::LowLatency)
            .sharing_mode(AudioSharingMode::Exclusive)
            .usage(AudioUsage::Game)
            .content_type(AudioContentType::Music)
            .format(AudioFormat::PCM_Float)
            .channel_count(2)
            .sample_rate(RATE as i32)
            .data_callback(Box::new(move |_s, data, frames| {
                // SAFETY: AAudio hands us `frames` interleaved stereo f32 frames.
                let out = unsafe { std::slice::from_raw_parts_mut(data as *mut f32, frames as usize * 2) };
                mixer.render(out);
                if mixer.song_done() {
                    mixer.seek(count_in);
                    cb_shared.loops.begin_loop(mixer.stream_frame());
                }
                AudioCallbackResult::Continue
            }))
            .error_callback(Box::new(move |_s, e| {
                // Only flag here; the game thread reopens the stream.
                err_shared.disconnected.store(true, Ordering::Release);
                let _ = e;
            }))
            .open_stream()
            .map_err(|e| format!("AAudio open: {e:?}"))?;

        let burst = stream.frames_per_burst();
        if burst > 0 {
            let _ = stream.set_buffer_size_in_frames(2 * burst);
        }
        log::info!(
            "AAudio: rate {} ch {} fmt {:?} sharing {:?} perf {:?} burst {} buffer {}/{} song '{}' {} BPM",
            stream.sample_rate(),
            stream.channel_count(),
            stream.format(),
            stream.sharing_mode(),
            stream.performance_mode(),
            burst,
            stream.buffer_size_in_frames(),
            stream.buffer_capacity_in_frames(),
            spec.title,
            bpm
        );
        // Validate before request_start enables the raw stereo f32 callback.
        if stream.sample_rate() != RATE as i32
            || stream.channel_count() != 2
            || !matches!(stream.format(), AudioFormat::PCM_Float)
        {
            return Err("AAudio stream incompatible with 48 kHz stereo float mixer".into());
        }
        stream.request_start().map_err(|e| format!("AAudio start: {e:?}"))?;
        Ok(AudioOut { stream, shared, queue, tempo, bpm, title: spec.title })
    }

    /// Latest positive timestamp. Callers must check advancement before scoring.
    pub fn anchor(&self) -> Option<Anchor> {
        if self.stream.state() != AudioStreamState::Started {
            return None;
        }
        let ts = self.stream.timestamp(Clockid::Monotonic).ok()?;
        if ts.frame_position <= 0 || self.disconnected() {
            return None;
        }
        Some(Anchor {
            epoch: self.shared.epoch,
            frame: ts.frame_position,
            ns: ts.time_nanoseconds,
            origin: self.shared.loops.origin_at(ts.frame_position)?,
            rate: RATE,
        })
    }

    /// Queue a feedback one-shot. Returns false if the queue was full (counted).
    pub fn play(&self, cmd: SfxCmd) -> bool {
        self.queue.push(cmd)
    }

    pub fn disconnected(&self) -> bool {
        self.shared.disconnected.load(Ordering::Acquire)
    }

    /// One-line health summary for periodic logging (control thread only).
    pub fn health(&self) -> String {
        let written = self.stream.frames_written();
        let latency_ms = self
            .stream
            .timestamp(Clockid::Monotonic)
            .ok()
            .map(|ts| {
                // Frames queued ahead of the presented one plus time since that
                // presentation: an estimate of write-to-speaker latency.
                let now = mono_now_ns();
                let ahead = (written - ts.frame_position) as f64 / RATE as f64 * 1e3;
                ahead - (now - ts.time_nanoseconds) as f64 / 1e6
            });
        format!(
            "audio state {:?} xruns {} buffer {} sfx dropped {} output latency ~{}",
            self.stream.state(),
            self.stream.x_run_count(),
            self.stream.buffer_size_in_frames(),
            self.queue.dropped(),
            latency_ms.map(|l| format!("{l:.1}ms")).unwrap_or_else(|| "n/a".into())
        )
    }
}

impl Drop for AudioOut {
    fn drop(&mut self) {
        let _ = self.stream.request_stop();
    }
}

pub fn mono_now_ns() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: valid out-pointer; CLOCK_MONOTONIC always exists on Android.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64
}

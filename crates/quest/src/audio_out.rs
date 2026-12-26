//! AAudio low-latency output driving the device-free `pulsefire_audio::Mixer`.
//!
//! * The data callback owns a [`Deck`] (mixer + transport): no allocation,
//!   deallocation, blocking locks, logging or I/O. Song loads, previews,
//!   pause and resume arrive as transport requests (see `transport`).
//! * The game thread calls [`AudioOut::anchor`] once per frame: it reads the
//!   AAudio presentation timestamp (stream frame F presented at monotonic T)
//!   and pairs it with the origin of the material being presented ->
//!   `pulsefire_core::clock::Anchor`, tagged with the request generation.
//! * Raw timestamps jitter (up to a burst, more on the shared path), so they
//!   go through `pulsefire_core::clock::ClockFilter` before becoming the
//!   anchor: judgement and target placement see a smooth, drift-tracking
//!   mapping instead of per-frame noise.
//! * Timestamps that never arrive or freeze fall back to a clock stamped by
//!   the data callback (`anchor_source`), with the callback-to-speaker
//!   latency learned while timestamps were good.
//! * Exclusive (MMAP) mode is requested first; if the device refuses it the
//!   stream is reopened in shared mode rather than running silent.
//! * Feedback one-shots go through the mixer's bounded SPSC queue; volumes
//!   and the music low-pass through lock-free `MixerControls`.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};
use std::sync::Arc;

use crate::audio_route::Routes;
use crate::perf::CallbackStats;
use crate::transport::{Deck, Request, Transport};
#[cfg(not(target_os = "android"))]
use crate::desktop::audio as device;
#[cfg(target_os = "android")]
use ndk::audio as device;
use device::{
    AudioCallbackResult, AudioContentType, AudioDirection, AudioFormat, AudioPerformanceMode,
    AudioSharingMode, AudioStream, AudioStreamBuilder, AudioStreamState, AudioUsage, Clockid,
};
use pulsefire_audio::mixer::MixerControls;
use pulsefire_audio::{Mixer, SfxCmd, SfxQueue};
use crate::anchor_source::{AnchorSource, Pick, Source, Stamp, StampCell};
use crate::buffer_tuner::BufferTuner;
use pulsefire_core::clock::Anchor;

/// Mixer rate. Quest's native output rate is 48 kHz; requesting it keeps
/// AAudio on the MMAP fast path (a mismatched rate forces a resampler).
pub const RATE: u32 = 48_000;

// Each opened stream has its own frame counter, even after a route change.
static NEXT_EPOCH: AtomicU32 = AtomicU32::new(1);

struct Shared {
    epoch: u32,
    disconnected: AtomicBool,
    /// Flagged by the app (never anchored); also sets `disconnected`.
    stalled: AtomicBool,
    /// Stream frame about to be rendered and when its callback started.
    stamp: StampCell,
    /// Data callback render durations (written by the callback).
    callback: CallbackStats,
    /// The device's count of frames written minus the mixer's count of frames
    /// rendered, read as a callback starts: every earlier block is in both,
    /// so it is exact there, and anywhere else a block may be on its way.
    /// Presentation timestamps use the device's count, the song the mixer's.
    /// AOSP keeps it at 0 even when a starting stream catches up with the
    /// hardware (`mFramesOffsetFromService`), so it is only reported.
    device_ahead: AtomicI64,
    /// Largest absolute gap since this stream opened, including callbacks
    /// between health reports.
    device_peak: AtomicI64,
}

impl Shared {
    fn record_gap(&self, written: i64, rendered: i64) {
        let ahead = written.saturating_sub(rendered);
        self.device_ahead.store(ahead, Ordering::Relaxed);
        if ahead != 0 {
            self.device_peak.fetch_max(ahead.saturating_abs(), Ordering::Relaxed);
        }
    }
}

pub struct AudioOut {
    stream: AudioStream,
    shared: Arc<Shared>,
    queue: Arc<SfxQueue>,
    transport: Arc<Transport>,
    controls: Arc<MixerControls>,
    /// Smoothed presentation clock and its source (game thread only).
    clock: Cell<AnchorSource>,
    /// Grows the buffer a burst at a time after xruns (game thread only).
    tuner: Cell<BufferTuner>,
    /// Output this stream plays through (None if unknown).
    pub route: Option<pulsefire_core::calibration::AudioRoute>,
}

impl AudioOut {
    /// Open and start the stream (silent until a request arrives):
    /// exclusive low-latency first, shared if that fails.
    pub fn open(routes: &Routes) -> Result<AudioOut, String> {
        match Self::open_with(routes, AudioSharingMode::Exclusive) {
            Ok(a) => Ok(a),
            Err(e) => {
                log::warn!("AAudio exclusive stream failed ({e}); trying shared");
                Self::open_with(routes, AudioSharingMode::Shared)
            }
        }
    }

    fn open_with(routes: &Routes, sharing: AudioSharingMode) -> Result<AudioOut, String> {
        let queue = Arc::new(SfxQueue::new());
        let mixer = Mixer::new(RATE, queue.clone());
        let controls = mixer.controls();
        let transport = Arc::new(Transport::default());
        let mut deck = Deck::new(mixer, transport.clone());

        let shared = Arc::new(Shared {
            epoch: NEXT_EPOCH.fetch_add(1, Ordering::Relaxed),
            disconnected: AtomicBool::new(false),
            stalled: AtomicBool::new(false),
            stamp: StampCell::default(),
            callback: CallbackStats::default(),
            device_ahead: AtomicI64::new(0),
            device_peak: AtomicI64::new(0),
        });
        let err_shared = shared.clone();
        let cb_shared = shared.clone();

        let stream = AudioStreamBuilder::new()
            .map_err(|e| format!("AAudio builder: {e:?}"))?
            .direction(AudioDirection::Output)
            .performance_mode(AudioPerformanceMode::LowLatency)
            .sharing_mode(sharing)
            .usage(AudioUsage::Game)
            .content_type(AudioContentType::Music)
            .format(AudioFormat::PCM_Float)
            .channel_count(2)
            .sample_rate(RATE as i32)
            .data_callback(Box::new(move |stream, data, frames| {
                // SAFETY: AAudio hands us `frames` interleaved stereo f32 frames.
                let out = unsafe { std::slice::from_raw_parts_mut(data as *mut f32, frames as usize * 2) };
                let t0 = mono_now_ns();
                cb_shared.record_gap(stream.frames_written(), deck.mixer.stream_frame());
                cb_shared.stamp.write(Stamp { frame: deck.mixer.stream_frame(), ns: t0 });
                deck.render(out);
                let budget = i64::from(frames) * 1_000_000_000 / i64::from(RATE);
                cb_shared.callback.record(mono_now_ns() - t0, budget);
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
            "AAudio: rate {} ch {} fmt {:?} sharing {:?} perf {:?} burst {} buffer {}/{}",
            stream.sample_rate(),
            stream.channel_count(),
            stream.format(),
            stream.sharing_mode(),
            stream.performance_mode(),
            burst,
            stream.buffer_size_in_frames(),
            stream.buffer_capacity_in_frames(),
        );
        // Validate before request_start enables the raw stereo f32 callback.
        if stream.sample_rate() != RATE as i32
            || stream.channel_count() != 2
            || !matches!(stream.format(), AudioFormat::PCM_Float)
        {
            return Err("AAudio stream incompatible with 48 kHz stereo float mixer".into());
        }
        stream.request_start().map_err(|e| format!("AAudio start: {e:?}"))?;
        let route = routes.route_of_device(stream.device_id());
        let clock = AnchorSource::new(shared.epoch, RATE, burst, stream.buffer_size_in_frames());
        log::info!("audio clock: timestamp age cutoff {} ms", clock.max_age_ns() / 1_000_000);
        Ok(AudioOut { stream, shared, queue, transport, controls, clock: Cell::new(clock), tuner: Cell::new(BufferTuner::default()), route })
    }

    /// Post a transport request; returns its generation.
    pub fn post(&self, req: Request) -> u32 {
        if req.events.is_some() && req.playing {
            self.relax_buffer();
        }
        self.transport.post(req)
    }

    pub fn revise_warnings(&self, gen: u32, events: Arc<[pulsefire_audio::mixer::FrameEvent]>) {
        self.transport.revise_warnings(gen, events);
    }

    pub fn controls(&self) -> &Arc<MixerControls> {
        &self.controls
    }

    /// Latest (smoothed) presentation anchor and the request generation
    /// whose material is being presented. Call once per frame: each call
    /// feeds the newest raw timestamp to the clock filter.
    pub fn anchor(&self, now_ns: i64, now: std::time::Instant, recovery: &mut crate::audio_recovery::Recovery) -> Option<(Anchor, u32)> {
        recovery.song_clock(now, self.presentation(now_ns), &self.transport)
    }

    // The clock and latency reports must reject the same broken timestamps.
    fn timestamp(&self, now_ns: i64) -> Option<(Stamp, i64)> {
        let ts = self.stream.timestamp(Clockid::Monotonic).ok()?;
        let written = self.stream.frames_written();
        let stamp = Stamp { frame: ts.frame_position, ns: ts.time_nanoseconds };
        Some((self.clock.get().device_stamp(now_ns, stamp, written)?, written))
    }

    fn latency_ms(&self, now_ns: i64) -> Option<f64> {
        let (ts, written) = self.timestamp(now_ns)?;
        let ahead = (written - ts.frame) as f64 / f64::from(RATE) * 1e3;
        Some(ahead - (now_ns - ts.ns) as f64 / 1e6)
    }

    fn presentation(&self, now_ns: i64) -> Option<Pick> {
        if self.stream.state() != AudioStreamState::Started || self.disconnected() {
            return None;
        }
        let ts = self.timestamp(now_ns).map(|(stamp, _)| stamp);
        let mut clock = self.clock.get();
        self.tune_buffer(now_ns, &mut clock);
        let before = clock.source();
        // Timestamps older than the cutoff (frozen or stalled) count as a
        // failed query: the callback clock takes over after a short gap.
        let pick = clock.update(now_ns, ts, self.shared.stamp.read());
        self.clock.set(clock);
        if clock.source() != before {
            // `jump`: the song clock's step at this switch (new anchor minus
            // old at the same instant; + = ahead). Known once both sources anchored.
            log::warn!(
                "audio clock source {:?} -> {:?} (latency {:.1} ms, ts age max {:.0} ms, jump {})",
                before,
                clock.source(),
                clock.latency_ns() / 1e6,
                clock.max_ts_age_ns as f64 / 1e6,
                clock.last_jump_ns.map(|j| format!("{:+.2} ms", j as f64 / 1e6)).unwrap_or_else(|| "n/a".into())
            );
        }
        pick
    }

    /// New xruns since the last frame: grow the buffer by a burst (see
    /// `buffer_tuner`). Two cheap AAudio getters per frame.
    fn tune_buffer(&self, now_ns: i64, clock: &mut AnchorSource) {
        let mut tuner = self.tuner.get();
        let old = self.stream.buffer_size_in_frames();
        if let Some(want) = tuner.check(
            now_ns,
            self.stream.x_run_count(),
            old,
            self.stream.frames_per_burst(),
            self.stream.buffer_capacity_in_frames(),
        ) {
            let _ = self.stream.set_buffer_size_in_frames(want);
            let got = self.stream.buffer_size_in_frames();
            clock.buffer_changed(got - old);
            log::warn!(
                "audio xruns {}: buffer {} -> {} frames (asked {}, grow {})",
                self.stream.x_run_count(),
                old,
                got,
                want,
                tuner.grows
            );
        }
        self.tuner.set(tuner);
    }

    /// New music starts: give back a burst that one stall long ago cost.
    fn relax_buffer(&self) {
        let mut tuner = self.tuner.get();
        let old = self.stream.buffer_size_in_frames();
        if let Some(want) = tuner.relax(self.stream.x_run_count(), old, self.stream.frames_per_burst()) {
            let _ = self.stream.set_buffer_size_in_frames(want);
            let got = self.stream.buffer_size_in_frames();
            let mut clock = self.clock.get();
            clock.buffer_changed(got - old);
            self.clock.set(clock);
            log::info!("audio clean: buffer {old} -> {got} frames");
        }
        self.tuner.set(tuner);
    }

    /// The app saw no anchor for a fresh start or resume: reopen the stream
    /// through the disconnect path.
    pub fn flag_stalled(&self) {
        self.shared.stalled.store(true, Ordering::Release);
        self.shared.disconnected.store(true, Ordering::Release);
    }

    /// The output device went away (fault injection only; AAudio's error
    /// callback does this for a real one).
    #[cfg(feature = "fault-injection")]
    pub fn flag_disconnected(&self) {
        self.shared.disconnected.store(true, Ordering::Release);
    }

    /// The app flagged this stream as stalled (not a device disconnect).
    pub fn stalled(&self) -> bool {
        self.shared.stalled.load(Ordering::Acquire)
    }

    /// Queue a feedback one-shot. Returns false if the queue was full (counted).
    pub fn play(&self, cmd: SfxCmd) -> bool {
        self.queue.push(cmd)
    }

    /// The feedback queue, for the input poll thread's own clicks.
    pub fn queue(&self) -> Arc<SfxQueue> {
        self.queue.clone()
    }

    pub fn disconnected(&self) -> bool {
        self.shared.disconnected.load(Ordering::Acquire)
    }

    /// One-line health summary for periodic logging (control thread only).
    pub fn health(&self) -> String {
        let latency_ms = self.latency_ms(mono_now_ns());
        let src = self.clock.get();
        let clock = src.ts;
        let (waits, timeouts, peak_ns) = self.queue.producer_waits();
        format!(
            "audio state {:?} {:?} xruns {} grows {} epoch {} device-mixer {}fr peak {}fr buffer {} sfx dropped {} waits {waits} timeouts {timeouts} max {peak_ns}ns output latency ~{} | clock resid max {:.2}ms resets {} rejected {} stale {} | src {} switches {} ts age max {:.0}ms cb lat {:.1}ms jump max {:.2}ms split max {:.2}ms",
            self.stream.state(),
            self.stream.sharing_mode(),
            self.stream.x_run_count(),
            self.tuner.get().grows,
            self.shared.epoch,
            self.shared.device_ahead.load(Ordering::Relaxed),
            self.shared.device_peak.load(Ordering::Relaxed),
            self.stream.buffer_size_in_frames(),
            self.queue.dropped(),
            latency_ms.map(|l| format!("{l:.1}ms")).unwrap_or_else(|| "n/a".into()),
            clock.max_residual_ns as f64 / 1e6,
            clock.resets,
            clock.rejected,
            clock.stale,
            if src.source() == Source::Callback { "cb" } else { "ts" },
            src.switches,
            src.max_ts_age_ns as f64 / 1e6,
            src.latency_ns() / 1e6,
            src.max_jump_ns as f64 / 1e6,
            src.max_split_ns as f64 / 1e6,
        )
    }

    /// Stream facts for the performance HUD / 1 Hz stats line (control
    /// thread only).
    pub fn facts(&self) -> crate::perf::AudioFacts {
        let now = mono_now_ns();
        let latency_ms = self.latency_ms(now).map(|ms| ms as f32);
        crate::perf::AudioFacts {
            rate: RATE,
            burst: self.stream.frames_per_burst(),
            buffer: self.stream.buffer_size_in_frames(),
            exclusive: matches!(self.stream.sharing_mode(), AudioSharingMode::Exclusive),
            xruns: self.stream.x_run_count(),
            sfx_dropped: self.queue.dropped(),
            voice_drops: self.queue.voice_drops(),
            latency_ms,
            anchor_age_ms: self.clock.get().ts.sample_age_ns(now).map(|age| age as f32 / 1e6),
            callback: self.shared.callback.take(),
        }
    }
}

// SAFETY: AudioOut has one control owner at a time and moves to a worker
// to close or back after opening. The Send data callback only reads the
// stream's atomic frames-written counter alongside the control thread.
unsafe impl Send for AudioOut {}

impl Drop for AudioOut {
    fn drop(&mut self) {
        let _ = self.stream.request_stop();
        // Short streams and disconnects can miss the five-second health log.
        let peak = self.shared.device_peak.load(Ordering::Relaxed);
        if peak != 0 {
            let last = self.shared.device_ahead.load(Ordering::Relaxed);
            log::warn!("audio closing epoch {} device-mixer {last}fr peak {peak}fr", self.shared.epoch);
        }
    }
}

#[cfg(all(test, not(target_os = "android")))]
#[test]
fn desktop_callbacks_keep_the_device_and_mixer_in_step() {
    use std::time::{Duration, Instant};
    let audio = AudioOut::open(&Routes::capture()).unwrap();
    let target = i64::from(audio.stream.frames_per_burst()) * 200;
    let start = Instant::now();
    while audio.stream.frames_written() < target {
        assert!(start.elapsed() < Duration::from_secs(5), "desktop stream stopped");
        std::thread::sleep(Duration::from_millis(10));
    }
    let line = audio.health();
    assert!(line.contains("device-mixer 0fr peak 0fr"), "{line}");
    // Model a short mismatch in each direction between two health reports.
    audio.shared.record_gap(96, 288);
    audio.shared.record_gap(384, 288);
    audio.shared.record_gap(480, 480);
    let line = audio.health();
    assert!(line.contains("device-mixer 0fr peak 192fr"), "{line}");
}

pub fn mono_now_ns() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: valid out-pointer; CLOCK_MONOTONIC always exists on Android.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec as i64 * 1_000_000_000 + ts.tv_nsec as i64
}

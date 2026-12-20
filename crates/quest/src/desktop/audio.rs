//! `ndk::audio` as far as `audio_out` uses it: a silent device that calls
//! the data callback once per burst in real time and reports presentation
//! timestamps from the same clock. The device never runs dry: a callback the
//! machine ran late is caught up and the timeline does not move.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const BURST: i32 = 96;
const CAPACITY: i32 = 4096;
/// Presentation delay past the buffer (Quest reports a few ms).
const OUTPUT_NS: i64 = 5_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioCallbackResult {
    Continue,
}
#[derive(Clone, Copy, Debug)]
pub enum AudioContentType {
    Music,
}
#[derive(Clone, Copy, Debug)]
pub enum AudioDirection {
    Output,
}
#[allow(non_camel_case_types)]
#[derive(Clone, Copy, Debug)]
pub enum AudioFormat {
    PCM_Float,
}
#[derive(Clone, Copy, Debug)]
pub enum AudioPerformanceMode {
    LowLatency,
}
#[derive(Clone, Copy, Debug)]
pub enum AudioSharingMode {
    Exclusive,
    Shared,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioStreamState {
    Open,
    Started,
}
#[derive(Clone, Copy, Debug)]
pub enum AudioUsage {
    Game,
}
#[derive(Clone, Copy, Debug)]
pub enum Clockid {
    Monotonic,
}
#[derive(Clone, Copy, Debug)]
pub struct AudioError(pub &'static str);
#[derive(Clone, Copy, Debug)]
pub struct Timestamp {
    pub frame_position: i64,
    pub time_nanoseconds: i64,
}

static UNPLUG: AtomicBool = AtomicBool::new(false);

/// The output in use goes away: its stream reports an error and stops.
pub fn unplug() {
    UNPLUG.store(true, Ordering::Release);
}

/// Stands in for the `&AudioStream` the callbacks get.
pub struct CallbackStream(Arc<Device>);

impl CallbackStream {
    pub fn frames_written(&self) -> i64 {
        self.0.written.load(Ordering::Acquire)
    }
}

type DataCallback = Box<dyn FnMut(&CallbackStream, *mut c_void, i32) -> AudioCallbackResult + Send>;
type ErrorCallback = Box<dyn FnMut(&CallbackStream, AudioError) + Send>;

pub struct AudioStreamBuilder {
    sharing: AudioSharingMode,
    rate: i32,
    data: Option<DataCallback>,
    error: Option<ErrorCallback>,
}

impl AudioStreamBuilder {
    pub fn new() -> Result<Self, AudioError> {
        Ok(Self { sharing: AudioSharingMode::Shared, rate: 48_000, data: None, error: None })
    }
    pub fn direction(self, _: AudioDirection) -> Self {
        self
    }
    pub fn performance_mode(self, _: AudioPerformanceMode) -> Self {
        self
    }
    pub fn sharing_mode(self, sharing: AudioSharingMode) -> Self {
        Self { sharing, ..self }
    }
    pub fn usage(self, _: AudioUsage) -> Self {
        self
    }
    pub fn content_type(self, _: AudioContentType) -> Self {
        self
    }
    pub fn format(self, _: AudioFormat) -> Self {
        self
    }
    pub fn channel_count(self, _: i32) -> Self {
        self
    }
    pub fn sample_rate(self, rate: i32) -> Self {
        Self { rate, ..self }
    }
    pub fn data_callback(self, f: DataCallback) -> Self {
        Self { data: Some(f), ..self }
    }
    pub fn error_callback(self, f: ErrorCallback) -> Self {
        Self { error: Some(f), ..self }
    }
    pub fn open_stream(self) -> Result<AudioStream, AudioError> {
        Ok(AudioStream {
            sharing: self.sharing,
            rate: self.rate,
            data: Mutex::new(self.data.zip(self.error)),
            thread: Mutex::new(None),
            dev: Arc::new(Device { stop: AtomicBool::new(false), start_ns: AtomicI64::new(0), written: AtomicI64::new(0), buffer: AtomicI32::new(CAPACITY) }),
        })
    }
}

struct Device {
    stop: AtomicBool,
    /// CLOCK_MONOTONIC when frame 0 was asked for; 0 before the start.
    start_ns: AtomicI64,
    written: AtomicI64,
    buffer: AtomicI32,
}

pub struct AudioStream {
    sharing: AudioSharingMode,
    rate: i32,
    data: Mutex<Option<(DataCallback, ErrorCallback)>>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    dev: Arc<Device>,
}

impl AudioStream {
    pub fn request_start(&self) -> Result<(), AudioError> {
        let (mut data, mut error) = self.data.lock().unwrap().take().ok_or(AudioError("already started"))?;
        let (dev, rate) = (self.dev.clone(), i64::from(self.rate));
        dev.start_ns.store(crate::audio_out::mono_now_ns(), Ordering::Release);
        *self.thread.lock().unwrap() = Some(std::thread::spawn(move || {
            let stream = CallbackStream(dev.clone());
            let mut buf = vec![0.0f32; 2 * BURST as usize];
            while !dev.stop.load(Ordering::Acquire) {
                if UNPLUG.swap(false, Ordering::AcqRel) {
                    error(&stream, AudioError("disconnected"));
                    return;
                }
                let written = dev.written.load(Ordering::Relaxed);
                let due = dev.start_ns.load(Ordering::Relaxed) + written * 1_000_000_000 / rate;
                let wait = due - crate::audio_out::mono_now_ns();
                if wait > 0 {
                    std::thread::sleep(Duration::from_nanos(wait as u64));
                }
                data(&stream, buf.as_mut_ptr().cast(), BURST);
                dev.written.store(written + i64::from(BURST), Ordering::Release);
            }
        }));
        Ok(())
    }
    pub fn request_stop(&self) -> Result<(), AudioError> {
        self.dev.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.lock().unwrap().take() {
            let _ = t.join();
        }
        Ok(())
    }
    pub fn state(&self) -> AudioStreamState {
        if self.dev.start_ns.load(Ordering::Acquire) != 0 { AudioStreamState::Started } else { AudioStreamState::Open }
    }
    /// The frame leaving the speaker now.
    pub fn timestamp(&self, _: Clockid) -> Result<Timestamp, AudioError> {
        let (start, rate) = (self.dev.start_ns.load(Ordering::Acquire), i64::from(self.rate));
        let first = start + i64::from(self.buffer_size_in_frames()) * 1_000_000_000 / rate + OUTPUT_NS;
        let now = crate::audio_out::mono_now_ns();
        if start == 0 || now < first {
            return Err(AudioError("nothing presented yet"));
        }
        let frame = ((now - first) * rate / 1_000_000_000).min(self.frames_written());
        Ok(Timestamp { frame_position: frame, time_nanoseconds: first + frame * 1_000_000_000 / rate })
    }
    pub fn frames_written(&self) -> i64 {
        self.dev.written.load(Ordering::Acquire)
    }
    pub fn set_buffer_size_in_frames(&self, n: i32) -> Result<i32, AudioError> {
        self.dev.buffer.store(n.clamp(BURST, CAPACITY), Ordering::Release);
        Ok(self.buffer_size_in_frames())
    }
    pub fn buffer_size_in_frames(&self) -> i32 {
        self.dev.buffer.load(Ordering::Acquire)
    }
    pub fn buffer_capacity_in_frames(&self) -> i32 {
        CAPACITY
    }
    pub fn frames_per_burst(&self) -> i32 {
        BURST
    }
    pub fn x_run_count(&self) -> i32 {
        0
    }
    pub fn sample_rate(&self) -> i32 {
        self.rate
    }
    pub fn channel_count(&self) -> i32 {
        2
    }
    pub fn format(&self) -> AudioFormat {
        AudioFormat::PCM_Float
    }
    pub fn sharing_mode(&self) -> AudioSharingMode {
        self.sharing
    }
    pub fn performance_mode(&self) -> AudioPerformanceMode {
        AudioPerformanceMode::LowLatency
    }
    /// No device id: `audio_route` then leaves the route unknown.
    pub fn device_id(&self) -> i32 {
        0
    }
}

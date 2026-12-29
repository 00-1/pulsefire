//! OpenXR + Vulkan game loop for Quest 3.
//!
//! Plays the procedural song through AAudio, renders the chart's targets with
//! the multiview instanced renderer, and judges trigger edges (timestamped by
//! OpenXR, mapped onto the audio clock) with the aim pose located at the edge
//! time. Logs frame pacing, an edge-to-predicted-display estimate, audio
//! health and tap timing every few seconds.
//! Structure follows the openxrs `vulkan.rs` example; see
//! docs/ARCHITECTURE.md for where this is heading.

use std::time::{Duration, Instant};

#[cfg(target_os = "android")]
use android_activity::input::{InputEvent, Keycode};
#[cfg(target_os = "android")]
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent};
#[cfg(not(target_os = "android"))]
use crate::desktop::android::{AndroidApp, MainEvent, PollEvent};
use ash::vk::{self, Handle};
use openxr as xr;

use crate::app::{self, App, Host, Input, PlaySpace, Shot};
use crate::audio_out::{self, AudioOut};
use crate::audio_recovery::worker::{close_stream, Close, ReopenWorker};
use crate::game::{Cue, HandPose, Scene};
use crate::math;
use crate::xr_exit::{self, runtime, xr_ok, Failure, LoopResult};
use crate::render::{warm_scene, Renderer, Targets};
use crate::transport::Request;
use crate::transport::FakeClock;
use pulsefire_game::Profile;
use crate::trigger::{Analog, FireMode, FireReader, Sample, Trigger};
use crate::perf::AudioFacts;
use crate::quality::{eye_rect, Quality};
use crate::foveation;
use crate::haptics::PcmHaptics;
use crate::input_poll;
use crate::slots::Slots;
use crate::lifecycle::{FrameCall, Lifecycle, MenuGates, RecentreGate, SessionAction, XrState};
use pulsefire_game::Key;

const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
const VIEW_COUNT: u32 = 2;
const PIPELINE_DEPTH: usize = 2;
/// Fallback refresh rate when the requested one is not offered.
const DEFAULT_HZ: f32 = 90.0;
/// Background = shader fog colour so distant geometry melts into it.
const CLEAR: [f32; 4] = [0.004, 0.006, 0.020, 1.0];
const STATS_EVERY: Duration = Duration::from_secs(5);

type Res<T> = Result<T, String>;

fn xe<E: std::fmt::Display>(what: &'static str) -> impl Fn(E) -> String {
    move |e| format!("{what}: {e}")
}

/// Fields drop in declaration order: `targets` (views and framebuffers over
/// the swapchain's images) must go before `handle` frees those images.
struct Swapchain {
    targets: Targets,
    handle: xr::Swapchain<xr::Vulkan>,
    resolution: vk::Extent2D,
    /// Foveation level last applied (None: not foveated or not yet set).
    fov_level: Option<foveation::Level>,
}

/// The Vulkan instance; destroyed when dropped (declare it before anything
/// created from it, so it drops last).
struct VkInstance(ash::Instance);

impl std::ops::Deref for VkInstance {
    type Target = ash::Instance;
    fn deref(&self) -> &ash::Instance {
        &self.0
    }
}

impl Drop for VkInstance {
    fn drop(&mut self) {
        unsafe { self.0.destroy_instance(None) };
    }
}

/// The Vulkan device; waits for it to idle and destroys it when dropped.
/// Everything created on it (renderer, targets, `FrameSync`, the XR session
/// using it) is declared after it, so it drops first on every exit path,
/// setup and frame errors included.
struct VkDevice(ash::Device);

impl std::ops::Deref for VkDevice {
    type Target = ash::Device;
    fn deref(&self) -> &ash::Device {
        &self.0
    }
}

impl Drop for VkDevice {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.device_wait_idle();
            self.0.destroy_device(None);
        }
    }
}

/// The driver's compiled shaders from the last launch (`pipeline_cache`).
struct ShaderCache<'a> {
    device: &'a ash::Device,
    cache: vk::PipelineCache,
    path: Option<std::path::PathBuf>,
}

impl<'a> ShaderCache<'a> {
    /// Without a data folder, or if the driver refuses, the cache is null and
    /// everything is compiled.
    unsafe fn load(device: &'a ash::Device, path: Option<std::path::PathBuf>) -> Self {
        let kept = path.as_deref().map(crate::pipeline_cache::take).unwrap_or_default();
        let make = |data: &[u8]| device.create_pipeline_cache(&vk::PipelineCacheCreateInfo::default().initial_data(data), None);
        let cache = make(&kept).or_else(|_| make(&[])).unwrap_or_else(|e| {
            log::warn!("pipeline cache: {e}");
            vk::PipelineCache::null()
        });
        log::info!("pipeline cache: {} bytes from the last launch", kept.len());
        ShaderCache { device, cache, path }
    }

    /// Writes it for the next launch, off this thread.
    unsafe fn keep(&mut self) {
        let Some(path) = self.path.take().filter(|_| self.cache != vk::PipelineCache::null()) else { return };
        let data = match self.device.get_pipeline_cache_data(self.cache) {
            Ok(data) => data,
            Err(e) => return log::warn!("pipeline cache data: {e}"),
        };
        let write = move || match crate::pipeline_cache::keep(&path, &data) {
            Ok(()) => log::info!("pipeline cache: {} bytes kept", data.len()),
            Err(e) => log::warn!("pipeline cache not kept: {e}"),
        };
        if let Err(e) = std::thread::Builder::new().name("pipeline-cache".into()).spawn(write) {
            log::warn!("pipeline cache not kept: {e}");
        }
    }
}

impl Drop for ShaderCache<'_> {
    fn drop(&mut self) {
        // Pipelines outlive the cache they were made through.
        unsafe { self.device.destroy_pipeline_cache(self.cache, None) }
    }
}

/// Command pool, per-slot fences and the timestamp query pool. Waits for the
/// device to idle, then destroys them when dropped.
struct FrameSync<'a> {
    device: &'a ash::Device,
    pool: vk::CommandPool,
    fences: Vec<vk::Fence>,
    query_pool: Option<vk::QueryPool>,
}

impl Drop for FrameSync<'_> {
    fn drop(&mut self) {
        unsafe {
            let _ = self.device.device_wait_idle();
            if let Some(qp) = self.query_pool {
                self.device.destroy_query_pool(qp, None);
            }
            for &f in &self.fences {
                self.device.destroy_fence(f, None);
            }
            self.device.destroy_command_pool(self.pool, None);
        }
    }
}

// Declared after the swapchain slot so early returns drain submitted work
// before OpenXR releases the images. Never wait on an unsubmitted fence.
struct DrainQueue<'a>(&'a ash::Device);

impl Drop for DrainQueue<'_> {
    fn drop(&mut self) {
        unsafe { let _ = self.0.device_wait_idle(); }
    }
}

/// The audio stream across a stopped session.
#[derive(Clone, Copy, PartialEq)]
enum Rest {
    Awake,
    /// The session just stopped: close the stream.
    Due,
    /// Closed; open a new one when the session is back.
    Asleep,
}

struct Hands {
    set: xr::ActionSet,
    trigger: xr::Action<bool>,
    /// Grip (squeeze), firing when SETTINGS > FIRE says so.
    squeeze: xr::Action<bool>,
    /// The same buttons as pull depths, for our own fire point (SETTINGS > PULL).
    pulls: [xr::Action<f32>; 2],
    haptic: xr::Action<xr::Haptic>,
    /// Kept for its spaces.
    #[allow(dead_code)]
    aim: xr::Action<xr::Posef>,
    aim_spaces: Vec<xr::Space>,
    menu: xr::Action<bool>,
    confirm: xr::Action<bool>,
    back: xr::Action<bool>,
    stick: xr::Action<xr::Vector2f>,
    paths: [xr::Path; 2],
    /// Require a release before a press counts after focus is regained.
    gates: [Trigger; 2],
    menu_gates: [MenuGates; 2],
    confirm_hold: crate::lifecycle::ConfirmHold,
    readers: [FireReader; 2],
    /// Fire mode and point the gates were last fed with; a change resets them.
    fire: (FireMode, Option<f32>),
}

impl Hands {
    /// The next press needs a release first.
    fn reset_gates(&mut self) {
        self.gates = Default::default();
        self.menu_gates = Default::default();
        self.confirm_hold = Default::default();
        self.readers = Default::default();
    }
}

/// The `debug.pulsefire.input` experiment: a thread that owns action syncs and
/// button reads (see `input_poll`). Stops and joins when dropped, so declare
/// it after the session.
struct InputPoller {
    state: std::sync::Arc<PollState>,
    thread: Option<std::thread::JoinHandle<()>>,
    period_ms: u64,
}

#[derive(Default)]
struct PollState {
    shared: std::sync::Mutex<input_poll::Shared>,
    queue: std::sync::Mutex<Option<std::sync::Arc<pulsefire_audio::SfxQueue>>>,
    stop: std::sync::atomic::AtomicBool,
    /// Only non-terminal errors allow the frame loop to take input back.
    failure: std::sync::OnceLock<Failure>,
}

impl InputPoller {
    fn spawn(session: &xr::Session<xr::Vulkan>, hands: &Hands, period_ms: u64) -> Option<InputPoller> {
        let state = std::sync::Arc::new(PollState::default());
        let (session, set, paths, shared) = (session.clone(), hands.set.clone(), hands.paths, state.clone());
        let (trigger, squeeze, pulls) = (hands.trigger.clone(), hands.squeeze.clone(), hands.pulls.clone());
        let (confirm, back, menu, stick) = (hands.confirm.clone(), hands.back.clone(), hands.menu.clone(), hands.stick.clone());
        let thread = std::thread::Builder::new().name("input-poll".into()).spawn(move || {
            use std::sync::atomic::Ordering;
            // SAFETY: plain syscall on this thread; a refusal only leaves the default priority.
            unsafe { libc::setpriority(libc::PRIO_PROCESS as _, 0, -10) };
            let mut readers: [FireReader; 2] = Default::default();
            let mut menu_gates: [MenuGates; 2] = Default::default();
            let mut read_epoch = 0;
            let mut read = |raw: &mut [input_poll::Raw; 2], cfg: &input_poll::Config, epoch: u32| -> LoopResult<i64> {
                if epoch != read_epoch {
                    readers = Default::default();
                    menu_gates = Default::default();
                    read_epoch = epoch;
                }
                session.sync_actions(&[(&set).into()]).map_err(runtime("sync actions"))?;
                let synced_ns = audio_out::mono_now_ns();
                for (h, r) in raw.iter_mut().enumerate() {
                    let sync_xr = cfg.xr_to_mono.map(|o| synced_ns - o);
                    [r.trigger, r.grip] = fire_buttons(&mut readers[h], [&trigger, &squeeze], &pulls, &session, paths[h], (cfg.fire, cfg.point), sync_xr)?;
                    let actions = [&confirm, &back, &menu];
                    let menu;
                    [r.confirm, r.back, menu] = menu_gates[h].sync(actions.map(|a| button_sample(a, &session, paths[h]).ok().flatten()));
                    r.menu = menu.is_some();
                    r.confirm_down = menu_gates[h].confirm_down();
                    r.stick = menu_gates[h].stick(stick_sample(&stick, &session, paths[h]));
                }
                Ok(synced_ns)
            };
            let period = Duration::from_millis(period_ms);
            let mut due = Instant::now();
            while !shared.stop.load(Ordering::Acquire) {
                let poll = lock(&shared.shared).start();
                if poll.config.live {
                    let t0 = Instant::now();
                    let mut raw = [input_poll::Raw::default(); 2];
                    match read(&mut raw, &poll.config, poll.epoch) {
                        Ok(synced_ns) => {
                            let us = t0.elapsed().as_micros() as u32;
                            // Taken first: one lock order everywhere.
                            let queue = lock(&shared.queue);
                            lock(&shared.shared).apply(poll, raw, synced_ns, us, |h| {
                                let cmd = crate::game::shot_click(h, synced_ns);
                                queue.as_ref().is_some_and(|q| q.push(cmd))
                            });
                        }
                        Err(e) => {
                            let _ = shared.failure.set(e);
                            return;
                        }
                    }
                }
                due += period;
                let now = Instant::now();
                if due > now {
                    std::thread::sleep(due - now);
                } else {
                    due = now; // overran: no burst of catch-up syncs
                }
            }
        });
        match thread {
            Ok(t) => {
                log::info!("input: polling every {period_ms} ms (debug.pulsefire.input)");
                Some(InputPoller { state, thread: Some(t), period_ms })
            }
            Err(e) => {
                log::warn!("input poll thread: {e}; syncing once per frame");
                None
            }
        }
    }
}

impl Drop for InputPoller {
    fn drop(&mut self) {
        self.state.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A poisoned lock still holds usable state (release builds abort on panic).
fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn stick_sample(a: &xr::Action<xr::Vector2f>, session: &xr::Session<xr::Vulkan>, path: xr::Path) -> Option<[f32; 2]> {
    let v = a.state(session, path).ok()?;
    v.is_active.then_some([v.current_state.x, v.current_state.y])
}

/// One hand's button after the last sync (None: inactive).
fn button_sample(a: &xr::Action<bool>, session: &xr::Session<xr::Vulkan>, path: xr::Path) -> Result<Option<Sample>, xr::sys::Result> {
    let st = a.state(session, path)?;
    Ok(st.is_active.then_some(Sample {
        down: st.current_state,
        changed: st.changed_since_last_sync,
        last_change_time: st.last_change_time.as_nanos(),
    }))
}

/// Both fire buttons of one hand after a sync, through our own fire point if
/// one is set.
fn fire_buttons(
    reader: &mut FireReader,
    buttons: [&xr::Action<bool>; 2],
    pulls: &[xr::Action<f32>; 2],
    session: &xr::Session<xr::Vulkan>,
    path: xr::Path,
    (fire, point): (FireMode, Option<f32>),
    sync_xr: Option<i64>,
) -> LoopResult<[Option<Sample>; 2]> {
    let (mut samples, mut analog) = ([None; 2], [None; 2]);
    // GRIP still reads the trigger: it fires when the profile has no squeeze.
    for i in 0..if fire == FireMode::Trigger { 1 } else { 2 } {
        samples[i] = button_sample(buttons[i], session, path).map_err(runtime("fire state"))?;
        let v = pulls[i].state(session, path).map_err(runtime("pull state"))?;
        analog[i] = v.is_active.then_some(Analog { value: v.current_state, last_change_time: v.last_change_time.as_nanos() });
    }
    let (samples, line) = reader.read(point, samples, analog, sync_xr);
    if let Some(line) = line {
        log::info!("{line}");
    }
    Ok(samples)
}

pub fn run(app: AndroidApp) -> Res<()> {
    #[cfg(not(target_os = "android"))]
    let platform = ();
    #[cfg(target_os = "android")]
    let platform = unsafe { xr::AndroidPlatformInfo::new(app.vm_as_ptr(), app.activity_as_ptr()) };
    let entry = unsafe { xr::Entry::load(&platform) }.map_err(xe("load OpenXR loader"))?;
    let avail = entry.enumerate_extensions().map_err(xe("enumerate extensions"))?;
    if !avail.khr_vulkan_enable2 {
        return Err("runtime lacks XR_KHR_vulkan_enable2".into());
    }
    let mut exts = xr::ExtensionSet::default();
    exts.khr_vulkan_enable2 = true;
    #[cfg(target_os = "android")]
    {
        if !avail.khr_android_create_instance {
            return Err("runtime lacks XR_KHR_android_create_instance".into());
        }
        exts.khr_android_create_instance = true;
        exts.khr_android_thread_settings = avail.khr_android_thread_settings;
    }
    exts.ext_local_floor = avail.ext_local_floor;
    exts.fb_display_refresh_rate = avail.fb_display_refresh_rate;
    exts.khr_convert_timespec_time = avail.khr_convert_timespec_time;
    exts.ext_performance_settings = avail.ext_performance_settings;
    exts.meta_performance_metrics = avail.meta_performance_metrics;
    // Quest 3 Touch Plus has its own profile; without it the runtime emulates oculus/touch.
    exts.meta_touch_controller_plus = avail.meta_touch_controller_plus;
    // PCM one-shots for sharp hit transients (haptics.rs); vibration otherwise.
    exts.fb_haptic_pcm = avail.fb_haptic_pcm;
    // GDD §7: taking the headset off pauses (proximity sensor). Without it
    // only the session state changes the runtime makes on doffing pause.
    exts.ext_user_presence = avail.ext_user_presence;
    log::info!("user presence events: {}", avail.ext_user_presence);
    // Fixed foveation (docs/research/claude5-20261218-foveation.md): all four
    // or none; the Vulkan device feature is checked later.
    let fov_exts = avail.fb_swapchain_update_state && avail.fb_foveation && avail.fb_foveation_configuration && avail.fb_foveation_vulkan;
    exts.fb_swapchain_update_state = fov_exts;
    exts.fb_foveation = fov_exts;
    exts.fb_foveation_configuration = fov_exts;
    exts.fb_foveation_vulkan = fov_exts;
    let instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "Pulsefire",
                application_version: 1,
                engine_name: "pulsefire",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &exts,
            &[],
            &platform,
        )
        .map_err(xe("create instance"))?;
    let props = instance.properties().map_err(xe("instance properties"))?;
    log::info!(
        "runtime {} {} (refresh-rate ext {}, timespec ext {})",
        props.runtime_name,
        props.runtime_version,
        avail.fb_display_refresh_rate,
        avail.khr_convert_timespec_time
    );
    let system = instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .map_err(xe("get system"))?;
    // The runtime lists its preferred mode first, which may be passthrough:
    // take OPAQUE wherever it is in the list.
    let modes = instance.enumerate_environment_blend_modes(system, VIEW_TYPE).map_err(xe("blend modes"))?;
    let opaque = xr::EnvironmentBlendMode::OPAQUE;
    let blend = if modes.contains(&opaque) { opaque } else { modes.first().copied().unwrap_or(opaque) };
    log::info!("blend mode {blend:?} of {modes:?}");

    let reqs = instance
        .graphics_requirements::<xr::Vulkan>(system)
        .map_err(xe("graphics requirements"))?;
    let want = xr::Version::new(1, 1, 0);
    if want < reqs.min_api_version_supported || want.major() > reqs.max_api_version_supported.major() {
        return Err(format!(
            "runtime wants Vulkan {}..{}",
            reqs.min_api_version_supported, reqs.max_api_version_supported
        ));
    }

    unsafe { run_vulkan(&app, &instance, system, blend, avail, fov_exts) }
}

#[allow(clippy::missing_transmute_annotations)]
unsafe fn run_vulkan(
    app: &AndroidApp,
    instance: &xr::Instance,
    system: xr::SystemId,
    blend: xr::EnvironmentBlendMode,
    avail: xr::ExtensionSet,
    fov_exts: bool,
) -> Res<()> {
    let vk_entry = ash::Entry::load().map_err(xe("load libvulkan"))?;
    let app_info = vk::ApplicationInfo::default()
        .application_version(1)
        .engine_version(1)
        .api_version(vk::make_api_version(0, 1, 1, 0));
    let vk_instance = {
        let raw = instance
            .create_vulkan_instance(
                system,
                std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                &vk::InstanceCreateInfo::default().application_info(&app_info) as *const _ as *const _,
            )
            .map_err(xe("xr create vk instance"))?
            .map_err(|r| format!("vkCreateInstance: {:?}", vk::Result::from_raw(r)))?;
        VkInstance(ash::Instance::load(vk_entry.static_fn(), vk::Instance::from_raw(raw as _)))
    };
    let pdev = vk::PhysicalDevice::from_raw(
        instance
            .vulkan_graphics_device(system, vk_instance.handle().as_raw() as _)
            .map_err(xe("xr graphics device"))? as _,
    );
    let pprops = vk_instance.get_physical_device_properties(pdev);
    let name = std::ffi::CStr::from_ptr(pprops.device_name.as_ptr()).to_string_lossy();
    log::info!("vulkan device {name}, api {}", pprops.api_version);
    let qfi = vk_instance
        .get_physical_device_queue_family_properties(pdev)
        .iter()
        .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or("no graphics queue")? as u32;
    // Foveation needs VK_EXT_fragment_density_map with non-subsampled
    // attachments (our MSAA, depth and swapchain images are ordinary).
    let fdm = fov_exts && {
        let has_ext = vk_instance
            .enumerate_device_extension_properties(pdev)
            .map(|v| v.iter().any(|e| e.extension_name_as_c_str() == Ok(vk::EXT_FRAGMENT_DENSITY_MAP_NAME)))
            .unwrap_or(false);
        let mut f = vk::PhysicalDeviceFragmentDensityMapFeaturesEXT::default();
        if has_ext {
            let mut f2 = vk::PhysicalDeviceFeatures2::default().push_next(&mut f);
            vk_instance.get_physical_device_features2(pdev, &mut f2);
        }
        log::info!(
            "foveation: xr exts {fov_exts}, vk ext {has_ext}, fdm {} non-subsampled {}",
            f.fragment_density_map,
            f.fragment_density_map_non_subsampled_images
        );
        has_ext && f.fragment_density_map == vk::TRUE && f.fragment_density_map_non_subsampled_images == vk::TRUE
    };
    let make_device = |fdm: bool| -> Res<ash::Device> {
        let mut mv = vk::PhysicalDeviceMultiviewFeatures { multiview: vk::TRUE, ..Default::default() };
        let mut fdm_features = vk::PhysicalDeviceFragmentDensityMapFeaturesEXT::default()
            .fragment_density_map(true)
            .fragment_density_map_non_subsampled_images(true);
        let dev_exts = [vk::EXT_FRAGMENT_DENSITY_MAP_NAME.as_ptr()];
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(qfi).queue_priorities(&[1.0])];
        let mut info = vk::DeviceCreateInfo::default().queue_create_infos(&queues).push_next(&mut mv);
        if fdm {
            info = info.enabled_extension_names(&dev_exts).push_next(&mut fdm_features);
        }
        let raw = instance
            .create_vulkan_device(
                system,
                std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                pdev.as_raw() as _,
                &info as *const _ as *const _,
            )
            .map_err(xe("xr create vk device"))?
            .map_err(|r| format!("vkCreateDevice: {:?}", vk::Result::from_raw(r)))?;
        Ok(ash::Device::load(vk_instance.fp_v1_0(), vk::Device::from_raw(raw as _)))
    };
    // The runtime adds its own device extensions; if ours clash, play unfoveated.
    let (device, fdm) = match make_device(fdm) {
        Ok(d) => (d, fdm),
        Err(e) if fdm => {
            log::warn!("device with fragment density map failed ({e}); retrying without foveation");
            (make_device(false)?, false)
        }
        Err(e) => return Err(e),
    };
    let device = VkDevice(device);
    log::info!("foveation {}", if fdm { "on (fragment density map)" } else { "off" });
    let queue = device.get_device_queue(qfi, 0);

    let (session, mut frame_wait, mut frame_stream) = instance
        .create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: vk_instance.handle().as_raw() as _,
                physical_device: pdev.as_raw() as _,
                device: device.handle().as_raw() as _,
                queue_family_index: qfi,
                queue_index: 0,
            },
        )
        .map_err(xe("create session"))?;

    // Swapchain format: prefer sRGB RGBA8 so linear clear values are encoded correctly.
    let formats = session.enumerate_swapchain_formats().map_err(xe("swapchain formats"))?;
    let format = color_format(&formats, |f| {
        let features = vk_instance.get_physical_device_format_properties(pdev, f).optimal_tiling_features;
        if !features.contains(vk::FormatFeatureFlags::COLOR_ATTACHMENT_BLEND) {
            return false;
        }
        // Match the transient stereo color attachment in Renderer::with_cache.
        match vk_instance.get_physical_device_image_format_properties(
            pdev,
            f,
            vk::ImageType::TYPE_2D,
            vk::ImageTiling::OPTIMAL,
            vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSIENT_ATTACHMENT,
            vk::ImageCreateFlags::empty(),
        ) {
            Ok(p) => p.max_array_layers >= VIEW_COUNT && p.sample_counts.contains(vk::SampleCountFlags::TYPE_4),
            Err(e) => {
                log::warn!("swapchain format {} MSAA query: {e:?}", f.as_raw());
                false
            }
        }
    })
    .ok_or_else(|| format!("no blendable stereo 4x color format in {formats:?}"))?;
    log::info!("swapchain format {}", format.as_raw());

    let hands = make_hands(instance, &session)?;
    let mut shaders = ShaderCache::load(&device, app.internal_data_path().map(|d| d.join("pipelines.bin")));
    let mut renderer = Renderer::with_cache(&vk_instance, &device, pdev, format, PIPELINE_DEPTH, fdm, shaders.cache)?;

    let mut sync = FrameSync { device: &device, pool: vk::CommandPool::null(), fences: Vec::with_capacity(PIPELINE_DEPTH), query_pool: None };
    sync.pool = device
        .create_command_pool(
            &vk::CommandPoolCreateInfo::default()
                .queue_family_index(qfi)
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER | vk::CommandPoolCreateFlags::TRANSIENT),
            None,
        )
        .map_err(xe("command pool"))?;
    let cmds = device
        .allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(sync.pool)
                .command_buffer_count(PIPELINE_DEPTH as u32),
        )
        .map_err(xe("command buffers"))?;
    for _ in 0..PIPELINE_DEPTH {
        let f = device
            .create_fence(&vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED), None)
            .map_err(xe("fence"))?;
        sync.fences.push(f);
    }
    // GPU frame time: a timestamp pair per pipeline slot, read back after
    // that slot's fence signals (never blocks on in-flight work).
    let ts_bits = vk_instance.get_physical_device_queue_family_properties(pdev)[qfi as usize].timestamp_valid_bits;
    let ts_period_ns = f64::from(pprops.limits.timestamp_period);
    // Mesa's software device (25.0, desktop runs only) crashes on timestamps.
    let software = cfg!(not(target_os = "android")) && name.contains("llvmpipe");
    sync.query_pool = if ts_bits > 0 && !software {
        device
            .create_query_pool(
                &vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(2 * PIPELINE_DEPTH as u32),
                None,
            )
            .map_err(|e| log::warn!("timestamp query pool: {e}"))
            .ok()
    } else {
        None
    };
    let (fences, query_pool) = (sync.fences.clone(), sync.query_pool);
    let mut queries_written = [false; PIPELINE_DEPTH];
    // The run each slot's timed frame was live play of, for `song_perf`.
    let mut query_run: [Option<crate::song_perf::RunKey>; PIPELINE_DEPTH] = [None; PIPELINE_DEPTH];

    let mut swapchain: Option<Swapchain> = None;
    let _drain = DrainQueue(&device);
    let mut events = xr::EventDataBuffer::new();
    // Android activity + XR session state: pauses, foregrounding, input gating.
    let mut lc = Lifecycle::default();
    let mut hold_watch = crate::lifecycle::HoldWatch::default();
    let mut frame = 0usize;
    #[cfg(not(target_os = "android"))]
    let mut previous_draw = None;
    let mut launch_draw = 0u32;
    let mut scene = Scene::default();
    let mut shots: Vec<Shot> = Vec::with_capacity(4);
    let mut views = [xr::View { pose: xr::Posef::IDENTITY, fov: xr::Fovf::default() }; VIEW_COUNT as usize];
    let mut stats_at = Instant::now();
    let mut perf_at = Instant::now();
    // The runtime can take a refresh request made at READY and never act on it
    // (Quest 3, Horizon OS 210): ask again once focused, a few times at most.
    let mut refresh_tries = 0_u8;
    let mut refresh_at = Instant::now();
    // One `perf song` line as each run ends (`song_perf.rs`).
    let mut song_perf = crate::song_perf::SongPerf::default();
    // Runtime-side counters (XR_META_performance_metrics), once the session runs.
    let mut meta: Option<MetaMetrics> = None;
    let mut hands = hands;
    // Experiment, off by default: the poll thread owns input when it runs.
    // `adb shell setprop debug.pulsefire.skip land` (or sky, or glow; then
    // restart) leaves that out, to read its GPU cost from the `perf` line.
    let skip = crate::render::passes::Skip::from_property(&debug_property(c"debug.pulsefire.skip"));
    log::info!("picture without: {skip}");
    // `adb shell setprop debug.pulsefire.quality 0` (then restart) never
    // lowers the picture to hold the frame rate; 1 to 4 hold that step.
    let mut quality = Quality::from_property(&debug_property(c"debug.pulsefire.quality"));
    let mut was_in_song = false;
    // What the last drawn frame's own work took, without waiting for the GPU.
    let mut busy_ns = 0i64;
    // `adb shell setprop debug.pulsefire.latch off` (then restart) draws with
    // the poses read at the start of the frame, to compare.
    let latching = debug_property(c"debug.pulsefire.latch") != b"off";
    log::info!("late latch: {latching}");
    let poll_ms = input_poll::period_ms(&debug_property(c"debug.pulsefire.input"));
    let mut poller: Option<InputPoller> = None;
    // Hands whose shot already clicked before aim location.
    let mut early = app::EarlyClicks::default();
    let mut xr_to_mono: Option<i64> = None;
    // XrTime of the previous xrSyncActions (edge time sanity bounds).
    let mut last_sync_xr: Option<i64> = None;
    let mut offset_at = Instant::now() - STATS_EVERY;
    let mut head = [0.0, 1.6, 0.0];
    let mut yaw = 0.0f32;
    let mut head_rot = [0.0, 0.0, 0.0, 1.0];

    // Audio drives the clock; without it the game runs on a display-clock stand-in.
    let routes = crate::audio_route::Routes::capture();
    let mut audio: Option<AudioOut> = None;
    let mut reopening = ReopenWorker::new();
    let mut retry_audio = false;
    let mut recovery = crate::audio_recovery::Recovery::default();
    // Even the first driver call can hang. Keep polling Android and XR
    // while it runs, with the same input deadline as a device change.
    let initial = routes.clone();
    if let Err(e) = reopening.initial(move || {
        #[cfg(feature = "fault-injection")]
        crate::fault::configured().stall(crate::fault::Step::AudioOpen);
        AudioOut::open(&initial).map_err(|e| log::error!("initial audio open failed: {e}")).ok()
    }) {
        log::error!("audio reopen worker: {e}");
        recovery.failed(Instant::now());
    }
    // While the session is stopped (Home, headset asleep) the stream is
    // closed: it would hold the exclusive output and wake the CPU for silence.
    let mut rest = Rest::Awake;
    let mut closing: Option<std::thread::JoinHandle<()>> = None;
    let mut fake = FakeClock::default();
    // Boxed once: two 4 KB buffers, filled and sent on this thread each frame.
    let mut pcm: Box<PcmHaptics> = Box::default();
    let mut rate_probe = crate::haptics::RateProbe::default();
    let pcm_wanted = instance.exts().fb_haptic_pcm.is_some() && !haptics_buzz_only();
    let data_dir = app.internal_data_path().unwrap_or_else(|| std::path::PathBuf::from("/data/local/tmp"));
    // Every player slot is read here, so switching needs no file access.
    let (slots, on_disk) = Slots::open(data_dir);
    let seated = on_disk.profiles[on_disk.player].settings.flag(Key::Seated);
    let (mut root, mut stage) = crate::reference_space::Root::open(avail.ext_local_floor, seated, |kind, play| {
        session.create_reference_space(kind, posef(play))
    }).map_err(xe("reference space"))?;
    log::info!("play space {:?}, floor y {:.2} m", root.kind, root.play.pos[1]);
    // Keep LOCAL alive for Meta-button events even on a floor-based root.
    let _local_probe = if root.kind == xr::ReferenceSpaceType::LOCAL {
        None
    } else {
        session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY).ok()
    };
    // Face the player on start; later on request or a runtime recentre,
    // only on a fresh tracked head from this session (`RecentreGate`).
    let mut recentre = RecentreGate::default();
    let mut changes = std::collections::VecDeque::new();
    let mut root_since = i64::MIN;

    let mut game = App::new(on_disk.profiles[on_disk.player].clone(), audio_out::RATE);
    // `adb shell setprop debug.pulsefire.haptics sync` (then restart): a pulse
    // on every calibration click, for tools/haptic_sync.py.
    game.haptic_sync.on = debug_property(c"debug.pulsefire.haptics") == b"sync";
    if game.haptic_sync.on {
        log::info!("haptics: a pulse on every calibration click");
    }
    // `adb shell setprop debug.pulsefire.perfhud on` (then restart): the
    // performance HUD and its frame-time graph, whatever SETTINGS say.
    game.perf_hud_forced = debug_property(c"debug.pulsefire.perfhud") == b"on";
    if game.perf_hud_forced {
        log::info!("perf hud on (debug.pulsefire.perfhud)");
    }
    game.fe.set_players(on_disk.player, on_disk.profiles);
    game.fe.set_player_saves(std::array::from_fn(|n| slots.writable(n)));
    // Song select offers REPLAY for these.
    for name in &on_disk.replays {
        game.fe.set_saved_replay(name);
    }
    game.fe.set_guided(true);
    // `adb shell setprop debug.pulsefire.lab on` (then restart): LAB in
    // SETTINGS and on the pause menu turns the feel knobs.
    if debug_property(c"debug.pulsefire.lab") == b"on" {
        log::info!("lab on");
        game.fe.enable_lab();
    }

    #[cfg(feature = "fault-injection")]
    let fault = crate::fault::configured();
    #[cfg(feature = "fault-injection")]
    let mut route_change = crate::fault::RouteChange::default();
    // Did the last frame wait ask for a picture?
    let mut shown = true;
    let result: LoopResult<()> = (|| 'main: loop {
        if poll_activity(app, &mut lc) {
            let start = Instant::now();
            log::info!("Android Destroy: stopping input");
            drop(poller.take());
            log::info!("requesting XR exit at {} ms", start.elapsed().as_millis());
            break 'main xr_exit::shutdown(
                || start.elapsed(),
                std::thread::sleep,
                || session.request_exit(),
                || Ok(instance.poll_event(&mut events)?.map(|event| match event {
                    xr::Event::SessionStateChanged(e) => e.state(),
                    xr::Event::InstanceLossPending(_) => xr::SessionState::LOSS_PENDING,
                    _ => xr::SessionState::UNKNOWN,
                })),
                || session.end().map(|_| ()),
            );
        }

        // The session was ended in this pass.
        let mut ended = false;
        // The last frame predates any EventsLost in this drain. Check its
        // timer now, but give queued state changes priority over a guess.
        let mut probe = lc.probe_end(shown, audio_out::mono_now_ns());
        while let Some(event) = instance.poll_event(&mut events).map_err(runtime("poll event"))? {
            match event {
                xr::Event::DisplayRefreshRateChangedFB(e) => {
                    log::info!(
                        "display refresh changed {} -> {} Hz",
                        e.from_display_refresh_rate(),
                        e.to_display_refresh_rate(),
                    );
                }
                xr::Event::SessionStateChanged(e) => {
                    probe = false;
                    log::info!("session state {:?}", e.state());
                    let state = match e.state() {
                        xr::SessionState::READY => XrState::Ready,
                        xr::SessionState::SYNCHRONIZED => XrState::Synchronized,
                        xr::SessionState::VISIBLE => XrState::Visible,
                        xr::SessionState::FOCUSED => XrState::Focused,
                        xr::SessionState::STOPPING => XrState::Stopping,
                        xr::SessionState::EXITING => XrState::Exiting,
                        xr::SessionState::LOSS_PENDING => XrState::LossPending,
                        _ => XrState::Other,
                    };
                    if state == XrState::Focused {
                        refresh_tries = 0;
                        refresh_at = Instant::now();
                    }
                    match lc.session(state) {
                        SessionAction::Begin => {
                            match session.begin(VIEW_TYPE) {
                                // Already begun, if the events between were lost.
                                Ok(_) | Err(xr::sys::Result::ERROR_SESSION_RUNNING) => {}
                                Err(e) => return Err(runtime("session begin")(e)),
                            }
                            shown = true;
                            drop(poller.take());
                            poller = poll_ms.and_then(|ms| InputPoller::spawn(&session, &hands, ms));
                            if avail.fb_display_refresh_rate {
                                set_refresh_rate(&session, game.fe.profile.settings.get(Key::RefreshRate) as f32);
                            }
                            set_perf_levels(instance, &session);
                            set_thread_roles(instance, &session);
                            if meta.is_none() {
                                meta = MetaMetrics::start(instance, &session);
                            }
                        }
                        SessionAction::End => {
                            // Join any in-flight action read before ending the session.
                            drop(poller.take());
                            xr_exit::ended(session.end())?;
                            ended = true;
                        }
                        SessionAction::Exit => break 'main Ok(()),
                        SessionAction::None => {}
                    }
                }
                xr::Event::PerfSettingsEXT(e) => {
                    log::warn!(
                        "perf notification {:?}/{:?}: {:?} -> {:?}",
                        e.domain(),
                        e.sub_domain(),
                        e.from_level(),
                        e.to_level()
                    );
                    game.perf.notify(e.domain() == xr::sys::PerfSettingsDomainEXT::GPU, e.to_level().into_raw());
                }
                xr::Event::ReferenceSpaceChangePending(e) => {
                    log::info!("reference space {:?} changes at {}", e.reference_space_type(), e.change_time().as_nanos());
                    let time = e.change_time().as_nanos();
                    if e.reference_space_type() == root.kind {
                        changes.push_back((time, e.pose_valid().then(|| e.pose_in_previous_space())));
                    }
                    recentre.space_change_pending(time);
                }
                xr::Event::UserPresenceChangedEXT(e) => {
                    log::info!("user present: {}", e.is_user_present());
                    lc.user_presence(e.is_user_present());
                    if !e.is_user_present() && game.can_recentre() {
                        recentre.request();
                    }
                }
                xr::Event::InteractionProfileChanged(_) => {
                    lc.bindings_changed(game.playing());
                    game.fe.cancel_holds();
                    // The PCM rate belongs to the controller now bound (0: none, or no PCM).
                    // `adb shell setprop debug.pulsefire.haptics buzz` (then restart) keeps the
                    // amplitude/duration buzz for an A/B on the headset.
                    let buzz = haptics_buzz_only();
                    for h in 0..2 {
                        pcm.bind(h, if buzz { 0.0 } else { pcm_sample_rate(instance, &session, &hands, h) });
                    }
                    log::info!("haptic pcm rate L {} R {} Hz{}", pcm.rate(0), pcm.rate(1), if buzz { " (buzz forced)" } else { "" });
                }
                xr::Event::InstanceLossPending(_) => break 'main Ok(()),
                xr::Event::EventsLost(e) => {
                    probe = false;
                    lc.events_lost();
                    log::warn!("lost {} XR events", e.lost_event_count());
                }
                _ => {}
            }
        }
        if probe {
            // Join any in-flight action read before ending the session.
            drop(poller.take());
            match xr_exit::ended(session.end()) {
                Ok(()) => {
                    log::warn!("session ended: its STOPPING event was lost");
                    lc.session(XrState::Stopping);
                    ended = true;
                }
                Err(lost @ Failure::Lost(..)) => return Err(lost),
                // It was only a guess, so no refusal may end the game.
                Err(Failure::Fatal(refusal)) => {
                    log::info!("the session goes on: {refusal}");
                    poller = poll_ms.and_then(|ms| InputPoller::spawn(&session, &hands, ms));
                }
            }
        }
        if ended {
            rest = Rest::Due;
            // Returning to a menu may involve a new standing position.
            if game.can_recentre() {
                recentre.request();
            }
            game.perf.gap();
        }
        if lc.running() && avail.fb_display_refresh_rate && refresh_tries < 4 && refresh_at.elapsed() >= Duration::from_secs(1) {
            refresh_at = Instant::now();
            refresh_tries += 1;
            if set_refresh_rate(&session, game.fe.profile.settings.get(Key::RefreshRate) as f32) {
                refresh_tries = u8::MAX;
            }
        }
        // RETRY with audio off: open a fresh stream (a new recovery budget).
        let retry = lc.running() && std::mem::take(&mut retry_audio) && audio.is_none();
        if retry && reopening.busy() && !reopening.retire() {
            // Both the old call and its replacement are still blocked.
            // Keep RETRY usable instead of waiting forever on AUDIO ...
            game.set_audio_off(true);
        }
        if lc.running() && rest == Rest::Due {
            rest = Rest::Awake; // Back before the stream was closed: it plays on.
        }
        let back = rest == Rest::Asleep;
        #[cfg(feature = "fault-injection")]
        if let Some(a) = audio.as_ref().filter(|_| route_change.due(fault, game.playing(), Instant::now())) {
            log::info!("injected audio-route failure: the output device went away");
            a.flag_disconnected();
        }
        let due = recovery.waiting() && recovery.due(Instant::now());
        if lc.running() && !reopening.busy() && (retry || back || due || audio.as_ref().is_some_and(|a| a.disconnected())) {
            let stalled = audio.as_ref().is_some_and(|a| a.stalled());
            let give_up = !recovery.begin(retry || back);
            if back {
                rest = Rest::Awake;
                log::info!("audio back with the session: reopening on a worker");
            } else if retry {
                log::info!("audio retry: reopening on a worker");
            } else if give_up {
                log::error!("audio recovery exhausted; continuing silent");
            } else if audio.is_none() {
                log::info!("retrying failed audio open");
            } else if stalled {
                log::warn!("audio stream stalled (no anchor); reopening on a worker");
            } else {
                log::warn!("audio stream disconnected; reopening on a worker");
            }
            lc.audio_pending(true);
            let old = audio.take();
            let closing = closing.take();
            let routes = routes.clone();
            let spawned = reopening.start(
                move || {
                    drop(old);
                    // An exclusive stream still open would leave only a shared one.
                    if let Some(c) = closing {
                        let _ = c.join();
                    }
                },
                move || {
                    if give_up { None } else { AudioOut::open(&routes).map_err(|e| log::error!("audio reopen failed: {e}")).ok() }
                },
            );
            if let Err(e) = spawned {
                log::error!("audio reopen worker: {e}");
                game.set_audio_off(true);
            }
        }
        if let Some(result) = reopening.poll_stream(&mut recovery) {
            match result {
                Ok(fresh) => {
                    // Also reset previews when a late open replaces the
                    // silent clock after its input gate already lifted.
                    lc.audio_lost();
                    audio = fresh;
                    let mut host = XrHost { retry_audio: &mut retry_audio, audio: audio.as_ref(), fake: &mut fake, session: &session, pcm: &mut pcm, early: &mut early, slots: &slots, refresh_ext: avail.fb_display_refresh_rate, motors: None };
                    game.apply_volumes(&mut host);
                    // Headphones plugged or Bluetooth connected: swap to that route's offsets.
                    game.set_audio_route(audio.as_ref().and_then(|a| a.route), &mut host);
                    // Gave up or the open failed: the pause/title screens say NO AUDIO.
                    game.set_audio_off(audio.is_none());
                }
                Err(_) => {
                    log::error!("audio reopen worker panicked");
                    game.set_audio_off(true);
                }
            }
        }
        if reopening.ran_out(Instant::now()) {
            log::error!("audio reopen hung; continuing silent");
            game.set_audio_off(true);
        }
        lc.audio_pending(reopening.holds_input() || recovery.waiting());
        if lc.take_pause() {
            song_perf.gap();
            if let Some(p) = &poller {
                lock(&p.state.shared).suspend();
            }
            recentre.interrupted();
            let mut host = XrHost { retry_audio: &mut retry_audio, audio: audio.as_ref(), fake: &mut fake, session: &session, pcm: &mut pcm, early: &mut early, slots: &slots, refresh_ext: avail.fb_display_refresh_rate, motors: None };
            game.suspend(&mut host);
            // The headset may be coming off: Android can end the process
            // from here on without another frame.
            slots.retry_now();
        }
        if !lc.running() {
            // Not while a stream is being opened: that one is closed next.
            if rest == Rest::Due && !reopening.busy() {
                rest = Rest::Awake;
                if let Some(old) = audio.take() {
                    rest = Rest::Asleep;
                    log::info!("audio closed while the session is stopped");
                    closing = close_stream(old, Close::Home);
                }
            }
            continue;
        }

        // Build the swapchain and its targets before the first frame wait,
        // not inside that frame (it takes tens of ms: the first frame would
        // miss its display slot).
        if swapchain.is_none() {
            let t0 = Instant::now();
            // Fail the whole setup step, including on devices with an FDM fallback.
            #[cfg(feature = "fault-injection")]
            fault.check(crate::fault::Step::Swapchain)?;
            swapchain = Some(match make_swapchain(instance, system, &session, &renderer, format) {
                Ok(sc) => sc,
                Err(Failure::Fatal(e)) if renderer.fdm => {
                    // Nothing has been submitted yet, so the renderer can be swapped.
                    log::warn!("foveated swapchain failed ({e}); rendering without foveation");
                    let plain = Renderer::with_cache(&vk_instance, &device, pdev, format, PIPELINE_DEPTH, false, shaders.cache)?;
                    drop(std::mem::replace(&mut renderer, plain));
                    make_swapchain(instance, system, &session, &renderer, format)?
                }
                Err(e) => return Err(e),
            });
            log::info!("swapchain ready in {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
            // The driver's first-use work happens here too, in a draw that is
            // never shown: the first frame would otherwise miss its slots.
            let t0 = Instant::now();
            renderer.skip = skip;
            if let Some(sc) = swapchain.as_mut() {
                warm_up(&device, queue, cmds[frame], fences[frame], &mut renderer, frame, sc)?;
            }
            log::info!("warm-up draw in {:.1} ms", t0.elapsed().as_secs_f64() * 1e3);
            // A driver may finish its shaders only in that first draw.
            shaders.keep();
        }
        // In a song, where a lost session costs the most.
        #[cfg(feature = "fault-injection")]
        if game.playing() {
            if let Err(e) = fault.check(crate::fault::Step::Session) {
                log::warn!("{e}");
                return Err(Failure::Lost("wait frame", xr::sys::Result::ERROR_SESSION_LOST));
            }
        }
        let fs = frame_wait.wait().map_err(runtime("wait frame"))?;
        // CPU frame time: from the frame wait returning to the end-frame call.
        let cpu_t0 = Instant::now();
        frame_stream.begin().map_err(runtime("begin frame"))?;
        shown = fs.should_render;
        let t_display = fs.predicted_display_time.as_nanos();
        if game.take_recentre_cancel() {
            recentre.cancel();
        }
        if game.take_recentre() {
            recentre.request();
        }
        // A runtime change takes effect at display time, including while
        // paused. Preserve the physical arena separately from facing it.
        while changes.front().is_some_and(|&(time, _)| time <= t_display) {
            let (time, pose) = changes.pop_front().unwrap();
            root_since = time;
            if let Some(next) = pose.and_then(|p| root.rebased(p)) {
                match session.create_reference_space(next.kind, posef(&next.play)) {
                    Ok(space) => {
                        stage = space;
                        root = next;
                        continue;
                    }
                    Err(e) => match runtime("reference space change")(e) {
                        lost @ Failure::Lost(..) => return Err(lost),
                        Failure::Fatal(reason) => log::warn!("{reason}"),
                    },
                }
            }
            root.lost_origin();
            if game.playing() {
                log::warn!("cannot preserve play space during a song: pausing");
                lc.origin_lost();
            }
        }
        game.set_recentre_waits(recentre.wanted());
        if offset_at.elapsed() >= Duration::from_secs(1) {
            offset_at = Instant::now();
            xr_to_mono = xr_mono_offset(instance).or(xr_to_mono);
            game.fe.set_xr_clock_available(xr_to_mono.is_some());
        }
        let now_ns = audio_out::mono_now_ns();
        let clock = match &audio {
            Some(a) => a.anchor(now_ns, cpu_t0, &mut recovery),
            None => fake.anchor(now_ns),
        };

        if lc.display_gap(t_display, game.playing()) {
            log::warn!("no picture for over {} ms mid-song: pausing", crate::lifecycle::STALL_NS / 1_000_000);
        }
        // Measure on this frame, before input can start a run on the
        // provisional LOCAL floor. Only a successful move needs a new
        // locate, so views, hands and the submitted layer share a space.
        let required = xr::ViewStateFlags::ORIENTATION_VALID | xr::ViewStateFlags::POSITION_VALID;
        let mut panel_moved = false;
        let (flags, views_ok, live) = loop {
            let (flags, count) = locate_views(&session, &stage, fs.predicted_display_time, &mut views)?;
            let views_ok = count == VIEW_COUNT as usize && flags.contains(required);
            if views_ok {
                let (a, b) = (views[0].pose.position, views[1].pose.position);
                head = [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0];
                let o = views[0].pose.orientation;
                head_rot = [o.x, o.y, o.z, o.w];
                yaw = app::yaw_of(head_rot);
            }
            let tracked = flags.contains(xr::ViewStateFlags::ORIENTATION_TRACKED | xr::ViewStateFlags::POSITION_TRACKED);
            let live = lc.view_input(views_ok && fs.should_render, tracked, t_display, game.playing());
            recentre.views(live.then_some((head, yaw)), tracked, t_display);
            if recentre.take_panel_reanchor() && game.screen() == pulsefire_game::Screen::Paused {
                game.fe.reanchor();
                panel_moved = true;
            }
            let seated = game.fe.profile.settings.flag(Key::Seated);
            let Some(next) = root.next(&recentre, game.can_recentre(), seated) else {
                break (flags, views_ok, live);
            };
            match session.create_reference_space(next.kind, posef(&next.play)) {
                Ok(space) => {
                    stage = space;
                    root = next;
                    if root.kind == xr::ReferenceSpaceType::LOCAL && tracked {
                        log::info!("estimated LOCAL floor y {:.2} m", root.play.pos[1]);
                    }
                    recentre.done();
                    game.recentred();
                    log::info!("recentred: yaw {:.1} deg at ({:.2}, {:.2})", root.play.yaw.to_degrees(), root.play.pos[0], root.play.pos[2]);
                }
                Err(e) => {
                    if let lost @ Failure::Lost(..) = runtime("recentre")(e) {
                        return Err(lost);
                    }
                    log::warn!("recentre failed: {e}");
                    recentre.failed();
                    break (flags, views_ok, live);
                }
            }
        };
        if views_ok {
            if let Some(a) = &audio {
                // `yaw` turns to the left.
                a.controls().set_facing(-yaw);
            }
        }
        let waiting_for_floor = game.can_recentre() && root.waiting_for_floor(&recentre);
        let live = live && !waiting_for_floor;
        let rotating = views_ok && fs.should_render && flags.contains(xr::ViewStateFlags::ORIENTATION_TRACKED);
        let quit_only = lc.poll_quit(game.screen() == pulsefire_game::Screen::Paused, rotating, t_display);
        let poll = live || quit_only;

        // Input: trigger edges with the aim pose at the edge time, buttons, stick.
        shots.clear();
        let mut held = [false; 2];
        let mut confirm_held = false;
        let (mut confirm, mut back, mut menu, mut stick) = (None, None, false, [0.0f32; 2]);
        let mut presses = [None; 2];
        let mut observed_ns = now_ns;
        let mut releases = [None; 2];
        let gate_reset = lc.take_gate_reset() || panel_moved || waiting_for_floor;
        if gate_reset {
            last_sync_xr = None;
            game.fe.cancel_holds();
            hands.reset_gates();
        }
        let fire = FireMode::from_setting(game.fe.profile.settings.get(Key::FireButton));
        let percent = pulsefire_game::profile::FIRE_POINTS[game.fe.profile.settings.get(Key::FirePoint) as usize];
        let point = (percent > 0).then_some(percent as f32 / 100.0);
        if (fire, point) != hands.fire {
            // A button held across the switch must be released first.
            game.fe.cancel_holds();
            hands.reset_gates();
            hands.fire = (fire, point);
        }
        if let Some(error) = poller.as_ref().and_then(|p| p.state.failure.get()) {
            match error {
                Failure::Lost(op, code) => return Err(Failure::Lost(op, *code)),
                Failure::Fatal(e) => log::error!("input poll stopped: {e}"),
            }
            poller = None;
            game.fe.cancel_holds();
            hands.reset_gates();
            last_sync_xr = None;
        }
        if let Some(p) = &poller {
            *lock(&p.state.queue) = audio.as_ref().map(|a| a.queue());
            let cfg = input_poll::Config { live: poll, fire, point, click: game.shot_live(), xr_to_mono };
            let mut shared = lock(&p.state.shared);
            shared.configure(cfg, gate_reset, now_ns, fs.predicted_display_period.as_nanos());
            let got = shared.take();
            drop(shared);
            presses = got.press;
            releases = got.release;
            observed_ns = got.synced_ns;
            if hold_watch.interrupted(now_ns, got.synced_ns) || got.lost_hold {
                game.fe.cancel_holds();
            }
            held = got.held;
            confirm_held = got.confirm_held;
            (confirm, back, menu, stick) = (got.confirm, got.back, got.menu, got.stick);
            game.perf.clamped += got.clamped;
        } else if poll {
            session.sync_actions(&[(&hands.set).into()]).map_err(runtime("sync actions"))?;
            let synced_ns = audio_out::mono_now_ns();
            observed_ns = synced_ns;
            let sync_xr = xr_to_mono.map(|o| synced_ns - o);
            for h in 0..2 {
                let buttons = [&hands.trigger, &hands.squeeze];
                let [trig, grip] = fire_buttons(&mut hands.readers[h], buttons, &hands.pulls, &session, hands.paths[h], hands.fire, sync_xr)?;
                let sample = fire.sample(trig, grip, hands.gates[h].down());
                held[h] = sample.is_some_and(|s| s.down);
                let mut e = hands.gates[h].sync_edges(sample);
                if let Some(now) = sync_xr {
                    let (sane, moved) = e.sane(last_sync_xr, now);
                    if moved > 0 && game.perf.clamped < 5 {
                        log::warn!("trigger edge time {:?} outside sync interval; using {:?}", e, sane);
                    }
                    game.perf.clamped += moved;
                    e = sane;
                }
                presses[h] = e.press.map(|edge| input_poll::Press { edge, seen_ns: synced_ns, clicked: false, xr_to_mono });
                releases[h] = e.release.map(|r| crate::xr_clock::mono_ns(r, xr_to_mono, synced_ns));
                let actions = [&hands.confirm, &hands.back, &hands.menu];
                let pressed = hands.menu_gates[h].sync(actions.map(|a| button_sample(a, &session, hands.paths[h]).ok().flatten()));
                hands.confirm_hold.sync(h, pressed[0].is_some(), hands.menu_gates[h].confirm_down());
                let pressed_ns = |t| crate::trigger::press_ns(t, xr_to_mono, last_sync_xr, synced_ns);
                confirm = confirm.max(pressed[0].map(pressed_ns));
                back = back.max(pressed[1].map(pressed_ns));
                menu |= pressed[2].is_some();
                let [x, y] = hands.menu_gates[h].stick(stick_sample(&hands.stick, &session, hands.paths[h]));
                if x.hypot(y) > stick[0].hypot(stick[1]) {
                    stick = [x, y];
                }
            }
            if hold_watch.interrupted(now_ns, synced_ns) {
                game.fe.cancel_holds();
            }
            confirm_held = hands.confirm_hold.held();
            last_sync_xr = sync_xr;
        } else {
            // No sync this frame: the next one starts a fresh interval.
            last_sync_xr = None;
        }
        if live {
            if game.fe.wants_pull() {
                let depth = |h: usize, i: usize| hands.pulls[i].state(&session, hands.paths[h]).ok().filter(|s| s.is_active).map(|s| s.current_state);
                game.fe.set_pull([0, 1].map(|h| fire.depth(depth(h, 0), depth(h, 1))));
            }
        }
        // Both menu buttons are known. Let an intervening callback hear
        // either hand before even the first display or historical locate.
        early = game.early_clicks(presses, menu, clock, |cmd| audio.as_ref().is_some_and(|a| a.play(cmd)));
        // Resolve shots in this frame's space even if historical tracking failed.
        let mut hand_poses = [HandPose::default(); 2];
        let mut aim_tracked = [false; 2];
        // SETTINGS > AIM ANGLE turns the blaster, its shots and the pointer alike.
        let tilt = game.fe.profile.settings.get(Key::AimAngle) as f32;
        for h in 0..2 {
            let (pose, flags) = locate_hand(&hands.aim_spaces[h], &stage, fs.predicted_display_time).unwrap_or_default();
            let pose = HandPose { valid: pose.valid && lc.hands_shown(), ..pose };
            hand_poses[h] = pose.tilted(tilt);
            aim_tracked[h] = pose.valid && flags.contains(xr::SpaceLocationFlags::ORIENTATION_TRACKED);
            if let Some(press) = presses[h] {
                let mono_ns = press.mono_ns();
                if press.xr_to_mono.is_some() {
                    game.perf.edge_sync(mono_ns, press.seen_ns);
                }
                let pose = press.aim(t_display, (pose, flags), |t| {
                    // Before the change the same offset meant another space.
                    if t < root_since { return None; }
                    locate_hand(&hands.aim_spaces[h], &stage, xr::Time::from_nanos(t))
                }).tilted(tilt);
                shots.push(Shot { hand: h, pose, mono_ns });
            }
        }

        let located = Instant::now();

        let capture = game.input_capture();
        {
            let (now_ns, display_ns) = crate::xr_clock::frame_times(now_ns, observed_ns, t_display, xr_to_mono);
            let input = Input {
                t: t_display as f64 / 1e9,
                now_ns,
                display_ns,
                frame_ns: fs.predicted_display_period.as_nanos(),
                head,
                head_rot,
                head_lost: lc.head_lost() || waiting_for_floor,
                quit_only,
                yaw,
                hands: hand_poses,
                aim_tracked,
                shots: &shots,
                held,
                releases,
                stick,
                confirm,
                confirm_held,
                back,
                menu,
                clock,
            };
            let mut host = XrHost { retry_audio: &mut retry_audio, audio: audio.as_ref(), fake: &mut fake, session: &session, pcm: &mut pcm, early: &mut early, slots: &slots, refresh_ext: avail.fb_display_refresh_rate, motors: Some((&hands, live)) };
            // A valid but newly untracked view can request a pause after
            // the event drain. Freeze the run before this frame's judgement.
            if lc.take_pause() {
                game.suspend(&mut host);
            }
            match lc.frame(views_ok, fs.should_render) {
                FrameCall::Suspend => game.suspend(&mut host),
                FrameCall::Skip => {}
                FrameCall::Frame { foreground } => {
                    if foreground {
                        // Re-place even a pause panel drawn while the headset
                        // was off, without moving the arena under a live run.
                        game.fe.reanchor();
                        game.foreground(&mut host);
                    }
                    if game.screen() == pulsefire_game::Screen::SongSelect {
                        slots.take_failed_replays(|name| game.fe.forget_saved_replay(name));
                        slots.take_landed_replays(|name| game.fe.set_saved_replay(name));
                    }
                    if game.screen() != pulsefire_game::Screen::Playing {
                        slots.retry(std::time::Instant::now());
                        game.fe.set_player_saves(slots.saving());
                    }
                    game.frame(&input, &mut host, &mut scene);
                    quality.dim(&mut scene, fs.predicted_display_period.as_nanos() as f32 / 1e9);
                    #[cfg(not(target_os = "android"))]
                    app.publish(crate::desktop::player::Observed::of(&game, clock, &root.play, stick));
                }
            }
        }
        if let Some(p) = &poller {
            lock(&p.state.shared).finish_frame(capture, game.input_capture(), game.shot_live());
        }
        // Sent already if the frame ran. Otherwise drop what is waiting.
        send_haptics(&session, &hands, &mut pcm, live);
        game.haptic_sync.rates([pcm.rate(0), pcm.rate(1)]);
        if live && pcm_wanted && rate_probe.due([pcm.rate(0), pcm.rate(1)], now_ns) {
            let mut found = false;
            for h in 0..2 {
                if !pcm.may_ask(h) {
                    continue;
                }
                let rate = pcm_sample_rate(instance, &session, &hands, h);
                found |= rate > 0.0;
                pcm.set_rate(h, rate);
            }
            if found {
                log::info!("haptic pcm rate L {} R {} Hz", pcm.rate(0), pcm.rate(1));
            }
        }

        if !fs.should_render {
            game.perf.gap();
            song_perf.gap();
            quality.gap();
            frame_stream
                .end(fs.predicted_display_time, blend, &[])
                .map_err(runtime("end frame"))?;
            continue;
        }

        // Before this frame is drawn: a song's first frame has its step.
        let in_song = matches!(game.screen(), pulsefire_game::Screen::Playing | pulsefire_game::Screen::Paused);
        if in_song && !was_in_song {
            if let Some(step) = quality.song() {
                log::info!("quality step {step}: one given back");
            }
        }
        was_in_song = in_song;
        if let Some(line) = song_perf.follow(game.run_key()) {
            log::info!("{line}");
        }
        if !game.playing() {
            song_perf.gap();
            quality.gap();
        } else if let Some(step) = quality.frame(t_display, fs.predicted_display_period.as_nanos(), busy_ns) {
            log::warn!("quality step {step}: the GPU missed frames");
        }
        game.perf.quality = quality.step();
        // Menus keep their size, for their text.
        let full = !in_song && game.screen() != pulsefire_game::Screen::Replay;
        renderer.percent = if full { 100 } else { quality.percent() };

        let sc = swapchain.as_mut().unwrap();
        if renderer.fdm {
            let want = foveation::level_for(game.screen(), quality.strong_foveation());
            if sc.fov_level != Some(want) {
                // Record the attempt either way: a failing runtime is not retried every frame.
                sc.fov_level = Some(want);
                match set_foveation(&session, &sc.handle, want) {
                    Ok(()) => {
                        log::info!("foveation level {want:?}");
                        game.perf.fov_level = want.raw() as u8;
                    }
                    Err(lost @ Failure::Lost(..)) => return Err(lost),
                    Err(Failure::Fatal(e)) => log::warn!("foveation level {want:?}: {e}"),
                }
            }
        }

        // Validate before taking an image or unsignalling a frame fence.
        if !views_ok {
            game.perf.gap();
            song_perf.gap();
            quality.gap();
            frame_stream.end(fs.predicted_display_time, blend, &[]).map_err(runtime("end untracked frame"))?;
            continue;
        }

        // Split the first few seconds without adding waits or timing steady-state draws.
        let tracing = launch_draw < 300;
        let mut previous = 0;
        let mut lap = || {
            if !tracing {
                return 0;
            }
            let now = cpu_t0.elapsed().as_micros();
            let delta = now - previous;
            previous = now;
            delta
        };
        let prep = lap();
        busy_ns = cpu_t0.elapsed().as_nanos() as i64;
        // The GPU first: no image is held while its work is waited for.
        device.wait_for_fences(&[fences[frame]], true, u64::MAX).map_err(xe("fence wait"))?;
        let fence = lap();
        let image = sc.handle.acquire_image().map_err(runtime("acquire image"))? as usize;
        let acquire = lap();
        // No limit: the crate reports a wait that timed out as a success, and
        // the picture would be drawn over one still being shown.
        sc.handle.wait_image(xr::Duration::INFINITE).map_err(runtime("wait image"))?;
        let wait = lap();
        // Nothing is left to wait for: if that took long, read the poses again
        // for the same display time and draw with those (`latch.rs`).
        let age = located.elapsed();
        let mut turned = 0.0f32;
        if latching && age >= crate::latch::STALE {
            let mut fresh = views;
            let (flags, count) = locate_views(&session, &stage, fs.predicted_display_time, &mut fresh)?;
            if count == VIEW_COUNT as usize && flags.contains(required) {
                views = fresh;
            }
            // A menu's pointer ends on its panel: the gun stays with it.
            let aiming = game.playing();
            for (h, old) in hand_poses.iter().enumerate().filter(|(_, p)| aiming && p.valid) {
                if let Some((pose, _)) = locate_hand(&hands.aim_spaces[h], &stage, fs.predicted_display_time) {
                    let pose = pose.tilted(tilt);
                    scene.latch(h, old, &pose);
                    if pose.valid {
                        turned = turned.max(crate::latch::aim_change(old, &pose));
                    }
                }
            }
        }
        game.perf.latched(age.as_nanos() as i64, turned);
        device.reset_fences(&[fences[frame]]).map_err(xe("fence reset"))?;
        let q0 = 2 * frame as u32;
        if let (Some(qp), true) = (query_pool, queries_written[frame]) {
            // This slot's previous submission has completed (fence above).
            let mut ts = [0u64; 2];
            if device.get_query_pool_results(qp, q0, &mut ts, vk::QueryResultFlags::TYPE_64).is_ok() {
                let mask = if ts_bits >= 64 { u64::MAX } else { (1u64 << ts_bits) - 1 };
                let ticks = (ts[1] & mask).wrapping_sub(ts[0] & mask) & mask;
                let ns = (ticks as f64 * ts_period_ns) as i64;
                game.perf.gpu(ns);
                song_perf.gpu(ns, query_run[frame]);
                if game.playing() && quality.gpu(ns) {
                    log::warn!("quality: gpu time 0, steps off");
                }
            }
        }
        let cmd = cmds[frame];
        device
            .begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))
            .map_err(xe("begin cmd"))?;
        if let Some(qp) = query_pool {
            device.cmd_reset_query_pool(cmd, qp, q0, 2);
            device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::TOP_OF_PIPE, qp, q0);
        }
        let view_proj = [eye_matrix(&views[0]), eye_matrix(&views[1])];
        renderer.skip = skip;
        renderer.record(cmd, frame, &sc.targets, image, &scene, &view_proj, CLEAR);
        if let Some(qp) = query_pool {
            device.cmd_write_timestamp(cmd, vk::PipelineStageFlags::BOTTOM_OF_PIPE, qp, q0 + 1);
            queries_written[frame] = true;
            query_run[frame] = if game.playing() { game.run_key() } else { None };
        }
        device.end_command_buffer(cmd).map_err(xe("end cmd"))?;
        let record = lap();

        #[cfg(feature = "fault-injection")]
        fault.check(crate::fault::Step::Submit)?;
        device
            .queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], fences[frame])
            .map_err(xe("submit"))?;
        let submit = lap();
        // Where a real runtime says so most often: the GPU still draws, and the
        // runtime still waits for the image.
        #[cfg(feature = "fault-injection")]
        if game.playing() {
            if let Err(e) = fault.check(crate::fault::Step::SessionLate) {
                log::warn!("{e}");
                return Err(Failure::Lost("end frame", xr::sys::Result::ERROR_SESSION_LOST));
            }
        }
        sc.handle.release_image().map_err(runtime("release image"))?;
        let release = lap();

        let [x, y, width, height] = eye_rect(sc.resolution.width, sc.resolution.height, renderer.percent).map(|v| v as i32);
        let rect = xr::Rect2Di { offset: xr::Offset2Di { x, y }, extent: xr::Extent2Di { width, height } };
        frame_stream
            .end(
                fs.predicted_display_time,
                blend,
                &[&xr::CompositionLayerProjection::new().space(&stage).views(&[
                    xr::CompositionLayerProjectionView::new().pose(views[0].pose).fov(views[0].fov).sub_image(
                        xr::SwapchainSubImage::new().swapchain(&sc.handle).image_array_index(0).image_rect(rect),
                    ),
                    xr::CompositionLayerProjectionView::new().pose(views[1].pose).fov(views[1].fov).sub_image(
                        xr::SwapchainSubImage::new().swapchain(&sc.handle).image_array_index(1).image_rect(rect),
                    ),
                ])],
            )
            .map_err(runtime("end frame"))?;
        let cpu = cpu_t0.elapsed();
        let report_due = perf_at.elapsed() >= Duration::from_secs(1);
        game.perf.frame(t_display, fs.predicted_display_period.as_nanos(), cpu.as_nanos() as i64);
        if game.playing() {
            // A regular sample on this frame already supplies the baseline.
            if !report_due {
                song_perf.comp_start(|| meta.as_ref()?.comp_dropped(&session));
            }
            song_perf.frame(t_display, fs.predicted_display_period.as_nanos(), cpu.as_nanos() as i64);
        }
        if tracing {
            launch_draw += 1;
            if launch_draw <= 4 || cpu > Duration::from_millis(20) {
                let total = cpu.as_micros();
                let end = total - previous;
                log::info!(
                    "launch draw {launch_draw} slot {frame} us total {total} prep {prep} fence {fence} \
                     acquire {acquire} wait {wait} record {record} submit {submit} release {release} end {end}"
                );
            }
        }
        // Pair the slow tail with its own frame. The perf windows cover
        // different numbers of seconds for presses and rendered frames.
        #[cfg(not(target_os = "android"))]
        {
            let last = previous_draw.replace(t_display);
            let period = fs.predicted_display_period.as_nanos();
            for press in presses.into_iter().flatten() {
                if let (Some(off), Some(prev)) = (press.xr_to_mono, last) {
                    let (edge, sync) = (press.edge, press.seen_ns - off);
                    if t_display - edge >= 30_000_000 {
                        log::info!(
                            "slow press {:?} us to_sync {} sync_to_display {} frame_lead {} display_gap {} period {} cpu {}",
                            game.screen(), (sync - edge) / 1000, (t_display - sync) / 1000,
                            (t_display + off - now_ns) / 1000, (t_display - prev) / 1000, period / 1000, cpu.as_micros()
                        );
                    }
                }
            }
        }
        for press in presses.into_iter().flatten() {
            if let Some(o) = press.xr_to_mono {
                game.perf.edge(press.edge, t_display);
                game.perf.edge_frame(press.mono_ns(), now_ns, t_display + o);
            }
        }
        if report_due {
            // One line per second (GAME_DESIGN §10); also feeds the HUD panel.
            perf_at = Instant::now();
            let facts: Option<AudioFacts> = audio.as_ref().map(|a| a.facts());
            game.perf.cut = renderer.dropped.saturating_add(scene.over);
            log::info!("{}", game.perf.tick(facts).log_line());
            // Read every second, so the two can be compared while a song plays.
            let want = crate::audio_route::speaker_stage(&debug_property(c"debug.pulsefire.speaker"), audio.as_ref().and_then(|a| a.route));
            if let Some(a) = &audio {
                if a.controls().speaker() != want {
                    a.controls().set_speaker(want);
                    log::info!("speaker stage: {want}");
                }
                let want = crate::audio_route::placed(&debug_property(c"debug.pulsefire.space"), a.route);
                if a.controls().placed() != want {
                    a.controls().set_placed(want);
                    log::info!("effects in space: {}", if want { "head" } else { "pan" });
                }
            }
            for (h, hand) in ["L", "R"].into_iter().enumerate() {
                let stats = pcm.take_partial(h);
                if stats.count > 0 {
                    log::info!("haptic pcm {hand} partial {} requested {} accepted {} samples",
                        stats.count, stats.requested, stats.accepted);
                }
            }
            if let Some(p) = &poller {
                let report = lock(&p.state.shared).report();
                log::info!("{}", report.log_line(p.period_ms));
            }
            if let Some(m) = &meta {
                let (line, dropped) = m.line(&session);
                log::info!("{line}");
                if let Some(n) = dropped {
                    song_perf.comp_dropped(n, if game.playing() { game.run_key() } else { None });
                }
            }
        }
        if stats_at.elapsed() >= STATS_EVERY {
            stats_at = Instant::now();
            if let Some(a) = &audio {
                log::info!("{} | anchor {} | xr->mono {:?}", a.health(), clock.is_some(), xr_to_mono);
            }
            log::info!("screen {:?} | instances {}", game.screen(), renderer.last_instances);
        }

        frame = (frame + 1) % PIPELINE_DEPTH;
    })();

    // No more input clicks once suspend posts the final stop. xrEndSession
    // belongs to STOPPING only, never to a lost session.
    drop(poller.take());
    let mut host = XrHost { retry_audio: &mut retry_audio, audio: audio.as_ref(), fake: &mut fake, session: &session, pcm: &mut pcm, early: &mut early, slots: &slots, refresh_ext: false, motors: None };

    // Everything drops in reverse order of creation, here and on every
    // early return: the queue drains, then the swapchain and its targets,
    // fences and pools, the renderer, the XR session, the device and the
    // Vulkan instance.
    let result = xr_exit::finish(result, &mut game, &mut host);
    // No subsequent open to wait for. The stream owns its callbacks and
    // transport, independently of the Activity and all XR/Vulkan objects.
    if let Some(stream) = audio {
        drop(close_stream(stream, Close::Exit));
    }
    result
}

/// The game's view of the device: audio transport, haptics, profile storage.
struct XrHost<'a> {
    retry_audio: &'a mut bool,
    audio: Option<&'a AudioOut>,
    fake: &'a mut FakeClock,
    session: &'a xr::Session<xr::Vulkan>,
    /// This frame's PCM haptics.
    pcm: &'a mut PcmHaptics,
    /// Shots already clicked before pose location: their click is not repeated.
    early: &'a mut app::EarlyClicks,
    slots: &'a Slots,
    refresh_ext: bool,
    /// Where haptics go during `App::frame`, and whether the runtime plays any.
    motors: Option<(&'a Hands, bool)>,
}

/// Local days since 1970 from the wall clock and time zone; 0 if unknown or
/// plainly wrong.
fn local_day() -> u32 {
    thread_local!(static LAST: std::cell::Cell<(libc::time_t, u32)> = const { std::cell::Cell::new((0, 0)) });
    // The menus ask every frame, and Android's localtime_r takes a lock and
    // reads a system property. Once a second is enough.
    // SAFETY: a null pointer is allowed; the time is returned.
    let now = unsafe { libc::time(std::ptr::null_mut()) };
    let (at, day) = LAST.get();
    if at == now {
        return day;
    }
    let day = day_at(now);
    LAST.set((now, day));
    day
}

fn day_at(now: libc::time_t) -> u32 {
    // SAFETY: the call only writes the local passed to it.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if now <= 0 || libc::localtime_r(&now, &mut tm).is_null() {
            return 0;
        }
        let day = u32::try_from((i64::from(now) + i64::from(tm.tm_gmtoff)).div_euclid(86_400)).unwrap_or(0);
        pulsefire_game::menu::daily::plausible_day(day)
    }
}

impl Host for XrHost<'_> {
    fn next_entrance(&self) -> Option<pulsefire_audio::mixer::BossEntrance> {
        self.audio.map(|a| a.controls().next_entrance())
    }
    fn day(&self) -> u32 {
        local_day()
    }
    fn retry_audio(&mut self) {
        *self.retry_audio = true;
    }
    fn audio_stalled(&mut self) {
        if let Some(a) = self.audio {
            a.flag_stalled();
        }
    }
    fn post(&mut self, req: Request) -> u32 {
        match self.audio {
            Some(a) => a.post(req),
            None => self.fake.post(&req, audio_out::mono_now_ns(), audio_out::RATE),
        }
    }
    fn revise_warnings(&mut self, gen: u32, events: std::sync::Arc<[pulsefire_audio::mixer::FrameEvent]>) {
        if let Some(a) = self.audio {
            a.revise_warnings(gen, events);
        }
    }
    fn haptic_limit(&mut self, peak: f32) {
        self.pcm.set_limit(peak);
    }
    fn cues_done(&mut self) {
        if let Some((hands, live)) = self.motors {
            send_haptics(self.session, hands, self.pcm, live);
        }
    }
    fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Sfx(cmd) => {
                if self.early.consumed(cmd) {
                    return;
                }
                if let Some(a) = self.audio {
                    a.play(cmd);
                }
            }
            Cue::Hold { hand, amplitude, ms, progress } => self.pcm.hold(hand, amplitude, ms, progress),
            Cue::Accent { hand, amplitude } => {
                self.pcm.milestone(hand, amplitude);
            }
            Cue::Haptic { hand, amplitude, ms } => {
                self.pcm.add(hand, amplitude, ms);
            }
            Cue::Pulse { hand, amplitude, ms, at_ns } => {
                self.pcm.pulse(hand, amplitude, ms, at_ns - crate::haptics::ahead_ns());
            }
        }
    }
    fn saves_allowed(&self, player: usize) -> bool {
        self.slots.writable(player)
    }
    fn player_changed(&mut self, player: usize) {
        self.slots.keep(self.slots.save_player(player));
    }
    fn save_profile(&mut self, player: usize, p: &Profile) {
        self.slots.keep(self.slots.save(player, p));
    }
    fn save_replay(&mut self, name: &str, encode: crate::app::ReplayWriter) {
        self.slots.keep(self.slots.save_replay(name, encode));
    }
    fn clear_player(&mut self, player: usize) {
        self.slots.keep(self.slots.clear(player));
    }
    fn replay_reader(&mut self, name: &str) -> crate::app::ReplayReader {
        self.slots.replay_reader(name)
    }
    fn volumes(&mut self, music: f32, sfx: f32) {
        if let Some(a) = self.audio {
            a.controls().set_music_volume(music);
            a.controls().set_sfx_volume(sfx);
        }
    }
    fn lowpass(&mut self, hz: f32, ms: f32) {
        if let Some(a) = self.audio {
            a.controls().set_music_lowpass(hz, ms);
        }
    }
    fn mute_warnings(&mut self) {
        if let Some(a) = self.audio {
            a.controls().mute_warnings(true);
        }
    }
    fn ambience(&mut self, bed: u8, level: f32) {
        if let Some(a) = self.audio {
            a.controls().set_ambience(bed, level);
        }
    }
    fn hit_bodies(&self) -> Option<std::sync::Arc<pulsefire_audio::mixer::MixerControls>> {
        self.audio.filter(|_| hit_bodies_on()).map(|a| a.controls().clone())
    }
    fn heat(&mut self, heat: u8) {
        if let Some(a) = self.audio {
            a.controls().set_heat(heat);
        }
    }
    fn refresh_rate(&mut self, hz: f32) {
        if self.refresh_ext {
            set_refresh_rate(self.session, hz);
        }
    }
}

/// `xrLocateViews` into caller-owned storage: one runtime call and no heap
/// allocation per frame (the `openxr` wrapper queries the count, then fills
/// a fresh Vec and maps it into a second one). Returns the view state flags
/// and the runtime's view count; parts the flags mark invalid are reset to
/// identity / zero, as the wrapper does. A count other than `VIEW_COUNT`
/// (never, for PRIMARY_STEREO) comes back with empty flags: the frame is
/// then skipped as untracked instead of ending the session.
fn locate_views(
    session: &xr::Session<xr::Vulkan>,
    space: &xr::Space,
    time: xr::Time,
    out: &mut [xr::View; VIEW_COUNT as usize],
) -> LoopResult<(xr::ViewStateFlags, usize)> {
    use xr::sys;
    let info = sys::ViewLocateInfo {
        ty: sys::ViewLocateInfo::TYPE,
        next: std::ptr::null(),
        view_configuration_type: VIEW_TYPE,
        display_time: time,
        space: space.as_raw(),
    };
    let mut state = sys::ViewState { ty: sys::ViewState::TYPE, next: std::ptr::null_mut(), view_state_flags: sys::ViewStateFlags::EMPTY };
    let blank = sys::View { ty: sys::View::TYPE, next: std::ptr::null_mut(), pose: xr::Posef::IDENTITY, fov: xr::Fovf::default() };
    let mut raw = [blank; VIEW_COUNT as usize];
    let mut count = 0u32;
    // SAFETY: live session and space handles from the same instance; `info`,
    // `state` and `raw` are valid for the call and `raw` holds VIEW_COUNT views.
    let r = unsafe {
        (session.instance().fp().locate_views)(session.as_raw(), &info, &mut state, VIEW_COUNT, &mut count, raw.as_mut_ptr())
    };
    if r == sys::Result::ERROR_SIZE_INSUFFICIENT {
        return Ok((sys::ViewStateFlags::EMPTY, count as usize));
    }
    if r.into_raw() < 0 {
        return Err(runtime("locate views")(r));
    }
    let flags = state.view_state_flags;
    let n = (count as usize).min(VIEW_COUNT as usize);
    for (o, v) in out.iter_mut().zip(&raw[..n]) {
        o.pose.orientation = if flags.contains(sys::ViewStateFlags::ORIENTATION_VALID) { v.pose.orientation } else { xr::Quaternionf::IDENTITY };
        o.pose.position = if flags.contains(sys::ViewStateFlags::POSITION_VALID) { v.pose.position } else { xr::Vector3f::default() };
        o.fov = v.fov;
        let p = o.pose.position;
        let q = o.pose.orientation;
        if !input_poll::usable(HandPose { pos: [p.x, p.y, p.z], rot: [q.x, q.y, q.z, q.w], valid: true }) {
            return Ok((sys::ViewStateFlags::EMPTY, count as usize));
        }
    }
    Ok((flags, count as usize))
}

/// CLOCK_MONOTONIC minus XrTime, measured through XR_KHR_convert_timespec_time.
/// None until conversion succeeds. Judge at observation time in practice.
fn xr_mono_offset(instance: &xr::Instance) -> Option<i64> {
    let ext = instance.exts().khr_convert_timespec_time.as_ref()?;
    let mono = audio_out::mono_now_ns();
    let ts = libc::timespec { tv_sec: (mono / 1_000_000_000) as _, tv_nsec: (mono % 1_000_000_000) as _ };
    let mut out = xr::Time::from_nanos(0);
    // SAFETY: valid instance handle and pointers; extension enabled at instance creation.
    let r = unsafe { (ext.convert_timespec_time_to_time)(instance.as_raw(), &ts as *const _ as *const _, &mut out) };
    (r == xr::sys::Result::SUCCESS).then(|| mono - out.as_nanos())
}

fn make_hands(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> Res<Hands> {
    let p = |s: &str| instance.string_to_path(s).map_err(|e| format!("path {s}: {e}"));
    let paths = [p("/user/hand/left")?, p("/user/hand/right")?];
    let set = instance.create_action_set("gameplay", "Gameplay", 0).map_err(xe("action set"))?;
    let trigger = set.create_action::<bool>("fire", "Fire", &paths).map_err(xe("fire action"))?;
    let squeeze = set.create_action::<bool>("squeeze", "Grip fire", &paths).map_err(xe("squeeze action"))?;
    let pulls = [
        set.create_action::<f32>("pull", "Trigger pull", &paths).map_err(xe("pull action"))?,
        set.create_action::<f32>("grip_pull", "Grip pull", &paths).map_err(xe("grip pull action"))?,
    ];
    let haptic = set.create_action::<xr::Haptic>("buzz", "Buzz", &paths).map_err(xe("haptic action"))?;
    let aim = set.create_action::<xr::Posef>("aim", "Aim", &paths).map_err(xe("aim action"))?;
    let menu = set.create_action::<bool>("menu", "Menu", &paths).map_err(xe("menu action"))?;
    let confirm = set.create_action::<bool>("confirm", "Confirm", &paths).map_err(xe("confirm action"))?;
    let back = set.create_action::<bool>("back", "Back", &paths).map_err(xe("back action"))?;
    let stick = set.create_action::<xr::Vector2f>("stick", "Navigate", &paths).map_err(xe("stick action"))?;
    // Same input paths on Touch (Quest 2/Pro emulation) and Touch Plus (Quest 3).
    let touch_bindings = || -> Res<Vec<xr::Binding>> {
        Ok(vec![
            xr::Binding::new(&trigger, p("/user/hand/left/input/trigger/value")?),
            xr::Binding::new(&trigger, p("/user/hand/right/input/trigger/value")?),
            xr::Binding::new(&squeeze, p("/user/hand/left/input/squeeze/value")?),
            xr::Binding::new(&squeeze, p("/user/hand/right/input/squeeze/value")?),
            xr::Binding::new(&pulls[0], p("/user/hand/left/input/trigger/value")?),
            xr::Binding::new(&pulls[0], p("/user/hand/right/input/trigger/value")?),
            xr::Binding::new(&pulls[1], p("/user/hand/left/input/squeeze/value")?),
            xr::Binding::new(&pulls[1], p("/user/hand/right/input/squeeze/value")?),
            xr::Binding::new(&haptic, p("/user/hand/left/output/haptic")?),
            xr::Binding::new(&haptic, p("/user/hand/right/output/haptic")?),
            xr::Binding::new(&aim, p("/user/hand/left/input/aim/pose")?),
            xr::Binding::new(&aim, p("/user/hand/right/input/aim/pose")?),
            xr::Binding::new(&menu, p("/user/hand/left/input/menu/click")?),
            xr::Binding::new(&confirm, p("/user/hand/left/input/x/click")?),
            xr::Binding::new(&confirm, p("/user/hand/right/input/a/click")?),
            xr::Binding::new(&back, p("/user/hand/left/input/y/click")?),
            xr::Binding::new(&back, p("/user/hand/right/input/b/click")?),
            xr::Binding::new(&stick, p("/user/hand/left/input/thumbstick")?),
            xr::Binding::new(&stick, p("/user/hand/right/input/thumbstick")?),
        ])
    };
    let touch = p("/interaction_profiles/oculus/touch_controller")?;
    instance.suggest_interaction_profile_bindings(touch, &touch_bindings()?).map_err(xe("touch bindings"))?;
    if instance.exts().meta_touch_controller_plus.is_some() {
        let plus = p("/interaction_profiles/meta/touch_controller_plus")?;
        match instance.suggest_interaction_profile_bindings(plus, &touch_bindings()?) {
            Ok(()) => log::info!("touch_controller_plus bindings suggested"),
            Err(e) => log::warn!("touch_controller_plus bindings: {e}"),
        }
    }
    let simple = p("/interaction_profiles/khr/simple_controller")?;
    instance
        .suggest_interaction_profile_bindings(
            simple,
            &[
                xr::Binding::new(&trigger, p("/user/hand/left/input/select/click")?),
                xr::Binding::new(&trigger, p("/user/hand/right/input/select/click")?),
                xr::Binding::new(&haptic, p("/user/hand/left/output/haptic")?),
                xr::Binding::new(&haptic, p("/user/hand/right/output/haptic")?),
                xr::Binding::new(&aim, p("/user/hand/left/input/aim/pose")?),
                xr::Binding::new(&aim, p("/user/hand/right/input/aim/pose")?),
                xr::Binding::new(&menu, p("/user/hand/left/input/menu/click")?),
                xr::Binding::new(&menu, p("/user/hand/right/input/menu/click")?),
            ],
        )
        .map_err(xe("simple bindings"))?;
    session.attach_action_sets(&[&set]).map_err(xe("attach actions"))?;
    let aim_spaces = paths
        .iter()
        .map(|&path| aim.create_space(session, path, xr::Posef::IDENTITY).map_err(xe("aim space")))
        .collect::<Res<Vec<_>>>()?;
    Ok(Hands { set, trigger, squeeze, pulls, haptic, aim, aim_spaces, menu, confirm, back, stick, paths, gates: Default::default(), menu_gates: Default::default(), confirm_hold: Default::default(), readers: Default::default(), fire: (FireMode::Trigger, None) })
}

/// Ask for sustained-high CPU and GPU clocks (XR_EXT_performance_settings):
/// steadier frame times at a thermal cost the runtime still manages.
fn set_perf_levels(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) {
    let Some(ext) = instance.exts().ext_performance_settings.as_ref() else {
        log::info!("XR_EXT_performance_settings unavailable");
        return;
    };
    for (name, domain) in [("cpu", xr::sys::PerfSettingsDomainEXT::CPU), ("gpu", xr::sys::PerfSettingsDomainEXT::GPU)] {
        // SAFETY: valid session handle; extension enabled at instance creation.
        let r = unsafe {
            (ext.perf_settings_set_performance_level)(session.as_raw(), domain, xr::sys::PerfSettingsLevelEXT::SUSTAINED_HIGH)
        };
        log::info!("perf level {name} sustained-high: {r:?}");
    }
}

/// XR_META_performance_metrics: the runtime's own frame and latency
/// counters (research claude-w2 18:05 latency). Logged once a second as a
/// `perfmeta` line beside `perf`, for comparison with our own estimates;
/// nothing in the game reacts to them (the spec advises against it).
struct MetaMetrics {
    query: xr::sys::pfn::QueryPerformanceMetricsCounterMETA,
    counters: Vec<(&'static str, xr::Path)>,
}

/// Counters worth a logcat column: label and spec path. Missing ones are skipped.
const META_COUNTERS: [(&str, &str); 5] = [
    ("app mtp", "/perfmetrics_meta/app/motion_to_photon_latency"),
    ("app cpu", "/perfmetrics_meta/app/cpu_frametime"),
    ("app gpu", "/perfmetrics_meta/app/gpu_frametime"),
    ("comp dropped", "/perfmetrics_meta/compositor/dropped_frame_count"),
    ("spacewarp", "/perfmetrics_meta/compositor/spacewarp_mode"),
];

impl MetaMetrics {
    fn start(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> Option<MetaMetrics> {
        let Some(ext) = instance.exts().meta_performance_metrics.as_ref() else {
            log::info!("XR_META_performance_metrics unavailable");
            return None;
        };
        let state = xr::sys::PerformanceMetricsStateMETA {
            ty: xr::sys::PerformanceMetricsStateMETA::TYPE,
            next: std::ptr::null(),
            enabled: xr::sys::TRUE,
        };
        // SAFETY: valid session handle; extension enabled at instance creation.
        let r = unsafe { (ext.set_performance_metrics_state)(session.as_raw(), &state) };
        if r != xr::sys::Result::SUCCESS {
            log::warn!("performance metrics enable: {r:?}");
            return None;
        }
        let mut n = 0u32;
        let mut paths = Vec::new();
        // SAFETY: two-call idiom with a buffer of the reported capacity.
        unsafe {
            let enumerate = ext.enumerate_performance_metrics_counter_paths;
            if enumerate(instance.as_raw(), 0, &mut n, std::ptr::null_mut()) == xr::sys::Result::SUCCESS && n > 0 {
                paths = vec![xr::Path::NULL; n as usize];
                if enumerate(instance.as_raw(), n, &mut n, paths.as_mut_ptr()) != xr::sys::Result::SUCCESS {
                    paths.clear();
                }
                paths.truncate(n as usize);
            }
        }
        let names: Vec<String> = paths.iter().filter_map(|&p| instance.path_to_string(p).ok()).collect();
        log::info!("performance metrics counters: {}", names.join(" "));
        let counters: Vec<(&'static str, xr::Path)> = META_COUNTERS
            .iter()
            .filter_map(|&(label, path)| {
                let p = instance.string_to_path(path).ok()?;
                paths.contains(&p).then_some((label, p))
            })
            .collect();
        if counters.is_empty() {
            return None;
        }
        Some(MetaMetrics { query: ext.query_performance_metrics_counter, counters })
    }

    /// One counter's value, `None` if the runtime has none.
    fn read(&self, session: &xr::Session<xr::Vulkan>, path: xr::Path) -> Option<xr::sys::PerformanceMetricsCounterMETA> {
        use xr::sys::{PerformanceMetricsCounterFlagsMETA as F, PerformanceMetricsCounterUnitMETA as U};
        let mut c = xr::sys::PerformanceMetricsCounterMETA {
            ty: xr::sys::PerformanceMetricsCounterMETA::TYPE,
            next: std::ptr::null(),
            counter_flags: F::EMPTY,
            counter_unit: U::GENERIC,
            uint_value: 0,
            float_value: 0.0,
        };
        // SAFETY: valid session; `c` is a properly typed output struct.
        (unsafe { (self.query)(session.as_raw(), path, &mut c) } == xr::sys::Result::SUCCESS).then_some(c)
    }

    /// The compositor's dropped-frame counter, for the run's `perf song`
    /// line (`song_perf.rs`).
    fn comp_dropped(&self, session: &xr::Session<xr::Vulkan>) -> Option<u64> {
        let &(_, path) = self.counters.iter().find(|(label, _)| *label == "comp dropped")?;
        Self::count(&self.read(session, path)?)
    }

    fn count(c: &xr::sys::PerformanceMetricsCounterMETA) -> Option<u64> {
        use xr::sys::PerformanceMetricsCounterFlagsMETA as F;
        if c.counter_flags.contains(F::UINT_VALUE_VALID) {
            Some(u64::from(c.uint_value))
        } else if c.counter_flags.contains(F::FLOAT_VALUE_VALID) && c.float_value >= 0.0 {
            Some(c.float_value.round() as u64)
        } else {
            None
        }
    }

    /// One `perfmeta` logcat line with every counter that has a value.
    fn line(&self, session: &xr::Session<xr::Vulkan>) -> (String, Option<u64>) {
        use xr::sys::{PerformanceMetricsCounterFlagsMETA as F, PerformanceMetricsCounterUnitMETA as U};
        let mut s = String::from("perfmeta");
        let mut dropped = None;
        for &(label, path) in &self.counters {
            let Some(c) = self.read(session, path) else {
                continue;
            };
            if label == "comp dropped" {
                dropped = Self::count(&c);
            }
            let unit = match c.counter_unit {
                U::MILLISECONDS => "ms",
                U::PERCENTAGE => "%",
                U::HERTZ => "Hz",
                _ => "",
            };
            if c.counter_flags.contains(F::FLOAT_VALUE_VALID) {
                s.push_str(&format!(" | {label} {:.2}{unit}", c.float_value));
            } else if c.counter_flags.contains(F::UINT_VALUE_VALID) {
                s.push_str(&format!(" | {label} {}{unit}", c.uint_value));
            }
        }
        (s, dropped)
    }
}

/// The controller's PCM haptic rate for a hand, 0 without XR_FB_haptic_pcm,
/// a bound controller, or on error.
fn pcm_sample_rate(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>, hands: &Hands, hand: usize) -> f32 {
    let Some(ext) = instance.exts().fb_haptic_pcm.as_ref() else {
        return 0.0;
    };
    let info = xr::sys::HapticActionInfo {
        ty: xr::sys::HapticActionInfo::TYPE,
        next: std::ptr::null(),
        action: hands.haptic.as_raw(),
        subaction_path: hands.paths[hand],
    };
    let mut out = xr::sys::DevicePcmSampleRateStateFB {
        ty: xr::sys::DevicePcmSampleRateStateFB::TYPE,
        next: std::ptr::null_mut(),
        sample_rate: 0.0,
    };
    // SAFETY: valid session and action handles; extension enabled at instance creation; `out` is a typed output struct.
    let r = unsafe { (ext.get_device_sample_rate)(session.as_raw(), &info, &mut out) };
    if r == xr::sys::Result::SUCCESS {
        out.sample_rate
    } else {
        // Asked every second while a hand is without: keep it out of the log.
        log::debug!("haptic pcm rate hand {hand}: {r:?}");
        0.0
    }
}

/// `debug.pulsefire.hitbody` is not `off` (read once): Perfects ring on the
/// beat rather than when they are judged (A/B on headset).
fn hit_bodies_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| debug_property(c"debug.pulsefire.hitbody") != b"off")
}

/// `debug.pulsefire.haptics` is `buzz`: skip PCM haptics (A/B on headset).
fn haptics_buzz_only() -> bool {
    debug_property(c"debug.pulsefire.haptics") == b"buzz"
}

/// Off Android the "properties" are environment variables.
#[cfg(not(target_os = "android"))]
pub(crate) fn debug_property(name: &std::ffi::CStr) -> Vec<u8> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    std::env::var_os(std::ffi::OsStr::from_bytes(name.to_bytes())).map(|v| v.into_vec()).unwrap_or_default()
}

/// An Android system property's bytes (empty if unset).
#[cfg(target_os = "android")]
pub(crate) fn debug_property(name: &std::ffi::CStr) -> Vec<u8> {
    extern "C" {
        fn __system_property_get(name: *const libc::c_char, value: *mut libc::c_char) -> libc::c_int;
    }
    // Bionic writes at most PROP_VALUE_MAX (92) bytes including the NUL.
    let mut value = [0u8; 92];
    // SAFETY: NUL-terminated name; the buffer holds PROP_VALUE_MAX bytes.
    let len = unsafe { __system_property_get(name.as_ptr(), value.as_mut_ptr().cast()) };
    value[..len.clamp(0, 91) as usize].to_vec()
}

/// Sends each hand's mixed one-shot for this frame (replacing what is
/// still playing, like a vibration does), then clears it. Without input
/// focus (`live`) the runtime plays nothing, so nothing is sent.
fn send_haptics(session: &xr::Session<xr::Vulkan>, hands: &Hands, pcm: &mut PcmHaptics, live: bool) {
    for h in 0..2 {
        let vibration = pcm.dispatch(h, live, crate::audio_out::mono_now_ns(), |buf, rate| {
            let mut consumed = 0u32;
            let one_shot = xr::HapticPcmVibrationFB::new().buffer(buf).sample_rate(rate).append(false).samples_consumed(&mut consumed);
            (hands.haptic.apply_feedback(session, hands.paths[h], &one_shot), consumed)
        });
        if let Some((amplitude, ms)) = vibration {
            let buzz = xr::HapticVibration::new()
                .amplitude(amplitude)
                .frequency(xr::FREQUENCY_UNSPECIFIED)
                .duration(xr::Duration::from_nanos(i64::from(ms) * 1_000_000));
            let _ = hands.haptic.apply_feedback(session, hands.paths[h], &buzz);
        }
    }
}

/// NativeActivity consumes one looper command per poll, sometimes without
/// a callback (InputQueueChanged). Drain a lifecycle burst before waiting
/// for another XR frame, but bound the work under continuous input.
fn poll_activity(app: &AndroidApp, lc: &mut Lifecycle) -> bool {
    let mut timeout = if lc.running() { Duration::ZERO } else { Duration::from_millis(100) };
    for _ in 0..16 {
        let mut idle = false;
        let mut input = false;
        app.poll_events(Some(timeout), |ev| match ev {
            PollEvent::Main(MainEvent::Resume { .. }) => lc.resume(),
            PollEvent::Main(MainEvent::Pause) => lc.pause(false),
            PollEvent::Main(MainEvent::Destroy) => lc.pause(true),
            PollEvent::Main(MainEvent::InputAvailable) => input = true,
            #[cfg(target_os = "android")]
            PollEvent::Timeout => idle = true,
            #[cfg(target_os = "android")]
            _ => {}
            #[cfg(not(target_os = "android"))]
            PollEvent::Wake => idle = true,
        });
        if lc.take_exit_request() {
            return true;
        }
        if idle {
            break;
        }
        if input {
            drain_android_input(app);
        }
        timeout = Duration::ZERO;
    }
    false
}

/// Answer every waiting Android input event. The game reads controllers
/// through OpenXR, but key events (a Bluetooth keyboard, `adb shell input`)
/// still reach the activity, and Android kills an app that leaves one
/// unanswered for a few seconds. `android-activity` also stops reporting
/// input until the queue is read.
#[cfg(target_os = "android")]
fn drain_android_input(app: &AndroidApp) {
    match app.input_events_iter() {
        Ok(mut events) => {
            // Back would finish the activity in mid-song; the rest (volume
            // keys) keeps the system's default action.
            while events.next(|e| match e {
                InputEvent::KeyEvent(k) if k.key_code() == Keycode::Back => InputStatus::Handled,
                _ => InputStatus::Unhandled,
            }) {}
        }
        Err(e) => log::warn!("android input: {e}"),
    }
}

#[cfg(not(target_os = "android"))]
fn drain_android_input(_: &AndroidApp) {}

/// Tell the runtime which thread is frame-critical
/// (XR_KHR_android_thread_settings, the OpenXR successor of VrApi's
/// `vrapi_SetPerfThread`): this one XR thread simulates, judges and submits
/// every frame, so it is both the application main and the renderer main
/// thread. Meta's runtime uses the roles to place and prioritise threads
/// (renderer last, as Meta's sample framework does). Workers (song bank,
/// saves, replay loads) stay unclassified; the AAudio callback has its own
/// real-time priority. Failures are logged and play goes on.
#[cfg(target_os = "android")]
fn set_thread_roles(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) {
    let Some(ext) = instance.exts().khr_android_thread_settings.as_ref() else {
        log::info!("XR_KHR_android_thread_settings unavailable");
        return;
    };
    // SAFETY: gettid has no preconditions.
    let tid = unsafe { libc::gettid() } as u32;
    for (name, role) in [
        ("app main", xr::sys::AndroidThreadTypeKHR::APPLICATION_MAIN),
        ("renderer main", xr::sys::AndroidThreadTypeKHR::RENDERER_MAIN),
    ] {
        // SAFETY: valid session handle; extension enabled at instance creation; tid is this thread.
        let r = unsafe { (ext.set_android_application_thread)(session.as_raw(), role, tid) };
        log::info!("thread {tid} {name}: {r:?}");
    }
}

#[cfg(not(target_os = "android"))]
fn set_thread_roles(_: &xr::Instance, _: &xr::Session<xr::Vulkan>) {}

/// Request the highest offered refresh rate at or below `want` (the
/// REFRESH setting), else the default. True when nothing is left to ask for.
fn set_refresh_rate(session: &xr::Session<xr::Vulkan>, want: f32) -> bool {
    match session.enumerate_display_refresh_rates() {
        Ok(rates) => {
            log::info!("display refresh rates {rates:?}, want {want}");
            if let Some(hz) = crate::perf::pick_refresh(&rates, want, DEFAULT_HZ) {
                // The change comes later, as DisplayRefreshRateChangedFB, or
                // not at all if this is the rate already.
                match session.get_display_refresh_rate() {
                    Ok(now) if now == hz => {
                        log::info!("display refresh rate now {hz} Hz");
                        return true;
                    }
                    Ok(now) => log::info!("requesting display refresh {hz} Hz, {now} Hz until then"),
                    Err(e) => log::warn!("query display refresh rate: {e}"),
                }
                if let Err(e) = session.request_display_refresh_rate(hz) {
                    log::warn!("request {hz} Hz failed: {e}");
                }
                return false;
            }
            true
        }
        Err(e) => {
            log::warn!("enumerate refresh rates: {e}");
            false
        }
    }
}

fn color_format(formats: &[u32], usable: impl Fn(vk::Format) -> bool) -> Option<vk::Format> {
    [vk::Format::R8G8B8A8_SRGB, vk::Format::B8G8R8A8_SRGB]
        .into_iter()
        .filter(|f| formats.contains(&(f.as_raw() as u32)))
        .chain(formats.iter().map(|&f| vk::Format::from_raw(f as i32)))
        .find(|&f| usable(f))
}

#[test]
fn swapchain_color_selection() {
    use vk::Format as F;
    let depth = F::D32_SFLOAT.as_raw() as u32;
    let rgba = F::R8G8B8A8_SRGB.as_raw() as u32;
    let bgra = F::B8G8R8A8_SRGB.as_raw() as u32;
    let linear = F::R8G8B8A8_UNORM.as_raw() as u32;
    let color = |f: F| f != F::D32_SFLOAT;
    assert!(color_format(&[], color).is_none());
    assert!(color_format(&[depth], color).is_none());
    assert!(color_format(&[depth, linear], color) == Some(F::R8G8B8A8_UNORM));
    assert!(color_format(&[linear, bgra, rgba], color) == Some(F::R8G8B8A8_SRGB));
    assert!(color_format(&[rgba, bgra], |f| f == F::B8G8R8A8_SRGB) == Some(F::B8G8R8A8_SRGB));
}

unsafe fn make_swapchain(
    instance: &xr::Instance,
    system: xr::SystemId,
    session: &xr::Session<xr::Vulkan>,
    renderer: &Renderer,
    format: vk::Format,
) -> LoopResult<Swapchain> {
    let views = instance
        .enumerate_view_configuration_views(system, VIEW_TYPE)
        .map_err(runtime("view config views"))?;
    if views.len() != VIEW_COUNT as usize {
        return Err(format!("expected 2 views, got {}", views.len()).into());
    }
    // `adb shell setprop debug.pulsefire.scale 123` (then restart) renders
    // Quest 3's panel resolution; its recommendation is lower.
    let scale = crate::perf::eye_scale(&debug_property(c"debug.pulsefire.scale"));
    let v = &views[0];
    let resolution = vk::Extent2D {
        width: crate::perf::scaled_side(v.recommended_image_rect_width, v.max_image_rect_width, scale),
        height: crate::perf::scaled_side(v.recommended_image_rect_height, v.max_image_rect_height, scale),
    };
    // Both array layers share one extent, even with asymmetric view limits.
    let resolution = vk::Extent2D {
        width: resolution.width.min(v.max_image_rect_width).min(views[1].max_image_rect_width),
        height: resolution.height.min(v.max_image_rect_height).min(views[1].max_image_rect_height),
    };
    if resolution.width == 0 || resolution.height == 0 {
        return Err("runtime reported an empty eye extent".to_owned().into());
    }
    log::info!("eye resolution {}x{} scale {scale}%", resolution.width, resolution.height);
    if renderer.fdm {
        let (handle, images, maps) = make_foveated_swapchain(instance, session, format, resolution)?;
        let targets = renderer.make_targets(&images, &maps, resolution)?;
        return Ok(Swapchain { handle, resolution, targets, fov_level: None });
    }
    let handle = session
        .create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
            format: format.as_raw() as _,
            sample_count: 1,
            width: resolution.width,
            height: resolution.height,
            face_count: 1,
            array_size: VIEW_COUNT,
            mip_count: 1,
        })
        .map_err(runtime("create swapchain"))?;
    let images: Vec<vk::Image> = handle
        .enumerate_images()
        .map_err(runtime("swapchain images"))?
        .into_iter()
        .map(vk::Image::from_raw)
        .collect();
    if images.is_empty() || images.iter().any(|i| i.as_raw() == 0) {
        return Err("runtime returned no usable swapchain images".to_owned().into());
    }
    let targets = renderer.make_targets(&images, &[], resolution)?;
    Ok(Swapchain { handle, resolution, targets, fov_level: None })
}

/// Draw every pipeline once into a swapchain image and wait for the GPU. The
/// image is released but never submitted as a layer, so nobody sees it.
///
/// # Safety
/// `slot`'s command buffer and fence must be idle (fence signalled).
unsafe fn warm_up(
    device: &ash::Device,
    queue: vk::Queue,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    renderer: &mut Renderer,
    slot: usize,
    sc: &mut Swapchain,
) -> LoopResult<()> {
    let image = sc.handle.acquire_image().map_err(runtime("warm-up acquire"))? as usize;
    sc.handle.wait_image(xr::Duration::INFINITE).map_err(runtime("warm-up wait"))?;
    device
        .begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))
        .map_err(xe("warm-up begin"))?;
    let fov = xr::Fovf { angle_left: -0.8, angle_right: 0.8, angle_up: 0.8, angle_down: -0.8 };
    let eye = eye_matrix(&xr::View { pose: xr::Posef::IDENTITY, fov });
    renderer.record(cmd, slot, &sc.targets, image, &warm_scene(), &[eye, eye], CLEAR);
    device.end_command_buffer(cmd).map_err(xe("warm-up end"))?;
    device.reset_fences(&[fence]).map_err(xe("warm-up fence reset"))?;
    device.queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], fence).map_err(xe("warm-up submit"))?;
    sc.handle.release_image().map_err(runtime("warm-up release"))?;
    device.wait_for_fences(&[fence], true, u64::MAX).map_err(xe("warm-up fence"))?;
    Ok(())
}

/// Swapchain created with `XrSwapchainCreateInfoFoveationFB`
/// (FRAGMENT_DENSITY_MAP), enumerated with a
/// `XrSwapchainImageFoveationVulkanFB` chained to every image: returns the
/// colour images and their runtime-owned density maps.
unsafe fn make_foveated_swapchain(
    instance: &xr::Instance,
    session: &xr::Session<xr::Vulkan>,
    format: vk::Format,
    resolution: vk::Extent2D,
) -> LoopResult<(xr::Swapchain<xr::Vulkan>, Vec<vk::Image>, Vec<vk::Image>)> {
    use xr::sys::{self, Handle as _};
    let fp = instance.fp();
    let mut fov = sys::SwapchainCreateInfoFoveationFB {
        ty: sys::SwapchainCreateInfoFoveationFB::TYPE,
        next: std::ptr::null_mut(),
        flags: sys::SwapchainCreateFoveationFlagsFB::FRAGMENT_DENSITY_MAP,
    };
    let info = sys::SwapchainCreateInfo {
        ty: sys::SwapchainCreateInfo::TYPE,
        next: &mut fov as *mut _ as *const _,
        create_flags: xr::SwapchainCreateFlags::EMPTY,
        usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT,
        format: format.as_raw() as _,
        sample_count: 1,
        width: resolution.width,
        height: resolution.height,
        face_count: 1,
        array_size: VIEW_COUNT,
        mip_count: 1,
    };
    let mut raw = sys::Swapchain::NULL;
    xr_ok("create foveated swapchain", (fp.create_swapchain)(session.as_raw(), &info, &mut raw))?;
    // Owned from here on: dropped (xrDestroySwapchain) on any later error.
    let handle = xr::Swapchain::from_raw(session.clone(), raw);
    let mut count = 0u32;
    xr_ok("count swapchain images", (fp.enumerate_swapchain_images)(raw, 0, &mut count, std::ptr::null_mut()))?;
    let mut maps: Vec<sys::SwapchainImageFoveationVulkanFB> = (0..count)
        .map(|_| sys::SwapchainImageFoveationVulkanFB {
            ty: sys::SwapchainImageFoveationVulkanFB::TYPE,
            next: std::ptr::null_mut(),
            image: 0,
            width: 0,
            height: 0,
        })
        .collect();
    // `maps` is not resized or moved while these pointers are live.
    let mut images: Vec<sys::SwapchainImageVulkanKHR> = maps
        .iter_mut()
        .map(|m| sys::SwapchainImageVulkanKHR {
            ty: sys::SwapchainImageVulkanKHR::TYPE,
            next: m as *mut _ as *mut _,
            image: 0,
        })
        .collect();
    xr_ok(
        "foveated swapchain images",
        (fp.enumerate_swapchain_images)(raw, count, &mut count, images.as_mut_ptr() as *mut sys::SwapchainImageBaseHeader),
    )?;
    images.truncate(count as usize);
    maps.truncate(count as usize);
    if images.is_empty() || images.iter().any(|i| i.image == 0) {
        return Err("runtime returned no usable foveated images".to_owned().into());
    }
    if let Some(m) = maps.first() {
        log::info!("density map {}x{} for {} images", m.width, m.height, count);
    }
    if maps.iter().any(|m| m.image == 0 || m.width == 0 || m.height == 0) {
        return Err("runtime returned no density map image".to_owned().into());
    }
    Ok((
        handle,
        images.iter().map(|i| vk::Image::from_raw(i.image)).collect(),
        maps.iter().map(|m| vk::Image::from_raw(m.image)).collect(),
    ))
}

/// Apply a fixed foveation level to the swapchain (XR_FB_foveation). The
/// profile can be destroyed once applied.
fn set_foveation(session: &xr::Session<xr::Vulkan>, sc: &xr::Swapchain<xr::Vulkan>, level: foveation::Level) -> LoopResult<()> {
    use xr::sys;
    let ext = session
        .instance()
        .exts()
        .fb_swapchain_update_state
        .as_ref()
        .ok_or_else(|| "XR_FB_swapchain_update_state not loaded".to_owned())?;
    let profile = session
        .create_foveation_profile(Some(xr::FoveationLevelProfile {
            level: sys::FoveationLevelFB::from_raw(level.raw()),
            vertical_offset: 0.0,
            dynamic: sys::FoveationDynamicFB::DISABLED,
        }))
        .map_err(runtime("foveation profile"))?;
    let state = sys::SwapchainStateFoveationFB {
        ty: sys::SwapchainStateFoveationFB::TYPE,
        next: std::ptr::null_mut(),
        flags: sys::SwapchainStateFoveationFlagsFB::EMPTY,
        profile: profile.as_raw(),
    };
    // SAFETY: valid swapchain created with foveation; extension enabled at instance creation.
    xr_ok("update swapchain foveation", unsafe {
        (ext.update_swapchain)(sc.as_raw(), &state as *const _ as *const sys::SwapchainStateBaseHeaderFB)
    })
}

/// Root-space pose of the play space.
fn posef(p: &PlaySpace) -> xr::Posef {
    let q = p.orientation();
    xr::Posef {
        orientation: xr::Quaternionf { x: q[0], y: q[1], z: q[2], w: q[3] },
        position: xr::Vector3f { x: p.pos[0], y: p.pos[1], z: p.pos[2] },
    }
}

/// Aim pose of one hand in stage space at `time`, if the runtime can locate it.
fn locate_hand(space: &xr::Space, stage: &xr::Space, time: xr::Time) -> Option<(HandPose, xr::SpaceLocationFlags)> {
    let loc = space.locate(stage, time).ok()?;
    let valid = loc
        .location_flags
        .contains(xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID);
    let p = loc.pose;
    let pose = HandPose {
        pos: [p.position.x, p.position.y, p.position.z],
        rot: [p.orientation.x, p.orientation.y, p.orientation.z, p.orientation.w],
        valid,
    };
    input_poll::usable(pose).then_some((pose, loc.location_flags))
}

fn eye_matrix(v: &xr::View) -> math::Mat4 {
    let f = v.fov;
    let proj = math::projection(f.angle_left, f.angle_right, f.angle_up, f.angle_down);
    let o = v.pose.orientation;
    let p = v.pose.position;
    math::mul(&proj, &math::view([o.x, o.y, o.z, o.w], [p.x, p.y, p.z]))
}

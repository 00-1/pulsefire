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

use android_activity::{AndroidApp, MainEvent, PollEvent};
use ash::vk::{self, Handle};
use openxr as xr;

use crate::audio_out::{self, AudioOut};
use crate::beat::{self, TapStats};
use crate::game::{Cue, HandPose, Play, Scene};
use crate::math;
use crate::render::{Renderer, Targets};
use pulsefire_core::chart::{Difficulty, Hand};
use pulsefire_core::clock::Anchor;
use crate::trigger::{Sample, Trigger};
use crate::stats::FrameStats;

const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;
const VIEW_COUNT: u32 = 2;
const PIPELINE_DEPTH: usize = 2;
/// Preferred refresh rate. 90 Hz first; 120 Hz once the full game holds it.
const PREFERRED_HZ: f32 = 90.0;
/// Background = shader fog colour so distant geometry melts into it.
const CLEAR: [f32; 4] = [0.004, 0.006, 0.020, 1.0];
const STATS_EVERY: Duration = Duration::from_secs(5);

type Res<T> = Result<T, String>;

fn xe<E: std::fmt::Display>(what: &'static str) -> impl Fn(E) -> String {
    move |e| format!("{what}: {e}")
}

struct Swapchain {
    handle: xr::Swapchain<xr::Vulkan>,
    resolution: vk::Extent2D,
    targets: Targets,
}

// Declared after the swapchain slot so early returns drain submitted work
// before OpenXR releases the images. Never wait on an unsubmitted fence.
struct DrainQueue<'a>(&'a ash::Device);

impl Drop for DrainQueue<'_> {
    fn drop(&mut self) {
        unsafe { let _ = self.0.device_wait_idle(); }
    }
}

struct Hands {
    set: xr::ActionSet,
    trigger: xr::Action<bool>,
    haptic: xr::Action<xr::Haptic>,
    aim: xr::Action<xr::Posef>,
    aim_spaces: Vec<xr::Space>,
    paths: [xr::Path; 2],
    /// Require a release before a press counts after focus is regained.
    gates: [Trigger; 2],
}

pub fn run(app: AndroidApp) -> Res<()> {
    let platform = unsafe { xr::AndroidPlatformInfo::new(app.vm_as_ptr(), app.activity_as_ptr()) };
    let entry = unsafe { xr::Entry::load(&platform) }.map_err(xe("load OpenXR loader"))?;
    let avail = entry.enumerate_extensions().map_err(xe("enumerate extensions"))?;
    if !avail.khr_vulkan_enable2 {
        return Err("runtime lacks XR_KHR_vulkan_enable2".into());
    }
    let mut exts = xr::ExtensionSet::default();
    exts.khr_vulkan_enable2 = true;
    exts.khr_android_create_instance = true;
    exts.fb_display_refresh_rate = avail.fb_display_refresh_rate;
    exts.khr_convert_timespec_time = avail.khr_convert_timespec_time;
    exts.ext_performance_settings = avail.ext_performance_settings;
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
    let blend = instance
        .enumerate_environment_blend_modes(system, VIEW_TYPE)
        .map_err(xe("blend modes"))?
        .first()
        .copied()
        .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);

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

    unsafe { run_vulkan(&app, &instance, system, blend, avail) }
}

#[allow(clippy::missing_transmute_annotations)]
unsafe fn run_vulkan(
    app: &AndroidApp,
    instance: &xr::Instance,
    system: xr::SystemId,
    blend: xr::EnvironmentBlendMode,
    avail: xr::ExtensionSet,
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
        ash::Instance::load(vk_entry.static_fn(), vk::Instance::from_raw(raw as _))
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
    let device = {
        let mut mv = vk::PhysicalDeviceMultiviewFeatures { multiview: vk::TRUE, ..Default::default() };
        let raw = instance
            .create_vulkan_device(
                system,
                std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                pdev.as_raw() as _,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&[vk::DeviceQueueCreateInfo::default()
                        .queue_family_index(qfi)
                        .queue_priorities(&[1.0])])
                    .push_next(&mut mv) as *const _ as *const _,
            )
            .map_err(xe("xr create vk device"))?
            .map_err(|r| format!("vkCreateDevice: {:?}", vk::Result::from_raw(r)))?;
        ash::Device::load(vk_instance.fp_v1_0(), vk::Device::from_raw(raw as _))
    };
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
    let format = [vk::Format::R8G8B8A8_SRGB, vk::Format::B8G8R8A8_SRGB]
        .into_iter()
        .find(|f| formats.contains(&(f.as_raw() as _)))
        .unwrap_or_else(|| vk::Format::from_raw(formats[0] as _));
    log::info!("swapchain format {}", format.as_raw());

    let hands = make_hands(instance, &session)?;
    let stage = session
        .create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
        .or_else(|_| session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY))
        .map_err(xe("reference space"))?;

    let mut renderer = Renderer::new(&vk_instance, &device, pdev, format, PIPELINE_DEPTH)?;

    let pool = device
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
                .command_pool(pool)
                .command_buffer_count(PIPELINE_DEPTH as u32),
        )
        .map_err(xe("command buffers"))?;
    let fences: Vec<vk::Fence> = (0..PIPELINE_DEPTH)
        .map(|_| {
            device
                .create_fence(&vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED), None)
                .unwrap()
        })
        .collect();

    let mut swapchain: Option<Swapchain> = None;
    let drain = DrainQueue(&device);
    let mut events = xr::EventDataBuffer::new();
    let mut running = false;
    let mut resumed = false;
    let mut focused = false;
    let mut quit = false;
    let mut exit_requested = false;
    let mut frame = 0usize;
    let mut scene = Scene::default();
    let mut cues: Vec<Cue> = Vec::with_capacity(32);
    let mut play: Option<(i64, Play)> = None;
    let mut fallback_anchor: Option<Anchor> = None;
    let mut hand_poses = [HandPose::default(); 2];
    let mut stats = FrameStats::default();
    let mut stats_at = Instant::now();
    let mut hands = hands;
    // Audio drives the beat: visuals and tap timing read the AAudio clock.
    let song = pulsefire_audio::song::find("first-light").unwrap_or(pulsefire_audio::song::CATALOGUE[0]);
    let chart = pulsefire_audio::Song::generate(song).chart(Difficulty::Normal);
    log::info!("chart '{}' {:?}: {} notes", chart.title, chart.difficulty, chart.notes.len());
    let mut audio = AudioOut::start(song).map_err(|e| log::error!("audio disabled: {e}")).ok();
    let mut taps = TapStats::default();
    let mut xr_to_mono: Option<i64> = None;
    let mut offset_at = Instant::now() - STATS_EVERY;

    'main: loop {
        // Android lifecycle: never block while the XR session is running.
        let timeout = if running { Some(Duration::ZERO) } else { Some(Duration::from_millis(100)) };
        app.poll_events(timeout, |ev| {
            match ev {
                PollEvent::Main(MainEvent::Resume { .. }) => resumed = true,
                PollEvent::Main(MainEvent::Pause | MainEvent::Destroy) => {
                    resumed = false;
                    hands.gates = Default::default();
                    quit |= matches!(ev, PollEvent::Main(MainEvent::Destroy));
                }
                _ => {}
            }
        });
        if quit && !exit_requested {
            exit_requested = true;
            match session.request_exit() {
                Ok(()) => {}
                Err(xr::sys::Result::ERROR_SESSION_NOT_RUNNING) => break 'main,
                Err(e) => return Err(format!("request_exit: {e}")),
            }
        }

        while let Some(event) = instance.poll_event(&mut events).map_err(xe("poll event"))? {
            match event {
                xr::Event::SessionStateChanged(e) => {
                    log::info!("session state {:?}", e.state());
                    match e.state() {
                        xr::SessionState::READY => {
                            session.begin(VIEW_TYPE).map_err(xe("session begin"))?;
                            running = true;
                            if avail.fb_display_refresh_rate {
                                set_refresh_rate(&session);
                            }
                            set_perf_levels(instance, &session);
                        }
                        xr::SessionState::FOCUSED => focused = true,
                        xr::SessionState::VISIBLE => {
                            focused = false;
                            hands.gates = Default::default();
                        }
                        xr::SessionState::STOPPING => {
                            session.end().map_err(xe("session end"))?;
                            hands.gates = Default::default();
                            stats.gap();
                            running = false;
                            focused = false;
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => break 'main,
                        _ => {}
                    }
                }
                xr::Event::InstanceLossPending(_) => break 'main,
                xr::Event::EventsLost(e) => {
                    hands.gates = Default::default();
                    log::warn!("lost {} XR events", e.lost_event_count());
                }
                _ => {}
            }
        }
        if !running {
            continue;
        }

        let fs = frame_wait.wait().map_err(xe("wait frame"))?;
        frame_stream.begin().map_err(xe("begin frame"))?;
        let t_display = fs.predicted_display_time.as_nanos();
        if offset_at.elapsed() >= Duration::from_secs(1) {
            offset_at = Instant::now();
            xr_to_mono = xr_mono_offset(instance).or(xr_to_mono);
        }
        if audio.as_ref().is_some_and(|a| a.disconnected()) {
            log::warn!("audio stream disconnected; reopening");
            drop(audio.take());
            audio = AudioOut::start(song).map_err(|e| log::error!("audio reopen failed: {e}")).ok();
        }
        // Audio clock anchor; without audio, run on the display clock (practice only).
        let anchor = audio.as_ref().and_then(|a| a.anchor()).or_else(|| {
            Some(*fallback_anchor.get_or_insert(Anchor {
                epoch: u32::MAX,
                frame: 0,
                ns: audio_out::mono_now_ns(),
                origin: 0,
                rate: audio_out::RATE,
            }))
        });
        let off = xr_to_mono.unwrap_or(0);
        let t_secs = t_display as f64 / 1e9;
        let tempo = audio.as_ref().map(|a| &a.tempo).unwrap_or(&chart.tempo);
        let bpm = audio.as_ref().map(|a| a.bpm).unwrap_or(f64::from(song.bpm_milli) / 1000.0);
        // A new song origin (first anchor, loop, stream reopen) starts a new play.
        if let Some(anc) = anchor {
            if play.as_ref().map_or(true, |(o, _)| *o != anc.origin) {
                if let Some((_, old)) = &play {
                    let sc = &old.score;
                    log::info!(
                        "play over: score {} max combo {} P/Gr/Gd/M {}/{}/{}/{} acc {:.1}% grade {}",
                        sc.score, sc.max_combo, sc.perfect, sc.great, sc.good, sc.miss,
                        sc.accuracy() * 100.0, sc.grade().label()
                    );
                }
                let head = head_position(&session, &stage, fs.predicted_display_time);
                play = Some((anc.origin, Play::new(&chart, anc.rate, head)));
            }
        }


        let mut edges = [None; 2];
        if focused && resumed && !quit {
            session.sync_actions(&[(&hands.set).into()]).map_err(xe("sync actions"))?;
            for h in 0..2 {
                let st = hands.trigger.state(&session, hands.paths[h]).map_err(xe("trigger state"))?;
                edges[h] = hands.gates[h].sync(st.is_active.then_some(Sample {
                    down: st.current_state,
                    changed: st.changed_since_last_sync,
                    last_change_time: st.last_change_time.as_nanos(),
                }));
                if let (Some(edge), Some(anc), Some((_, p))) = (edges[h], anchor, play.as_mut()) {
                    // Aim where the hand pointed at the edge time, not at poll time.
                    let pose = locate_hand(&hands.aim_spaces[h], &stage, xr::Time::from_nanos(edge))
                        .filter(|p| p.valid)
                        .unwrap_or(hand_poses[h]);
                    let frame = anc.song_frame(edge + off);
                    let hand = if h == 0 { Hand::Left } else { Hand::Right };
                    p.shoot(frame, hand, pose, t_secs, &mut cues);
                    let b = tempo.beat_at_seconds(frame as f64 / f64::from(anc.rate));
                    if b > -0.5 {
                        taps.push(beat::nearest_beat_error_ms(b, bpm));
                    }
                }
            }
        }
        for h in 0..2 {
            hand_poses[h] = locate_hand(&hands.aim_spaces[h], &stage, fs.predicted_display_time).unwrap_or_default();
        }
        if let (Some(anc), Some((_, p))) = (anchor, play.as_mut()) {
            p.update(anc.song_frame(audio_out::mono_now_ns()), t_secs, &mut cues);
        }
        for cue in cues.drain(..) {
            match cue {
                Cue::Sfx(cmd) => {
                    if let Some(a) = &audio {
                        a.play(cmd);
                    }
                }
                Cue::Haptic { hand, amplitude, ms } => {
                    let buzz = xr::HapticVibration::new()
                        .amplitude(amplitude)
                        .frequency(xr::FREQUENCY_UNSPECIFIED)
                        .duration(xr::Duration::from_nanos(i64::from(ms) * 1_000_000));
                    let _ = hands.haptic.apply_feedback(&session, hands.paths[hand], &buzz);
                }
            }
        }

        if !fs.should_render {
            stats.gap();
            frame_stream
                .end(fs.predicted_display_time, blend, &[])
                .map_err(xe("end frame"))?;
            continue;
        }

        if swapchain.is_none() {
            swapchain = Some(make_swapchain(instance, system, &session, &renderer, format)?);
        }
        let sc = swapchain.as_mut().unwrap();

        // Validate before taking an image or unsignalling a frame fence.
        let (flags, views) = session
            .locate_views(VIEW_TYPE, fs.predicted_display_time, &stage)
            .map_err(xe("locate views"))?;
        let required = xr::ViewStateFlags::ORIENTATION_VALID | xr::ViewStateFlags::POSITION_VALID;
        if views.len() != VIEW_COUNT as usize || !flags.contains(required) {
            stats.gap();
            frame_stream.end(fs.predicted_display_time, blend, &[]).map_err(xe("end untracked frame"))?;
            continue;
        }

        let image = sc.handle.acquire_image().map_err(xe("acquire image"))? as usize;
        device.wait_for_fences(&[fences[frame]], true, u64::MAX).map_err(xe("fence wait"))?;
        device.reset_fences(&[fences[frame]]).map_err(xe("fence reset"))?;
        let cmd = cmds[frame];
        device
            .begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))
            .map_err(xe("begin cmd"))?;
        scene.clear();
        if let (Some(anc), Some((_, p))) = (anchor, play.as_ref()) {
            let display_frame = anc.song_frame(t_display + off);
            let beat = tempo.beat_at_seconds(display_frame as f64 / f64::from(anc.rate));
            p.build_scene(display_frame, t_secs, beat, &hand_poses, &mut scene);
        }
        let view_proj = [eye_matrix(&views[0]), eye_matrix(&views[1])];
        renderer.record(cmd, frame, &sc.targets, image, &scene, &view_proj, CLEAR);
        device.end_command_buffer(cmd).map_err(xe("end cmd"))?;

        sc.handle.wait_image(xr::Duration::INFINITE).map_err(xe("wait image"))?;
        device
            .queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&[cmd])], fences[frame])
            .map_err(xe("submit"))?;
        sc.handle.release_image().map_err(xe("release image"))?;

        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di { width: sc.resolution.width as _, height: sc.resolution.height as _ },
        };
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
            .map_err(xe("end frame"))?;
        stats.frame(t_display, fs.predicted_display_period.as_nanos());
        for edge in edges.into_iter().flatten() {
            stats.edge(edge, t_display);
        }
        if stats_at.elapsed() >= STATS_EVERY {
            stats_at = Instant::now();
            let s = stats.take();
            log::info!(
                "frames {} mean {:.2}ms max {:.2}ms missed {} | edges {} edge->predicted display mean {:.1}ms max {:.1}ms",
                s.frames, s.mean_ms, s.max_ms, s.missed, s.edges, s.edge_to_display_ms, s.edge_to_display_max_ms
            );
            if let Some(a) = &audio {
                let tap = taps
                    .median_mad()
                    .map(|(m, d)| format!("tap vs beat median {m:+.1}ms MAD {d:.1}ms n={}", taps.len()))
                    .unwrap_or_else(|| "no taps".into());
                log::info!("{} | anchor {} | xr->mono {:?} | {tap}", a.health(), anchor.is_some(), xr_to_mono);
            }
            if let Some((_, p)) = &play {
                let sc = &p.score;
                log::info!(
                    "play: score {} combo {} health {:.0} P/Gr/Gd/M {}/{}/{}/{} instances {}",
                    sc.score, sc.combo, sc.health, sc.perfect, sc.great, sc.good, sc.miss, renderer.last_instances
                );
            }
        }

        frame = (frame + 1) % PIPELINE_DEPTH;
    }

    drop(drain);
    drop((session, frame_wait, frame_stream, stage, hands));
    for f in fences {
        device.destroy_fence(f, None);
    }
    if let Some(sc) = swapchain {
        renderer.destroy_targets(sc.targets);
    }
    renderer.destroy();
    device.destroy_command_pool(pool, None);
    device.destroy_device(None);
    vk_instance.destroy_instance(None);
    Ok(())
}

/// CLOCK_MONOTONIC minus XrTime, measured through XR_KHR_convert_timespec_time.
/// None if the extension is unavailable (taps are then not timed).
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
    let haptic = set.create_action::<xr::Haptic>("buzz", "Buzz", &paths).map_err(xe("haptic action"))?;
    let aim = set.create_action::<xr::Posef>("aim", "Aim", &paths).map_err(xe("aim action"))?;
    let touch = p("/interaction_profiles/oculus/touch_controller")?;
    instance
        .suggest_interaction_profile_bindings(
            touch,
            &[
                xr::Binding::new(&trigger, p("/user/hand/left/input/trigger/value")?),
                xr::Binding::new(&trigger, p("/user/hand/right/input/trigger/value")?),
                xr::Binding::new(&haptic, p("/user/hand/left/output/haptic")?),
                xr::Binding::new(&haptic, p("/user/hand/right/output/haptic")?),
                xr::Binding::new(&aim, p("/user/hand/left/input/aim/pose")?),
                xr::Binding::new(&aim, p("/user/hand/right/input/aim/pose")?),
            ],
        )
        .map_err(xe("touch bindings"))?;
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
            ],
        )
        .map_err(xe("simple bindings"))?;
    session.attach_action_sets(&[&set]).map_err(xe("attach actions"))?;
    let aim_spaces = paths
        .iter()
        .map(|&path| aim.create_space(session, path, xr::Posef::IDENTITY).map_err(xe("aim space")))
        .collect::<Res<Vec<_>>>()?;
    Ok(Hands { set, trigger, haptic, aim, aim_spaces, paths, gates: Default::default() })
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

fn set_refresh_rate(session: &xr::Session<xr::Vulkan>) {
    match session.enumerate_display_refresh_rates() {
        Ok(rates) => {
            log::info!("display refresh rates {rates:?}");
            if rates.iter().any(|r| (r - PREFERRED_HZ).abs() < 0.5) {
                if let Err(e) = session.request_display_refresh_rate(PREFERRED_HZ) {
                    log::warn!("request {PREFERRED_HZ} Hz failed: {e}");
                }
            }
            if let Ok(hz) = session.get_display_refresh_rate() {
                log::info!("display refresh rate now {hz} Hz");
            }
        }
        Err(e) => log::warn!("enumerate refresh rates: {e}"),
    }
}

unsafe fn make_swapchain(
    instance: &xr::Instance,
    system: xr::SystemId,
    session: &xr::Session<xr::Vulkan>,
    renderer: &Renderer,
    format: vk::Format,
) -> Res<Swapchain> {
    let views = instance
        .enumerate_view_configuration_views(system, VIEW_TYPE)
        .map_err(xe("view config views"))?;
    if views.len() != VIEW_COUNT as usize {
        return Err(format!("expected 2 views, got {}", views.len()));
    }
    let resolution = vk::Extent2D {
        width: views[0].recommended_image_rect_width,
        height: views[0].recommended_image_rect_height,
    };
    log::info!("eye resolution {}x{}", resolution.width, resolution.height);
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
        .map_err(xe("create swapchain"))?;
    let images: Vec<vk::Image> = handle
        .enumerate_images()
        .map_err(xe("swapchain images"))?
        .into_iter()
        .map(vk::Image::from_raw)
        .collect();
    let targets = renderer.make_targets(&images, resolution)?;
    Ok(Swapchain { handle, resolution, targets })
}

/// Aim pose of one hand in stage space at `time`, if the runtime can locate it.
fn locate_hand(space: &xr::Space, stage: &xr::Space, time: xr::Time) -> Option<HandPose> {
    let loc = space.locate(stage, time).ok()?;
    let valid = loc
        .location_flags
        .contains(xr::SpaceLocationFlags::ORIENTATION_VALID | xr::SpaceLocationFlags::POSITION_VALID);
    let p = loc.pose;
    Some(HandPose {
        pos: [p.position.x, p.position.y, p.position.z],
        rot: [p.orientation.x, p.orientation.y, p.orientation.z, p.orientation.w],
        valid,
    })
}

/// Head (centre eye) position in stage space; arena default if untracked.
fn head_position(session: &xr::Session<xr::Vulkan>, stage: &xr::Space, time: xr::Time) -> [f32; 3] {
    match session.locate_views(VIEW_TYPE, time, stage) {
        Ok((flags, views)) if views.len() == 2 && flags.contains(xr::ViewStateFlags::POSITION_VALID) => {
            let (a, b) = (views[0].pose.position, views[1].pose.position);
            [(a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.z + b.z) / 2.0]
        }
        _ => [0.0, 1.6, 0.0],
    }
}

fn eye_matrix(v: &xr::View) -> math::Mat4 {
    let f = v.fov;
    let proj = math::projection(f.angle_left, f.angle_right, f.angle_up, f.angle_down);
    let o = v.pose.orientation;
    let p = v.pose.position;
    math::mul(&proj, &math::view([o.x, o.y, o.z, o.w], [p.x, p.y, p.z]))
}

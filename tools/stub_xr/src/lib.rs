//! A stand-in for the Quest's OpenXR runtime, so that CI can play the real
//! APK on an Android emulator: the Khronos loader opens it through a runtime
//! manifest, and a script moves the head, hands, buttons and session over a
//! socket (`control`).
//!
//! It offers the Quest extensions the game uses, keeps frame time with the
//! clock, gives out real Vulkan images, and writes down calls the
//! specification forbids (`MISUSE` in logcat, `stats`). It shows nothing on a
//! display, predicts nothing, and is written from the specification: how
//! Meta's runtime behaves and performs is for the headset to tell.

#![allow(clippy::missing_safety_doc)]

/// The calls of a session that is gone fail, and so do those of the instance
/// once that is gone too. Destroying still works.
macro_rules! alive {
    ($s:expr) => {
        if let Some(lost) = $s.lost {
            return lost;
        }
    };
}

mod control;
mod gpu;
mod math;
mod state;

use std::ffi::{c_char, CStr};
use std::ptr;

use openxr_sys as sys;
use sys::{pfn, Handle, Result as R, SessionState};

use state::{hand_of, now, state, ActionDef, FrameStep, Place, WaitFault};

const EYE: [u32; 2] = [400, 420];
const RATES: [f32; 4] = [72.0, 80.0, 90.0, 120.0];
const PCM_RATE: f32 = 2000.0;

pub(crate) fn log(line: &str) {
    #[cfg(target_os = "android")]
    {
        #[link(name = "log")]
        extern "C" {
            fn __android_log_write(prio: i32, tag: *const c_char, text: *const c_char) -> i32;
        }
        let text = std::ffi::CString::new(line).unwrap_or_default();
        // SAFETY: NUL-terminated strings.
        unsafe { __android_log_write(4, c"stubxr".as_ptr(), text.as_ptr()) };
    }
    #[cfg(not(target_os = "android"))]
    eprintln!("stubxr: {line}");
}

/// Name and version. The four foveation extensions are left out: they need
/// a fragment density map, which the emulator's GPU does not have.
const EXTENSIONS: [(&CStr, u32); 10] = [
    (c"XR_KHR_android_create_instance", 3),
    (c"XR_KHR_android_thread_settings", 6),
    (c"XR_KHR_vulkan_enable2", 2),
    (c"XR_KHR_convert_timespec_time", 1),
    (c"XR_FB_display_refresh_rate", 1),
    (c"XR_FB_haptic_pcm", 1),
    (c"XR_EXT_performance_settings", 4),
    (c"XR_EXT_user_presence", 1),
    (c"XR_META_performance_metrics", 2),
    (c"XR_META_touch_controller_plus", 1),
];

const COUNTERS: [&str; 2] = ["/perfmetrics_meta/app/cpu_frametime", "/perfmetrics_meta/compositor/dropped_frame_count"];

/// The struct at `p` is what its type field says, or the call fails.
macro_rules! typed {
    ($p:expr, $t:ty) => {
        if $p.is_null() || (*$p).ty != <$t>::TYPE {
            state().wrong(concat!("bad ", stringify!($t)));
            return R::ERROR_VALIDATION_FAILURE;
        }
    };
}

unsafe fn text<const N: usize>(out: &mut [c_char; N], s: &str) {
    for (o, b) in out.iter_mut().zip(s.bytes().chain([0])) {
        *o = b as c_char;
    }
    out[N - 1] = 0;
}

/// The two-call idiom: how many, then that many.
unsafe fn list<T: Copy>(items: &[T], cap: u32, count: *mut u32, out: *mut T) -> R {
    *count = items.len() as u32;
    if cap == 0 {
        return R::SUCCESS;
    }
    if (cap as usize) < items.len() {
        return R::ERROR_SIZE_INSUFFICIENT;
    }
    for (i, v) in items.iter().enumerate() {
        out.add(i).write(*v);
    }
    R::SUCCESS
}

/// Strings: the same, with a NUL.
unsafe fn string(s: &str, cap: u32, count: *mut u32, out: *mut c_char) -> R {
    let bytes: Vec<c_char> = s.bytes().chain([0]).map(|b| b as c_char).collect();
    list(&bytes, cap, count, out)
}

// ---- Instance and system ----

unsafe extern "system" fn enumerate_layers(_: u32, count: *mut u32, _: *mut sys::ApiLayerProperties) -> R {
    *count = 0;
    R::SUCCESS
}

unsafe extern "system" fn enumerate_extensions(_: *const c_char, cap: u32, count: *mut u32, out: *mut sys::ExtensionProperties) -> R {
    *count = EXTENSIONS.len() as u32;
    if cap == 0 {
        return R::SUCCESS;
    }
    if cap < *count {
        return R::ERROR_SIZE_INSUFFICIENT;
    }
    for (i, (name, version)) in EXTENSIONS.iter().enumerate() {
        let o = out.add(i);
        typed!(o, sys::ExtensionProperties);
        text(&mut (*o).extension_name, name.to_str().unwrap());
        (*o).extension_version = *version;
    }
    R::SUCCESS
}

unsafe extern "system" fn create_instance(info: *const sys::InstanceCreateInfo, out: *mut sys::Instance) -> R {
    typed!(info, sys::InstanceCreateInfo);
    let mut s = state();
    if s.instance.is_some() {
        return R::ERROR_LIMIT_REACHED;
    }
    s.exts.clear();
    for i in 0..(*info).enabled_extension_count as usize {
        let name = CStr::from_ptr(*(*info).enabled_extension_names.add(i));
        if !EXTENSIONS.iter().any(|e| e.0 == name) {
            log(&format!("no extension {name:?}"));
            return R::ERROR_EXTENSION_NOT_PRESENT;
        }
        s.exts.insert(name.to_string_lossy().into_owned());
    }
    let h = s.handle();
    s.instance = Some(h);
    *out = Handle::from_raw(h);
    drop(s);
    control::listen();
    log("instance created");
    R::SUCCESS
}

unsafe extern "system" fn destroy_instance(_: sys::Instance) -> R {
    destroy_session(sys::Session::from_raw(0));
    let mut s = state();
    s.instance = None;
    s.lost = None;
    s.events.clear();
    s.actions.clear();
    s.sets.clear();
    s.bindings.clear();
    s.attached = false;
    log("instance destroyed");
    R::SUCCESS
}

unsafe extern "system" fn instance_properties(_: sys::Instance, out: *mut sys::InstanceProperties) -> R {
    typed!(out, sys::InstanceProperties);
    (*out).runtime_version = sys::Version::new(1, 0, 0);
    text(&mut (*out).runtime_name, "Pulsefire stub");
    R::SUCCESS
}

unsafe extern "system" fn poll_event(_: sys::Instance, out: *mut sys::EventDataBuffer) -> R {
    typed!(out, sys::EventDataBuffer);
    let mut s = state();
    // A lost session leaves the instance and its events.
    if s.lost == Some(R::ERROR_INSTANCE_LOST) {
        return R::ERROR_INSTANCE_LOST;
    }
    match s.events.pop_front() {
        Some(e) => {
            out.write(e);
            R::SUCCESS
        }
        None => R::EVENT_UNAVAILABLE,
    }
}

unsafe extern "system" fn result_to_string(_: sys::Instance, r: R, out: *mut c_char) -> R {
    let mut b = [0 as c_char; sys::MAX_RESULT_STRING_SIZE];
    text(&mut b, &format!("{r:?}"));
    ptr::copy_nonoverlapping(b.as_ptr(), out, b.len());
    R::SUCCESS
}

unsafe extern "system" fn get_system(_: sys::Instance, info: *const sys::SystemGetInfo, out: *mut sys::SystemId) -> R {
    typed!(info, sys::SystemGetInfo);
    if (*info).form_factor != sys::FormFactor::HEAD_MOUNTED_DISPLAY {
        return R::ERROR_FORM_FACTOR_UNSUPPORTED;
    }
    *out = sys::SystemId::from_raw(1);
    R::SUCCESS
}

unsafe extern "system" fn system_properties(_: sys::Instance, id: sys::SystemId, out: *mut sys::SystemProperties) -> R {
    typed!(out, sys::SystemProperties);
    (*out).system_id = id;
    text(&mut (*out).system_name, "Emulated headset");
    (*out).graphics_properties = sys::SystemGraphicsProperties { max_swapchain_image_height: 4096, max_swapchain_image_width: 4096, max_layer_count: 16 };
    (*out).tracking_properties = sys::SystemTrackingProperties { orientation_tracking: sys::TRUE, position_tracking: sys::TRUE };
    R::SUCCESS
}

/// Passthrough first, as a Quest may list it: the game must ask for opaque.
unsafe extern "system" fn blend_modes(_: sys::Instance, _: sys::SystemId, _: sys::ViewConfigurationType, cap: u32, count: *mut u32, out: *mut sys::EnvironmentBlendMode) -> R {
    list(&[sys::EnvironmentBlendMode::ALPHA_BLEND, sys::EnvironmentBlendMode::OPAQUE], cap, count, out)
}

unsafe extern "system" fn view_configurations(_: sys::Instance, _: sys::SystemId, cap: u32, count: *mut u32, out: *mut sys::ViewConfigurationType) -> R {
    list(&[sys::ViewConfigurationType::PRIMARY_STEREO], cap, count, out)
}

unsafe extern "system" fn view_configuration_views(_: sys::Instance, _: sys::SystemId, kind: sys::ViewConfigurationType, cap: u32, count: *mut u32, out: *mut sys::ViewConfigurationView) -> R {
    if kind != sys::ViewConfigurationType::PRIMARY_STEREO {
        return R::ERROR_VIEW_CONFIGURATION_TYPE_UNSUPPORTED;
    }
    let v = sys::ViewConfigurationView {
        ty: sys::ViewConfigurationView::TYPE,
        next: ptr::null_mut(),
        recommended_image_rect_width: EYE[0],
        max_image_rect_width: 2 * EYE[0],
        recommended_image_rect_height: EYE[1],
        max_image_rect_height: 2 * EYE[1],
        recommended_swapchain_sample_count: 1,
        max_swapchain_sample_count: 4,
    };
    list(&[v, v], cap, count, out)
}

unsafe extern "system" fn string_to_path(_: sys::Instance, s: *const c_char, out: *mut sys::Path) -> R {
    let Ok(s) = CStr::from_ptr(s).to_str() else { return R::ERROR_PATH_FORMAT_INVALID };
    if !s.starts_with('/') || s.ends_with('/') {
        return R::ERROR_PATH_FORMAT_INVALID;
    }
    *out = sys::Path::from_raw(state().make_path(s));
    R::SUCCESS
}

unsafe extern "system" fn path_to_string(_: sys::Instance, p: sys::Path, cap: u32, count: *mut u32, out: *mut c_char) -> R {
    match state().path(p.into_raw()) {
        Some(s) => string(s, cap, count, out),
        None => R::ERROR_PATH_INVALID,
    }
}

// ---- Session ----

unsafe extern "system" fn create_session(_: sys::Instance, info: *const sys::SessionCreateInfo, out: *mut sys::Session) -> R {
    typed!(info, sys::SessionCreateInfo);
    let binding = (*info).next.cast::<sys::GraphicsBindingVulkanKHR>();
    if binding.is_null() || (*binding).ty != sys::GraphicsBindingVulkanKHR::TYPE {
        return R::ERROR_GRAPHICS_DEVICE_INVALID;
    }
    let Some(gpu) = gpu::adopt(&*binding) else {
        state().wrong("session without the graphics calls that come first");
        return R::ERROR_GRAPHICS_REQUIREMENTS_CALL_MISSING;
    };
    let mut s = state();
    if s.session.is_some() {
        return R::ERROR_LIMIT_REACHED;
    }
    let h = s.handle();
    s.session = Some(h);
    s.gpu = Some(gpu);
    s.exiting = false;
    s.deaf = false;
    s.lost = None;
    s.wait_fault = None;
    s.lose_at_end = false;
    s.end_hold = None;
    s.hidden = false;
    s.running = false;
    s.state = SessionState::UNKNOWN;
    s.go(SessionState::IDLE);
    s.go(SessionState::READY);
    *out = Handle::from_raw(h);
    R::SUCCESS
}

unsafe extern "system" fn destroy_session(_: sys::Session) -> R {
    let mut s = state();
    if s.session.is_none() {
        return R::SUCCESS;
    }
    let left: Vec<u64> = s.swapchains.keys().copied().collect();
    for h in left {
        gpu::destroy_swapchain(&mut s, h);
    }
    s.session = None;
    s.gpu = None;
    s.running = false;
    s.spaces.clear();
    s.attached = false;
    s.frame = FrameStep::Idle;
    log("session destroyed");
    R::SUCCESS
}

unsafe extern "system" fn begin_session(_: sys::Session, info: *const sys::SessionBeginInfo) -> R {
    typed!(info, sys::SessionBeginInfo);
    let mut s = state();
    alive!(s);
    if s.running {
        s.wrong("begin of a running session");
        return R::ERROR_SESSION_RUNNING;
    }
    if s.state != SessionState::READY {
        s.wrong("begin before READY");
        return R::ERROR_SESSION_NOT_READY;
    }
    s.running = true;
    s.events_lost = false;
    s.frame = FrameStep::Idle;
    s.wake = now();
    s.count("sessions");
    s.go(SessionState::SYNCHRONIZED);
    R::SUCCESS
}

unsafe extern "system" fn end_session(_: sys::Session) -> R {
    let mut s = state();
    alive!(s);
    s.not_ending("xrEndSession");
    if !s.running {
        s.wrong("end of a session not running");
        return R::ERROR_SESSION_NOT_RUNNING;
    }
    if s.state != SessionState::STOPPING {
        // A game that was told of lost events cannot know the state. It may
        // try, and has to live with the refusal.
        if s.events_lost {
            s.count("refused ends");
        } else {
            s.wrong("end before STOPPING");
        }
        return R::ERROR_SESSION_NOT_STOPPING;
    }
    s.running = false;
    s.go(SessionState::IDLE);
    if s.exiting {
        s.go(SessionState::EXITING);
    }
    R::SUCCESS
}

unsafe extern "system" fn request_exit(_: sys::Session) -> R {
    let mut s = state();
    alive!(s);
    if !s.running {
        return R::ERROR_SESSION_NOT_RUNNING;
    }
    if !s.deaf {
        s.exiting = true;
        s.stop();
    }
    R::SUCCESS
}

// ---- Frames ----

unsafe extern "system" fn wait_frame(_: sys::Session, _: *const sys::FrameWaitInfo, out: *mut sys::FrameState) -> R {
    typed!(out, sys::FrameState);
    let mut s = state();
    alive!(s);
    if !s.running {
        return R::ERROR_SESSION_NOT_RUNNING;
    }
    if s.frame == FrameStep::Waited {
        // The real one would block here for ever.
        s.wrong("second wait without a begin");
        return R::ERROR_CALL_ORDER_INVALID;
    }
    match s.wait_fault.take() {
        Some(WaitFault::Fail(code)) => {
            log(&format!("injected wait frame {code:?}"));
            return code;
        }
        Some(WaitFault::Stall(ms)) => {
            log(&format!("injected wait frame stall of {ms} ms"));
            drop(s);
            std::thread::sleep(std::time::Duration::from_millis(ms));
            s = state();
            // The runtime may have gone or stopped the session meanwhile.
            alive!(s);
            if !s.running {
                return R::ERROR_SESSION_NOT_RUNNING;
            }
        }
        None => {}
    }
    s.frame = FrameStep::Waited;
    let from = s.hz;
    if let Some(to) = s.hz_next.take().filter(|&to| to != from) {
        s.hz = to;
        s.event(sys::EventDataDisplayRefreshRateChangedFB {
            ty: sys::EventDataDisplayRefreshRateChangedFB::TYPE,
            next: ptr::null(),
            from_display_refresh_rate: from,
            to_display_refresh_rate: to,
        });
    }
    let period = (1e9 / f64::from(s.hz)) as i64;
    let t = now();
    let mut wake = s.wake + period;
    if t > wake {
        let missed = (t - wake + period - 1) / period;
        wake += missed * period;
        *s.counts.entry("missed").or_default() += missed as u64;
    }
    s.wake = wake;
    // Shown a frame and a half after the wake-up.
    s.display = wake + period * 3 / 2;
    let render = matches!(s.state, SessionState::VISIBLE | SessionState::FOCUSED);
    // The first frames come before the session is shown.
    let display = s.display;
    drop(s);
    let left = wake - now();
    if left > 0 {
        std::thread::sleep(std::time::Duration::from_nanos(left as u64));
    }
    (*out).predicted_display_time = sys::Time::from_nanos(display);
    (*out).predicted_display_period = sys::Duration::from_nanos(period);
    (*out).should_render = render.into();
    R::SUCCESS
}

unsafe extern "system" fn begin_frame(_: sys::Session, _: *const sys::FrameBeginInfo) -> R {
    let mut s = state();
    alive!(s);
    match s.frame {
        FrameStep::Waited => {
            s.frame = FrameStep::Begun;
            R::SUCCESS
        }
        _ => {
            s.wrong("begin frame without a wait");
            R::ERROR_CALL_ORDER_INVALID
        }
    }
}

unsafe extern "system" fn end_frame(_: sys::Session, info: *const sys::FrameEndInfo) -> R {
    typed!(info, sys::FrameEndInfo);
    let hold = {
        let mut s = state();
        alive!(s);
        if (*info).layer_count > 0 { s.end_hold.take() } else { None }
    };
    if let Some(ms) = hold {
        // The game's thread waits in here with its work submitted, while
        // the script and Android go on: the system may close the app now.
        log(&format!("injected end frame stall of {ms} ms"));
        state().holding = true;
        std::thread::sleep(std::time::Duration::from_millis(ms));
        state().holding = false;
        log("end frame stall over");
    }
    let mut s = state();
    alive!(s);
    if s.frame != FrameStep::Begun {
        s.wrong("end frame without a begin");
        return R::ERROR_CALL_ORDER_INVALID;
    }
    s.frame = FrameStep::Idle;
    // The silent-exit check waits for a hidden frame before removing the
    // task. An empty frame alone leaves earlier draws queued on SwiftShader.
    // Drain on the submitting thread before stats can report this frame.
    if s.deaf && s.hidden && (*info).layer_count == 0 {
        if let Some(gpu) = &s.gpu {
            if gpu.device.queue_wait_idle(gpu.queue).is_err() {
                return R::ERROR_RUNTIME_FAILURE;
            }
        }
    }
    s.count("frames");
    if (*info).display_time.as_nanos() != s.display {
        s.wrong("end frame with another frame's display time");
    }
    if (*info).environment_blend_mode != sys::EnvironmentBlendMode::OPAQUE {
        s.wrong("not opaque");
    }
    if (*info).layer_count > 0 && s.blind {
        s.wrong("layer drawn from views without a valid pose");
    }
    s.sighted = false;
    for i in 0..(*info).layer_count as usize {
        let layer = *(*info).layers.add(i);
        if (*layer).ty != sys::CompositionLayerProjection::TYPE {
            s.wrong("not a projection layer");
            return R::ERROR_LAYER_INVALID;
        }
        let layer = &*layer.cast::<sys::CompositionLayerProjection>();
        if s.world(layer.space.into_raw()).is_none() {
            s.wrong("layer in a destroyed space");
            return R::ERROR_HANDLE_INVALID;
        }
        if layer.view_count != 2 {
            s.wrong("not two views");
            return R::ERROR_LAYER_INVALID;
        }
        for v in std::slice::from_raw_parts(layer.views, 2) {
            let (o, r) = (v.pose.orientation, v.sub_image.image_rect);
            let norm = o.x * o.x + o.y * o.y + o.z * o.z + o.w * o.w;
            let ok = s.swapchains.get(&v.sub_image.swapchain.into_raw()).map(|c| {
                let inside = r.offset.x >= 0 && r.offset.y >= 0 && (r.offset.x + r.extent.width) as u32 <= c.size[0] && (r.offset.y + r.extent.height) as u32 <= c.size[1];
                (c.last.is_some() && c.out.is_empty(), inside && v.sub_image.image_array_index < 2)
            });
            match ok {
                None => {
                    s.wrong("layer with a destroyed swapchain");
                    return R::ERROR_HANDLE_INVALID;
                }
                Some((false, _)) => {
                    s.wrong("layer from an image not released");
                    return R::ERROR_LAYER_INVALID;
                }
                Some((_, false)) => {
                    s.wrong("layer outside its image");
                    return R::ERROR_SWAPCHAIN_RECT_INVALID;
                }
                _ => {}
            }
            if (norm - 1.0).abs() > 0.01 {
                s.wrong("view pose is not a rotation");
                return R::ERROR_POSE_INVALID;
            }
        }
        s.count("layers");
        if let Some(path) = s.shot.take() {
            let chain = (*layer.views).sub_image.swapchain.into_raw();
            match gpu::save(&s, chain, &path) {
                Ok(()) => log(&format!("picture saved: {path}")),
                Err(e) => log(&format!("picture failed: {e}")),
            }
        }
    }
    if s.lose_at_end && (*info).layer_count > 0 {
        s.lose_at_end = false;
        s.lost = Some(R::ERROR_SESSION_LOST);
        log("injected session loss at end frame");
        return R::ERROR_SESSION_LOST;
    }
    // Shown after its first frame, as the Quest does.
    if s.state == SessionState::SYNCHRONIZED && !s.exiting && !s.hidden {
        s.go(SessionState::VISIBLE);
        s.go(SessionState::FOCUSED);
    }
    R::SUCCESS
}

unsafe extern "system" fn locate_views(_: sys::Session, info: *const sys::ViewLocateInfo, out: *mut sys::ViewState, cap: u32, count: *mut u32, views: *mut sys::View) -> R {
    typed!(info, sys::ViewLocateInfo);
    typed!(out, sys::ViewState);
    *count = 2;
    if cap == 0 {
        return R::SUCCESS;
    }
    if cap < 2 {
        return R::ERROR_SIZE_INSUFFICIENT;
    }
    let mut s = state();
    alive!(s);
    let Some((base, _)) = s.world((*info).space.into_raw()) else {
        s.wrong("views in a destroyed space");
        return R::ERROR_HANDLE_INVALID;
    };
    let (head, tracked, located) = (math::compose(math::inverse(base), s.head), s.tracked, s.located);
    // A second, later look in the same frame may find the head gone: the game
    // then rightly draws with the valid views it already has.
    s.sighted |= located;
    s.blind = !s.sighted;
    drop(s);
    for (i, side) in [-0.032f32, 0.032].into_iter().enumerate() {
        let v = views.add(i);
        typed!(v, sys::View);
        // Undefined without the valid bits: no rotation at all, so that a
        // layer drawn from it fails loudly.
        (*v).pose = if located { math::compose(head, math::pose([side, 0.0, 0.0], 0.0, 0.0)) } else { std::mem::zeroed() };
        // About the Quest 3's: wider outwards than inwards.
        let (left, right) = if i == 0 { (-0.94, 0.70) } else { (-0.70, 0.94) };
        (*v).fov = sys::Fovf { angle_left: left, angle_right: right, angle_up: 0.73, angle_down: -0.96 };
    }
    (*out).view_state_flags = if located {
        sys::ViewStateFlags::ORIENTATION_VALID | sys::ViewStateFlags::POSITION_VALID
    } else {
        sys::ViewStateFlags::EMPTY
    };
    if tracked {
        (*out).view_state_flags |= sys::ViewStateFlags::ORIENTATION_TRACKED | sys::ViewStateFlags::POSITION_TRACKED;
    }
    R::SUCCESS
}

// ---- Spaces ----

unsafe extern "system" fn enumerate_spaces(_: sys::Session, cap: u32, count: *mut u32, out: *mut sys::ReferenceSpaceType) -> R {
    list(&[sys::ReferenceSpaceType::VIEW, sys::ReferenceSpaceType::LOCAL, sys::ReferenceSpaceType::STAGE], cap, count, out)
}

unsafe extern "system" fn create_reference_space(_: sys::Session, info: *const sys::ReferenceSpaceCreateInfo, out: *mut sys::Space) -> R {
    typed!(info, sys::ReferenceSpaceCreateInfo);
    let place = match (*info).reference_space_type {
        sys::ReferenceSpaceType::STAGE => Place::Stage,
        sys::ReferenceSpaceType::LOCAL => Place::Local,
        sys::ReferenceSpaceType::VIEW => Place::View,
        _ => return R::ERROR_REFERENCE_SPACE_UNSUPPORTED,
    };
    let mut s = state();
    alive!(s);
    let h = s.handle();
    s.spaces.insert(h, (place, (*info).pose_in_reference_space));
    s.count("spaces");
    *out = Handle::from_raw(h);
    R::SUCCESS
}

unsafe extern "system" fn create_action_space(_: sys::Session, info: *const sys::ActionSpaceCreateInfo, out: *mut sys::Space) -> R {
    typed!(info, sys::ActionSpaceCreateInfo);
    let mut s = state();
    if s.actions.get(&(*info).action.into_raw()).is_none_or(|a| a.kind != sys::ActionType::POSE_INPUT) {
        s.wrong("space of an action that is no pose");
        return R::ERROR_ACTION_TYPE_MISMATCH;
    }
    let Some(hand) = s.path((*info).subaction_path.into_raw()).and_then(hand_of) else { return R::ERROR_PATH_UNSUPPORTED };
    let h = s.handle();
    s.spaces.insert(h, (Place::Hand(hand), (*info).pose_in_action_space));
    *out = Handle::from_raw(h);
    R::SUCCESS
}

unsafe extern "system" fn locate_space(space: sys::Space, base: sys::Space, time: sys::Time, out: *mut sys::SpaceLocation) -> R {
    typed!(out, sys::SpaceLocation);
    let mut s = state();
    alive!(s);
    if time.as_nanos() <= 0 {
        s.wrong("space located at no time");
        return R::ERROR_TIME_INVALID;
    }
    let (Some((a, seen)), Some((b, _))) = (s.world(space.into_raw()), s.world(base.into_raw())) else {
        s.wrong("destroyed space located");
        return R::ERROR_HANDLE_INVALID;
    };
    (*out).pose = math::compose(math::inverse(b), a);
    (*out).location_flags = if seen {
        sys::SpaceLocationFlags::ORIENTATION_VALID | sys::SpaceLocationFlags::POSITION_VALID | sys::SpaceLocationFlags::ORIENTATION_TRACKED | sys::SpaceLocationFlags::POSITION_TRACKED
    } else {
        sys::SpaceLocationFlags::EMPTY
    };
    let velocity = (*out).next.cast::<sys::SpaceVelocity>();
    if !velocity.is_null() && (*velocity).ty == sys::SpaceVelocity::TYPE {
        (*velocity).velocity_flags = sys::SpaceVelocityFlags::EMPTY;
    }
    R::SUCCESS
}

unsafe extern "system" fn destroy_space(space: sys::Space) -> R {
    state().spaces.remove(&space.into_raw());
    R::SUCCESS
}

// ---- Input ----

unsafe extern "system" fn create_action_set(_: sys::Instance, info: *const sys::ActionSetCreateInfo, out: *mut sys::ActionSet) -> R {
    typed!(info, sys::ActionSetCreateInfo);
    let mut s = state();
    let h = s.handle();
    s.sets.insert(h);
    *out = Handle::from_raw(h);
    R::SUCCESS
}

unsafe extern "system" fn destroy_action_set(set: sys::ActionSet) -> R {
    state().sets.remove(&set.into_raw());
    R::SUCCESS
}

unsafe extern "system" fn create_action(_: sys::ActionSet, info: *const sys::ActionCreateInfo, out: *mut sys::Action) -> R {
    typed!(info, sys::ActionCreateInfo);
    let mut s = state();
    if s.attached {
        s.wrong("action made after the sets were attached");
        return R::ERROR_ACTIONSETS_ALREADY_ATTACHED;
    }
    let subs = (0..(*info).count_subaction_paths as usize).map(|i| (*(*info).subaction_paths.add(i)).into_raw()).collect();
    let h = s.handle();
    s.actions.insert(h, ActionDef { kind: (*info).action_type, subs });
    *out = Handle::from_raw(h);
    R::SUCCESS
}

unsafe extern "system" fn destroy_action(_: sys::Action) -> R {
    R::SUCCESS
}

/// What a profile has, after `/user/hand/left` or `right`.
fn has_input(profile: &str, path: &str) -> bool {
    let Some(hand) = hand_of(path) else { return false };
    let rest = &path[if hand == 0 { 15 } else { 16 }..];
    let common = ["/input/aim/pose", "/input/grip/pose", "/output/haptic"];
    if profile.ends_with("khr/simple_controller") {
        return common.contains(&rest) || ["/input/select/click", "/input/menu/click"].contains(&rest);
    }
    if !profile.contains("/touch_controller") {
        return false;
    }
    let own: &[&str] = if hand == 0 {
        &["/input/x/click", "/input/y/click", "/input/x/touch", "/input/y/touch", "/input/menu/click"]
    } else {
        &["/input/a/click", "/input/b/click", "/input/a/touch", "/input/b/touch", "/input/system/click"]
    };
    let both = ["/input/trigger/value", "/input/trigger/touch", "/input/squeeze/value", "/input/thumbstick", "/input/thumbstick/x", "/input/thumbstick/y", "/input/thumbstick/click"];
    common.contains(&rest) || own.contains(&rest) || both.contains(&rest)
}

unsafe extern "system" fn suggest_bindings(_: sys::Instance, info: *const sys::InteractionProfileSuggestedBinding) -> R {
    typed!(info, sys::InteractionProfileSuggestedBinding);
    let mut s = state();
    if s.attached {
        s.wrong("bindings suggested after the sets were attached");
        return R::ERROR_ACTIONSETS_ALREADY_ATTACHED;
    }
    let Some(profile) = s.path((*info).interaction_profile.into_raw()).map(String::from) else { return R::ERROR_PATH_INVALID };
    if profile.contains("/meta/") && !s.exts.contains("XR_META_touch_controller_plus") {
        return R::ERROR_PATH_UNSUPPORTED;
    }
    let mut all = Vec::new();
    for b in std::slice::from_raw_parts((*info).suggested_bindings, (*info).count_suggested_bindings as usize) {
        let Some(path) = s.path(b.binding.into_raw()).map(String::from) else { return R::ERROR_PATH_INVALID };
        if !has_input(&profile, &path) {
            s.wrong(format!("{profile} has no {path}"));
            return R::ERROR_PATH_UNSUPPORTED;
        }
        all.push((b.action.into_raw(), path));
    }
    s.bindings.insert(profile, all);
    R::SUCCESS
}

unsafe extern "system" fn attach(_: sys::Session, info: *const sys::SessionActionSetsAttachInfo) -> R {
    typed!(info, sys::SessionActionSetsAttachInfo);
    let mut s = state();
    if s.attached {
        s.wrong("action sets attached twice");
        return R::ERROR_ACTIONSETS_ALREADY_ATTACHED;
    }
    s.attached = true;
    let session = Handle::from_raw(s.session.unwrap_or(0));
    s.event(sys::EventDataInteractionProfileChanged { ty: sys::EventDataInteractionProfileChanged::TYPE, next: ptr::null(), session });
    R::SUCCESS
}

unsafe extern "system" fn current_profile(_: sys::Session, _: sys::Path, out: *mut sys::InteractionProfileState) -> R {
    typed!(out, sys::InteractionProfileState);
    let mut s = state();
    let p = s.profile().cloned();
    (*out).interaction_profile = sys::Path::from_raw(p.map_or(0, |p| s.make_path(&p)));
    R::SUCCESS
}

unsafe extern "system" fn sync_actions(_: sys::Session, info: *const sys::ActionsSyncInfo) -> R {
    typed!(info, sys::ActionsSyncInfo);
    let mut s = state();
    alive!(s);
    if !s.attached {
        s.wrong("sync before the sets were attached");
        return R::ERROR_ACTIONSET_NOT_ATTACHED;
    }
    s.count("syncs");
    s.before = std::mem::take(&mut s.synced);
    if !s.focused() {
        return R::SESSION_NOT_FOCUSED;
    }
    s.synced = s.inputs.clone();
    let seen = s.synced.iter().filter(|(p, v)| p.ends_with("trigger/value") && v.0 > 0.5 && s.before.get(*p).is_none_or(|b| b.0 <= 0.5)).count();
    *s.counts.entry("pulls").or_default() += seen as u64;
    R::SUCCESS
}

/// The action's value now and at the sync before, when it changed, and
/// whether a controller gives it one.
unsafe fn read(info: *const sys::ActionStateGetInfo, kind: sys::ActionType, axis: &str) -> Result<(f32, f32, i64, bool), R> {
    if (*info).ty != sys::ActionStateGetInfo::TYPE {
        return Err(R::ERROR_VALIDATION_FAILURE);
    }
    let mut s = state();
    if let Some(lost) = s.lost {
        return Err(lost);
    }
    let (action, sub) = ((*info).action.into_raw(), (*info).subaction_path.into_raw());
    let Some(def) = s.actions.get(&action) else { return Err(R::ERROR_HANDLE_INVALID) };
    if def.kind != kind {
        s.wrong("action read as another type");
        return Err(R::ERROR_ACTION_TYPE_MISMATCH);
    }
    if sub != 0 && !def.subs.contains(&sub) {
        s.wrong("action read for a hand it does not have");
        return Err(R::ERROR_PATH_UNSUPPORTED);
    }
    let mut r = (0.0f32, 0.0f32, 0i64, false);
    if !s.focused() {
        return Ok(r);
    }
    for path in s.sources(action, sub) {
        let hand = hand_of(path).unwrap_or(0);
        if !s.active[hand] {
            continue;
        }
        let key = format!("{path}{axis}");
        let (v, t) = s.synced.get(&key).copied().unwrap_or((0.0, 0));
        let b = s.before.get(&key).map_or(0.0, |b| b.0);
        if v.abs() >= r.0.abs() {
            r = (v, b, t, true);
        }
    }
    Ok(r)
}

unsafe extern "system" fn state_boolean(_: sys::Session, info: *const sys::ActionStateGetInfo, out: *mut sys::ActionStateBoolean) -> R {
    typed!(out, sys::ActionStateBoolean);
    match read(info, sys::ActionType::BOOLEAN_INPUT, "") {
        Ok((v, b, t, on)) => {
            (*out).current_state = (v > 0.5).into();
            (*out).changed_since_last_sync = ((v > 0.5) != (b > 0.5)).into();
            (*out).last_change_time = sys::Time::from_nanos(t);
            (*out).is_active = on.into();
            R::SUCCESS
        }
        Err(e) => e,
    }
}

unsafe extern "system" fn state_float(_: sys::Session, info: *const sys::ActionStateGetInfo, out: *mut sys::ActionStateFloat) -> R {
    typed!(out, sys::ActionStateFloat);
    match read(info, sys::ActionType::FLOAT_INPUT, "") {
        Ok((v, b, t, on)) => {
            (*out).current_state = v;
            (*out).changed_since_last_sync = (v != b).into();
            (*out).last_change_time = sys::Time::from_nanos(t);
            (*out).is_active = on.into();
            R::SUCCESS
        }
        Err(e) => e,
    }
}

unsafe extern "system" fn state_vector(_: sys::Session, info: *const sys::ActionStateGetInfo, out: *mut sys::ActionStateVector2f) -> R {
    typed!(out, sys::ActionStateVector2f);
    let kind = sys::ActionType::VECTOR2F_INPUT;
    match (read(info, kind, "/x"), read(info, kind, "/y")) {
        (Ok(x), Ok(y)) => {
            (*out).current_state = sys::Vector2f { x: x.0, y: y.0 };
            (*out).changed_since_last_sync = (x.0 != x.1 || y.0 != y.1).into();
            (*out).last_change_time = sys::Time::from_nanos(x.2.max(y.2));
            (*out).is_active = x.3.into();
            R::SUCCESS
        }
        (Err(e), _) | (_, Err(e)) => e,
    }
}

unsafe extern "system" fn state_pose(_: sys::Session, info: *const sys::ActionStateGetInfo, out: *mut sys::ActionStatePose) -> R {
    typed!(out, sys::ActionStatePose);
    match read(info, sys::ActionType::POSE_INPUT, "") {
        Ok(r) => {
            (*out).is_active = r.3.into();
            R::SUCCESS
        }
        Err(e) => e,
    }
}

// ---- Haptics ----

unsafe extern "system" fn apply_haptic(_: sys::Session, info: *const sys::HapticActionInfo, haptic: *const sys::HapticBaseHeader) -> R {
    typed!(info, sys::HapticActionInfo);
    let mut s = state();
    alive!(s);
    if s.actions.get(&(*info).action.into_raw()).is_none_or(|a| a.kind != sys::ActionType::VIBRATION_OUTPUT) {
        s.wrong("buzz of an action that is no output");
        return R::ERROR_ACTION_TYPE_MISMATCH;
    }
    let live = s.focused();
    match (*haptic).ty {
        sys::HapticVibration::TYPE => {
            let v = &*haptic.cast::<sys::HapticVibration>();
            if !(0.0..=1.0).contains(&v.amplitude) || (v.duration.as_nanos() <= 0 && v.duration != sys::Duration::MIN_HAPTIC) {
                s.wrong(format!("vibration of {:?} at {}", v.duration, v.amplitude));
                return R::ERROR_VALIDATION_FAILURE;
            }
            if live {
                s.count("buzzes");
            }
        }
        sys::HapticPcmVibrationFB::TYPE => {
            if !s.exts.contains("XR_FB_haptic_pcm") {
                return R::ERROR_VALIDATION_FAILURE;
            }
            let v = &*haptic.cast::<sys::HapticPcmVibrationFB>();
            let samples = std::slice::from_raw_parts(v.buffer, v.buffer_size as usize);
            if samples.is_empty() || samples.iter().any(|x| !(-1.0..=1.0).contains(x)) || v.sample_rate != PCM_RATE {
                s.wrong("bad haptic samples");
                return R::ERROR_VALIDATION_FAILURE;
            }
            *v.samples_consumed = if live { v.buffer_size } else { 0 };
            if live {
                s.count("pcm");
            }
        }
        _ => return R::ERROR_VALIDATION_FAILURE,
    }
    if live { R::SUCCESS } else { R::SESSION_NOT_FOCUSED }
}

unsafe extern "system" fn stop_haptic(_: sys::Session, _: *const sys::HapticActionInfo) -> R {
    R::SUCCESS
}

unsafe extern "system" fn pcm_rate(_: sys::Session, info: *const sys::HapticActionInfo, out: *mut sys::DevicePcmSampleRateGetInfoFB) -> R {
    typed!(info, sys::HapticActionInfo);
    typed!(out, sys::DevicePcmSampleRateStateFB);
    (*out).sample_rate = PCM_RATE;
    R::SUCCESS
}

// ---- Extensions ----

unsafe extern "system" fn time_to_timespec(_: sys::Instance, t: sys::Time, out: *mut libc::timespec) -> R {
    let ns = t.as_nanos();
    *out = libc::timespec { tv_sec: (ns / 1_000_000_000) as _, tv_nsec: (ns % 1_000_000_000) as _ };
    R::SUCCESS
}

unsafe extern "system" fn timespec_to_time(_: sys::Instance, ts: *const libc::timespec, out: *mut sys::Time) -> R {
    #[allow(clippy::unnecessary_cast)]
    let ns = (*ts).tv_sec as i64 * 1_000_000_000 + (*ts).tv_nsec as i64;
    *out = sys::Time::from_nanos(ns);
    R::SUCCESS
}

unsafe extern "system" fn refresh_rates(_: sys::Session, cap: u32, count: *mut u32, out: *mut f32) -> R {
    list(&RATES, cap, count, out)
}

unsafe extern "system" fn refresh_rate(_: sys::Session, out: *mut f32) -> R {
    *out = state().hz;
    R::SUCCESS
}

unsafe extern "system" fn request_refresh(_: sys::Session, hz: f32) -> R {
    if !RATES.contains(&hz) && hz != 0.0 {
        return R::ERROR_DISPLAY_REFRESH_RATE_UNSUPPORTED_FB;
    }
    let mut s = state();
    alive!(s);
    // Not at once: the display changes with the next frame, as on a Quest.
    s.hz_next = Some(if hz == 0.0 { RATES[0] } else { hz });
    R::SUCCESS
}

unsafe extern "system" fn set_performance_level(_: sys::Session, _: sys::PerfSettingsDomainEXT, _: sys::PerfSettingsLevelEXT) -> R {
    state().count("perf levels");
    R::SUCCESS
}

#[cfg(target_os = "android")]
unsafe extern "system" fn set_thread(_: sys::Session, role: sys::AndroidThreadTypeKHR, tid: u32) -> R {
    // A thread of this process.
    if !std::path::Path::new(&format!("/proc/self/task/{tid}")).exists() {
        state().wrong(format!("thread {tid} is not ours"));
        return R::ERROR_ANDROID_THREAD_SETTINGS_ID_INVALID_KHR;
    }
    log(&format!("thread {tid}: {role:?}"));
    state().count("thread roles");
    R::SUCCESS
}

unsafe extern "system" fn metric_paths(_: sys::Instance, cap: u32, count: *mut u32, out: *mut sys::Path) -> R {
    let mut s = state();
    let paths = COUNTERS.map(|c| sys::Path::from_raw(s.make_path(c)));
    drop(s);
    list(&paths, cap, count, out)
}

unsafe extern "system" fn set_metrics(_: sys::Session, info: *const sys::PerformanceMetricsStateMETA) -> R {
    typed!(info, sys::PerformanceMetricsStateMETA);
    R::SUCCESS
}

unsafe extern "system" fn get_metrics(_: sys::Session, out: *mut sys::PerformanceMetricsStateMETA) -> R {
    typed!(out, sys::PerformanceMetricsStateMETA);
    (*out).enabled = sys::TRUE;
    R::SUCCESS
}

unsafe extern "system" fn query_metric(_: sys::Session, path: sys::Path, out: *mut sys::PerformanceMetricsCounterMETA) -> R {
    typed!(out, sys::PerformanceMetricsCounterMETA);
    use sys::{PerformanceMetricsCounterFlagsMETA as F, PerformanceMetricsCounterUnitMETA as U};
    let s = state();
    match s.path(path.into_raw()) {
        Some(p) if p == COUNTERS[0] => {
            (*out).counter_flags = F::ANY_VALUE_VALID | F::FLOAT_VALUE_VALID;
            (*out).counter_unit = U::MILLISECONDS;
            (*out).float_value = 1.0;
        }
        Some(p) if p == COUNTERS[1] => {
            (*out).counter_flags = F::ANY_VALUE_VALID | F::UINT_VALUE_VALID;
            (*out).counter_unit = U::GENERIC;
            (*out).uint_value = s.counts.get("missed").copied().unwrap_or(0) as u32;
        }
        _ => return R::ERROR_PATH_UNSUPPORTED,
    }
    R::SUCCESS
}

/// For core functions the game has no use for: any arguments, always no.
unsafe extern "system" fn unsupported() -> R {
    log("a function the stub does not have was called");
    R::ERROR_FUNCTION_UNSUPPORTED
}

/// Core 1.0 functions left to [`unsupported`].
const LEFT_OUT: [&str; 6] = [
    "xrStructureTypeToString",
    "xrGetViewConfigurationProperties",
    "xrGetReferenceSpaceBoundsRect",
    "xrEnumerateBoundSourcesForAction",
    "xrGetInputSourceLocalizedName",
    "xrEnumerateApiLayerProperties",
];

unsafe extern "system" fn get_proc_addr(instance: sys::Instance, name: *const c_char, out: *mut Option<pfn::VoidFunction>) -> R {
    let name = CStr::from_ptr(name).to_str().unwrap_or("");
    // The cast to the function's own type checks each signature.
    macro_rules! find {
        ($($text:literal $ty:ident $f:path $(, $ext:literal)?;)*) => {
            match name {
                $($text => {
                    let have = true $(&& (instance.into_raw() == 0 || state().exts.contains($ext)))?;
                    let f: pfn::$ty = $f;
                    have.then(|| std::mem::transmute::<pfn::$ty, pfn::VoidFunction>(f))
                })*
                _ if LEFT_OUT.contains(&name) => {
                    let f: unsafe extern "system" fn() -> R = unsupported;
                    Some(std::mem::transmute::<unsafe extern "system" fn() -> R, pfn::VoidFunction>(f))
                }
                _ => None,
            }
        };
    }
    #[cfg(target_os = "android")]
    if name == "xrSetAndroidApplicationThreadKHR" {
        let f: pfn::SetAndroidApplicationThreadKHR = set_thread;
        *out = Some(std::mem::transmute::<pfn::SetAndroidApplicationThreadKHR, pfn::VoidFunction>(f));
        return R::SUCCESS;
    }
    *out = find! {
        "xrGetInstanceProcAddr" GetInstanceProcAddr get_proc_addr;
        "xrEnumerateApiLayerProperties" EnumerateApiLayerProperties enumerate_layers;
        "xrEnumerateInstanceExtensionProperties" EnumerateInstanceExtensionProperties enumerate_extensions;
        "xrCreateInstance" CreateInstance create_instance;
        "xrDestroyInstance" DestroyInstance destroy_instance;
        "xrGetInstanceProperties" GetInstanceProperties instance_properties;
        "xrPollEvent" PollEvent poll_event;
        "xrResultToString" ResultToString result_to_string;
        "xrGetSystem" GetSystem get_system;
        "xrGetSystemProperties" GetSystemProperties system_properties;
        "xrEnumerateEnvironmentBlendModes" EnumerateEnvironmentBlendModes blend_modes;
        "xrEnumerateViewConfigurations" EnumerateViewConfigurations view_configurations;
        "xrEnumerateViewConfigurationViews" EnumerateViewConfigurationViews view_configuration_views;
        "xrStringToPath" StringToPath string_to_path;
        "xrPathToString" PathToString path_to_string;
        "xrCreateSession" CreateSession create_session;
        "xrDestroySession" DestroySession destroy_session;
        "xrBeginSession" BeginSession begin_session;
        "xrEndSession" EndSession end_session;
        "xrRequestExitSession" RequestExitSession request_exit;
        "xrWaitFrame" WaitFrame wait_frame;
        "xrBeginFrame" BeginFrame begin_frame;
        "xrEndFrame" EndFrame end_frame;
        "xrLocateViews" LocateViews locate_views;
        "xrEnumerateReferenceSpaces" EnumerateReferenceSpaces enumerate_spaces;
        "xrCreateReferenceSpace" CreateReferenceSpace create_reference_space;
        "xrCreateActionSpace" CreateActionSpace create_action_space;
        "xrLocateSpace" LocateSpace locate_space;
        "xrDestroySpace" DestroySpace destroy_space;
        "xrCreateActionSet" CreateActionSet create_action_set;
        "xrDestroyActionSet" DestroyActionSet destroy_action_set;
        "xrCreateAction" CreateAction create_action;
        "xrDestroyAction" DestroyAction destroy_action;
        "xrSuggestInteractionProfileBindings" SuggestInteractionProfileBindings suggest_bindings;
        "xrAttachSessionActionSets" AttachSessionActionSets attach;
        "xrGetCurrentInteractionProfile" GetCurrentInteractionProfile current_profile;
        "xrSyncActions" SyncActions sync_actions;
        "xrGetActionStateBoolean" GetActionStateBoolean state_boolean;
        "xrGetActionStateFloat" GetActionStateFloat state_float;
        "xrGetActionStateVector2f" GetActionStateVector2f state_vector;
        "xrGetActionStatePose" GetActionStatePose state_pose;
        "xrApplyHapticFeedback" ApplyHapticFeedback apply_haptic;
        "xrStopHapticFeedback" StopHapticFeedback stop_haptic;
        "xrEnumerateSwapchainFormats" EnumerateSwapchainFormats gpu::formats;
        "xrCreateSwapchain" CreateSwapchain gpu::create;
        "xrDestroySwapchain" DestroySwapchain gpu::destroy;
        "xrEnumerateSwapchainImages" EnumerateSwapchainImages gpu::images;
        "xrAcquireSwapchainImage" AcquireSwapchainImage gpu::acquire;
        "xrWaitSwapchainImage" WaitSwapchainImage gpu::wait;
        "xrReleaseSwapchainImage" ReleaseSwapchainImage gpu::release;
        "xrCreateVulkanInstanceKHR" CreateVulkanInstanceKHR gpu::create_instance, "XR_KHR_vulkan_enable2";
        "xrCreateVulkanDeviceKHR" CreateVulkanDeviceKHR gpu::create_device, "XR_KHR_vulkan_enable2";
        "xrGetVulkanGraphicsDevice2KHR" GetVulkanGraphicsDevice2KHR gpu::graphics_device, "XR_KHR_vulkan_enable2";
        "xrGetVulkanGraphicsRequirements2KHR" GetVulkanGraphicsRequirements2KHR gpu::requirements, "XR_KHR_vulkan_enable2";
        "xrConvertTimeToTimespecTimeKHR" ConvertTimeToTimespecTimeKHR time_to_timespec, "XR_KHR_convert_timespec_time";
        "xrConvertTimespecTimeToTimeKHR" ConvertTimespecTimeToTimeKHR timespec_to_time, "XR_KHR_convert_timespec_time";
        "xrEnumerateDisplayRefreshRatesFB" EnumerateDisplayRefreshRatesFB refresh_rates, "XR_FB_display_refresh_rate";
        "xrGetDisplayRefreshRateFB" GetDisplayRefreshRateFB refresh_rate, "XR_FB_display_refresh_rate";
        "xrRequestDisplayRefreshRateFB" RequestDisplayRefreshRateFB request_refresh, "XR_FB_display_refresh_rate";
        "xrGetDeviceSampleRateFB" GetDeviceSampleRateFB pcm_rate, "XR_FB_haptic_pcm";
        "xrPerfSettingsSetPerformanceLevelEXT" PerfSettingsSetPerformanceLevelEXT set_performance_level, "XR_EXT_performance_settings";
        "xrEnumeratePerformanceMetricsCounterPathsMETA" EnumeratePerformanceMetricsCounterPathsMETA metric_paths, "XR_META_performance_metrics";
        "xrSetPerformanceMetricsStateMETA" SetPerformanceMetricsStateMETA set_metrics, "XR_META_performance_metrics";
        "xrGetPerformanceMetricsStateMETA" GetPerformanceMetricsStateMETA get_metrics, "XR_META_performance_metrics";
        "xrQueryPerformanceMetricsCounterMETA" QueryPerformanceMetricsCounterMETA query_metric, "XR_META_performance_metrics";
    };
    if (*out).is_some() { R::SUCCESS } else { R::ERROR_FUNCTION_UNSUPPORTED }
}

/// Where the loader comes in.
#[no_mangle]
pub unsafe extern "system" fn xrNegotiateLoaderRuntimeInterface(loader: *const sys::NegotiateLoaderInfo, request: *mut sys::NegotiateRuntimeRequest) -> R {
    if loader.is_null() || request.is_null() || (*loader).min_interface_version > 1 || (*loader).max_interface_version < 1 {
        return R::ERROR_INITIALIZATION_FAILED;
    }
    stay();
    (*request).runtime_interface_version = 1;
    (*request).runtime_api_version = sys::Version::new(1, 0, 34);
    (*request).get_instance_proc_addr = Some(get_proc_addr);
    R::SUCCESS
}

/// The loader unloads a runtime when its instance goes; the socket's thread
/// must not lose its code.
fn stay() {
    // SAFETY: an address in this library, and a library already loaded.
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if libc::dladdr(stay as *const () as *const _, &mut info) != 0 && !info.dli_fname.is_null() {
            libc::dlopen(info.dli_fname, libc::RTLD_NOW | libc::RTLD_NODELETE);
        }
    }
}

#[cfg(test)]
mod tests;

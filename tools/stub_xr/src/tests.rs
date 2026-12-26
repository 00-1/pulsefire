//! The game's own OpenXR crate against the stub, up to where Vulkan starts.

use super::*;
use openxr as xr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The runtime is one global state: tests that drive it take turns.
static SERIAL: Mutex<()> = Mutex::new(());

fn assert_misuse_count(expected: usize) {
    // Failure formatting must not lock the runtime a second time.
    let s = state();
    assert_eq!(s.misuse.len(), expected, "{:?}", s.misuse);
}

#[test]
fn the_openxr_crate_takes_it_for_a_runtime() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let mut get = None;
        assert_eq!(get_proc_addr(sys::Instance::NULL, c"xrGetInstanceProcAddr".as_ptr(), &mut get), R::SUCCESS);
        let entry = xr::Entry::from_get_instance_proc_addr(std::mem::transmute::<pfn::VoidFunction, pfn::GetInstanceProcAddr>(get.unwrap()), &()).unwrap();
        let avail = entry.enumerate_extensions().unwrap();
        assert!(avail.khr_vulkan_enable2 && avail.fb_haptic_pcm && avail.ext_user_presence && avail.meta_touch_controller_plus);
        assert!(!avail.fb_foveation);
        // All it offers, as the game does: every function of theirs is looked up.
        let exts = avail;
        let app = xr::ApplicationInfo { application_name: "t", application_version: 1, engine_name: "t", engine_version: 1, api_version: xr::Version::new(1, 0, 0) };
        let instance = entry.create_instance(&app, &exts, &[], &()).unwrap();
        assert_eq!(instance.properties().unwrap().runtime_name, "Pulsefire stub");
        let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY).unwrap();
        assert_eq!(instance.enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO).unwrap().len(), 2);

        let p = instance.string_to_path("/user/hand/left").unwrap();
        assert_eq!(instance.path_to_string(p).unwrap(), "/user/hand/left");
        let set = instance.create_action_set("s", "S", 0).unwrap();
        let fire = set.create_action::<bool>("f", "F", &[p]).unwrap();
        let touch = instance.string_to_path("/interaction_profiles/oculus/touch_controller").unwrap();
        let bind = |path: &str| instance.suggest_interaction_profile_bindings(touch, &[xr::Binding::new(&fire, instance.string_to_path(path).unwrap())]);
        assert!(bind("/user/hand/left/input/a/click").is_err(), "the left controller has no A");
        assert_eq!(state().misuse.len(), 1);
        bind("/user/hand/left/input/trigger/value").unwrap();
        assert!(instance.poll_event(&mut xr::EventDataBuffer::new()).unwrap().is_none());

        // Inputs reach the action bound to them, with the time they changed.
        {
            let mut s = state();
            (s.running, s.state, s.attached) = (true, SessionState::FOCUSED, true);
        }
        let sync = sys::ActionsSyncInfo { ty: sys::ActionsSyncInfo::TYPE, next: ptr::null(), count_active_action_sets: 0, active_action_sets: ptr::null() };
        let pull = || {
            sync_actions(sys::Session::NULL, &sync);
            let get = sys::ActionStateGetInfo { ty: sys::ActionStateGetInfo::TYPE, next: ptr::null(), action: fire.as_raw(), subaction_path: p };
            let mut out: sys::ActionStateBoolean = std::mem::zeroed();
            out.ty = sys::ActionStateBoolean::TYPE;
            assert_eq!(state_boolean(sys::Session::NULL, &get, &mut out), R::SUCCESS);
            assert!(bool::from(out.is_active));
            (bool::from(out.current_state), bool::from(out.changed_since_last_sync), out.last_change_time.as_nanos())
        };
        assert!(!pull().0);
        let t = now();
        let trigger = "/user/hand/left/input/trigger/value";
        assert_eq!(control::command(&["set", trigger, "1"]).unwrap(), "ok");
        assert!(control::pulse_pending(&state(), trigger, 0));
        let (down, changed, at) = pull();
        assert!(down && changed && (t..now()).contains(&at));
        assert!(!control::pulse_pending(&state(), trigger, 0));
        assert_eq!(pull(), (true, false, at));
        assert!(control::command(&["stats"]).unwrap().contains("\"pulls\": 1"));
        // A second pulse before the next sync must not reuse the first
        // down sample. Without a sampled release it is still just one edge.
        control::command(&["set", trigger, "0"]).unwrap();
        control::command(&["set", trigger, "1"]).unwrap();
        assert!(control::pulse_pending(&state(), trigger, 0));
        assert!(pull().0);
        assert!(!control::pulse_pending(&state(), trigger, 0));
        assert!(control::command(&["stats"]).unwrap().contains("\"pulls\": 1"));
        control::command(&["set", trigger, "0"]).unwrap();
        assert!(!pull().0);
        control::command(&["set", trigger, "1"]).unwrap();
        assert!(pull().0);
        assert!(control::command(&["stats"]).unwrap().contains("\"pulls\": 2"));
        assert!(control::command(&["jump"]).is_none());

        // A lost session fails its own calls; a lost instance its events too.
        let event = || instance.poll_event(&mut xr::EventDataBuffer::new()).map(|_| ());
        for (what, lost, events) in [("session", R::ERROR_SESSION_LOST, Ok(())), ("instance", R::ERROR_INSTANCE_LOST, Err(R::ERROR_INSTANCE_LOST))] {
            assert_eq!(control::command(&["lose", what]).unwrap(), "ok");
            assert_eq!(sync_actions(sys::Session::NULL, &sync), lost);
            assert_eq!(begin_frame(sys::Session::NULL, ptr::null()), lost);
            assert_eq!(event(), events);
        }
        assert_eq!(state().misuse.len(), 1, "a lost runtime is not the game's fault");
        drop((fire, set, instance));
        assert_eq!(state().lost, None, "the next instance starts alive");
    }
}

#[test]
fn a_faulty_runtime_fails_or_delays_one_frame_wait() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        {
            let mut s = state();
            (s.running, s.state, s.lost, s.frame) = (true, SessionState::FOCUSED, None, FrameStep::Idle);
        }
        let wait = || {
            let mut out: sys::FrameState = std::mem::zeroed();
            out.ty = sys::FrameState::TYPE;
            let t0 = Instant::now();
            let r = wait_frame(sys::Session::NULL, ptr::null(), &mut out);
            if r == R::SUCCESS {
                assert_eq!(begin_frame(sys::Session::NULL, ptr::null()), R::SUCCESS);
                state().frame = FrameStep::Idle;
            }
            (r, t0.elapsed())
        };
        assert_eq!(wait().0, R::SUCCESS);

        // A failure is once, and leaves the next wait to work.
        assert_eq!(control::command(&["fault", "wait", "fail"]).unwrap(), "ok");
        assert_eq!(wait().0, R::ERROR_RUNTIME_FAILURE);
        assert_eq!(state().frame, FrameStep::Idle, "a failed wait starts no frame");
        assert_eq!(wait().0, R::SUCCESS);

        // A hitch returns late, counts the frames it skipped, and is once.
        let missed = || state().counts.get("missed").copied().unwrap_or(0);
        let before = missed();
        assert_eq!(control::command(&["fault", "wait", "300"]).unwrap(), "ok");
        let (r, took) = wait();
        assert!(r == R::SUCCESS && took >= Duration::from_millis(300), "{r:?} after {took:?}");
        assert!(missed() >= before + 15, "300 ms skips about 21 frames at 72 Hz");
        assert!(wait().1 < Duration::from_millis(100));

        // A runtime lost during a hitch says so when the wait returns.
        control::command(&["fault", "wait", "200"]).unwrap();
        let t = std::thread::spawn(move || wait().0);
        std::thread::sleep(Duration::from_millis(50));
        control::command(&["lose", "session"]).unwrap();
        assert_eq!(t.join().unwrap(), R::ERROR_SESSION_LOST);

        assert!(control::command(&["fault", "wait", "20000"]).is_none(), "longer than any hitch");
        assert!(control::command(&["fault", "wait", "soon"]).is_none());
        assert!(state().misuse.iter().all(|m| !m.contains("wait")), "a faulty runtime is not the game's fault");
        let mut s = state();
        (s.running, s.state, s.lost, s.frame, s.wait_fault) = (false, SessionState::UNKNOWN, None, FrameStep::Idle, None);
    }
}

#[test]
fn a_space_is_found_from_another() {
    let turned = math::pose([1.0, 0.0, 0.0], 90.0, 0.0);
    // One metre ahead of someone facing left is one metre to the left.
    let p = math::compose(turned, math::pose([0.0, 0.0, -1.0], 0.0, 0.0)).position;
    assert!(p.x.abs() < 1e-5 && p.z.abs() < 1e-5);
    let back = math::compose(math::inverse(turned), turned);
    assert!((back.orientation.w - 1.0).abs() < 1e-5 && back.position.x.abs() < 1e-5);
}

/// A running session with one swapchain and space, and a way to end a frame
/// with or without a layer drawn into it. Left as found afterwards.
unsafe fn with_frames(test: impl FnOnce(&dyn Fn(bool) -> R)) {
    let (space, chain) = (9_001, 9_002);
    {
        let mut s = state();
        (s.running, s.state, s.lost, s.frame, s.display) = (true, SessionState::FOCUSED, None, FrameStep::Idle, 0);
        s.spaces.insert(space, (Place::Stage, sys::Posef::IDENTITY));
        let out = Default::default();
        s.swapchains.insert(chain, state::Swapchain { images: vec![], memory: vec![], size: EYE, next: 0, out, last: Some(0) });
    }
    let rect = sys::Rect2Di { offset: sys::Offset2Di { x: 0, y: 0 }, extent: sys::Extent2Di { width: 400, height: 420 } };
    let view = |eye| sys::CompositionLayerProjectionView {
        ty: sys::CompositionLayerProjectionView::TYPE,
        next: ptr::null(),
        pose: sys::Posef::IDENTITY,
        fov: sys::Fovf { angle_left: -0.8, angle_right: 0.8, angle_up: 0.8, angle_down: -0.8 },
        sub_image: sys::SwapchainSubImage { swapchain: sys::Swapchain::from_raw(chain), image_rect: rect, image_array_index: eye },
    };
    let views = [view(0), view(1)];
    let layer = sys::CompositionLayerProjection {
        ty: sys::CompositionLayerProjection::TYPE,
        next: ptr::null(),
        layer_flags: sys::CompositionLayerFlags::EMPTY,
        space: sys::Space::from_raw(space),
        view_count: 2,
        views: views.as_ptr(),
    };
    let layers = [ptr::from_ref(&layer).cast::<sys::CompositionLayerBaseHeader>()];
    let end = |drawn: bool| {
        state().frame = FrameStep::Begun;
        let info = sys::FrameEndInfo {
            ty: sys::FrameEndInfo::TYPE,
            next: ptr::null(),
            display_time: sys::Time::from_nanos(0),
            environment_blend_mode: sys::EnvironmentBlendMode::OPAQUE,
            layer_count: u32::from(drawn),
            layers: layers.as_ptr(),
        };
        end_frame(sys::Session::NULL, &info)
    };
    test(&end);
    let mut s = state();
    s.spaces.remove(&space);
    s.swapchains.remove(&chain);
    (s.running, s.state, s.lost, s.frame, s.end_hold) = (false, SessionState::UNKNOWN, None, FrameStep::Idle, None);
}

#[test]
fn a_session_lost_late_goes_as_a_drawn_frame_ends() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let misuse = state().misuse.len();
        with_frames(|end| {
            assert_eq!(end(true), R::SUCCESS);
            assert_eq!(control::command(&["lose", "late"]).unwrap(), "ok");
            assert_eq!(state().lost, None, "nothing is lost until a frame ends");
            // A frame with nothing drawn, as while hidden, submitted no work.
            assert_eq!(end(false), R::SUCCESS);
            assert_eq!(end(true), R::ERROR_SESSION_LOST);
            // Gone for good, and once: the calls after it fail as for any loss.
            assert_eq!(begin_frame(sys::Session::NULL, ptr::null()), R::ERROR_SESSION_LOST);
            assert!(!state().lose_at_end);
        });
        assert_misuse_count(misuse);
    }
}

#[test]
fn a_drawn_frame_held_by_the_runtime_leaves_room_for_a_close() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let misuse = state().misuse.len();
        with_frames(|end| {
            assert_eq!(control::command(&["fault", "end", "300"]).unwrap(), "ok");
            // An empty frame, as while hidden, is not the one held.
            let t0 = Instant::now();
            assert_eq!(end(false), R::SUCCESS);
            assert!(t0.elapsed() < Duration::from_millis(100));
            assert!(!control::command(&["stats"]).unwrap().contains("\"holding\": true"));

            // While a drawn frame is held, the script and other threads go
            // on; a teardown from one of them is the game's mistake.
            let other = std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(100));
                let seen = control::command(&["stats"]).unwrap().contains("\"holding\": true");
                gpu::destroy(sys::Swapchain::from_raw(77));
                seen
            });
            let t0 = Instant::now();
            assert_eq!(end(true), R::SUCCESS);
            assert!(t0.elapsed() >= Duration::from_millis(300));
            assert!(other.join().unwrap(), "stats show the frame held");
            assert!(!state().holding);
            let wrong: Vec<_> = state().misuse[misuse..].to_vec();
            assert_eq!(wrong.len(), 1, "{wrong:?}");
            assert!(wrong[0].contains("xrDestroySwapchain while a frame is still ending"), "{wrong:?}");

            // Once: the next drawn frame ends at once, and nothing is flagged.
            let t0 = Instant::now();
            assert_eq!(end(true), R::SUCCESS);
            assert!(t0.elapsed() < Duration::from_millis(100));
            gpu::destroy(sys::Swapchain::from_raw(77));
            assert_eq!(state().misuse.len(), misuse + 1);
            assert!(control::command(&["fault", "end", "20000"]).is_none(), "longer than any hitch");
        });
        state().misuse.truncate(misuse);
    }
}

#[test]
fn a_head_lost_outright_gives_views_no_valid_pose() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        let misuse = state().misuse.len();
        let (stage, view) = (9_011, 9_012);
        {
            let mut s = state();
            s.spaces.insert(stage, (Place::Stage, sys::Posef::IDENTITY));
            s.spaces.insert(view, (Place::View, sys::Posef::IDENTITY));
        }
        let locate = || {
            let info = sys::ViewLocateInfo {
                ty: sys::ViewLocateInfo::TYPE,
                next: ptr::null(),
                view_configuration_type: sys::ViewConfigurationType::PRIMARY_STEREO,
                display_time: sys::Time::from_nanos(1),
                space: sys::Space::from_raw(stage),
            };
            let mut out: sys::ViewState = std::mem::zeroed();
            out.ty = sys::ViewState::TYPE;
            let mut views: [sys::View; 2] = std::mem::zeroed();
            views.iter_mut().for_each(|v| v.ty = sys::View::TYPE);
            let mut count = 0;
            assert_eq!(locate_views(sys::Session::NULL, &info, &mut out, 2, &mut count, views.as_mut_ptr()), R::SUCCESS);
            (out.view_state_flags, views[0].pose.orientation.w)
        };
        let head = || {
            let mut out: sys::SpaceLocation = std::mem::zeroed();
            out.ty = sys::SpaceLocation::TYPE;
            assert_eq!(locate_space(sys::Space::from_raw(view), sys::Space::from_raw(stage), sys::Time::from_nanos(1), &mut out), R::SUCCESS);
            out.location_flags
        };
        use sys::ViewStateFlags as V;
        let valid = V::ORIENTATION_VALID | V::POSITION_VALID;
        let tracked = V::ORIENTATION_TRACKED | V::POSITION_TRACKED;
        assert_eq!(locate().0, valid | tracked);

        // Cameras covered: the last pose stays, valid but untracked.
        control::command(&["head", "off"]).unwrap();
        assert_eq!(locate().0, valid);
        assert!(head().contains(sys::SpaceLocationFlags::ORIENTATION_VALID));

        // Lost outright: no valid bits, no pose to draw from.
        assert_eq!(control::command(&["head", "lost"]).unwrap(), "ok");
        let (flags, w) = locate();
        assert_eq!(flags, V::EMPTY);
        assert_eq!(w, 0.0, "an undefined pose is no rotation");
        assert_eq!(head(), sys::SpaceLocationFlags::EMPTY);

        with_frames(|end| {
            // Lost between two looks of one frame: the first one's views are
            // still good to draw from.
            assert_eq!(end(true), R::SUCCESS);
            assert_misuse_count(misuse);
            // Ending a frame with nothing in it is what the game should do.
            locate();
            assert_eq!(end(false), R::SUCCESS);
            assert_eq!(state().misuse.len(), misuse);
            locate();
            // Drawing one from views without a pose is the game's mistake.
            assert_eq!(end(true), R::SUCCESS);
            assert_eq!(state().misuse[misuse..], ["layer drawn from views without a valid pose".to_string()]);
            state().misuse.truncate(misuse);

            // Found again: valid and tracked, and drawing is fine.
            control::command(&["head", "on"]).unwrap();
            assert_eq!(locate().0, valid | tracked);
            assert!(head().contains(sys::SpaceLocationFlags::POSITION_TRACKED));
            assert_eq!(end(true), R::SUCCESS);
            assert_misuse_count(misuse);
        });
        let mut s = state();
        s.spaces.remove(&stage);
        s.spaces.remove(&view);
        s.blind = false;
        s.sighted = false;
    }
}

#[test]
fn a_refresh_rate_changes_with_the_next_frame_and_a_stop_can_go_unseen() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        {
            let mut s = state();
            (s.session, s.running, s.state, s.lost, s.frame) = (Some(1), true, SessionState::FOCUSED, None, FrameStep::Idle);
            (s.hz, s.hz_next) = (72.0, None);
            s.events.clear();
        }
        let next = || state().events.pop_front().map(|e| e.ty);
        assert_eq!(request_refresh(sys::Session::NULL, 90.0), R::SUCCESS);
        let mut hz = 0.0;
        refresh_rate(sys::Session::NULL, &mut hz);
        assert_eq!((hz, next()), (72.0, None), "the old rate until a frame is waited for");
        let mut out: sys::FrameState = std::mem::zeroed();
        out.ty = sys::FrameState::TYPE;
        assert_eq!(wait_frame(sys::Session::NULL, ptr::null(), &mut out), R::SUCCESS);
        refresh_rate(sys::Session::NULL, &mut hz);
        assert_eq!((hz, next(), next()), (90.0, Some(sys::EventDataDisplayRefreshRateChangedFB::TYPE), None));

        assert_eq!(control::command(&["stop", "unseen"]).unwrap(), "ok");
        assert_eq!((next(), next()), (Some(sys::EventDataEventsLost::TYPE), None));
        assert_eq!(end_session(sys::Session::NULL), R::SUCCESS, "it was STOPPING all the same");

        // Hidden, not stopped: a try is refused, and no fault of a game that
        // was told of the loss. Of any other it is.
        {
            let mut s = state();
            (s.running, s.state, s.events_lost) = (true, SessionState::FOCUSED, false);
            s.events.clear();
        }
        assert_eq!(control::command(&["hide", "unseen"]).unwrap(), "ok");
        assert_eq!((next(), next()), (Some(sys::EventDataEventsLost::TYPE), None));
        let misuse = state().misuse.len();
        assert_eq!(end_session(sys::Session::NULL), R::ERROR_SESSION_NOT_STOPPING);
        assert_eq!(state().misuse.len(), misuse);
        assert!(state().running);
        state().events_lost = false;
        assert_eq!(end_session(sys::Session::NULL), R::ERROR_SESSION_NOT_STOPPING);
        assert_eq!(state().misuse.len(), misuse + 1);
        assert_eq!(control::command(&["show"]).unwrap(), "ok");
        assert!(!state().hidden);

        // STOPPING can arrive after the game's last poll but before a
        // successful probe. Ending queues IDLE behind the unread event.
        {
            let mut s = state();
            assert_eq!(s.state, SessionState::SYNCHRONIZED);
            s.stop();
            assert_eq!(s.state, SessionState::STOPPING);
            assert_eq!(s.events.len(), 1);
        }
        assert_eq!(end_session(sys::Session::NULL), R::SUCCESS);
        assert_eq!(state().state, SessionState::IDLE);
        let changed = Some(sys::EventDataSessionStateChanged::TYPE);
        assert_eq!((next(), next(), next()), (changed, changed, None));
        assert!(!state().running);

        let mut s = state();
        s.misuse.truncate(misuse);
        (s.session, s.running, s.hz, s.frame) = (None, false, 72.0, FrameStep::Idle);
        s.events.clear();
    }
}

//! The game's own OpenXR crate against the stub, up to where Vulkan starts.

use super::*;
use openxr as xr;

#[test]
fn the_openxr_crate_takes_it_for_a_runtime() {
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
fn a_space_is_found_from_another() {
    let turned = math::pose([1.0, 0.0, 0.0], 90.0, 0.0);
    // One metre ahead of someone facing left is one metre to the left.
    let p = math::compose(turned, math::pose([0.0, 0.0, -1.0], 0.0, 0.0)).position;
    assert!(p.x.abs() < 1e-5 && p.z.abs() < 1e-5);
    let back = math::compose(math::inverse(turned), turned);
    assert!((back.orientation.w - 1.0).abs() < 1e-5 && back.position.x.abs() < 1e-5);
}

//! Which output the AAudio stream plays through (GAME_DESIGN §7: offsets are
//! kept per audio route, since Bluetooth adds 150-250 ms that wired and
//! built-in outputs do not).
//!
//! AAudio only reports a device id; the type comes from Java
//! `AudioManager.getDevices(GET_DEVICES_OUTPUTS)` matched by
//! `AudioDeviceInfo.getId()`. Called after each stream open, which happens
//! at start-up and on the reopen worker (a route change disconnects the
//! stream), never in the frame loop.

use pulsefire_core::calibration::AudioRoute;

/// `android.media.AudioDeviceInfo.TYPE_*` -> route.
pub fn route_for_type(t: i32) -> AudioRoute {
    match t {
        // BUILTIN_EARPIECE, BUILTIN_SPEAKER, BUILTIN_SPEAKER_SAFE
        1 | 2 | 24 => AudioRoute::BuiltIn,
        // WIRED_HEADSET, WIRED_HEADPHONES, LINE_ANALOG, AUX_LINE
        3 | 4 | 5 | 19 => AudioRoute::Wired,
        // BLUETOOTH_SCO, BLUETOOTH_A2DP, HEARING_AID, BLE_HEADSET, BLE_SPEAKER, BLE_BROADCAST
        7 | 8 | 23 | 26 | 27 | 30 => AudioRoute::Bluetooth,
        // USB_DEVICE, USB_ACCESSORY, USB_HEADSET
        11 | 12 | 22 => AudioRoute::Usb,
        _ => AudioRoute::Other,
    }
}

/// Whether the mixer's bass stage for small speakers runs, from
/// `debug.pulsefire.speaker`: `on` = on the built-in speakers only, `all` =
/// on every output, anything else = never.
pub fn speaker_stage(property: &[u8], route: Option<AudioRoute>) -> bool {
    match property {
        b"on" => route == Some(AudioRoute::BuiltIn),
        b"all" => true,
        _ => false,
    }
}

/// Whether effects are placed around the head (`pulsefire_audio::space`) or
/// panned, from `debug.pulsefire.space`: `head` or `pan` on every output.
/// Otherwise by output: in headphones each ear hears its own channel only, so
/// the mixer has to play the part of the head. Between the headset's speakers
/// and the ears the real one already does.
pub fn placed(property: &[u8], route: Option<AudioRoute>) -> bool {
    match property {
        b"head" => true,
        b"pan" => false,
        _ => matches!(route, Some(AudioRoute::Wired | AudioRoute::Bluetooth | AudioRoute::Usb)),
    }
}

/// The desktop stand-in device has no route.
#[cfg(all(not(target_os = "android"), feature = "xr-desktop"))]
#[derive(Clone)]
pub(crate) struct Routes;

#[cfg(all(not(target_os = "android"), feature = "xr-desktop"))]
impl Routes {
    pub fn capture() -> Self {
        Routes
    }

    pub fn route_of_device(&self, _: i32) -> Option<AudioRoute> {
        None
    }
}

// Only the startup thread may borrow the Activity. Reopen workers can
// outlive android_main, so give them a global reference to the application
// context and the process VM. Query the current devices on every open.
#[cfg(target_os = "android")]
#[derive(Clone)]
pub(crate) struct Routes(Option<std::sync::Arc<Application>>);

#[cfg(target_os = "android")]
struct Application {
    vm: jni::JavaVM,
    context: jni::objects::GlobalRef,
}

#[cfg(target_os = "android")]
impl Routes {
    pub fn capture() -> Self {
        let service = Application::capture().map_err(|e| log::warn!("audio route lookup failed: {e}")).ok();
        Routes(service.map(std::sync::Arc::new))
    }

    pub fn route_of_device(&self, device_id: i32) -> Option<AudioRoute> {
        let service = self.0.as_ref()?;
        if device_id <= 0 {
            return None;
        }
        match service.device_type(device_id) {
            Ok(Some(t)) => {
                let r = route_for_type(t);
                log::info!("audio route: device {device_id} type {t} -> {}", r.key());
                Some(r)
            }
            Ok(None) => {
                log::warn!("audio route: device {device_id} not among the outputs");
                None
            }
            Err(e) => {
                log::warn!("audio route lookup failed: {e}");
                None
            }
        }
    }
}

#[cfg(target_os = "android")]
impl Application {
    fn capture() -> jni::errors::Result<Self> {
        let ctx = ndk_context::android_context();
        // SAFETY: android-activity owns this reference until android_main
        // returns. The process VM remains valid across Activity recreation.
        let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }?;
        let activity = unsafe { jni::objects::JObject::from_raw(ctx.context().cast()) };
        let context = {
            let mut env = vm.attach_current_thread()?;
            let result = env.with_local_frame(4, |env| {
                let app = env.call_method(&activity, "getApplicationContext", "()Landroid/content/Context;", &[])?.l()?;
                env.new_global_ref(app)
            });
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            result?
        };
        Ok(Self { vm, context })
    }

    fn device_type(&self, device_id: i32) -> Result<Option<i32>, String> {
        use jni::objects::{JObjectArray, JValue};
        let mut env = self.vm.attach_current_thread().map_err(|e| format!("attach: {e}"))?;
        let mut find = || -> jni::errors::Result<Option<i32>> {
            let name = env.new_string("audio")?;
            let am = env
                .call_method(self.context.as_obj(), "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[(&name).into()])?
                .l()?;
            // AudioManager.GET_DEVICES_OUTPUTS = 2
            let devs: JObjectArray = env.call_method(&am, "getDevices", "(I)[Landroid/media/AudioDeviceInfo;", &[JValue::Int(2)])?.l()?.into();
            for i in 0..env.get_array_length(&devs)? {
                let d = env.get_object_array_element(&devs, i)?;
                let id = env.call_method(&d, "getId", "()I", &[])?.i()?;
                if id == device_id {
                    return Ok(Some(env.call_method(&d, "getType", "()I", &[])?.i()?));
                }
                env.delete_local_ref(d)?;
            }
            Ok(None)
        };
        let r = find();
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        r.map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speaker_stage_is_opt_in_and_for_built_in_speakers() {
        for route in [None, Some(AudioRoute::BuiltIn), Some(AudioRoute::Bluetooth)] {
            assert!(!speaker_stage(b"", route) && !speaker_stage(b"off", route) && speaker_stage(b"all", route));
            assert_eq!(speaker_stage(b"on", route), route == Some(AudioRoute::BuiltIn));
        }
    }

    #[test]
    fn effects_are_placed_in_headphones_unless_told_otherwise() {
        for (route, by_default) in [
            (None, false),
            (Some(AudioRoute::BuiltIn), false),
            (Some(AudioRoute::Other), false),
            (Some(AudioRoute::Wired), true),
            (Some(AudioRoute::Usb), true),
            (Some(AudioRoute::Bluetooth), true),
        ] {
            assert_eq!(placed(b"", route), by_default);
            assert!(placed(b"head", route) && !placed(b"pan", route));
        }
    }

    #[test]
    fn device_types_map_to_routes() {
        assert_eq!(route_for_type(2), AudioRoute::BuiltIn);
        assert_eq!(route_for_type(4), AudioRoute::Wired);
        assert_eq!(route_for_type(8), AudioRoute::Bluetooth);
        assert_eq!(route_for_type(26), AudioRoute::Bluetooth);
        assert_eq!(route_for_type(22), AudioRoute::Usb);
        assert_eq!(route_for_type(9), AudioRoute::Other);
    }
}

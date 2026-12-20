//! The script's line to the headset: a socket in the abstract namespace
//! (`adb forward tcp:N localabstract:pulsefire.xr`). One command per line,
//! one line back. `tools/android_emulator.py` is the other end.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::Once;
use std::time::Duration;

#[cfg(target_os = "android")]
use std::os::android::net::SocketAddrExt;
#[cfg(target_os = "linux")]
use std::os::linux::net::SocketAddrExt;

use openxr_sys as sys;
use sys::SessionState;

use crate::math;
use crate::state::{now, state, State, WaitFault};

pub fn listen() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let at = SocketAddr::from_abstract_name("pulsefire.xr").and_then(|a| UnixListener::bind_addr(&a));
        match at {
            Ok(l) => {
                let _ = std::thread::Builder::new().name("stubxr".into()).spawn(move || {
                    for s in l.incoming().flatten() {
                        let _ = std::thread::Builder::new().name("stubxr-line".into()).spawn(move || serve(s));
                    }
                });
            }
            Err(e) => crate::log(&format!("no control socket: {e}")),
        }
    });
}

fn serve(mut s: UnixStream) {
    let Ok(r) = s.try_clone() else { return };
    for line in BufReader::new(r).lines().map_while(Result::ok) {
        let words: Vec<&str> = line.split_whitespace().collect();
        let reply = command(&words).unwrap_or_else(|| format!("error: {line}"));
        if writeln!(s, "{reply}").is_err() {
            return;
        }
    }
}

fn floats<const N: usize>(w: &[&str]) -> Option<[f32; N]> {
    let v: Vec<f32> = w.iter().map(|x| x.parse().ok()).collect::<Option<_>>()?;
    v.try_into().ok()
}

fn frames(s: &State) -> u64 {
    s.counts.get("frames").copied().unwrap_or(0)
}

pub(super) fn pulse_pending(s: &State, path: &str, first: u64) -> bool {
    if path.ends_with("/trigger/value") {
        // A 60 ms shot can fit between two syncs on the software GPU.
        // Match the value and change time so an earlier pull cannot count.
        return s.synced.get(path) != s.inputs.get(path);
    }
    path.ends_with("/click") && frames(s) < first + 2
}

pub fn command(w: &[&str]) -> Option<String> {
    let mut s = state();
    match w {
        // A button or axis, by its OpenXR path.
        ["set", path, v] => s.set(path, v.parse().ok()?),
        // Down, held for some ms, and up again.
        ["pulse", path, ms] => {
            let ms = ms.parse().ok()?;
            s.set(path, 1.0);
            let first = frames(&s);
            drop(s);
            std::thread::sleep(Duration::from_millis(ms));
            // Bound the wait even if the app stops polling.
            for _ in 0..300 {
                if !pulse_pending(&state(), path, first) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            state().set(path, 0.0);
        }
        // x y z yaw pitch, cameras covered (the last pose stays, untracked),
        // or no pose at all (no valid bits).
        ["head", "off"] => s.tracked = false,
        ["head", "lost"] => (s.tracked, s.located) = (false, false),
        ["head", "on"] => (s.tracked, s.located) = (true, true),
        ["head", rest @ ..] => {
            let [x, y, z, yaw, pitch] = floats(rest)?;
            s.head = math::pose([x, y, z], yaw, pitch);
        }
        [hand @ ("left" | "right"), "off"] => s.active[usize::from(*hand == "right")] = false,
        [hand @ ("left" | "right"), "on"] => s.active[usize::from(*hand == "right")] = true,
        [hand @ ("left" | "right"), rest @ ..] => {
            let [x, y, z, yaw, pitch] = floats(rest)?;
            s.hands[usize::from(*hand == "right")] = math::pose([x, y, z], yaw, pitch);
        }
        // The system menu over the game, and away again.
        ["menu", "open"] if s.state == SessionState::FOCUSED => s.go(SessionState::VISIBLE),
        ["menu", "close"] if s.state == SessionState::VISIBLE => s.go(SessionState::FOCUSED),
        // Out of sight but still running, as before the system closes an app.
        ["hide"] if matches!(s.state, SessionState::VISIBLE | SessionState::FOCUSED) => {
            s.hidden = true;
            if s.state == SessionState::FOCUSED {
                s.go(SessionState::VISIBLE);
            }
            s.go(SessionState::SYNCHRONIZED);
        }
        ["deaf"] => s.deaf = true,
        // The runtime goes away: at once, between any two calls, with notice,
        // or as the next drawn frame ends, after the game submitted its work.
        ["lose", "session"] => s.lost = Some(sys::Result::ERROR_SESSION_LOST),
        ["lose", "instance"] => s.lost = Some(sys::Result::ERROR_INSTANCE_LOST),
        ["lose", "soon"] => s.go(SessionState::LOSS_PENDING),
        ["lose", "late"] => s.lose_at_end = true,
        // A faulty runtime: the next frame wait fails without losing the
        // session, or returns late as in a compositor hitch (at most 10 s).
        ["fault", "wait", "fail"] => s.wait_fault = Some(WaitFault::Fail(sys::Result::ERROR_RUNTIME_FAILURE)),
        ["fault", "wait", ms] => s.wait_fault = Some(WaitFault::Stall(ms.parse().ok().filter(|ms| *ms <= 10_000)?)),
        // The next drawn frame is held inside xrEndFrame (at most 10 s), so
        // that the system can close the app in the middle of a visible draw.
        ["fault", "end", ms] => s.end_hold = Some(ms.parse().ok().filter(|ms| *ms <= 10_000)?),
        // Away from the display (Home, another app), and back.
        ["stop"] => s.stop(),
        // The same, but the queue overflowed: the game is told only that.
        ["stop", "unseen"] => {
            s.stop();
            let lost_event_count = s.events.len() as u32;
            s.events.clear();
            s.event(sys::EventDataEventsLost { ty: sys::EventDataEventsLost::TYPE, next: std::ptr::null(), lost_event_count });
        }
        ["ready"] if !s.running && s.state == SessionState::IDLE => s.go(SessionState::READY),
        ["worn", on @ ("0" | "1")] => {
            let session = sys::Handle::from_raw(s.session?);
            s.event(sys::EventDataUserPresenceChangedEXT {
                ty: sys::EventDataUserPresenceChangedEXT::TYPE,
                next: std::ptr::null(),
                session,
                is_user_present: (*on == "1").into(),
            });
        }
        // The wearer holds the Meta button: LOCAL moves to the head.
        ["recentre"] => {
            let session = sys::Handle::from_raw(s.session?);
            let yaw = 2.0 * s.head.orientation.y.atan2(s.head.orientation.w).to_degrees();
            let p = s.head.position;
            s.local = math::pose([p.x, p.y, p.z], yaw, 0.0);
            s.event(sys::EventDataReferenceSpaceChangePending {
                ty: sys::EventDataReferenceSpaceChangePending::TYPE,
                next: std::ptr::null(),
                session,
                reference_space_type: sys::ReferenceSpaceType::LOCAL,
                change_time: sys::Time::from_nanos(now()),
                pose_valid: sys::FALSE,
                pose_in_previous_space: sys::Posef::IDENTITY,
            });
        }
        // Left eye of the next frame, as a PPM file.
        ["shot", path] => {
            s.shot = Some((*path).into());
            drop(s);
            for _ in 0..500 {
                std::thread::sleep(Duration::from_millis(10));
                if state().shot.is_none() {
                    return Some("ok".into());
                }
            }
            state().shot = None;
            return None;
        }
        ["stats"] => {
            let counts: Vec<String> = s.counts.iter().map(|(k, v)| format!("\"{k}\": {v}")).collect();
            let misuse: Vec<String> = s.misuse.iter().map(|m| format!("{m:?}")).collect();
            return Some(format!(
                "{{\"state\": \"{:?}\", \"running\": {}, \"holding\": {}, \"hz\": {}, \"counts\": {{{}}}, \"misuse\": [{}]}}",
                s.state,
                s.running,
                s.holding,
                s.hz,
                counts.join(", "),
                misuse.join(", ")
            ));
        }
        _ => return None,
    }
    Some("ok".into())
}

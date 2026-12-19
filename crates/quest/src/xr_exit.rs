//! Keep runtime loss distinct from renderer and application failures until
//! the frame loop has stopped and the game can be suspended with live audio.
use crate::app::{App, Host};
use openxr::sys::Result as Code;

pub type LoopResult<T> = Result<T, Failure>;

#[derive(Debug)]
pub enum Failure {
    Lost(&'static str, Code),
    Fatal(String),
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Fatal(message)
    }
}

pub fn runtime(op: &'static str) -> impl Fn(Code) -> Failure {
    move |code| match code {
        Code::ERROR_SESSION_LOST | Code::ERROR_INSTANCE_LOST => Failure::Lost(op, code),
        _ => Failure::Fatal(format!("{op}: {code}")),
    }
}

pub fn finish(result: LoopResult<()>, game: &mut App, host: &mut dyn Host) -> Result<(), String> {
    game.suspend(host);
    match result {
        Ok(()) => Ok(()),
        Err(Failure::Lost(op, code)) => {
            log::warn!("{op}: {code}");
            Ok(())
        }
        Err(Failure::Fatal(message)) => Err(message),
    }
}

// Raw extension calls follow the same XR_SUCCEEDED rule as the bindings.
// SESSION_LOSS_PENDING still supplies valid outputs (including new handles).
pub fn xr_ok(op: &'static str, code: Code) -> LoopResult<()> {
    if code.into_raw() >= 0 {
        Ok(())
    } else {
        Err(runtime(op)(code))
    }
}

#[test]
fn swapchain_loss_is_distinct_from_pending_loss_and_fallback_errors() {
    let create = |code| xr_ok("create foveated swapchain", code);
    create(Code::SESSION_LOSS_PENDING).unwrap();
    assert!(matches!(create(Code::ERROR_SESSION_LOST), Err(Failure::Lost(..))));
    assert!(matches!(create(Code::ERROR_INSTANCE_LOST), Err(Failure::Lost(..))));
    assert!(matches!(create(Code::ERROR_FEATURE_UNSUPPORTED), Err(Failure::Fatal(_))));
}

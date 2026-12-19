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

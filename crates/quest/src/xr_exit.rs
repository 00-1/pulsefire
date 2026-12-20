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

/// What `xrEndSession` answered. A session about to be lost has ended for
/// good: no READY will follow, and waiting for one would be a black screen.
pub fn ended(answer: Result<Code, Code>) -> LoopResult<()> {
    match answer {
        Ok(Code::SESSION_LOSS_PENDING) => Err(Failure::Lost("session end", Code::SESSION_LOSS_PENDING)),
        Ok(_) => Ok(()),
        Err(code) => Err(runtime("session end")(code)),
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
    assert!(matches!(
        create(Code::ERROR_SESSION_LOST),
        Err(Failure::Lost(..))
    ));
    assert!(matches!(
        create(Code::ERROR_INSTANCE_LOST),
        Err(Failure::Lost(..))
    ));
    assert!(matches!(
        create(Code::ERROR_FEATURE_UNSUPPORTED),
        Err(Failure::Fatal(_))
    ));
}

use openxr::SessionState as State;
use std::time::Duration;

// Android can deliver Destroy with only 129 ms left before killing the
// process (emulator run 50474186242). Give STOPPING a little over one
// 72 Hz frame, leaving time for saves and the GPU drain even on silence.
const GRACE: Duration = Duration::from_millis(20);

/// Between frames, with the input thread joined. OpenXR permits destroying
/// even a running session. Give STOPPING -> xrEndSession -> EXITING a chance
/// without entering another unbounded xrWaitFrame or starting new work.
pub fn shutdown(
    elapsed: impl Fn() -> Duration,
    sleep: impl Fn(Duration),
    request: impl FnOnce() -> openxr::Result<()>,
    mut poll: impl FnMut() -> openxr::Result<Option<State>>,
    end: impl FnOnce() -> openxr::Result<()>,
) -> LoopResult<()> {
    match request() {
        Ok(()) => {}
        Err(Code::ERROR_SESSION_NOT_RUNNING) => return Ok(()),
        Err(e) => return Err(runtime("request_exit")(e)),
    }
    let mut end = Some(end);
    loop {
        let age = elapsed();
        if age >= GRACE {
            log::warn!("XR exit timeout at {} ms, tearing down", age.as_millis());
            return Ok(());
        }
        match poll().map_err(runtime("poll event"))? {
            None => {
                // Polling itself can use the remainder of the deadline.
                let left = GRACE.saturating_sub(elapsed());
                if !left.is_zero() {
                    sleep(left.min(Duration::from_millis(2)));
                }
            }
            Some(State::STOPPING) => {
                if let Some(stop) = end.take() {
                    stop().map_err(runtime("session end"))?;
                }
            }
            Some(state @ (State::EXITING | State::LOSS_PENDING | State::READY)) => {
                log::info!("XR shutdown {state:?} at {} ms", elapsed().as_millis());
                return Ok(());
            }
            Some(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_session_lost_as_it_ends_is_not_waited_for() {
        assert!(ended(Ok(Code::SUCCESS)).is_ok());
        for lost in [Ok(Code::SESSION_LOSS_PENDING), Err(Code::ERROR_SESSION_LOST), Err(Code::ERROR_INSTANCE_LOST)] {
            assert!(matches!(ended(lost), Err(Failure::Lost(..))), "{lost:?}");
        }
        // A refusal, which the probe survives.
        for no in [Code::ERROR_SESSION_NOT_STOPPING, Code::ERROR_SESSION_NOT_RUNNING, Code::ERROR_RUNTIME_FAILURE] {
            assert!(matches!(ended(Err(no)), Err(Failure::Fatal(_))), "{no:?}");
        }
    }

    #[test]
    fn silent_or_busy_runtime_cannot_extend_destroy_grace() {
        for event in [None, Some(State::UNKNOWN)] {
            // Nine milliseconds already spent stopping the input poller.
            let ms = Cell::new(9);
            shutdown(
                || Duration::from_millis(ms.get()),
                |d| ms.set(ms.get() + d.as_millis() as u64),
                || Ok(()),
                || {
                    assert!(ms.get() < 20);
                    ms.set(ms.get() + 1);
                    Ok(event)
                },
                || panic!("no STOPPING"),
            )
            .unwrap();
            assert_eq!(ms.get(), 20);
        }
    }

    #[test]
    fn destroy_still_ends_a_session_that_replies_after_a_short_wait() {
        let ms = Cell::new(0);
        let ended = Cell::new(false);
        shutdown(
            || Duration::from_millis(ms.get()),
            |d| ms.set(ms.get() + d.as_millis() as u64),
            || Ok(()),
            || Ok(if ms.get() < 14 {
                None
            } else if ended.get() {
                Some(State::EXITING)
            } else {
                Some(State::STOPPING)
            }),
            || {
                ended.set(true);
                Ok(())
            },
        )
        .unwrap();
        assert!(ended.get());
        assert_eq!(ms.get(), 14);
    }

    #[test]
    fn shutdown_obeys_session_order_and_never_restarts() {
        for terminal in [State::EXITING, State::READY, State::LOSS_PENDING] {
            let mut events = [
                None,
                Some(State::SYNCHRONIZED),
                Some(State::STOPPING),
                Some(State::IDLE),
                Some(terminal),
            ]
            .into_iter();
            let ended = Cell::new(false);
            shutdown(
                || Duration::ZERO,
                |_| {},
                || Ok(()),
                || {
                    let event = events.next().unwrap();
                    if event == Some(State::IDLE) {
                        assert!(ended.get());
                    }
                    Ok(event)
                },
                || {
                    ended.set(true);
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(events.len(), 0);
        }
    }

    #[test]
    fn loss_during_exit_still_uses_clean_loss_path() {
        let result = shutdown(
            || Duration::ZERO,
            |_| {},
            || Ok(()),
            || Err(Code::ERROR_INSTANCE_LOST),
            || panic!("lost instance"),
        );
        assert!(matches!(result, Err(Failure::Lost(..))));
    }
}

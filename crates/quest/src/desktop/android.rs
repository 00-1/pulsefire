//! `android-activity` as far as `xr_app` uses it.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use super::player::Observed;

#[derive(Clone, Copy, Debug)]
pub enum MainEvent {
    Resume {},
    Pause,
    Destroy,
    InputAvailable,
}

pub enum PollEvent {
    Wake,
    Main(MainEvent),
}

#[derive(Default)]
struct Shared {
    events: Mutex<VecDeque<MainEvent>>,
    wake: Condvar,
    seen: Mutex<Observed>,
}

/// The scripted activity: the player posts events, the XR loop polls them
/// and publishes what a player would see and hear.
#[derive(Clone)]
pub struct AndroidApp {
    data: PathBuf,
    shared: Arc<Shared>,
}

impl AndroidApp {
    /// An activity just resumed, keeping its files in `data`.
    pub fn new(data: PathBuf) -> AndroidApp {
        let app = AndroidApp { data, shared: Arc::default() };
        app.post(MainEvent::Resume {});
        app
    }

    pub fn post(&self, e: MainEvent) {
        self.shared.events.lock().unwrap().push_back(e);
        self.shared.wake.notify_all();
    }

    pub fn internal_data_path(&self) -> Option<PathBuf> {
        Some(self.data.clone())
    }

    /// Runs `f` for every waiting event, or waits up to `timeout` for one.
    pub fn poll_events(&self, timeout: Option<Duration>, mut f: impl FnMut(PollEvent)) {
        let mut q = self.shared.events.lock().unwrap();
        if q.is_empty() {
            q = match timeout {
                Some(Duration::ZERO) => q,
                Some(t) => self.shared.wake.wait_timeout(q, t).unwrap().0,
                None => self.shared.wake.wait(q).unwrap(),
            };
        }
        let events = std::mem::take(&mut *q);
        drop(q);
        if events.is_empty() {
            f(PollEvent::Wake);
        }
        for e in events {
            f(PollEvent::Main(e));
        }
    }

    pub fn publish(&self, seen: Observed) {
        self.shared.seen.lock().unwrap().update(seen);
    }

    pub fn seen(&self) -> Observed {
        self.shared.seen.lock().unwrap().clone()
    }
}

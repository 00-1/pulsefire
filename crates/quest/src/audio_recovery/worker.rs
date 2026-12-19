//! AAudio close and open can both block inside the device driver. Hand
//! ownership to XR only on receipt. On exit the worker keeps any unclaimed
//! stream and closes it itself, even if the open returns much later.

use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use std::time::{Duration, Instant};

pub(crate) enum Close {
    Home,
    Exit,
}

/// The game has posted its last stop. Both request_stop and the NDK
/// destructor can block. Only a subsequent open after Home should join
/// this worker, to give the old exclusive stream time to release the device.
pub(crate) fn close_stream(stream: impl Send + 'static, why: Close) -> Option<JoinHandle<()>> {
    Builder::new().name("audio-close".into()).spawn(move || {
        match why {
            // Let the pause fade play before closing in the background.
            Close::Home => std::thread::sleep(Duration::from_millis(100)),
            Close::Exit => {
                #[cfg(all(target_os = "android", feature = "fault-injection"))]
                crate::fault::configured().stall(crate::fault::Step::AudioClose);
            }
        }
        drop(stream);
    }).map_err(|e| log::error!("audio close worker: {e}")).ok()
}

struct Opening<T> {
    result: Receiver<T>,
    owner: Arc<()>,
    thread: JoinHandle<()>,
}

pub(crate) struct ReopenWorker<T> {
    active: Option<Opening<T>>,
    patience: super::Patience,
    // Allow one manual replacement of a stuck call. Repeated presses must
    // never accumulate an unbounded number of blocked threads and streams.
    retired: Option<JoinHandle<()>>,
}

impl<T: Send + 'static> ReopenWorker<T> {
    pub fn new() -> Self {
        Self { active: None, retired: None, patience: Default::default() }
    }

    pub fn busy(&self) -> bool {
        self.active.is_some()
    }

    pub fn holds_input(&self) -> bool {
        self.patience.holds_input()
    }

    pub fn ran_out(&mut self, now: Instant) -> bool {
        self.patience.ran_out(now)
    }

    pub fn initial(&mut self, open: impl FnOnce() -> T + Send + 'static) -> std::io::Result<()> {
        self.spawn(None::<fn()>, open)
    }

    pub fn start(&mut self, close: impl FnOnce() + Send + 'static, open: impl FnOnce() -> T + Send + 'static) -> std::io::Result<()> {
        self.spawn(Some(close), open)
    }

    fn spawn(&mut self, close: Option<impl FnOnce() + Send + 'static>, open: impl FnOnce() -> T + Send + 'static) -> std::io::Result<()> {
        debug_assert!(!self.busy());
        let owner = Arc::new(());
        let wanted = Arc::downgrade(&owner);
        // No buffered value for the frame thread to drop on shutdown.
        let (tx, result) = sync_channel(0);
        let thread = Builder::new().name("audio-reopen".into()).spawn(move || {
            let start = Instant::now();
            let reopening = close.is_some();
            if let Some(close) = close {
                close();
            }
            if wanted.strong_count() == 0 {
                return;
            }
            let stream = open();
            if reopening {
                log::info!("audio reopen took {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
            }
            let _ = tx.send(stream);
        })?;
        self.patience.started(Instant::now());
        self.active = Some(Opening { result, owner, thread });
        Ok(())
    }

    /// Only after the input timeout, on a deliberate RETRY.
    pub fn retire(&mut self) -> bool {
        if self.retired.as_ref().is_some_and(|t| !t.is_finished()) {
            return false;
        }
        if let Some(old) = self.active.take() {
            self.patience.finished();
            drop(old.owner);
            self.retired = Some(old.thread);
        }
        true
    }

    /// Never join here. A worker can be in open, close or JNI even after
    /// the player has asked Android to destroy the Activity.
    pub fn poll(&mut self) -> Option<Result<T, TryRecvError>> {
        let result = self.active.as_ref()?.result.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        self.patience.finished();
        self.active = None;
        Some(result)
    }
}

impl<T: Send + 'static> ReopenWorker<Option<T>> {
    /// Once the player can play silently, only a real change of clock
    /// warrants another pause. A late failure leaves RETRY to the player.
    pub fn poll_stream(&mut self, recovery: &mut super::Recovery) -> Option<Result<Option<T>, TryRecvError>> {
        let waiting = self.holds_input();
        match self.poll()? {
            Ok(None) if !waiting || recovery.failed(Instant::now()) => None,
            result => Some(result),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::thread::{self, ThreadId};

    const LIMIT: Duration = Duration::from_secs(5);

    struct Stream(Sender<ThreadId>);
    impl Drop for Stream {
        fn drop(&mut self) {
            self.0.send(thread::current().id()).unwrap();
        }
    }

    #[test]
    fn exit_hands_the_live_stream_to_a_closer_without_waiting_for_it() {
        let (release, gate) = channel();
        let (disposed, closed) = channel();
        struct Blocked(Sender<ThreadId>, Receiver<()>);
        impl Drop for Blocked {
            fn drop(&mut self) {
                self.1.recv_timeout(LIMIT).expect("exit waited for close");
                self.0.send(thread::current().id()).unwrap();
            }
        }
        let worker = close_stream(Blocked(disposed, gate), Close::Exit).unwrap();
        let closer = worker.thread().id();
        drop(worker);
        assert_ne!(closer, thread::current().id());
        release.send(()).unwrap();
        assert_eq!(closed.recv_timeout(LIMIT).unwrap(), closer);
    }

    #[test]
    fn waking_can_wait_for_the_old_stream_to_release_the_device() {
        let (disposed, closed) = channel();
        let worker = close_stream(Stream(disposed), Close::Home).unwrap();
        let closer = worker.thread().id();
        worker.join().unwrap();
        assert_eq!(closed.try_recv().unwrap(), closer);
    }

    #[test]
    fn only_a_prompt_failure_schedules_another_input_freeze() {
        for late in [false, true] {
            let mut recovery = super::super::Recovery::default();
            let mut worker = ReopenWorker::new();
            worker.initial(|| None::<()>).unwrap();
            let start = Instant::now();
            if late {
                assert!(worker.ran_out(start + LIMIT));
            }
            while worker.busy() {
                assert!(start.elapsed() < LIMIT);
                assert!(worker.poll_stream(&mut recovery).is_none());
                thread::yield_now();
            }
            assert_eq!(recovery.waiting(), !late);
        }
    }

    #[test]
    fn a_blocked_first_open_releases_input_and_can_still_deliver_audio() {
        let (release, gate) = channel();
        let mut worker = ReopenWorker::new();
        worker.initial(move || gate.recv_timeout(LIMIT).unwrap()).unwrap();
        assert!(worker.holds_input() && worker.poll().is_none());
        let late = Instant::now() + Duration::from_secs(3);
        assert!(worker.ran_out(late) && !worker.holds_input());
        assert!(worker.busy() && !worker.ran_out(late));
        release.send(Some(48_000)).unwrap();
        let start = Instant::now();
        let mut recovery = Default::default();
        loop {
            if let Some(result) = worker.poll_stream(&mut recovery) {
                assert_eq!(result.unwrap(), Some(48_000));
                break;
            }
            assert!(start.elapsed() < LIMIT);
            thread::yield_now();
        }
        assert!(!worker.busy() && !worker.holds_input());
    }

    #[test]
    fn shutdown_does_not_wait_for_an_open_and_disposes_the_late_stream_on_its_worker() {
        let (entered, started) = channel();
        let (release, gate) = channel();
        let (disposed, closed) = channel();
        let mut worker = ReopenWorker::new();
        worker.start(|| {}, move || {
            entered.send(thread::current().id()).unwrap();
            gate.recv_timeout(LIMIT).unwrap();
            Stream(disposed)
        }).unwrap();
        let opener = started.recv_timeout(LIMIT).unwrap();
        assert!(worker.poll().is_none());
        drop(worker);
        release.send(()).unwrap();
        assert_eq!(closed.recv_timeout(LIMIT).unwrap(), opener);
    }

    #[test]
    fn a_retry_can_bypass_one_stalled_close_without_starting_an_orphan_stream() {
        let (release, gate) = channel();
        let (opened, old) = channel();
        let mut worker = ReopenWorker::new();
        worker.start(move || gate.recv_timeout(LIMIT).unwrap(), move || opened.send(1).unwrap()).unwrap();
        assert!(worker.retire());
        worker.start(|| {}, || ()).unwrap();
        assert!(!worker.retire(), "only one abandoned worker allowed");
        let start = Instant::now();
        while worker.busy() {
            assert!(start.elapsed() < LIMIT);
            if let Some(result) = worker.poll() {
                result.unwrap();
            }
            thread::yield_now();
        }
        release.send(()).unwrap();
        assert_eq!(old.recv_timeout(LIMIT), Err(std::sync::mpsc::RecvTimeoutError::Disconnected));
    }
}

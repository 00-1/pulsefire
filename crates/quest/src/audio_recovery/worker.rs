//! AAudio close and open can both block inside the device driver. Hand
//! ownership to XR only on receipt. On exit the worker keeps any unclaimed
//! stream and closes it itself, even if the open returns much later.

use std::sync::mpsc::{sync_channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};
use std::time::Instant;

struct Opening<T> {
    result: Receiver<T>,
    owner: Arc<()>,
    thread: JoinHandle<()>,
}

pub(crate) struct ReopenWorker<T> {
    active: Option<Opening<T>>,
    // Allow one manual replacement of a stuck call. Repeated presses must
    // never accumulate an unbounded number of blocked threads and streams.
    retired: Option<JoinHandle<()>>,
}

impl<T: Send + 'static> ReopenWorker<T> {
    pub fn new() -> Self {
        Self { active: None, retired: None }
    }

    pub fn busy(&self) -> bool {
        self.active.is_some()
    }

    pub fn start(&mut self, close: impl FnOnce() + Send + 'static, open: impl FnOnce() -> T + Send + 'static) -> std::io::Result<()> {
        debug_assert!(!self.busy());
        let owner = Arc::new(());
        let wanted = Arc::downgrade(&owner);
        // No buffered value for the frame thread to drop on shutdown.
        let (tx, result) = sync_channel(0);
        let thread = Builder::new().name("audio-reopen".into()).spawn(move || {
            let start = Instant::now();
            close();
            if wanted.strong_count() == 0 {
                return;
            }
            let stream = open();
            log::info!("audio reopen took {:.1} ms", start.elapsed().as_secs_f64() * 1e3);
            let _ = tx.send(stream);
        })?;
        self.active = Some(Opening { result, owner, thread });
        Ok(())
    }

    /// Only after the input timeout, on a deliberate RETRY.
    pub fn retire(&mut self) -> bool {
        if self.retired.as_ref().is_some_and(|t| !t.is_finished()) {
            return false;
        }
        if let Some(old) = self.active.take() {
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
        self.active = None;
        Some(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::thread::{self, ThreadId};
    use std::time::Duration;

    const LIMIT: Duration = Duration::from_secs(5);

    struct Stream(Sender<ThreadId>);
    impl Drop for Stream {
        fn drop(&mut self) {
            self.0.send(thread::current().id()).unwrap();
        }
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

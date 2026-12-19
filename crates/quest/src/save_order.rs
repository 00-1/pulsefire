//! One order per file that is saved over and over. Assign tickets on the XR thread, before
//! spawning workers. A slow older worker must never replace a newer save.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub struct SaveOrder {
    issued: AtomicU64,
    completed: Mutex<u64>,
}

impl SaveOrder {
    pub const fn new() -> Self {
        Self { issued: AtomicU64::new(0), completed: Mutex::new(0) }
    }

    pub fn ticket(&self) -> u64 {
        self.issued.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn write(&self, ticket: u64, save: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<bool> {
        self.commit(ticket, false, save)
    }

    /// Once a clear starts, even a partial failure must bar older workers.
    /// The clear itself stays retryable by a later save.
    pub fn clear(&self, ticket: u64, save: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<bool> {
        self.commit(ticket, true, save)
    }

    fn commit(&self, ticket: u64, clear: bool, save: impl FnOnce() -> std::io::Result<()>) -> std::io::Result<bool> {
        let mut completed = self.completed.lock().unwrap_or_else(|e| e.into_inner());
        if ticket <= *completed {
            return Ok(false);
        }
        if clear {
            *completed = ticket - 1;
        }
        save()?;
        *completed = ticket;
        Ok(true)
    }
}

#[test]
fn reverse_completion_cannot_roll_back_a_profile() {
    let order = SaveOrder::new();
    let first = order.ticket();
    let second = order.ticket();
    assert!(order.write(second, || Ok(())).unwrap());
    assert!(!order.write(first, || panic!("stale write")).unwrap());
    assert!(order.write(order.ticket(), || Ok(())).unwrap());
}

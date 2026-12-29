use crate::{Error, Result};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use tokio::sync::{Semaphore, SemaphorePermit};

/// One inference at a time, with a bounded number of waiters.
/// Dropping a waiting future (client went away) removes it from the queue.
pub struct Queue {
    slot: Semaphore,
    waiting: AtomicUsize,
    max_waiting: usize,
}

struct Waiting<'a>(&'a AtomicUsize);
impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

impl Queue {
    pub fn new(max_waiting: usize) -> Self {
        Self {
            slot: Semaphore::new(1),
            waiting: AtomicUsize::new(0),
            max_waiting,
        }
    }

    pub async fn acquire(&self) -> Result<SemaphorePermit<'_>> {
        if let Ok(p) = self.slot.try_acquire() {
            return Ok(p);
        }
        let before = self.waiting.fetch_add(1, SeqCst);
        let _guard = Waiting(&self.waiting);
        if before >= self.max_waiting {
            return Err(Error::QueueFull);
        }
        self.slot
            .acquire()
            .await
            .map_err(|_| Error::Runtime("queue closed".into()))
    }

    pub fn busy(&self) -> bool {
        self.slot.available_permits() == 0
    }
    pub fn waiting(&self) -> usize {
        self.waiting.load(SeqCst)
    }
}

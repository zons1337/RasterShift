use std::{
    sync::{Condvar, Mutex, PoisonError},
    time::Duration,
};

use super::CancelToken;
use crate::errors::Result;

const CANCEL_CHECK_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Debug)]
pub struct MemoryBudget {
    capacity: u64,
    used: Mutex<u64>,
    released: Condvar,
}

#[derive(Debug)]
pub struct MemoryPermit<'a> {
    budget: &'a MemoryBudget,
    bytes: u64,
}

impl MemoryBudget {
    pub fn new(capacity: u64) -> Self {
        Self {
            capacity,
            used: Mutex::new(0),
            released: Condvar::new(),
        }
    }

    pub fn acquire(&self, bytes: u64, cancel: &CancelToken) -> Result<MemoryPermit<'_>> {
        let bytes = bytes.min(self.capacity);
        let mut used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            cancel.check()?;
            if self.capacity - *used >= bytes {
                *used += bytes;
                return Ok(MemoryPermit {
                    budget: self,
                    bytes,
                });
            }
            used = self
                .released
                .wait_timeout(used, CANCEL_CHECK_INTERVAL)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for MemoryPermit<'_> {
    fn drop(&mut self) {
        let mut used = self
            .budget
            .used
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *used -= self.bytes;
        self.budget.released.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::{
        sync::atomic::{AtomicU64, Ordering},
        thread,
    };

    use super::*;
    use crate::errors::ConvertError;

    #[test]
    fn concurrent_permits_stay_within_capacity() {
        let budget = MemoryBudget::new(100);
        let current = AtomicU64::new(0);
        let peak = AtomicU64::new(0);
        thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let permit = budget.acquire(40, &CancelToken::default()).unwrap();
                    let now = current.fetch_add(permit.bytes, Ordering::SeqCst) + permit.bytes;
                    peak.fetch_max(now, Ordering::SeqCst);
                    thread::sleep(Duration::from_millis(5));
                    current.fetch_sub(permit.bytes, Ordering::SeqCst);
                });
            }
        });
        assert!(peak.load(Ordering::SeqCst) <= 100);
    }

    #[test]
    fn oversized_requests_run_alone_instead_of_blocking() {
        let budget = MemoryBudget::new(100);
        assert!(budget.acquire(1_000, &CancelToken::default()).is_ok());
    }

    #[test]
    fn waiting_stops_when_cancelled() {
        let budget = MemoryBudget::new(10);
        let cancel = CancelToken::default();
        let _held = budget.acquire(10, &cancel).unwrap();
        thread::scope(|scope| {
            let waiting = scope.spawn(|| budget.acquire(5, &cancel).map(|_| ()));
            cancel.cancel();
            assert!(matches!(
                waiting.join().unwrap(),
                Err(ConvertError::Cancelled)
            ));
        });
    }
}

//! Shared request pacing for external providers.
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A tiny per-provider pacer shared by clones.
///
/// Bulk import issues one catalog request per pasted set; spacing those out is
/// what keeps a public page from answering 429. Keyed APIs get a shorter gap.
#[derive(Clone)]
pub(crate) struct Pacer {
    last: Arc<Mutex<Option<Instant>>>,
    gap: Duration,
    cooldown_until: Arc<Mutex<Option<Instant>>>,
}

impl Pacer {
    pub(crate) fn new(gap_ms: u64) -> Self {
        Self {
            last: Arc::new(Mutex::new(None)),
            gap: Duration::from_millis(gap_ms),
            cooldown_until: Arc::new(Mutex::new(None)),
        }
    }

    /// Wait for the provider's spacing and report whether a request may go out.
    ///
    /// A provider that has just answered 429 can call [`cooldown`](Self::cooldown);
    /// later callers get `false` instead of spending more requests against a wall.
    pub(crate) fn wait(&self) -> bool {
        if self.cooling_down() {
            return false;
        }
        if !self.gap.is_zero() {
            // A panic in another caller must not poison pacing for the whole
            // process; the cached instant is still a valid `Option<Instant>`.
            let mut last = self
                .last
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some(prev) = *last {
                let elapsed = prev.elapsed();
                if elapsed < self.gap {
                    std::thread::sleep(self.gap - elapsed);
                }
            }
            *last = Some(Instant::now());
        }
        // Another in-flight caller may have tripped the cooldown while this one
        // was sleeping; re-check before letting the request go out.
        !self.cooling_down()
    }

    pub(crate) fn cooling_down(&self) -> bool {
        let mut until = self
            .cooldown_until
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match *until {
            Some(at) if Instant::now() < at => true,
            Some(_) => {
                *until = None;
                false
            }
            None => false,
        }
    }

    /// Stop sending new requests to this provider for `duration`.
    pub(crate) fn cooldown(&self, duration: Duration) {
        let until = Instant::now() + duration;
        let mut current = self
            .cooldown_until
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if current.is_none_or(|at| until > at) {
            *current = Some(until);
        }
    }
}

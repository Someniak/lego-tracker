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
}

impl Pacer {
    pub(crate) fn new(gap_ms: u64) -> Self {
        Self {
            last: Arc::new(Mutex::new(None)),
            gap: Duration::from_millis(gap_ms),
        }
    }

    pub(crate) fn wait(&self) {
        if self.gap.is_zero() {
            return;
        }
        let mut last = self.last.lock().expect("pacer mutex poisoned");
        if let Some(prev) = *last {
            let elapsed = prev.elapsed();
            if elapsed < self.gap {
                std::thread::sleep(self.gap - elapsed);
            }
        }
        *last = Some(Instant::now());
    }
}

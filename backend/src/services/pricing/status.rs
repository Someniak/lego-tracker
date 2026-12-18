//! Live status of a full price rescan, scoped to its owner.
use super::models::RefreshStatus;
use crate::models::OwnerId;
use crate::state::RescanGuard;

/// Snapshot the owner's in-flight full rescan, or an idle status when none is running.
pub fn refresh_status(guard: &RescanGuard, owner_id: OwnerId) -> RefreshStatus {
    match guard.progress(owner_id) {
        Some(progress) => RefreshStatus {
            running: true,
            total: progress.total,
            completed: progress.completed,
            refreshed: progress.refreshed,
            unpriced: progress.unpriced,
            failed: progress.failed,
            current_set: progress.current_set,
        },
        None => RefreshStatus {
            running: false,
            total: 0,
            completed: 0,
            refreshed: 0,
            unpriced: 0,
            failed: 0,
            current_set: None,
        },
    }
}

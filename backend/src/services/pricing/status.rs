//! Live status of a full price rescan, scoped to its owner.
use super::models::{ActiveSetProgress, RefreshStatus, SourceProgress};
use crate::models::OwnerId;
use crate::state::RescanGuard;

/// Snapshot the owner's in-flight full rescan, or an idle status when none is running.
pub fn refresh_status(guard: &RescanGuard, owner_id: OwnerId) -> RefreshStatus {
    match guard.progress(owner_id) {
        Some(progress) => {
            let mut sources: Vec<SourceProgress> = progress
                .sources
                .into_iter()
                .map(|source| SourceProgress {
                    id: source.id,
                    label: source.label,
                    active: source.active as i64,
                    queried: source.queried as i64,
                })
                .collect();
            sources.sort_by_key(|source| source.id);
            let active_sets = progress
                .active_sets
                .into_iter()
                .map(|set| ActiveSetProgress {
                    set_number: set.set_number,
                    name: set.name,
                })
                .collect();
            RefreshStatus {
                running: true,
                total: progress.total,
                completed: progress.completed,
                refreshed: progress.refreshed,
                unpriced: progress.unpriced,
                failed: progress.failed,
                current_set: progress.current_set,
                active_sets,
                sources,
            }
        }
        None => RefreshStatus {
            running: false,
            total: 0,
            completed: 0,
            refreshed: 0,
            unpriced: 0,
            failed: 0,
            current_set: None,
            active_sets: Vec::new(),
            sources: Vec::new(),
        },
    }
}

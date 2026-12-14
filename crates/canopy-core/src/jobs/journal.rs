//! The undo journal: one entry per finished job that can be undone, kept on disk so undo survives
//! closing the app. What it needs from git is pinned under `refs/canopy/undo/<id>` (see
//! `offers::Restore`), and let go when the entry is forgotten.

use git_cli::prelude::{CommitId, RepoFacts, Timestamp};
use serde::{Deserialize, Serialize};

use crate::fleet::RepoKey;
use crate::offers::Restore;

/// The most entries kept per repository; older ones are forgotten.
const PER_REPO: usize = 20;

/// Something that can be undone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// Unique, and the last part of its pin: `refs/canopy/undo/<id>`.
    pub id: String,
    pub repo: RepoKey,
    pub at: Timestamp,
    /// What was done, as the notice said it: "Dropped stash@{0}".
    pub done: String,
    pub restore: Restore,
    /// Where HEAD was when it finished.
    pub head_after: Option<CommitId>,
}

/// Which entries to keep: within `keep_days` (the activity log's setting) and the newest
/// `PER_REPO` of each repository. Entries are in the order they were made.
pub fn keep_in_journal(entries: &[JournalEntry], now: Timestamp, keep_days: u32) -> Vec<bool> {
    const DAY: i64 = 24 * 60 * 60;
    let mut keep = vec![false; entries.len()];
    let mut per_repo: std::collections::HashMap<&RepoKey, usize> = Default::default();
    for (i, entry) in entries.iter().enumerate().rev() {
        let fresh = now.0 - entry.at.0 < i64::from(keep_days.max(1)) * DAY;
        let n = per_repo.entry(&entry.repo).or_default();
        if fresh && *n < PER_REPO {
            keep[i] = true;
            *n += 1;
        }
    }
    keep
}

/// The entries of `repo` that can still be undone, newest first.
pub fn undoable<'a>(
    entries: &'a [JournalEntry],
    repo: &RepoKey,
    facts: &RepoFacts,
) -> Vec<&'a JournalEntry> {
    entries
        .iter()
        .rev()
        .filter(|e| &e.repo == repo && e.restore.applies(facts, e.head_after.as_ref()))
        .collect()
}

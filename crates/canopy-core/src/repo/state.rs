//! What state a repository is in: worked out from its facts, never stored (docs/model.md §2).

use git_cli::prelude::*;

use crate::plants::{Plant, planted};

/// An operation git has under way, which must be finished or aborted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operation {
    Merging,
    /// On step `step` of `total` (0 when git hasn't said).
    Rebasing {
        step: u32,
        total: u32,
    },
    CherryPicking,
    Reverting,
    Bisecting,
}

/// Where a repository's working tree stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RepoState {
    Clean,
    /// Changes and no conflicts.
    Changed(Counts),
    /// Conflicted files outside any operation (after `stash pop`, say).
    Conflicted(Counts),
    /// An operation under way, with whatever changes and conflicts it has so far.
    InOperation {
        operation: Operation,
        counts: Counts,
    },
}

/// How many files differ, by kind. A file with both staged and unstaged changes counts in both.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Counts {
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicted: u32,
}

impl Counts {
    pub fn of(status: &StatusReport) -> Counts {
        let mut counts = Counts::default();
        for entry in &status.entries {
            match entry {
                FileEntry::Changed {
                    staged, unstaged, ..
                } => {
                    counts.staged += u32::from(*staged != Change::Unmodified);
                    counts.unstaged += u32::from(*unstaged != Change::Unmodified);
                }
                FileEntry::Conflicted { .. } => counts.conflicted += 1,
                FileEntry::Untracked { .. } => {
                    counts.untracked += u32::from(!planted(Plant::UntrackedNotCounted))
                }
            }
        }
        counts
    }

    /// Files with changes of any kind (each file once).
    pub fn files(status: &StatusReport) -> u32 {
        status.entries.len() as u32
    }

    pub fn is_empty(&self) -> bool {
        *self == Counts::default()
    }
}

/// The operation git's markers say is under way, if any. When several markers exist (a merge
/// inside a bisect), the one that blocks most comes first.
pub fn operation(markers: &Markers) -> Option<Operation> {
    if let Some(progress) = markers.rebase {
        Some(Operation::Rebasing {
            step: progress.step,
            total: progress.total,
        })
    } else if markers.merge {
        Some(Operation::Merging)
    } else if markers.cherry_pick {
        Some(Operation::CherryPicking)
    } else if markers.revert {
        Some(Operation::Reverting)
    } else if markers.bisect && !planted(Plant::BisectIgnored) {
        Some(Operation::Bisecting)
    } else {
        None
    }
}

/// The repository's state, from its facts.
pub fn repo_state(facts: &RepoFacts) -> RepoState {
    let counts = Counts::of(&facts.status);
    match operation(&facts.markers) {
        Some(operation) => RepoState::InOperation { operation, counts },
        None if counts.conflicted > 0 => RepoState::Conflicted(counts),
        None if !counts.is_empty() => RepoState::Changed(counts),
        None => RepoState::Clean,
    }
}

impl RepoState {
    pub fn counts(&self) -> Counts {
        match *self {
            RepoState::Clean => Counts::default(),
            RepoState::Changed(c)
            | RepoState::Conflicted(c)
            | RepoState::InOperation { counts: c, .. } => c,
        }
    }
}

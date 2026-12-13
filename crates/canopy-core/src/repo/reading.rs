//! A repository's reading: an owned state machine (docs/model.md §3, "A repo's reading").
//!
//! The shell runs [`ReadingEffect`]s and turns file events, timers and finished reads into
//! [`ReadingEvent`]s. Every transition is in [`Reading::on`].

use std::sync::Arc;

use git_cli::prelude::{RepoFacts, Timestamp};

/// One reading of a repository: its facts, and when they were read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub facts: RepoFacts,
    pub read_at: Timestamp,
}

/// Where a repository's reading stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Reading {
    /// Found by the scan, not read yet.
    #[default]
    Unread,
    /// A read is under way. Keeps the previous snapshot to show meanwhile. `again`: something
    /// changed during the read, so read once more when it ends.
    Reading {
        previous: Option<Arc<Snapshot>>,
        again: bool,
    },
    /// Read. `stale`: files changed since, and a read follows once they're quiet.
    Read {
        snapshot: Arc<Snapshot>,
        stale: bool,
    },
    /// The last read failed (with git's reason).
    Unreadable { error: String, stale: bool },
    /// Its folder is gone.
    Gone,
}

/// Everything that moves a reading.
#[derive(Debug, Clone)]
pub enum ReadingEvent {
    /// The fleet scan found the repository (again).
    Found,
    /// Something in the repository changed on disk.
    Changed,
    /// No file events for a while since the last change: time to read.
    Quiet,
    /// The user asked for a fresh reading.
    Refresh,
    /// A read finished.
    Arrived(Result<Arc<Snapshot>, String>),
    /// The repository's folder disappeared.
    Vanished,
}

/// What the shell does for a reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadingEffect {
    /// Read the repository, and send `Arrived` with the result.
    Read,
    /// Send `Quiet` once file events have stopped for a moment.
    AwaitQuiet,
}

impl Reading {
    /// The one transition function: every state × event pair is decided here (RULES.md SM-5, SM-6).
    pub fn on(self, event: ReadingEvent) -> (Reading, Option<ReadingEffect>) {
        use {Reading as S, ReadingEffect as Do, ReadingEvent as E};
        match (self, event) {
            // Start reading.
            (S::Unread | S::Gone, E::Found | E::Refresh) => (
                S::Reading {
                    previous: None,
                    again: false,
                },
                Some(Do::Read),
            ),
            (S::Read { snapshot, .. }, E::Refresh) => (
                S::Reading {
                    previous: Some(snapshot),
                    again: false,
                },
                Some(Do::Read),
            ),
            (S::Unreadable { .. }, E::Refresh) => (
                S::Reading {
                    previous: None,
                    again: false,
                },
                Some(Do::Read),
            ),

            // A read ends: read again if something changed meanwhile.
            (S::Reading { again: true, .. }, E::Arrived(Ok(snapshot))) => (
                S::Reading {
                    previous: Some(snapshot), // the newer reading replaces the older one
                    again: false,
                },
                Some(Do::Read),
            ),
            (
                S::Reading {
                    again: true,
                    previous,
                },
                E::Arrived(Err(_)),
            ) => (
                S::Reading {
                    previous,
                    again: false,
                },
                Some(Do::Read),
            ),
            (S::Reading { again: false, .. }, E::Arrived(Ok(snapshot))) => (
                S::Read {
                    snapshot,
                    stale: false,
                },
                None,
            ),
            (S::Reading { again: false, .. }, E::Arrived(Err(error))) => (
                S::Unreadable {
                    error,
                    stale: false,
                },
                None,
            ),

            // Files changed: wait for them to settle, then read.
            (S::Reading { previous, .. }, E::Changed) => (
                S::Reading {
                    previous,
                    again: true,
                },
                None,
            ),
            (S::Read { snapshot, .. }, E::Changed) => (
                S::Read {
                    snapshot,
                    stale: true,
                },
                Some(Do::AwaitQuiet),
            ),
            (S::Unreadable { error, .. }, E::Changed) => {
                (S::Unreadable { error, stale: true }, Some(Do::AwaitQuiet))
            }
            (
                S::Read {
                    snapshot,
                    stale: true,
                },
                E::Quiet,
            ) => (
                S::Reading {
                    previous: Some(snapshot),
                    again: false,
                },
                Some(Do::Read),
            ),
            (S::Unreadable { stale: true, .. }, E::Quiet) => (
                S::Reading {
                    previous: None,
                    again: false,
                },
                Some(Do::Read),
            ),

            // Gone, from anywhere.
            (_, E::Vanished) => (S::Gone, None),

            // Decided: nothing happens.
            (s @ (S::Read { stale: false, .. } | S::Unreadable { stale: false, .. }), E::Quiet) => {
                (s, None)
            } // already current
            (s @ (S::Unread | S::Reading { .. } | S::Gone), E::Quiet) => (s, None), // nothing waiting on it
            (s @ (S::Unread | S::Gone), E::Changed) => (s, None), // the scan will read it
            (s @ (S::Reading { .. } | S::Read { .. } | S::Unreadable { .. }), E::Found) => {
                (s, None)
            } // already known
            (s @ S::Reading { .. }, E::Refresh) => (s, None),     // already reading
            (s @ (S::Unread | S::Read { .. } | S::Unreadable { .. } | S::Gone), E::Arrived(_)) => {
                (s, None)
            } // a late answer
        }
    }

    /// The newest snapshot there is: the current one, or while re-reading, the previous one.
    pub fn snapshot(&self) -> Option<&Snapshot> {
        match self {
            Reading::Read { snapshot, .. } => Some(snapshot),
            Reading::Reading { previous, .. } => previous.as_deref(),
            Reading::Unread | Reading::Unreadable { .. } | Reading::Gone => None,
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(self, Reading::Reading { .. })
    }
}

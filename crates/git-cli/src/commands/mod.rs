//! Every command, one file each, with its output type and parser beside it.

mod actions;
mod branches;
pub(crate) mod diff;
mod fetch;
mod log;
mod remotes;
mod staging;
mod stashes;
mod status;
mod top_level;
mod worktrees;

pub use actions::*;
pub use branches::{BranchList, BranchRef, Track, Upstream};
pub use diff::{Diff, DiffLine, FileDiff, Hunk, LineKind};
pub use fetch::Fetch;
pub use log::{CommitSummary, HeadCommit, Log, LogEntry};
pub use remotes::{Remote, RemoteBranch, RemoteBranchList, RemoteList, Tag, TagList};
pub use staging::{ApplyPatch, Commit, Stage, Unstage, UnstageNew};
pub use stashes::{Stash, StashList};
pub use status::{Change, Conflict, FileEntry, HeadInfo, Status, StatusReport};
pub use top_level::{RepoDirs, TopLevel};
pub use worktrees::{Worktree, WorktreeList};

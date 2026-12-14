//! Everything git can say about one repository, read in one go: [`read_repo`].
//!
//! The app and the simulation both read repositories through this, so they can't read them
//! differently. It only gathers facts; what they mean (clean, conflicted, behind…) is worked out
//! in `canopy-core`.

use std::path::{Path, PathBuf};

use crate::commands::*;
use crate::exec::{GitError, Runner};
use crate::types::Timestamp;

/// The facts about one repository at one moment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFacts {
    pub dirs: RepoDirs,
    pub status: StatusReport,
    pub branches: Vec<BranchRef>,
    pub stashes: Vec<Stash>,
    pub worktrees: Vec<Worktree>,
    pub remotes: Vec<Remote>,
    /// Branches on the remotes, as of the last fetch.
    pub remote_branches: Vec<RemoteBranch>,
    pub tags: Vec<Tag>,
    /// The commit HEAD points at. `None` before the first commit.
    pub head_commit: Option<CommitSummary>,
    pub markers: Markers,
    /// When any remote was last fetched (the time `FETCH_HEAD` was written). `None` if never.
    pub last_fetch: Option<Timestamp>,
}

/// The files git leaves in its folder while an operation is under way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Markers {
    /// `MERGE_HEAD`: a merge is waiting to be committed.
    pub merge: bool,
    /// `rebase-merge/` or `rebase-apply/`, with how far it has got.
    pub rebase: Option<RebaseProgress>,
    /// `CHERRY_PICK_HEAD`.
    pub cherry_pick: bool,
    /// `REVERT_HEAD`.
    pub revert: bool,
    /// `BISECT_LOG`.
    pub bisect: bool,
}

/// A rebase's position: on step `step` of `total` (both from 1). Zero when git hasn't said.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RebaseProgress {
    pub step: u32,
    pub total: u32,
}

impl Markers {
    /// Reads the markers in a `.git` folder: this worktree's own folder, where git keeps them.
    pub fn read(git_dir: &Path) -> Markers {
        let number = |path: PathBuf| {
            std::fs::read_to_string(path)
                .ok()
                .and_then(|s| s.trim().parse().ok())
                .unwrap_or(0)
        };
        let rebase = if git_dir.join("rebase-merge").is_dir() {
            Some(RebaseProgress {
                step: number(git_dir.join("rebase-merge/msgnum")),
                total: number(git_dir.join("rebase-merge/end")),
            })
        } else if git_dir.join("rebase-apply").is_dir() {
            Some(RebaseProgress {
                step: number(git_dir.join("rebase-apply/next")),
                total: number(git_dir.join("rebase-apply/last")),
            })
        } else {
            None
        };
        Markers {
            merge: git_dir.join("MERGE_HEAD").is_file(),
            rebase,
            cherry_pick: git_dir.join("CHERRY_PICK_HEAD").is_file(),
            revert: git_dir.join("REVERT_HEAD").is_file(),
            bisect: git_dir.join("BISECT_LOG").is_file(),
        }
    }
}

/// Reads everything about the repository at `path` (any folder inside it).
pub fn read_repo<R: Runner>(git: &R, path: &Path) -> Result<RepoFacts, GitError> {
    let dirs = git.read(path, TopLevel::default())?;
    let top = dirs.top.as_path();
    let status = git.read(top, Status::default())?;
    let head_commit = match status.head.commit {
        Some(_) => Some(git.read(top, HeadCommit::default())?),
        None => None,
    };
    Ok(RepoFacts {
        branches: git.read(top, BranchList::default())?,
        stashes: git.read(top, StashList::default())?,
        worktrees: git.read(top, WorktreeList::default())?,
        remotes: git.read(top, RemoteList::default())?,
        remote_branches: git.read(top, RemoteBranchList::default())?,
        tags: git.read(top, TagList::default())?,
        head_commit,
        markers: Markers::read(&dirs.git_dir),
        last_fetch: modified(&dirs.common_dir.join("FETCH_HEAD")),
        status,
        dirs,
    })
}

fn modified(path: &Path) -> Option<Timestamp> {
    let time = std::fs::metadata(path).ok()?.modified().ok()?;
    let seconds = time.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(Timestamp(seconds as i64))
}

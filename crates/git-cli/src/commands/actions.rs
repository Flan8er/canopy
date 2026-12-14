//! Commands that change branches, stashes, operations, remotes and worktrees: everything behind
//! Canopy's offers (`canopy_core::offers`).

use std::path::PathBuf;

use crate::output::{OutputError, Query};
use crate::types::{BranchName, RemoteName, Revision};

use super::diff::{Diff, FileDiff};

// ---------------------------------------------------------------------------------------------
// Stashes

git_args! {
    /// `git stash apply`: apply a stash and keep it.
    pub struct StashApply: write ["stash", "apply", "--index"] {
        pub stash: Option<Revision> = positional,
    }
}

git_args! {
    /// `git stash pop`: apply a stash and drop it (kept if applying conflicts).
    pub struct StashPop: write ["stash", "pop", "--index"] {
        pub stash: Option<Revision> = positional,
    }
}

git_args! {
    /// `git stash drop`: delete a stash. Its commit stays in the repository until git cleans up,
    /// so `StashStore` can put it back.
    pub struct StashDrop: write ["stash", "drop"] {
        pub stash: Option<Revision> = positional,
    }
}

git_args! {
    /// `git stash store`: put a stash commit back on the list (undoing a drop).
    pub struct StashStore: write ["stash", "store"] {
        pub message: Option<String> = "--message",
        pub commit: Option<Revision> = positional,
    }
}

git_args! {
    /// `git stash show -p`: a stash's changes as a patch, untracked files included.
    pub struct StashShow: read ["stash", "show", "--patch", "--include-untracked", "--no-color", "--no-ext-diff"] {
        pub stash: Option<Revision> = positional,
    }
}

impl Query for StashShow {
    type Output = Vec<FileDiff>;
    fn parse(stdout: &str) -> Result<Vec<FileDiff>, OutputError> {
        Diff::parse(stdout)
    }
}

git_args! {
    /// `git show`: one commit's changes as a patch (no message: the log has it).
    pub struct Show: read ["show", "--format=", "--patch", "--no-color", "--no-ext-diff", "--no-renames"] {
        pub commit: Option<Revision> = positional,
    }
}

impl Query for Show {
    type Output = Vec<FileDiff>;
    fn parse(stdout: &str) -> Result<Vec<FileDiff>, OutputError> {
        Diff::parse(stdout)
    }
}

// ---------------------------------------------------------------------------------------------
// Branches

git_args! {
    /// `git switch`: make a branch current.
    pub struct Switch: write ["switch"] {
        pub branch: Option<BranchName> = positional,
    }
}

git_args! {
    /// `git switch --detach`: check out a commit without a branch.
    pub struct SwitchDetach: write ["switch", "--detach"] {
        pub commit: Option<Revision> = positional,
    }
}

git_args! {
    /// `git switch -c`: create a branch (at `start`, or HEAD) and make it current.
    pub struct SwitchCreate: write ["switch", "-c"] {
        pub name: Option<BranchName> = positional,
        pub start: Option<Revision> = positional,
    }
}

git_args! {
    /// `git branch <name> <start>`: create a branch without switching to it (undoing a delete).
    pub struct BranchCreate: write ["branch"] {
        pub name: Option<BranchName> = positional,
        pub start: Option<Revision> = positional,
    }
}

git_args! {
    /// `git branch --delete`: delete a branch; with `force`, even if it isn't merged.
    pub struct BranchDelete: write ["branch", "--delete"] {
        pub force: bool = "--force",
        pub name: Option<BranchName> = positional,
    }
}

git_args! {
    /// `git merge`: merge a branch into the current one.
    pub struct Merge: write ["merge", "--no-edit"] {
        pub from: Option<Revision> = positional,
    }
}

git_args! {
    /// `git push`: push a branch to a remote; `set_upstream` makes it track the pushed branch.
    pub struct Push: write ["push"] {
        pub set_upstream: bool = "--set-upstream",
        pub remote: Option<RemoteName> = positional,
        pub branch: Option<BranchName> = positional,
    }
}

git_args! {
    /// `git pull --ff-only`: bring the current branch up to its upstream, only if no merge is needed.
    pub struct Pull: write ["pull", "--ff-only"] {}
}

// ---------------------------------------------------------------------------------------------
// Commits

git_args! {
    /// `git revert`: a new commit that undoes one.
    pub struct Revert: write ["revert", "--no-edit"] {
        pub commit: Option<Revision> = positional,
    }
}

git_args! {
    /// `git cherry-pick`: copy a commit onto the current branch.
    pub struct CherryPick: write ["cherry-pick"] {
        pub commit: Option<Revision> = positional,
    }
}

// ---------------------------------------------------------------------------------------------
// Finishing an operation under way

git_args! {
    /// `git merge --abort`.
    pub struct MergeAbort: write ["merge", "--abort"] {}
}

git_args! {
    /// Finishing a merge: commit it with git's own message.
    pub struct MergeContinue: write ["commit", "--no-edit"] {}
}

git_args! {
    /// `git rebase --abort`.
    pub struct RebaseAbort: write ["rebase", "--abort"] {}
}

git_args! {
    /// `git rebase --continue`.
    pub struct RebaseContinue: write ["rebase", "--continue"] {}
}

git_args! {
    /// `git cherry-pick --abort`.
    pub struct CherryPickAbort: write ["cherry-pick", "--abort"] {}
}

git_args! {
    /// `git cherry-pick --continue`.
    pub struct CherryPickContinue: write ["cherry-pick", "--continue"] {}
}

git_args! {
    /// `git revert --abort`.
    pub struct RevertAbort: write ["revert", "--abort"] {}
}

git_args! {
    /// `git revert --continue`.
    pub struct RevertContinue: write ["revert", "--continue"] {}
}

git_args! {
    /// `git bisect reset`: end a bisect and go back to where it started.
    pub struct BisectReset: write ["bisect", "reset"] {}
}

// ---------------------------------------------------------------------------------------------
// Worktrees

git_args! {
    /// `git worktree remove`: delete a linked worktree's folder and its record (refused if it has
    /// changes).
    pub struct WorktreeRemove: write ["worktree", "remove"] {
        pub path: Option<PathBuf> = positional,
    }
}

git_args! {
    /// `git worktree prune`: forget worktrees whose folders are gone.
    pub struct WorktreePrune: write ["worktree", "prune"] {}
}

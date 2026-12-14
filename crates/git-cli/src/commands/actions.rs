//! Commands that change branches, stashes, operations, remotes and worktrees: everything behind
//! Canopy's offers (`canopy_core::offers`).

use std::path::PathBuf;

use crate::output::{OutputError, Query};
use crate::types::{BranchName, CommitId, FilePath, RemoteName, Revision, TagName};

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
    /// With `refspec` instead of `branch`, pushes exactly that (`<commit>:refs/heads/<name>`, or a
    /// tag); `force_with_lease` replaces the remote branch only if it's where it was last fetched.
    pub struct Push: write ["push"] {
        pub set_upstream: bool = "--set-upstream",
        pub force_with_lease: bool = "--force-with-lease",
        pub delete: bool = "--delete",
        pub remote: Option<RemoteName> = positional,
        pub branch: Option<BranchName> = positional,
        pub refspec: Option<String> = positional,
    }
}

git_args! {
    /// `git pull --ff-only`: bring the current branch up to its upstream, only if no merge is needed.
    pub struct Pull: write ["pull", "--ff-only"] {}
}

git_args! {
    /// `git pull --rebase`: bring the current branch up to its upstream, replaying its own commits
    /// on top.
    pub struct PullRebase: write ["pull", "--rebase"] {}
}

git_args! {
    /// `git branch --move`: rename a branch.
    pub struct BranchRename: write ["branch", "--move"] {
        pub old: Option<BranchName> = positional,
        pub new: Option<BranchName> = positional,
    }
}

git_args! {
    /// `git switch --track`: make a local branch from a remote one (`origin/feature`), tracking it,
    /// and switch to it.
    pub struct SwitchTrack: write ["switch", "--track"] {
        pub remote_branch: Option<String> = positional,
    }
}

git_args! {
    /// `git rebase <onto>`: replay the current branch's own commits on top of another.
    pub struct Rebase: write ["rebase"] {
        pub onto: Option<Revision> = positional,
    }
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

git_args! {
    /// `git reset`: move the current branch to a commit. Mixed (the default) keeps the changes as
    /// unstaged; `soft` keeps them staged; `hard` throws them away.
    /// `keep` moves it only if no uncommitted change would be lost (undo uses it).
    pub struct Reset: write ["reset"] {
        pub soft: bool = "--soft",
        pub hard: bool = "--hard",
        pub keep: bool = "--keep",
        pub commit: Option<Revision> = positional,
    }
}

git_args! {
    /// `git commit --amend`: replace the last commit with one made of it and what's staged, with
    /// the message on stdin.
    pub struct CommitAmend: write ["commit", "--amend", "--file=-"] {}
}

git_args! {
    /// `git tag`: mark a commit. With a message, an annotated tag.
    pub struct TagCreate: write ["tag"] {
        pub message: Option<String> = "--message",
        pub name: Option<TagName> = positional,
        pub commit: Option<Revision> = positional,
    }
}

git_args! {
    /// `git tag --delete`.
    pub struct TagDelete: write ["tag", "--delete"] {
        pub name: Option<TagName> = positional,
    }
}

// ---------------------------------------------------------------------------------------------
// Changes and conflicts

git_args! {
    /// `git stash push`: put changes aside (only `paths`, if given). It also discards them, so
    /// Canopy's Discard is a stash that is kept under `refs/canopy/` instead of on the list.
    pub struct StashPush: write ["stash", "push"] {
        pub include_untracked: bool = "--include-untracked",
        pub message: Option<String> = "--message",
        pub paths: Vec<FilePath> = pathspec,
    }
}

git_args! {
    /// `git stash create`: a commit of the uncommitted changes to tracked files, without touching
    /// them or the stash list. Prints nothing when there are none.
    pub struct StashCreate: write ["stash", "create"] {}
}

impl Query for StashCreate {
    type Output = Option<CommitId>;
    fn parse(stdout: &str) -> Result<Option<CommitId>, OutputError> {
        let id = stdout.trim();
        Ok((!id.is_empty()).then(|| CommitId::new(id)))
    }
}

git_args! {
    /// `git restore --source`: set files to how they are in another commit or tree, in the index,
    /// the working tree, or both. A tracked file the source doesn't have is removed.
    pub struct RestoreFrom: write ["restore"] {
        pub source: Option<Revision> = "--source",
        pub staged: bool = "--staged",
        pub worktree: bool = "--worktree",
        pub paths: Vec<FilePath> = pathspec,
    }
}

git_args! {
    /// `git checkout --ours/--theirs`: take one side of a conflicted file.
    pub struct CheckoutSide: write ["checkout"] {
        pub ours: bool = "--ours",
        pub theirs: bool = "--theirs",
        pub paths: Vec<FilePath> = pathspec,
    }
}

// ---------------------------------------------------------------------------------------------
// Refs

git_args! {
    /// `git update-ref <name> <value>`: point a ref at a commit. Canopy keeps what undo needs under
    /// `refs/canopy/undo/`, so git's cleanup never removes it.
    pub struct UpdateRef: write ["update-ref"] {
        pub name: Option<String> = positional,
        pub value: Option<Revision> = positional,
    }
}

git_args! {
    /// `git update-ref -d`: delete a ref.
    pub struct DeleteRef: write ["update-ref", "-d"] {
        pub name: Option<String> = positional,
    }
}

git_args! {
    /// `git rev-parse --verify`: the commit a revision names.
    pub struct RevParse: read ["rev-parse", "--verify", "--quiet", "--end-of-options"] {
        pub revision: Option<Revision> = positional,
    }
}

impl Query for RevParse {
    type Output = CommitId;
    fn parse(stdout: &str) -> Result<CommitId, OutputError> {
        let id = stdout.trim();
        if id.is_empty() {
            return Err(OutputError::new("rev-parse", "no commit"));
        }
        Ok(CommitId::new(id))
    }
}

// ---------------------------------------------------------------------------------------------
// Repositories and remotes

git_args! {
    /// `git clone <from> <folder>`: copy a repository, from a URL or a folder on disk.
    pub struct CloneRepo: write ["clone"] {
        pub from: Option<String> = positional,
        pub folder: Option<PathBuf> = positional,
    }
}

git_args! {
    /// `git init <folder>`: a new, empty repository.
    pub struct InitRepo: write ["init"] {
        pub folder: Option<PathBuf> = positional,
    }
}

git_args! {
    /// `git remote add`.
    pub struct RemoteAdd: write ["remote", "add"] {
        pub name: Option<RemoteName> = positional,
        pub url: Option<String> = positional,
    }
}

git_args! {
    /// `git remote set-url`: change where a remote points.
    pub struct RemoteSetUrl: write ["remote", "set-url"] {
        pub name: Option<RemoteName> = positional,
        pub url: Option<String> = positional,
    }
}

git_args! {
    /// `git remote remove`: forget a remote and its remote-tracking branches.
    pub struct RemoteRemove: write ["remote", "remove"] {
        pub name: Option<RemoteName> = positional,
    }
}

git_args! {
    /// `git remote rename`.
    pub struct RemoteRename: write ["remote", "rename"] {
        pub old: Option<RemoteName> = positional,
        pub new: Option<RemoteName> = positional,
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

git_args! {
    /// `git worktree add <path> <branch>`: check a branch out in a folder of its own.
    pub struct WorktreeAdd: write ["worktree", "add"] {
        pub path: Option<PathBuf> = positional,
        pub branch: Option<BranchName> = positional,
    }
}

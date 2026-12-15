//! What Canopy offers to do, and how (RULES.md ACT-3: one place decides). Each kind of thing has
//! one function that lists the offers that make sense for it right now (`lists.rs`), and the
//! offers that need words from the user (a name, a message, a URL) are made by one checked function
//! each (`forms.rs`). Each offer knows the git commands it runs, whether it loses something (and so
//! asks first), whether git may refuse it for reasons only git can see, and how to undo it
//! (`restore.rs`). The app shows offers as buttons and forms; the simulation picks among them and
//! requires them to work.

mod forms;
mod lists;
mod restore;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use git_cli::prelude::*;

use crate::repo::Operation;

pub use forms::{
    Form, FormError, add_remote, amend, branch_from, clone_folder_for, clone_repo, create_tag,
    form_open, init_repo, rename_branch, rename_remote, set_remote_url, stash_changes,
};
pub use lists::{
    branch_offers, change_offers, commit_offers, file_offers, hunk_offer, operation_offers,
    remote_branch_offers, remote_offers, stash_offers, tag_offers, worktree_offers, worktree_path,
};
pub use restore::{Before, Restore, UNDO_REFS};

/// One git command, with what to give it on stdin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub command: Command,
    pub input: Option<String>,
}

impl From<Command> for Step {
    fn from(command: Command) -> Self {
        Step {
            command,
            input: None,
        }
    }
}

fn step(command: impl Into<Command>) -> Step {
    Step::from(command.into())
}

/// How far a reset goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    /// Keep the undone commits' changes, staged.
    Soft,
    /// Keep them, unstaged.
    Mixed,
    /// Throw them away, and every uncommitted change too.
    Hard,
}

impl ResetMode {
    pub const ALL: [ResetMode; 3] = [ResetMode::Soft, ResetMode::Mixed, ResetMode::Hard];
}

/// Something Canopy can do to a repository (or, for `CloneRepo` and `InitRepo`, to the root folder).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    // An operation under way
    /// Finish the operation under way (after resolving its conflicts).
    Continue(Operation),
    /// Stop the operation under way and go back to where it started.
    Abort(Operation),

    // Changes
    /// Throw away every change to these files, staged or not, untracked files included; with no
    /// paths, every change there is. Kept for undo under `refs/canopy/undo/`.
    Discard {
        paths: Vec<FilePath>,
        /// The paths are untracked files (their undo comes from the stash's untracked part).
        untracked: bool,
    },
    /// Throw away one hunk of a file's unstaged changes.
    DiscardHunk {
        path: FilePath,
        patch: String,
    },
    /// Put every change aside as a stash.
    StashChanges {
        message: Option<String>,
        untracked: bool,
    },
    /// Replace the last commit with one made of it, what's staged, and this message.
    Amend {
        message: String,
    },
    /// Resolve a conflicted file by taking one side's version.
    TakeSide {
        path: FilePath,
        ours: bool,
    },

    // Stashes
    ApplyStash {
        index: u32,
    },
    PopStash {
        index: u32,
    },
    DropStash {
        index: u32,
        commit: CommitId,
        message: String,
    },

    // Branches
    Switch {
        branch: BranchName,
    },
    /// Merge this branch into the current one.
    Merge {
        branch: BranchName,
    },
    /// Replay the current branch's own commits on top of this one.
    RebaseOnto {
        branch: BranchName,
    },
    RenameBranch {
        from: BranchName,
        to: BranchName,
    },
    DeleteBranch {
        branch: BranchName,
        commit: CommitId,
        protected: bool,
    },
    /// Make a branch at a commit and switch to it.
    BranchFrom {
        commit: CommitId,
        name: BranchName,
    },
    /// Make a local branch from a remote one, tracking it, and switch to it.
    TrackRemote {
        remote: RemoteName,
        branch: BranchName,
    },
    /// Check a branch out in a folder of its own.
    AddWorktree {
        branch: BranchName,
        path: PathBuf,
    },

    // Sync
    Push {
        branch: BranchName,
        remote: RemoteName,
        set_upstream: bool,
    },
    /// Replace the remote branch with this one, if it's still where it was last fetched. Never
    /// offered for a protected branch.
    ForcePush {
        branch: BranchName,
        remote: RemoteName,
        /// Where the remote branch was, for undo.
        was: CommitId,
    },
    /// Fetch every remote, forgetting branches deleted there.
    Fetch,
    /// Fast-forward the current branch to its upstream.
    Pull,
    /// Replay the current branch's own commits on top of its upstream's.
    PullRebase,
    DeleteRemoteBranch {
        remote: RemoteName,
        branch: BranchName,
        commit: CommitId,
        protected: bool,
    },

    // Commits and tags
    Revert {
        commit: CommitId,
    },
    CherryPick {
        commit: CommitId,
    },
    /// Check a commit out, without a branch.
    CheckOut {
        commit: CommitId,
    },
    /// Move the current branch to a commit.
    Reset {
        commit: CommitId,
        mode: ResetMode,
    },
    CreateTag {
        name: TagName,
        commit: CommitId,
        message: Option<String>,
    },
    DeleteTag {
        name: TagName,
        commit: CommitId,
        message: Option<String>,
    },
    PushTag {
        name: TagName,
        remote: RemoteName,
    },

    // Remotes
    AddRemote {
        name: RemoteName,
        url: String,
    },
    SetRemoteUrl {
        name: RemoteName,
        url: String,
        /// Its URL before, for undo.
        was: String,
    },
    RenameRemote {
        from: RemoteName,
        to: RemoteName,
    },
    RemoveRemote {
        name: RemoteName,
        url: String,
    },

    // Worktrees
    RemoveWorktree {
        path: PathBuf,
        /// The branch it had out, so undo can check it out again there.
        branch: Option<BranchName>,
    },
    PruneWorktrees,

    // The root folder
    /// Copy a repository (from a URL or a folder) into a new folder under the root.
    CloneRepo {
        from: String,
        folder: PathBuf,
    },
    /// A new, empty repository in a new folder under the root.
    InitRepo {
        folder: PathBuf,
    },

    /// Undo an earlier offer.
    Undo(Restore),
}

impl Offer {
    /// Its button's words.
    pub fn label(&self) -> String {
        match self {
            Offer::Continue(Operation::Bisecting) | Offer::Abort(Operation::Bisecting) => {
                "End bisect".into()
            }
            Offer::Continue(op) => format!("Continue {}", op.word()),
            Offer::Abort(op) => format!("Abort {}", op.word()),
            Offer::Discard { paths, .. } if !paths.is_empty() => "Discard".into(),
            Offer::Discard { .. } => "Discard all".into(),
            Offer::DiscardHunk { .. } => "Discard hunk".into(),
            Offer::StashChanges { .. } => "Stash".into(),
            Offer::Amend { .. } => "Amend last commit".into(),
            Offer::TakeSide { ours: true, .. } => "Take ours".into(),
            Offer::TakeSide { ours: false, .. } => "Take theirs".into(),
            Offer::ApplyStash { .. } => "Apply".into(),
            Offer::PopStash { .. } => "Pop".into(),
            Offer::DropStash { .. } => "Drop".into(),
            Offer::Switch { .. } => "Switch to".into(),
            Offer::Merge { .. } => "Merge into current".into(),
            Offer::RebaseOnto { .. } => "Rebase current onto".into(),
            Offer::RenameBranch { .. } => "Rename".into(),
            Offer::DeleteBranch { .. } => "Delete".into(),
            Offer::BranchFrom { .. } => "Branch from here".into(),
            Offer::TrackRemote { .. } => "Check out".into(),
            Offer::AddWorktree { .. } => "Open as worktree".into(),
            Offer::Push {
                set_upstream: true, ..
            } => "Publish".into(),
            Offer::Push { .. } => "Push".into(),
            Offer::ForcePush { .. } => "Force push".into(),
            Offer::Fetch => "Fetch".into(),
            Offer::Pull => "Pull".into(),
            Offer::PullRebase => "Pull and rebase".into(),
            Offer::DeleteRemoteBranch { .. } => "Delete on remote".into(),
            Offer::Revert { .. } => "Revert".into(),
            Offer::CherryPick { .. } => "Cherry-pick".into(),
            Offer::CheckOut { .. } => "Check out".into(),
            Offer::Reset {
                mode: ResetMode::Soft,
                ..
            } => "Reset (keep staged)".into(),
            Offer::Reset {
                mode: ResetMode::Mixed,
                ..
            } => "Reset (keep changes)".into(),
            Offer::Reset {
                mode: ResetMode::Hard,
                ..
            } => "Reset (discard)".into(),
            Offer::CreateTag { .. } => "Tag".into(),
            Offer::DeleteTag { .. } => "Delete".into(),
            Offer::PushTag { .. } => "Push".into(),
            Offer::AddRemote { .. } => "Add remote".into(),
            Offer::SetRemoteUrl { .. } => "Change URL".into(),
            Offer::RenameRemote { .. } => "Rename".into(),
            Offer::RemoveRemote { .. } => "Remove".into(),
            Offer::RemoveWorktree { .. } => "Remove".into(),
            Offer::PruneWorktrees => "Forget lost worktrees".into(),
            Offer::CloneRepo { .. } => "Clone".into(),
            Offer::InitRepo { .. } => "Create".into(),
            Offer::Undo(_) => "Undo".into(),
        }
    }

    /// It loses something, so the user confirms first (and it has an undo where one is possible).
    pub fn destructive(&self) -> bool {
        matches!(
            self,
            Offer::Discard { .. }
                | Offer::DiscardHunk { .. }
                | Offer::DropStash { .. }
                | Offer::DeleteBranch { .. }
                | Offer::ForcePush { .. }
                | Offer::DeleteRemoteBranch { .. }
                | Offer::Reset {
                    mode: ResetMode::Hard,
                    ..
                }
                | Offer::DeleteTag { .. }
                | Offer::RemoveRemote { .. }
                | Offer::RemoveWorktree { .. }
        )
    }

    /// It touches a protected branch: confirmed a second time.
    pub fn needs_second_confirmation(&self) -> bool {
        matches!(
            self,
            Offer::DeleteBranch {
                protected: true,
                ..
            } | Offer::DeleteRemoteBranch {
                protected: true,
                ..
            }
        )
    }

    /// Git may refuse it for reasons Canopy can't see beforehand (a conflict, a rejected push, a
    /// branch that isn't merged). Anything else must work whenever it's offered: the simulation
    /// fails if it doesn't.
    pub fn may_refuse(&self, facts: &RepoFacts) -> bool {
        let dirty = !facts.status.entries.is_empty();
        // Aborting resets the index, and git won't throw away unstaged changes on the way (found
        // by the simulation: a cherry-pick with a file staged and then edited again can't abort).
        let unstaged = facts.status.entries.iter().any(
            |e| matches!(e, FileEntry::Changed { unstaged, .. } if *unstaged != Change::Unmodified),
        );
        match self {
            Offer::Abort(_) => unstaged,
            // Changes in the way.
            Offer::Pull
            | Offer::Switch { .. }
            | Offer::CheckOut { .. }
            | Offer::BranchFrom { .. }
            | Offer::TrackRemote { .. } => dirty,
            Offer::Discard { .. }
            | Offer::DiscardHunk { .. }
            | Offer::StashChanges { .. }
            | Offer::Amend { .. }
            | Offer::TakeSide { .. }
            | Offer::DropStash { .. }
            | Offer::RenameBranch { .. }
            | Offer::AddWorktree { .. }
            | Offer::Reset { .. }
            | Offer::CreateTag { .. }
            | Offer::DeleteTag { .. }
            | Offer::AddRemote { .. }
            | Offer::SetRemoteUrl { .. }
            | Offer::RenameRemote { .. }
            | Offer::RemoveRemote { .. }
            | Offer::PruneWorktrees
            | Offer::InitRepo { .. } => false,
            Offer::Undo(restore) => restore.may_refuse(),
            Offer::Continue(_)
            | Offer::ApplyStash { .. }
            | Offer::PopStash { .. }
            | Offer::Merge { .. }
            | Offer::RebaseOnto { .. }
            | Offer::Revert { .. }
            | Offer::CherryPick { .. }
            | Offer::Push { .. }
            | Offer::ForcePush { .. }
            | Offer::PullRebase
            | Offer::Fetch
            | Offer::DeleteRemoteBranch { .. }
            | Offer::PushTag { .. }
            | Offer::DeleteBranch { .. }
            | Offer::RemoveWorktree { .. }
            | Offer::CloneRepo { .. } => true,
        }
    }

    /// Whether the working tree is saved (`git stash create`, pinned under `refs/canopy/undo/`)
    /// before it runs, so its undo can put the changes back.
    pub fn saves_worktree(&self) -> bool {
        matches!(
            self,
            Offer::Reset {
                mode: ResetMode::Hard,
                ..
            }
        )
    }

    /// The commands it runs, in order. `pin` is the ref this run may keep things under for its
    /// undo (`refs/canopy/undo/<id>`).
    pub fn steps(&self, pin: &str) -> Vec<Step> {
        let stash = |index: u32| Some(Revision::new(format!("stash@{{{index}}}")));
        let rev = |id: &CommitId| Some(Revision::new(id.as_str()));
        match self {
            Offer::Continue(Operation::Merging) => vec![step(MergeContinue::default())],
            Offer::Continue(Operation::Rebasing { .. }) => vec![step(RebaseContinue::default())],
            Offer::Continue(Operation::CherryPicking) => vec![step(CherryPickContinue::default())],
            Offer::Continue(Operation::Reverting) => vec![step(RevertContinue::default())],
            Offer::Continue(Operation::Bisecting) | Offer::Abort(Operation::Bisecting) => {
                vec![step(BisectReset::default())]
            }
            Offer::Abort(Operation::Merging) => vec![step(MergeAbort::default())],
            Offer::Abort(Operation::Rebasing { .. }) => vec![step(RebaseAbort::default())],
            Offer::Abort(Operation::CherryPicking) => vec![step(CherryPickAbort::default())],
            Offer::Abort(Operation::Reverting) => vec![step(RevertAbort::default())],
            // A stash of just these files removes their changes; it's then kept under the pin
            // and taken off the stash list, so the list shows only the user's own stashes.
            Offer::Discard { paths, .. } => vec![
                step(StashPush {
                    include_untracked: !crate::plants::planted(
                        crate::plants::Plant::DiscardLeavesUntracked,
                    ),
                    message: Some("Canopy: discarded".into()),
                    paths: paths.clone(),
                }),
                step(UpdateRef {
                    name: Some(pin.to_owned()),
                    value: stash(0),
                }),
                step(StashDrop { stash: stash(0) }),
            ],
            Offer::DiscardHunk { patch, .. } => vec![Step {
                command: ApplyPatch {
                    cached: false,
                    reverse: true,
                }
                .into(),
                input: Some(patch.clone()),
            }],
            Offer::StashChanges { message, untracked } => vec![step(StashPush {
                include_untracked: *untracked,
                message: message.clone(),
                paths: Vec::new(),
            })],
            Offer::Amend { message } => vec![Step {
                command: CommitAmend::default().into(),
                input: Some(message.clone()),
            }],
            Offer::TakeSide { path, ours } => vec![
                step(CheckoutSide {
                    ours: *ours,
                    theirs: !*ours,
                    paths: vec![path.clone()],
                }),
                step(Stage {
                    all: false,
                    paths: vec![path.clone()],
                }),
            ],
            Offer::ApplyStash { index } => vec![step(StashApply {
                stash: stash(*index),
            })],
            Offer::PopStash { index } => vec![step(StashPop {
                stash: stash(*index),
            })],
            Offer::DropStash { index, .. } => vec![step(StashDrop {
                stash: stash(*index),
            })],
            Offer::Switch { branch } => vec![step(Switch {
                branch: Some(branch.clone()),
            })],
            Offer::Merge { branch } => vec![step(Merge {
                from: Some(branch.clone().into()),
            })],
            Offer::RebaseOnto { branch } => vec![step(Rebase {
                onto: Some(branch.clone().into()),
            })],
            Offer::RenameBranch { from, to } => vec![step(BranchRename {
                old: Some(from.clone()),
                new: Some(to.clone()),
            })],
            Offer::DeleteBranch { branch, .. } => vec![step(BranchDelete {
                force: false,
                name: Some(branch.clone()),
            })],
            Offer::BranchFrom { commit, name } => vec![step(SwitchCreate {
                name: Some(name.clone()),
                start: rev(commit),
            })],
            Offer::TrackRemote { remote, branch } => vec![step(SwitchTrack {
                remote_branch: Some(format!("{remote}/{branch}")),
            })],
            Offer::AddWorktree { branch, path } => vec![step(WorktreeAdd {
                path: Some(path.clone()),
                branch: Some(branch.clone()),
            })],
            Offer::Push {
                branch,
                remote,
                set_upstream,
            } => vec![step(Push {
                set_upstream: *set_upstream,
                remote: Some(remote.clone()),
                branch: Some(branch.clone()),
                ..Push::default()
            })],
            Offer::ForcePush { branch, remote, .. } => vec![step(Push {
                force_with_lease: true,
                remote: Some(remote.clone()),
                branch: Some(branch.clone()),
                ..Push::default()
            })],
            Offer::Fetch => vec![step(Fetch {
                all: true,
                prune: true,
                remote: None,
            })],
            Offer::Pull => vec![step(Pull::default())],
            Offer::PullRebase => vec![step(PullRebase::default())],
            Offer::DeleteRemoteBranch { remote, branch, .. } => vec![step(Push {
                delete: true,
                remote: Some(remote.clone()),
                branch: Some(branch.clone()),
                ..Push::default()
            })],
            Offer::Revert { commit } => vec![step(Revert {
                commit: rev(commit),
            })],
            Offer::CherryPick { commit } => vec![step(CherryPick {
                commit: rev(commit),
            })],
            Offer::CheckOut { commit } => vec![step(SwitchDetach {
                commit: rev(commit),
            })],
            Offer::Reset { commit, mode } => vec![step(Reset {
                soft: *mode == ResetMode::Soft,
                hard: *mode == ResetMode::Hard,
                keep: false,
                commit: rev(commit),
            })],
            Offer::CreateTag {
                name,
                commit,
                message,
            } => vec![step(TagCreate {
                message: message.clone(),
                name: Some(name.clone()),
                commit: rev(commit),
            })],
            Offer::DeleteTag { name, .. } => vec![step(TagDelete {
                name: Some(name.clone()),
            })],
            Offer::PushTag { name, remote } => vec![step(Push {
                remote: Some(remote.clone()),
                refspec: Some(format!("refs/tags/{name}")),
                ..Push::default()
            })],
            Offer::AddRemote { name, url } => vec![step(RemoteAdd {
                name: Some(name.clone()),
                url: Some(url.clone()),
            })],
            Offer::SetRemoteUrl { name, url, .. } => vec![step(RemoteSetUrl {
                name: Some(name.clone()),
                url: Some(url.clone()),
            })],
            Offer::RenameRemote { from, to } => vec![step(RemoteRename {
                old: Some(from.clone()),
                new: Some(to.clone()),
            })],
            Offer::RemoveRemote { name, .. } => vec![step(RemoteRemove {
                name: Some(name.clone()),
            })],
            Offer::RemoveWorktree { path, .. } => vec![step(WorktreeRemove {
                path: Some(path.clone()),
            })],
            Offer::PruneWorktrees => vec![step(WorktreePrune::default())],
            Offer::CloneRepo { from, folder } => vec![step(CloneRepo {
                from: Some(from.clone()),
                folder: Some(folder.clone()),
            })],
            Offer::InitRepo { folder } => vec![step(InitRepo {
                folder: Some(folder.clone()),
            })],
            // Undoing also lets go of what was kept for it.
            Offer::Undo(restore) => {
                let mut steps = restore.steps();
                if let Some(pin) = restore.pin() {
                    steps.push(step(DeleteRef {
                        name: Some(pin.to_owned()),
                    }));
                }
                steps
            }
        }
    }

    /// What puts back what it changed, given what was true just before it ran. `None` when there
    /// is nothing to undo, or no way to.
    pub fn undo(&self, before: &Before) -> Option<Restore> {
        let head = || before.head.clone();
        match self {
            Offer::DropStash {
                commit, message, ..
            } => Some(Restore::StoreStash {
                commit: commit.clone(),
                message: message.clone(),
            }),
            Offer::DeleteBranch { branch, commit, .. } => Some(Restore::CreateBranch {
                branch: branch.clone(),
                commit: commit.clone(),
            }),
            // Everything: the whole stash goes back, staged as it was.
            Offer::Discard { paths, .. } if paths.is_empty() => Some(Restore::ApplySaved {
                pin: before.pin.clone(),
            }),
            // Some files: only those, from the stash's parts. Applying the whole stash would also
            // re-apply everything else that was staged, which is still staged (found by the
            // simulation: a stash of one file records the whole index).
            Offer::Discard { paths, untracked } => Some(Restore::RestorePaths {
                pin: before.pin.clone(),
                paths: paths.clone(),
                untracked: *untracked,
            }),
            Offer::DiscardHunk { patch, .. } => Some(Restore::ReapplyPatch {
                patch: patch.clone(),
            }),
            Offer::Amend { .. } => head().map(|previous| Restore::UnAmend { previous }),
            Offer::Reset {
                mode: ResetMode::Hard,
                ..
            } => head().map(|to| Restore::MoveHead {
                to,
                saved: before.saved.as_ref().map(|_| before.pin.clone()),
            }),
            Offer::Reset { mode, .. } => head().map(|to| Restore::ResetBack {
                to,
                soft: *mode == ResetMode::Soft,
            }),
            // Anything that moves the current branch: put it back where it was.
            Offer::Merge { .. }
            | Offer::RebaseOnto { .. }
            | Offer::Pull
            | Offer::PullRebase
            | Offer::Revert { .. }
            | Offer::CherryPick { .. } => head().map(|to| Restore::MoveHead { to, saved: None }),
            Offer::RenameBranch { from, to } => Some(Restore::RenameBranch {
                from: to.clone(),
                to: from.clone(),
            }),
            Offer::ForcePush {
                branch,
                remote,
                was,
            } => Some(Restore::PushBranch {
                remote: remote.clone(),
                branch: branch.clone(),
                commit: was.clone(),
                force: true,
            }),
            Offer::DeleteRemoteBranch {
                remote,
                branch,
                commit,
                ..
            } => Some(Restore::PushBranch {
                remote: remote.clone(),
                branch: branch.clone(),
                commit: commit.clone(),
                force: false,
            }),
            Offer::DeleteTag {
                name,
                commit,
                message,
            } => Some(Restore::CreateTag {
                name: name.clone(),
                commit: commit.clone(),
                message: message.clone(),
            }),
            Offer::SetRemoteUrl { name, was, .. } => Some(Restore::SetRemoteUrl {
                name: name.clone(),
                url: was.clone(),
            }),
            Offer::RenameRemote { from, to } => Some(Restore::RenameRemote {
                from: to.clone(),
                to: from.clone(),
            }),
            Offer::RemoveRemote { name, url } => Some(Restore::AddRemote {
                name: name.clone(),
                url: url.clone(),
            }),
            Offer::RemoveWorktree {
                path,
                branch: Some(branch),
            } => Some(Restore::AddWorktree {
                path: path.clone(),
                branch: branch.clone(),
            }),
            _ => None,
        }
    }

    /// Where its commands run: the repository, or (for a clone or a new repository) the root.
    pub fn runs_in_root(&self) -> bool {
        matches!(self, Offer::CloneRepo { .. } | Offer::InitRepo { .. })
    }
}

impl Operation {
    /// The operation's name in a sentence: "Abort merge".
    pub fn word(self) -> &'static str {
        match self {
            Operation::Merging => "merge",
            Operation::Rebasing { .. } => "rebase",
            Operation::CherryPicking => "cherry-pick",
            Operation::Reverting => "revert",
            Operation::Bisecting => "bisect",
        }
    }
}

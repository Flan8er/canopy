//! Undo: what puts back what an offer changed. A `Restore` is plain data (it's kept on disk in the
//! undo journal), made by `Offer::undo` from what was true just before the offer ran. Anything git
//! would otherwise clean up (discarded changes, the working tree before a hard reset) is kept under
//! [`UNDO_REFS`] until the journal forgets it.

use std::path::PathBuf;

use git_cli::prelude::*;
use serde::{Deserialize, Serialize};

use super::{Step, step};
use crate::plants::{Plant, planted};
use crate::repo::operation;

/// Where Canopy keeps what an undo needs, one ref per journal entry: `refs/canopy/undo/<id>`.
pub const UNDO_REFS: &str = "refs/canopy/undo/";

/// What was true just before an offer ran.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Before {
    /// The commit HEAD was on.
    pub head: Option<CommitId>,
    /// The uncommitted changes, saved by `git stash create` (offers that `saves_worktree`).
    pub saved: Option<CommitId>,
    /// The ref this run may keep things under (`refs/canopy/undo/<id>`).
    pub pin: String,
}

/// How to put something back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Restore {
    /// Put a dropped stash back on the list.
    StoreStash {
        commit: CommitId,
        message: String,
    },
    /// Make a deleted branch again, where it was.
    CreateBranch {
        branch: BranchName,
        commit: CommitId,
    },
    /// Move the current branch back to `to`, keeping every uncommitted edit (refused if one would be
    /// lost), though staged edits come back unstaged; then, if the changes from before were saved
    /// under a pin, apply them again, staged as they were.
    MoveHead {
        to: CommitId,
        saved: Option<String>,
    },
    /// Undo a reset that kept the changes, with the reset that mirrors it: `soft` puts the branch
    /// back and keeps everything exactly; otherwise (mixed) every edit is kept, staged ones come
    /// back unstaged. (`reset --keep` would refuse: the kept changes are what it would overwrite.)
    ResetBack {
        to: CommitId,
        soft: bool,
    },
    /// Apply discarded changes again (kept under a pin).
    ApplySaved {
        pin: String,
    },
    /// Put some discarded files back from the stash kept under a pin: each file's staged and
    /// unstaged versions, and nothing else.
    RestorePaths {
        pin: String,
        paths: Vec<FilePath>,
        untracked: bool,
    },
    /// Apply a discarded hunk again.
    ReapplyPatch {
        patch: String,
    },
    /// Undo an amend: back to the commit before it, with its changes staged.
    UnAmend {
        previous: CommitId,
    },
    RenameBranch {
        from: BranchName,
        to: BranchName,
    },
    /// Put a remote branch back at a commit (after deleting or force-pushing it).
    PushBranch {
        remote: RemoteName,
        branch: BranchName,
        commit: CommitId,
        force: bool,
    },
    CreateTag {
        name: TagName,
        commit: CommitId,
        message: Option<String>,
    },
    AddRemote {
        name: RemoteName,
        url: String,
    },
    SetRemoteUrl {
        name: RemoteName,
        url: String,
    },
    RenameRemote {
        from: RemoteName,
        to: RemoteName,
    },
    AddWorktree {
        path: PathBuf,
        branch: BranchName,
    },
}

impl Restore {
    /// The commands that put it back.
    pub fn steps(&self) -> Vec<Step> {
        let rev = |id: &CommitId| Some(Revision::new(id.as_str()));
        match self {
            Restore::StoreStash { commit, message } => vec![step(StashStore {
                message: Some(message.clone()),
                commit: rev(commit),
            })],
            Restore::CreateBranch { branch, commit } => vec![step(BranchCreate {
                name: Some(branch.clone()),
                start: rev(commit),
            })],
            Restore::MoveHead { to, saved } => {
                let mut steps = vec![step(Reset {
                    keep: true,
                    commit: rev(to),
                    ..Reset::default()
                })];
                if let Some(pin) = saved
                    .as_ref()
                    .filter(|_| !planted(Plant::UndoSkipsSavedChanges))
                {
                    steps.push(step(StashApply {
                        stash: Some(Revision::new(pin.as_str())),
                    }));
                }
                steps
            }
            // A stash commit's parts: `^2` the index, `^3` the untracked files, itself the folder.
            Restore::RestorePaths {
                pin,
                paths,
                untracked: true,
            } => vec![step(RestoreFrom {
                source: Some(Revision::new(format!("{pin}^3"))),
                worktree: true,
                paths: paths.clone(),
                ..RestoreFrom::default()
            })],
            Restore::RestorePaths { pin, paths, .. } => vec![
                step(RestoreFrom {
                    source: Some(Revision::new(format!("{pin}^2"))),
                    staged: true,
                    worktree: true,
                    paths: paths.clone(),
                }),
                step(RestoreFrom {
                    source: Some(Revision::new(pin.as_str())),
                    worktree: true,
                    paths: paths.clone(),
                    ..RestoreFrom::default()
                }),
            ],
            Restore::ApplySaved { pin } => vec![step(StashApply {
                stash: Some(Revision::new(pin.as_str())),
            })],
            Restore::ReapplyPatch { patch } => vec![Step {
                command: ApplyPatch {
                    cached: false,
                    reverse: false,
                }
                .into(),
                input: Some(patch.clone()),
            }],
            Restore::ResetBack { to, soft } => vec![step(Reset {
                soft: *soft,
                commit: rev(to),
                ..Reset::default()
            })],
            Restore::UnAmend { previous } => vec![step(Reset {
                soft: true,
                commit: rev(previous),
                ..Reset::default()
            })],
            Restore::RenameBranch { from, to } => vec![step(BranchRename {
                old: Some(from.clone()),
                new: Some(to.clone()),
            })],
            Restore::PushBranch {
                remote,
                branch,
                commit,
                force,
            } => vec![step(Push {
                force_with_lease: *force,
                remote: Some(remote.clone()),
                refspec: Some(format!("{commit}:refs/heads/{branch}")),
                ..Push::default()
            })],
            Restore::CreateTag {
                name,
                commit,
                message,
            } => vec![step(TagCreate {
                message: message.clone(),
                name: Some(name.clone()),
                commit: rev(commit),
            })],
            Restore::AddRemote { name, url } => vec![step(RemoteAdd {
                name: Some(name.clone()),
                url: Some(url.clone()),
            })],
            Restore::SetRemoteUrl { name, url } => vec![step(RemoteSetUrl {
                name: Some(name.clone()),
                url: Some(url.clone()),
            })],
            Restore::RenameRemote { from, to } => vec![step(RemoteRename {
                old: Some(from.clone()),
                new: Some(to.clone()),
            })],
            Restore::AddWorktree { path, branch } => vec![step(WorktreeAdd {
                path: Some(path.clone()),
                branch: Some(branch.clone()),
            })],
        }
    }

    /// The pin it reads from, which can be let go once it has run.
    pub fn pin(&self) -> Option<&str> {
        match self {
            Restore::MoveHead { saved, .. } => saved.as_deref(),
            Restore::ApplySaved { pin } | Restore::RestorePaths { pin, .. } => Some(pin),
            _ => None,
        }
    }

    /// Git may refuse it: changes made since may be in the way, or the remote may have moved.
    pub fn may_refuse(&self) -> bool {
        matches!(
            self,
            Restore::MoveHead { .. }
                | Restore::ApplySaved { .. }
                | Restore::RestorePaths { .. }
                | Restore::ReapplyPatch { .. }
                | Restore::PushBranch { .. }
                | Restore::AddWorktree { .. }
        )
    }

    /// Whether it still makes sense: nothing has happened since that it would trample. `head_after`
    /// is where HEAD was when the undone offer finished.
    pub fn applies(&self, facts: &RepoFacts, head_after: Option<&CommitId>) -> bool {
        let busy = operation(&facts.markers).is_some();
        let has_branch = |name: &BranchName| facts.branches.iter().any(|b| &b.name == name);
        let has_remote = |name: &RemoteName| facts.remotes.iter().any(|r| &r.name == name);
        match self {
            Restore::StoreStash { commit, .. } => {
                !facts.stashes.iter().any(|s| &s.commit == commit)
            }
            Restore::CreateBranch { branch, .. } => !has_branch(branch),
            // Only while HEAD is where the undone offer left it: undoing after more commits would
            // take those away too.
            Restore::MoveHead { .. } | Restore::ResetBack { .. } | Restore::UnAmend { .. } => {
                !busy && head_after.is_some() && facts.status.head.commit.as_ref() == head_after
            }
            // A stash won't apply over a conflict; a patch applies whenever its lines are there.
            Restore::ApplySaved { .. } | Restore::RestorePaths { .. } => !busy,
            Restore::ReapplyPatch { .. } => true,
            Restore::RenameBranch { from, to } => has_branch(from) && !has_branch(to),
            Restore::PushBranch { remote, .. } => has_remote(remote),
            Restore::CreateTag { name, .. } => !facts.tags.iter().any(|t| &t.name == name),
            Restore::AddRemote { name, .. } => !has_remote(name),
            Restore::SetRemoteUrl { name, .. } => has_remote(name),
            Restore::RenameRemote { from, to } => has_remote(from) && !has_remote(to),
            Restore::AddWorktree { path, branch } => {
                has_branch(branch)
                    && !facts
                        .worktrees
                        .iter()
                        .any(|w| &w.path == path || w.branch.as_ref() == Some(branch))
            }
        }
    }
}

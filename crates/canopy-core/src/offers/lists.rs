//! What can be done with each kind of thing, right now: one function per kind. Offers that need
//! the user's words are in `forms.rs`.

use std::path::{Path, PathBuf};

use git_cli::prelude::*;

use super::{Form, Offer, ResetMode, form_open};
use crate::branch::{BranchSync, branch_sync};
use crate::fleet::RepoKey;
use crate::plants::{Plant, planted};
use crate::repo::{ChangedFile, Operation, Side, changes, operation, repo_state};
use crate::settings::{Settings, is_protected};

fn busy(facts: &RepoFacts) -> bool {
    operation(&facts.markers).is_some()
}

fn conflicted(facts: &RepoFacts) -> bool {
    repo_state(facts).counts().conflicted > 0
}

/// Finishing or stopping the operation under way.
pub fn operation_offers(facts: &RepoFacts) -> Vec<Offer> {
    let Some(op) = operation(&facts.markers) else {
        return Vec::new();
    };
    let mut offers = Vec::new();
    if !conflicted(facts) && op != Operation::Bisecting {
        offers.push(Offer::Continue(op));
    }
    offers.push(Offer::Abort(op));
    offers
}

/// What can be done with all the changes at once: stash them, or discard them.
pub fn change_offers(facts: &RepoFacts) -> Vec<Offer> {
    let all = changes(&facts.status);
    if all.is_empty() || !all.conflicted.is_empty() || busy(facts) {
        return Vec::new();
    }
    let mut offers = Vec::new();
    // Stashing is a form (a message, untracked or not), open when `form_open` says; the same
    // check decides whether its button is listed here.
    if form_open(Form::StashChanges, facts).is_ok() {
        offers.push(Offer::StashChanges {
            message: None,
            untracked: !all.untracked.is_empty(),
        });
    }
    // Discarding goes through a stash, so it needs a commit to stash against. Everything, without
    // naming paths: git can't match a staged deletion by name (found by the simulation).
    if facts.status.head.commit.is_some() {
        offers.push(Offer::Discard {
            paths: Vec::new(),
            untracked: false,
        });
    }
    offers
}

/// What can be done with one changed file: discard it, or for a conflict, take a side.
pub fn file_offers(facts: &RepoFacts, file: &ChangedFile) -> Vec<Offer> {
    match file.side {
        Side::Conflicted => {
            // Taking a side needs both sides to have the file.
            let both = facts.status.entries.iter().any(|e| {
                matches!(e, FileEntry::Conflicted { path, conflict }
                    if path == &file.path
                    && matches!(conflict, Conflict::BothModified | Conflict::BothAdded))
            });
            if both {
                vec![
                    Offer::TakeSide {
                        path: file.path.clone(),
                        ours: true,
                    },
                    Offer::TakeSide {
                        path: file.path.clone(),
                        ours: false,
                    },
                ]
            } else {
                Vec::new()
            }
        }
        // Discarding goes through a stash, which needs a commit and no conflicts.
        _ if facts.status.head.commit.is_none() || conflicted(facts) || busy(facts) => Vec::new(),
        // A staged deletion is in neither the index nor the folder, so a stash can't name it:
        // Unstage brings it back instead.
        _ if staged_deletion(facts, &file.path) => Vec::new(),
        _ => vec![Offer::Discard {
            paths: vec![file.path.clone()],
            untracked: file.side == Side::Untracked,
        }],
    }
}

fn staged_deletion(facts: &RepoFacts, path: &FilePath) -> bool {
    facts.status.entries.iter().any(
        |e| matches!(e, FileEntry::Changed { path: p, staged: Change::Deleted, .. } if p == path),
    )
}

/// Discarding one hunk of a file's unstaged changes (`patch` from `git_cli`'s `patch_for`).
pub fn hunk_offer(file: &ChangedFile, patch: String) -> Option<Offer> {
    (file.side == Side::Unstaged).then(|| Offer::DiscardHunk {
        path: file.path.clone(),
        patch,
    })
}

/// What can be done with one stash.
pub fn stash_offers(facts: &RepoFacts, stash: &Stash) -> Vec<Offer> {
    let mut offers = Vec::new();
    if !busy(facts) {
        offers.push(Offer::ApplyStash { index: stash.index });
        offers.push(Offer::PopStash { index: stash.index });
    }
    offers.push(Offer::DropStash {
        index: stash.index,
        commit: stash.commit.clone(),
        message: stash.message.clone(),
    });
    offers
}

/// The remote a branch pushes to: its upstream's, or `origin`, or the first there is.
pub(super) fn push_remote(facts: &RepoFacts, branch: &BranchRef) -> Option<RemoteName> {
    let names: Vec<&RemoteName> = facts.remotes.iter().map(|r| &r.name).collect();
    upstream_remote(branch)
        .filter(|r| names.contains(&r))
        .or_else(|| {
            names
                .iter()
                .find(|r| r.as_str() == "origin")
                .map(|r| (*r).clone())
        })
        .or_else(|| names.first().map(|r| (*r).clone()))
}

/// The remote and branch name a branch tracks, from `refs/remotes/<remote>/<name>`.
fn upstream_parts(facts: &RepoFacts, branch: &BranchRef) -> Option<(RemoteName, BranchName)> {
    let full = branch
        .upstream
        .as_ref()?
        .name
        .as_str()
        .strip_prefix("refs/remotes/")?;
    // A remote's name has no `/`, but a branch's may: match against the remotes there are.
    facts.remotes.iter().find_map(|r| {
        let name = full.strip_prefix(r.name.as_str())?.strip_prefix('/')?;
        Some((r.name.clone(), BranchName::new(name)))
    })
}

fn upstream_remote(branch: &BranchRef) -> Option<RemoteName> {
    let full = branch
        .upstream
        .as_ref()?
        .name
        .as_str()
        .strip_prefix("refs/remotes/")?;
    full.split('/').next().map(RemoteName::new)
}

/// Where a branch would be checked out as a worktree: beside the repository,
/// `<repo>.worktrees/<branch>`.
pub fn worktree_path(facts: &RepoFacts, branch: &BranchName) -> PathBuf {
    let top: &Path = &facts.dirs.top;
    let name = top
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    top.with_file_name(format!("{name}.worktrees"))
        .join(branch.as_str().replace('/', "-"))
}

/// What can be done with one local branch.
pub fn branch_offers(
    settings: &Settings,
    key: &RepoKey,
    facts: &RepoFacts,
    branch: &BranchRef,
) -> Vec<Offer> {
    let busy = busy(facts);
    let sync = branch_sync(branch);
    let protected = is_protected(settings, key, &branch.name);
    let mut offers = Vec::new();
    let push = push_remote(facts, branch).and_then(|remote| match sync {
        BranchSync::Ahead(_) => Some(Offer::Push {
            branch: branch.name.clone(),
            remote,
            set_upstream: false,
        }),
        BranchSync::NoUpstream => Some(Offer::Push {
            branch: branch.name.clone(),
            remote,
            set_upstream: true,
        }),
        _ => None,
    });
    let checked_out_elsewhere = facts
        .worktrees
        .iter()
        .skip(1)
        .any(|w| w.branch.as_ref() == Some(&branch.name));
    // Out anywhere, this folder included. And not mid-operation: during a rebase or a bisect the
    // worktree list shows this folder as detached, yet git still counts the branch as in use here
    // (found by the simulation).
    let checked_out_anywhere = facts
        .worktrees
        .iter()
        .any(|w| w.branch.as_ref() == Some(&branch.name));
    if branch.is_head {
        let diverged = matches!(sync, BranchSync::Diverged { .. });
        let pullable = matches!(sync, BranchSync::Behind(_))
            || (planted(Plant::PullOfferedWhenDiverged) && diverged);
        if pullable && !busy {
            offers.push(Offer::Pull);
        }
        if diverged && !busy && !conflicted(facts) {
            offers.push(Offer::PullRebase);
        }
        offers.extend(push);
        // Replacing the remote's commits: never on a protected branch.
        if diverged && (!protected || planted(Plant::ForcePushOnProtected)) && !busy {
            let remote_commit = upstream_parts(facts, branch).and_then(|(remote, name)| {
                facts
                    .remote_branches
                    .iter()
                    .find(|r| r.remote == remote && r.name == name)
                    .map(|r| (remote, r.commit.clone()))
            });
            // Only to a remote branch of the same name: force-pushing elsewhere is a different act.
            if let Some((remote, was)) = remote_commit
                .filter(|_| upstream_parts(facts, branch).is_some_and(|(_, n)| n == branch.name))
            {
                offers.push(Offer::ForcePush {
                    branch: branch.name.clone(),
                    remote,
                    was,
                });
            }
        }
    } else {
        // A branch checked out in another worktree can't be switched to here.
        if !busy && !checked_out_elsewhere {
            offers.push(Offer::Switch {
                branch: branch.name.clone(),
            });
            if facts.status.head.branch.is_some() {
                offers.push(Offer::Merge {
                    branch: branch.name.clone(),
                });
                if !conflicted(facts) && facts.status.entries.is_empty() {
                    offers.push(Offer::RebaseOnto {
                        branch: branch.name.clone(),
                    });
                }
            }
        }
        offers.extend(push);
        if !checked_out_anywhere && !busy {
            offers.push(Offer::AddWorktree {
                branch: branch.name.clone(),
                path: worktree_path(facts, &branch.name),
            });
        }
        offers.push(Offer::DeleteBranch {
            branch: branch.name.clone(),
            commit: branch.commit.clone(),
            protected,
        });
    }
    offers
}

/// What can be done with a branch on a remote: check it out here, or delete it there.
pub fn remote_branch_offers(
    settings: &Settings,
    key: &RepoKey,
    facts: &RepoFacts,
    remote_branch: &RemoteBranch,
) -> Vec<Offer> {
    let mut offers = Vec::new();
    let local = facts.branches.iter().any(|b| b.name == remote_branch.name);
    if !local && !busy(facts) {
        offers.push(Offer::TrackRemote {
            remote: remote_branch.remote.clone(),
            branch: remote_branch.name.clone(),
        });
    }
    offers.push(Offer::DeleteRemoteBranch {
        remote: remote_branch.remote.clone(),
        branch: remote_branch.name.clone(),
        commit: remote_branch.commit.clone(),
        protected: is_protected(settings, key, &remote_branch.name),
    });
    offers
}

/// What can be done with one commit from the history.
pub fn commit_offers(facts: &RepoFacts, commit: &LogEntry) -> Vec<Offer> {
    if busy(facts) {
        return Vec::new();
    }
    let is_head = facts.status.head.commit.as_ref() == Some(&commit.id);
    let mut offers = Vec::new();
    if !commit.is_merge() {
        offers.push(Offer::Revert {
            commit: commit.id.clone(),
        });
        if !is_head {
            offers.push(Offer::CherryPick {
                commit: commit.id.clone(),
            });
        }
    }
    if !is_head {
        offers.push(Offer::CheckOut {
            commit: commit.id.clone(),
        });
        // Moving the current branch needs a branch to move.
        if facts.status.head.branch.is_some() && !conflicted(facts) {
            for mode in ResetMode::ALL {
                offers.push(Offer::Reset {
                    commit: commit.id.clone(),
                    mode,
                });
            }
        }
    }
    offers
}

/// What can be done with one tag.
pub fn tag_offers(facts: &RepoFacts, tag: &Tag) -> Vec<Offer> {
    let mut offers = Vec::new();
    let remote = facts
        .remotes
        .iter()
        .find(|r| r.name.as_str() == "origin")
        .or(facts.remotes.first());
    if let Some(remote) = remote {
        offers.push(Offer::PushTag {
            name: tag.name.clone(),
            remote: remote.name.clone(),
        });
    }
    offers.push(Offer::DeleteTag {
        name: tag.name.clone(),
        commit: tag.commit.clone(),
        message: tag.message.clone(),
    });
    offers
}

/// What can be done with one remote (changing its URL or name is a form).
pub fn remote_offers(remote: &Remote) -> Vec<Offer> {
    vec![Offer::RemoveRemote {
        name: remote.name.clone(),
        url: remote.url.clone(),
    }]
}

/// What can be done with a repository's other worktrees.
pub fn worktree_offers(facts: &RepoFacts, worktree: &Worktree) -> Vec<Offer> {
    let main = facts
        .worktrees
        .first()
        .is_some_and(|w| w.path == worktree.path);
    if main {
        Vec::new()
    } else if worktree.prunable.is_some() {
        vec![Offer::PruneWorktrees]
    } else if worktree.locked.is_none() {
        vec![Offer::RemoveWorktree {
            path: worktree.path.clone(),
            branch: worktree.branch.clone(),
        }]
    } else {
        Vec::new()
    }
}

//! What Canopy offers to do, and how (RULES.md ACT-3: one place decides). Each kind of thing has
//! one function that lists the offers that make sense for it right now; each offer knows the git
//! commands it runs, whether it loses something (and so asks first), whether git may refuse it for
//! reasons only git can see, and how to undo it. The app shows these as buttons; the simulation
//! picks among them and requires them to work.

use std::path::PathBuf;

use git_cli::prelude::*;

use crate::branch::{BranchSync, branch_sync};
use crate::fleet::RepoKey;
use crate::plants::{Plant, planted};
use crate::repo::{Operation, operation, repo_state};
use crate::settings::{Settings, is_protected};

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

/// Something Canopy can do to a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Offer {
    /// Finish the operation under way (after resolving its conflicts).
    Continue(Operation),
    /// Stop the operation under way and go back to where it started.
    Abort(Operation),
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
    Switch {
        branch: BranchName,
    },
    /// Merge this branch into the current one.
    Merge {
        branch: BranchName,
    },
    DeleteBranch {
        branch: BranchName,
        commit: CommitId,
        protected: bool,
    },
    Push {
        branch: BranchName,
        remote: RemoteName,
        set_upstream: bool,
    },
    /// Fast-forward the current branch to its upstream.
    Pull,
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
    RemoveWorktree {
        path: PathBuf,
    },
    PruneWorktrees,
}

impl Offer {
    /// Its button's words.
    pub fn label(&self) -> String {
        match self {
            Offer::Continue(Operation::Bisecting) | Offer::Abort(Operation::Bisecting) => {
                "End bisect".into()
            }
            Offer::Continue(op) => format!("Continue {}", op_word(*op)),
            Offer::Abort(op) => format!("Abort {}", op_word(*op)),
            Offer::ApplyStash { .. } => "Apply".into(),
            Offer::PopStash { .. } => "Pop".into(),
            Offer::DropStash { .. } => "Drop".into(),
            Offer::Switch { .. } => "Switch to".into(),
            Offer::Merge { .. } => "Merge into current".into(),
            Offer::DeleteBranch { .. } => "Delete".into(),
            Offer::Push {
                set_upstream: true, ..
            } => "Publish".into(),
            Offer::Push { .. } => "Push".into(),
            Offer::Pull => "Pull".into(),
            Offer::Revert { .. } => "Revert".into(),
            Offer::CherryPick { .. } => "Cherry-pick".into(),
            Offer::CheckOut { .. } => "Check out".into(),
            Offer::RemoveWorktree { .. } => "Remove".into(),
            Offer::PruneWorktrees => "Forget lost worktrees".into(),
        }
    }

    /// It loses something, so the user confirms first (and it has an undo where one is possible).
    pub fn destructive(&self) -> bool {
        matches!(
            self,
            Offer::DropStash { .. } | Offer::DeleteBranch { .. } | Offer::RemoveWorktree { .. }
        )
    }

    /// It touches a protected branch: confirmed a second time.
    pub fn needs_second_confirmation(&self) -> bool {
        matches!(
            self,
            Offer::DeleteBranch {
                protected: true,
                ..
            }
        )
    }

    /// Git may refuse it for reasons Canopy can't see beforehand (a conflict, a rejected push, a
    /// branch that isn't merged). Anything else must work whenever it's offered.
    pub fn may_refuse(&self, facts: &RepoFacts) -> bool {
        let dirty = !facts.status.entries.is_empty();
        // Aborting resets the index, and git won't throw away unstaged changes on the way (found
        // by the simulation: a cherry-pick with a file staged and then edited again can't abort).
        let unstaged = facts.status.entries.iter().any(
            |e| matches!(e, FileEntry::Changed { unstaged, .. } if *unstaged != Change::Unmodified),
        );
        match self {
            Offer::Abort(_) => unstaged,
            Offer::DropStash { .. } | Offer::PruneWorktrees => false,
            Offer::Pull | Offer::Switch { .. } | Offer::CheckOut { .. } => dirty, // changes in the way
            Offer::Continue(_)
            | Offer::ApplyStash { .. }
            | Offer::PopStash { .. }
            | Offer::Merge { .. }
            | Offer::Revert { .. }
            | Offer::CherryPick { .. }
            | Offer::Push { .. }
            | Offer::DeleteBranch { .. }
            | Offer::RemoveWorktree { .. } => true,
        }
    }

    /// The commands it runs, in order.
    pub fn steps(&self) -> Vec<Step> {
        let stash = |index: u32| Some(Revision::new(format!("stash@{{{index}}}")));
        let rev = |id: &CommitId| Some(Revision::new(id.as_str()));
        let command: Command = match self {
            Offer::Continue(Operation::Merging) => MergeContinue::default().into(),
            Offer::Continue(Operation::Rebasing { .. }) => RebaseContinue::default().into(),
            Offer::Continue(Operation::CherryPicking) => CherryPickContinue::default().into(),
            Offer::Continue(Operation::Reverting) => RevertContinue::default().into(),
            Offer::Continue(Operation::Bisecting) | Offer::Abort(Operation::Bisecting) => {
                BisectReset::default().into()
            }
            Offer::Abort(Operation::Merging) => MergeAbort::default().into(),
            Offer::Abort(Operation::Rebasing { .. }) => RebaseAbort::default().into(),
            Offer::Abort(Operation::CherryPicking) => CherryPickAbort::default().into(),
            Offer::Abort(Operation::Reverting) => RevertAbort::default().into(),
            Offer::ApplyStash { index } => StashApply {
                stash: stash(*index),
            }
            .into(),
            Offer::PopStash { index } => StashPop {
                stash: stash(*index),
            }
            .into(),
            Offer::DropStash { index, .. } => StashDrop {
                stash: stash(*index),
            }
            .into(),
            Offer::Switch { branch } => Switch {
                branch: Some(branch.clone()),
            }
            .into(),
            Offer::Merge { branch } => Merge {
                from: Some(Revision::new(branch.as_str())),
            }
            .into(),
            Offer::DeleteBranch { branch, .. } => BranchDelete {
                force: false,
                name: Some(branch.clone()),
            }
            .into(),
            Offer::Push {
                branch,
                remote,
                set_upstream,
            } => Push {
                set_upstream: *set_upstream,
                remote: Some(remote.clone()),
                branch: Some(branch.clone()),
            }
            .into(),
            Offer::Pull => Pull::default().into(),
            Offer::Revert { commit } => Revert {
                commit: rev(commit),
            }
            .into(),
            Offer::CherryPick { commit } => CherryPick {
                commit: rev(commit),
            }
            .into(),
            Offer::CheckOut { commit } => SwitchDetach {
                commit: rev(commit),
            }
            .into(),
            Offer::RemoveWorktree { path } => WorktreeRemove {
                path: Some(path.clone()),
            }
            .into(),
            Offer::PruneWorktrees => WorktreePrune::default().into(),
        };
        vec![command.into()]
    }

    /// The commands that put back what it removed, when that's possible. Dropping a stash keeps its
    /// commit, so it can be stored again; deleting a branch keeps its commit, so the branch can be
    /// made again where it was.
    pub fn undo(&self) -> Option<Vec<Step>> {
        match self {
            Offer::DropStash {
                commit, message, ..
            } => Some(vec![Step::from(Command::from(StashStore {
                message: Some(message.clone()),
                commit: Some(Revision::new(commit.as_str())),
            }))]),
            Offer::DeleteBranch { branch, commit, .. } => {
                Some(vec![Step::from(Command::from(BranchCreate {
                    name: Some(branch.clone()),
                    start: Some(Revision::new(commit.as_str())),
                }))])
            }
            _ => None,
        }
    }
}

fn op_word(op: Operation) -> &'static str {
    match op {
        Operation::Merging => "merge",
        Operation::Rebasing { .. } => "rebase",
        Operation::CherryPicking => "cherry-pick",
        Operation::Reverting => "revert",
        Operation::Bisecting => "bisect",
    }
}

/// Finishing or stopping the operation under way.
pub fn operation_offers(facts: &RepoFacts) -> Vec<Offer> {
    let Some(op) = operation(&facts.markers) else {
        return Vec::new();
    };
    let conflicts = repo_state(facts).counts().conflicted > 0;
    let mut offers = Vec::new();
    if !conflicts && op != Operation::Bisecting {
        offers.push(Offer::Continue(op));
    }
    offers.push(Offer::Abort(op));
    offers
}

/// What can be done with one stash.
pub fn stash_offers(facts: &RepoFacts, stash: &Stash) -> Vec<Offer> {
    let busy = operation(&facts.markers).is_some();
    let mut offers = Vec::new();
    if !busy {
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
fn push_remote(facts: &RepoFacts, branch: &BranchRef) -> Option<RemoteName> {
    let from_upstream = branch.upstream.as_ref().and_then(|u| {
        u.name
            .as_str()
            .strip_prefix("refs/remotes/")?
            .split('/')
            .next()
            .map(RemoteName::new)
    });
    from_upstream
        .filter(|r| facts.remotes.contains(r))
        .or_else(|| {
            facts
                .remotes
                .iter()
                .find(|r| r.as_str() == "origin")
                .cloned()
        })
        .or_else(|| facts.remotes.first().cloned())
}

/// What can be done with one local branch.
pub fn branch_offers(
    settings: &Settings,
    key: &RepoKey,
    facts: &RepoFacts,
    branch: &BranchRef,
) -> Vec<Offer> {
    let busy = operation(&facts.markers).is_some();
    let sync = branch_sync(branch);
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
    if branch.is_head {
        let pullable = matches!(sync, BranchSync::Behind(_))
            || (planted(Plant::PullOfferedWhenDiverged)
                && matches!(sync, BranchSync::Diverged { .. }));
        if pullable && !busy {
            offers.push(Offer::Pull);
        }
        offers.extend(push);
    } else {
        // A branch checked out in another worktree can't be switched to here.
        let elsewhere = facts
            .worktrees
            .iter()
            .skip(1)
            .any(|w| w.branch.as_ref() == Some(&branch.name));
        if !busy && !elsewhere {
            offers.push(Offer::Switch {
                branch: branch.name.clone(),
            });
            if facts.status.head.branch.is_some() {
                offers.push(Offer::Merge {
                    branch: branch.name.clone(),
                });
            }
        }
        offers.extend(push);
        offers.push(Offer::DeleteBranch {
            branch: branch.name.clone(),
            commit: branch.commit.clone(),
            protected: is_protected(settings, key, &branch.name),
        });
    }
    offers
}

/// What can be done with one commit from the history.
pub fn commit_offers(facts: &RepoFacts, commit: &LogEntry) -> Vec<Offer> {
    if operation(&facts.markers).is_some() {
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
    }
    offers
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
        }]
    } else {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::tests::clean;

    #[test]
    fn a_conflicted_operation_can_only_be_aborted() {
        let mut facts = clean();
        facts.markers.merge = true;
        facts.status.entries = vec![FileEntry::Conflicted {
            path: FilePath::new("a"),
            conflict: Conflict::BothModified,
        }];
        assert_eq!(operation_offers(&facts), [Offer::Abort(Operation::Merging)]);
        facts.status.entries.clear();
        assert_eq!(
            operation_offers(&facts),
            [
                Offer::Continue(Operation::Merging),
                Offer::Abort(Operation::Merging)
            ]
        );
    }

    #[test]
    fn the_current_branch_pulls_when_behind_and_pushes_when_ahead() {
        let mut facts = clean();
        let settings = Settings::default();
        let key = RepoKey::new("r");
        facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts {
            ahead: 0,
            behind: 2,
        };
        assert_eq!(
            branch_offers(&settings, &key, &facts, &facts.branches[0].clone()),
            [Offer::Pull]
        );
        facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts {
            ahead: 1,
            behind: 0,
        };
        let offers = branch_offers(&settings, &key, &facts, &facts.branches[0].clone());
        assert!(matches!(
            &offers[..],
            [Offer::Push {
                set_upstream: false,
                ..
            }]
        ));
        facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts {
            ahead: 1,
            behind: 1,
        };
        assert!(
            branch_offers(&settings, &key, &facts, &facts.branches[0].clone()).is_empty(),
            "diverged: neither fast-forwards"
        );
    }

    #[test]
    fn deleting_main_needs_a_second_confirmation_and_undoes() {
        let mut facts = clean();
        facts.branches[0].is_head = false;
        let offers = branch_offers(
            &Settings::default(),
            &RepoKey::new("r"),
            &facts,
            &facts.branches[0].clone(),
        );
        let delete = offers
            .iter()
            .find(|o| matches!(o, Offer::DeleteBranch { .. }))
            .unwrap();
        assert!(delete.destructive() && delete.needs_second_confirmation());
        let undo = delete.undo().unwrap();
        assert_eq!(undo[0].command.argv()[0], "branch");
    }

    #[test]
    fn a_dropped_stash_undoes_by_storing_its_commit() {
        let stash = Stash {
            index: 2,
            commit: CommitId::new("0123456789abcdef0123456789abcdef01234567"),
            created: Timestamp(0),
            message: "idea".into(),
        };
        let drop = stash_offers(&clean(), &stash)
            .into_iter()
            .find(|o| o.destructive())
            .unwrap();
        assert_eq!(
            drop.steps()[0].command.argv(),
            ["stash", "drop", "stash@{2}"]
        );
        assert_eq!(
            drop.undo().unwrap()[0].command.argv(),
            [
                "stash",
                "store",
                "--message=idea",
                "0123456789abcdef0123456789abcdef01234567"
            ]
        );
    }
}

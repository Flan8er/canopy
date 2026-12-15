//! Keeping a copy of the uncommitted changes, untracked files included, without changing them:
//! [`save_changes`]. Canopy does this before a hard reset, so its undo can put everything back.
//! The app and the simulation both save this way.

use std::path::Path;

use crate::command::Command;
use crate::commands::{RevParse, StashApply, StashDrop, StashPush, UpdateRef};
use crate::exec::{GitError, Output, Runner};
use crate::types::{CommitId, Revision};

/// One command run while saving, and how it went (for the activity log).
pub type Ran = (Command, Result<Output, GitError>);

/// Saves the uncommitted changes (staged, unstaged and untracked) as a stash commit kept under
/// `pin`, and leaves the folder and the stash list as they were: stash everything, pin the stash,
/// apply it straight back (staged as it was), drop it from the list.
///
/// `git stash create` would be simpler, but it leaves untracked files out, and a hard reset
/// overwrites an untracked file the target commit tracks (found by the simulation).
///
/// Returns the commands it ran, and the pinned commit (`None` when there was nothing to save, or a
/// command failed).
pub fn save_changes<R: Runner>(git: &R, repo: &Path, pin: &str) -> (Vec<Ran>, Option<CommitId>) {
    let stash_head = |git: &R| {
        git.read(
            repo,
            RevParse {
                revision: Some(Revision::new("refs/stash")),
            },
        )
        .ok()
    };
    let top = || Some(Revision::new("stash@{0}"));
    let mut ran: Vec<Ran> = Vec::new();
    let before = stash_head(git);
    let push: Command = StashPush {
        include_untracked: true,
        message: Some("Canopy: saved before a reset".into()),
        paths: Vec::new(),
    }
    .into();
    let result = git.run(repo, &push);
    let pushed = result.is_ok();
    ran.push((push, result));
    let after = stash_head(git);
    let Some(saved) = after.filter(|after| pushed && Some(after) != before.as_ref()) else {
        return (ran, None); // nothing to save
    };
    let rest: [Command; 3] = [
        UpdateRef {
            name: Some(pin.to_owned()),
            value: Some(saved.clone().into()),
        }
        .into(),
        StashApply { stash: top() }.into(),
        StashDrop { stash: top() }.into(),
    ];
    for command in rest {
        let result = git.run(repo, &command);
        let failed = result.is_err();
        ran.push((command, result));
        if failed {
            return (ran, None);
        }
    }
    (ran, Some(saved))
}

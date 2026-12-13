//! The rules that hold after every step (RULES.md SIM-4). Each is a sentence a user would
//! understand, and that sentence is the failure message.

use std::fmt;
use std::path::Path;

use canopy_core::prelude::*;
use git_cli::prelude::*;

use crate::oracle::{self, Oracle, Sync};
use crate::world::World;

/// A broken rule: which one (the sentence, the same each time it breaks) and the details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Broken {
    pub rule: &'static str,
    pub detail: String,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.rule, self.detail)
    }
}

fn broken(rule: &'static str, detail: impl fmt::Debug) -> Result<(), Broken> {
    Err(Broken {
        rule,
        detail: format!("{detail:?}"),
    })
}

/// What a check saw, for the run's statistics.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    pub operation: Option<Operation>,
    pub syncs: Vec<BranchSync>,
    pub conflicted_outside_operation: bool,
}

/// Checks one repository: Canopy's reading against the oracle's.
pub fn check(world: &World, repo: &Path) -> Result<Seen, Broken> {
    let facts = match read_repo(&world.git(), repo) {
        Ok(facts) => facts,
        Err(e) => {
            broken("Canopy can read every healthy repository", e.to_string())?;
            unreachable!()
        }
    };
    let truth = oracle::read(world, repo);
    let state = repo_state(&facts);
    let counts = state.counts();

    let expected = Counts {
        staged: truth.staged,
        unstaged: truth.unstaged,
        untracked: truth.untracked,
        conflicted: truth.conflicted,
    };
    if counts != expected {
        broken("the file counts match git's", (counts, expected))?;
    }

    let operation = canopy_core::repo::operation(&facts.markers).map(name);
    if operation != truth.operation {
        broken(
            "the operation under way matches git's",
            (operation, truth.operation),
        )?;
    }

    let mut syncs = Vec::new();
    for (branch, expected) in &truth.branches {
        let Some(found) = facts.branches.iter().find(|b| b.name.as_str() == branch) else {
            broken("every branch git has is listed", branch)?;
            unreachable!()
        };
        let sync = branch_sync(found);
        if !agrees(sync, *expected) {
            broken("each branch's sync matches git's", (branch, sync, expected))?;
        }
        syncs.push(sync);
    }
    if facts.branches.len() != truth.branches.len() {
        broken(
            "no branch is listed that git doesn't have",
            (facts.branches.len(), truth.branches.len()),
        )?;
    }

    if facts.stashes.len() as u32 != truth.stashes {
        broken(
            "the stash count matches git's",
            (facts.stashes.len(), truth.stashes),
        )?;
    }

    check_attention(&facts, &truth)?;

    Ok(Seen {
        operation: canopy_core::repo::operation(&facts.markers),
        syncs,
        conflicted_outside_operation: matches!(state, RepoState::Conflicted(_)),
    })
}

/// Attention says exactly what the oracle's facts imply.
fn check_attention(facts: &RepoFacts, truth: &Oracle) -> Result<(), Broken> {
    let found = attention(facts);
    let has = |f: &dyn Fn(&Attention) -> bool| found.iter().any(f);

    let any_changes = truth.staged + truth.unstaged + truth.untracked > 0;
    if has(&|a| matches!(a, Attention::Uncommitted(_))) != any_changes {
        broken(
            "uncommitted work is flagged exactly when there is some",
            (found.clone(), any_changes),
        )?;
    }
    if has(&|a| matches!(a, Attention::NoRemote)) == truth.has_remote {
        broken(
            "a repository without a remote is flagged, and only then",
            (found.clone(), truth.has_remote),
        )?;
    }
    if has(&|a| matches!(a, Attention::Detached)) != (truth.detached && truth.operation.is_none()) {
        broken(
            "a detached HEAD is flagged outside an operation, and only then",
            (found.clone(), truth.detached),
        )?;
    }
    if has(&|a| matches!(a, Attention::Stashes(_))) != (truth.stashes > 0) {
        broken(
            "stashes are flagged exactly when there are some",
            (found.clone(), truth.stashes),
        )?;
    }

    let unpushed = truth
        .branches
        .iter()
        .any(|(_, s)| matches!(s, Sync::Counts { ahead, .. } if *ahead > 0));
    let should_need = truth.operation.is_some() || truth.conflicted > 0 || any_changes || unpushed;
    if needs_attention(facts) != should_need {
        broken(
            "a repository needs attention exactly when it has work only here, or something half-done",
            (found, should_need),
        )?;
    }
    Ok(())
}

fn agrees(sync: BranchSync, truth: Sync) -> bool {
    match (sync, truth) {
        (BranchSync::NoUpstream, Sync::NoUpstream) | (BranchSync::UpstreamGone, Sync::Gone) => true,
        (
            BranchSync::UpToDate,
            Sync::Counts {
                ahead: 0,
                behind: 0,
            },
        ) => true,
        (BranchSync::Ahead(a), Sync::Counts { ahead, behind: 0 }) => a == ahead,
        (BranchSync::Behind(b), Sync::Counts { ahead: 0, behind }) => b == behind,
        (
            BranchSync::Diverged {
                ahead: a,
                behind: b,
            },
            Sync::Counts { ahead, behind },
        ) => a == ahead && b == behind,
        _ => false,
    }
}

fn name(operation: Operation) -> &'static str {
    match operation {
        Operation::Merging => "merge",
        Operation::Rebasing { .. } => "rebase",
        Operation::CherryPicking => "cherry-pick",
        Operation::Reverting => "revert",
        Operation::Bisecting => "bisect",
    }
}

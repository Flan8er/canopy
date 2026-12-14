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
    check_refs(&facts, &truth)?;
    check_offers(&facts, &truth)?;
    check_changes(world, repo, &facts, &truth)?;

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

/// The remotes (with their URLs), the remote branches and the tags are exactly git's.
fn check_refs(facts: &RepoFacts, truth: &Oracle) -> Result<(), Broken> {
    let remotes: Vec<(String, String)> = facts
        .remotes
        .iter()
        .map(|r| (r.name.to_string(), r.url.clone()))
        .collect();
    if remotes != truth.remotes {
        broken(
            "the remotes and their URLs match git's",
            (remotes, &truth.remotes),
        )?;
    }
    let mut remote_branches: Vec<String> = facts
        .remote_branches
        .iter()
        .map(|b| format!("{}/{}", b.remote, b.name))
        .collect();
    remote_branches.sort();
    if remote_branches != truth.remote_branches {
        broken(
            "the branches on the remotes match git's",
            (remote_branches, &truth.remote_branches),
        )?;
    }
    let mut tags: Vec<String> = facts.tags.iter().map(|t| t.name.to_string()).collect();
    tags.sort();
    if tags != truth.tags {
        broken("the tags match git's", (tags, &truth.tags))?;
    }
    Ok(())
}

/// Pull and Push are offered only when git's own counts say they would do something and succeed:
/// Pull (fast-forward only) when the branch is behind and not ahead, Push when it's ahead and not
/// behind, or when it has no upstream yet. Checked on every branch after every step, so it doesn't
/// wait for a random action to try the offer (RULES.md SIM-5).
fn check_offers(facts: &RepoFacts, truth: &Oracle) -> Result<(), Broken> {
    let (settings, key) = (Settings::default(), RepoKey::new("sim"));
    for branch in &facts.branches {
        let Some((_, sync)) = truth
            .branches
            .iter()
            .find(|(name, _)| name == branch.name.as_str())
        else {
            continue;
        };
        for offer in branch_offers(&settings, &key, facts, branch) {
            let fits = match (&offer, sync) {
                (Offer::Pull, Sync::Counts { ahead, behind }) => *ahead == 0 && *behind > 0,
                (Offer::Pull, _) => false,
                (
                    Offer::Push {
                        set_upstream: true, ..
                    },
                    s,
                ) => *s == Sync::NoUpstream,
                (Offer::Push { .. }, Sync::Counts { ahead, behind }) => *ahead > 0 && *behind == 0,
                (Offer::Push { .. }, _) => false,
                // Never replace a protected branch's commits on the remote.
                (Offer::ForcePush { branch, .. }, _) => !is_protected(&settings, &key, branch),
                _ => true,
            };
            if !fits {
                broken(
                    "pull and push are offered only when git says they would work, and force push never on a protected branch",
                    (branch.name.as_str(), offer.label(), sync),
                )?;
            }
        }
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

/// The Changes tab lists every file git shows, on each side; and Canopy's diff of each changed file
/// adds and removes as many lines as `git diff --numstat` says.
fn check_changes(
    world: &World,
    repo: &Path,
    facts: &RepoFacts,
    truth: &Oracle,
) -> Result<(), Broken> {
    let groups = changes(&facts.status);
    let listed = (
        groups.staged.len() as u32,
        groups.unstaged.len() as u32,
        groups.untracked.len() as u32,
        groups.conflicted.len() as u32,
    );
    let expected = (
        truth.staged,
        truth.unstaged,
        truth.untracked,
        truth.conflicted,
    );
    if listed != expected {
        broken(
            "the Changes tab lists every file git shows, on each side",
            (listed, expected),
        )?;
    }
    for cached in [false, true] {
        let diff = match world.git().read(
            repo,
            Diff {
                cached,
                ..Default::default()
            },
        ) {
            Ok(diff) => diff,
            Err(e) => return broken("Canopy can read every diff", e.to_string()),
        };
        let numstat = oracle::numstat(world, repo, cached);
        for file in diff.iter().filter(|f| !f.binary && !f.combined) {
            let (added, removed) = file.counts();
            match numstat.get(file.path.as_str()) {
                Some(&(a, r)) if (a, r) == (added, removed) => {}
                other => broken(
                    "each file's diff adds and removes what git says",
                    (file.path.as_str(), cached, (added, removed), other),
                )?,
            }
        }
    }
    Ok(())
}

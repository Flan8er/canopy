//! What needs attention in a repository, and the fleet's order (docs/model.md §2).

use git_cli::prelude::*;

use crate::branch::{BranchSync, branch_sync};
use crate::repo::{Operation, RepoState, repo_state};

/// How much something matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// Worth knowing: behind, stashes, a gone upstream.
    Info,
    /// Work that exists only here: uncommitted or unpushed.
    Work,
    /// Something half-done that blocks other work: an operation, conflicts.
    Urgent,
}

/// One thing that needs attention in a repository.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Attention {
    /// A merge, rebase, cherry-pick, revert or bisect is under way.
    Operation(Operation),
    /// Files with conflicts, outside any operation.
    Conflicts(u32),
    /// Files with uncommitted changes (staged, unstaged or untracked).
    Uncommitted(u32),
    /// Commits on a branch that its upstream doesn't have.
    Unpushed { branch: BranchName, commits: u32 },
    /// The branch and its upstream both have commits the other lacks.
    Diverged {
        branch: BranchName,
        ahead: u32,
        behind: u32,
    },
    /// Commits on the upstream to pull.
    Behind { branch: BranchName, commits: u32 },
    /// A branch that tracks nothing, in a repository that has a remote.
    NeverPushed { branch: BranchName },
    /// A branch whose upstream was deleted.
    UpstreamGone { branch: BranchName },
    /// The repository has no remote: everything in it exists only here.
    NoRemote,
    /// Stashed changes.
    Stashes(u32),
    /// HEAD isn't on a branch (outside any operation).
    Detached,
    /// Worktrees whose folders are gone.
    PrunableWorktrees(u32),
}

impl Attention {
    pub fn level(&self) -> Level {
        match self {
            Attention::Operation(_) | Attention::Conflicts(_) => Level::Urgent,
            Attention::Uncommitted(_) | Attention::Unpushed { .. } | Attention::Diverged { .. } => {
                Level::Work
            }
            Attention::Behind { .. }
            | Attention::NeverPushed { .. }
            | Attention::UpstreamGone { .. }
            | Attention::NoRemote
            | Attention::Stashes(_)
            | Attention::Detached
            | Attention::PrunableWorktrees(_) => Level::Info,
        }
    }
}

/// Everything that needs attention in a repository, most important first. The one definition
/// (RULES.md OWN-3): the fleet view, its filter and its order all use it.
pub fn attention(facts: &RepoFacts) -> Vec<Attention> {
    let mut found = Vec::new();
    match repo_state(facts) {
        RepoState::InOperation { operation, .. } => found.push(Attention::Operation(operation)),
        RepoState::Conflicted(counts) => found.push(Attention::Conflicts(counts.conflicted)),
        RepoState::Changed(_) | RepoState::Clean => {}
    }
    let uncommitted = facts
        .status
        .entries
        .iter()
        .filter(|e| !matches!(e, FileEntry::Conflicted { .. }))
        .count() as u32;
    if uncommitted > 0 {
        found.push(Attention::Uncommitted(uncommitted));
    }

    let has_remote = !facts.remotes.is_empty();
    if !has_remote {
        found.push(Attention::NoRemote);
    }
    for branch in &facts.branches {
        let name = branch.name.clone();
        match branch_sync(branch) {
            BranchSync::UpToDate => {}
            BranchSync::Ahead(commits) => found.push(Attention::Unpushed {
                branch: name,
                commits,
            }),
            BranchSync::Behind(commits) => found.push(Attention::Behind {
                branch: name,
                commits,
            }),
            BranchSync::Diverged { ahead, behind } => found.push(Attention::Diverged {
                branch: name,
                ahead,
                behind,
            }),
            BranchSync::UpstreamGone => found.push(Attention::UpstreamGone { branch: name }),
            BranchSync::NoUpstream if has_remote => {
                found.push(Attention::NeverPushed { branch: name })
            }
            BranchSync::NoUpstream => {} // covered by NoRemote
        }
    }

    if !facts.stashes.is_empty() {
        found.push(Attention::Stashes(facts.stashes.len() as u32));
    }
    let detached = facts.status.head.branch.is_none() && facts.status.head.commit.is_some();
    if detached && crate::repo::operation(&facts.markers).is_none() {
        found.push(Attention::Detached);
    }
    let prunable = facts
        .worktrees
        .iter()
        .filter(|w| w.prunable.is_some())
        .count() as u32;
    if prunable > 0 {
        found.push(Attention::PrunableWorktrees(prunable));
    }

    found.sort_by_key(|a| std::cmp::Reverse(a.level())); // stable: keeps the order above within a level
    found
}

/// Whether a repository has work that exists only here, or something half-done.
pub fn needs_attention(facts: &RepoFacts) -> bool {
    attention(facts).iter().any(|a| a.level() >= Level::Work)
}

/// When anything was last committed on any branch.
pub fn last_activity(facts: &RepoFacts) -> Option<Timestamp> {
    facts
        .branches
        .iter()
        .map(|b| b.committed)
        .chain(facts.head_commit.as_ref().map(|c| c.committed))
        .max()
}

/// The fleet view's order: the most important attention first, then by key.
pub fn fleet_order<'a, K: Ord + 'a>(
    entries: impl IntoIterator<Item = (K, Option<&'a RepoFacts>)>,
) -> Vec<K> {
    let mut ranked: Vec<(Option<Level>, K)> = entries
        .into_iter()
        .map(|(key, facts)| {
            (
                facts.and_then(|f| attention(f).first().map(Attention::level)),
                key,
            )
        })
        .collect();
    ranked.sort_by(|(a_level, a_key), (b_level, b_key)| {
        b_level.cmp(a_level).then_with(|| a_key.cmp(b_key))
    });
    ranked.into_iter().map(|(_, key)| key).collect()
}

/// The dashboard's tiles: what kind of concern a repository has. A repository can have several,
/// and each tile filters to the repositories that have its concern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Concern {
    /// An operation under way, or conflicts.
    HalfDone,
    /// Work that exists only on this machine: uncommitted, unpushed, diverged, never pushed, or a
    /// repository without a remote.
    OnlyHere,
    /// Commits on an upstream to pull.
    Behind,
    /// Stashed changes.
    Stashed,
}

impl Concern {
    pub const ALL: [Concern; 4] = [
        Concern::HalfDone,
        Concern::OnlyHere,
        Concern::Behind,
        Concern::Stashed,
    ];
}

/// The concerns one attention item raises (none for housekeeping: detached, gone upstreams,
/// lost worktrees). A diverged branch raises two: its own commits, and commits to pull.
pub fn concern(a: &Attention) -> &'static [Concern] {
    match a {
        Attention::Operation(_) | Attention::Conflicts(_) => &[Concern::HalfDone],
        Attention::Uncommitted(_)
        | Attention::Unpushed { .. }
        | Attention::NeverPushed { .. }
        | Attention::NoRemote => &[Concern::OnlyHere],
        Attention::Diverged { .. } => &[Concern::OnlyHere, Concern::Behind],
        Attention::Behind { .. } => &[Concern::Behind],
        Attention::Stashes(_) => &[Concern::Stashed],
        Attention::Detached | Attention::UpstreamGone { .. } | Attention::PrunableWorktrees(_) => {
            &[]
        }
    }
}

/// Every concern a repository has, each once.
pub fn concerns(facts: &RepoFacts) -> Vec<Concern> {
    let mut found: Vec<Concern> = attention(facts).iter().flat_map(concern).copied().collect();
    found.sort();
    found.dedup();
    found
}

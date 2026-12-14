//! Canopy's simulation (RULES.md section 8): real git, in throwaway folders, driven by seeded
//! actions, with Canopy's reading of every touched repository checked against git's own after
//! every step. Git is the oracle (`oracle.rs`).
//!
//! Also the sample repositories for development (`samples.rs`), made by the same helpers the
//! simulation uses.

pub mod actions;
pub mod invariants;
pub mod jobs;
pub mod offers;
pub mod oracle;
pub mod rng;
pub mod samples;
pub mod world;

use std::collections::{BTreeMap, BTreeSet};

use canopy_core::prelude::BranchSync;
use serde::{Deserialize, Serialize};

pub use actions::{Action, ActionKind, Outcome, apply};
pub use invariants::Broken;
use rng::Rng;
use world::World;

/// How a run went.
#[derive(Debug, Clone)]
pub struct SimResult {
    pub actions: Vec<Action>,
    /// What each step did ("Commit:done:1"), to tell when a saved run stops following its path.
    pub trace: Vec<String>,
    pub failure: Option<Failure>,
    pub stats: Stats,
}

/// The first broken rule.
#[derive(Debug, Clone)]
pub struct Failure {
    pub step: usize,
    pub action: Action,
    pub broken: Broken,
}

/// What a run reached: for the coverage check (RULES.md SIM-9).
#[derive(Debug, Clone, Default)]
pub struct Stats {
    /// How often each kind changed something (done or refused).
    pub ran: BTreeMap<String, u32>,
    pub refused: u32,
    pub operations: BTreeSet<&'static str>,
    pub syncs: BTreeSet<&'static str>,
    pub conflicted_outside_operation: bool,
}

/// Runs a simulation: `steps` random actions from `seed`, or exactly `actions` (to replay).
pub fn simulate(seed: u64, steps: usize, actions: Option<&[Action]>) -> SimResult {
    let mut rng = Rng::new(seed);
    let mut world = World::new(seed, &mut rng);
    let mut result = SimResult {
        actions: Vec::new(),
        trace: Vec::new(),
        failure: None,
        stats: Stats::default(),
    };
    let count = actions.map_or(steps, <[Action]>::len);

    for step in 0..count {
        let action = match actions {
            Some(list) => list[step].clone(),
            None => Action::random(&mut rng),
        };
        let outcome = apply(&mut world, &action);
        result.actions.push(action.clone());
        let touched = match outcome {
            Outcome::Done(i) => {
                *result
                    .stats
                    .ran
                    .entry(format!("{:?}", action.kind))
                    .or_default() += 1;
                Some(i)
            }
            Outcome::Refused(i) => {
                *result
                    .stats
                    .ran
                    .entry(format!("{:?}", action.kind))
                    .or_default() += 1;
                result.stats.refused += 1;
                Some(i)
            }
            Outcome::Skipped => None,
            Outcome::Failed(_, ref reason) => {
                let broken = Broken {
                    rule: "Canopy's own git commands work on a healthy repository",
                    detail: reason.clone(),
                };
                result.trace.push(format!(
                    "{:?}:failed:{}",
                    action.kind,
                    outcome_index(&outcome)
                ));
                result.failure = Some(Failure {
                    step,
                    action: action.clone(),
                    broken,
                });
                break;
            }
        };
        result.trace.push(format!(
            "{:?}:{}",
            action.kind,
            match outcome {
                Outcome::Done(i) => format!("done:{i}"),
                Outcome::Refused(i) => format!("refused:{i}"),
                Outcome::Skipped => "skipped".to_owned(),
                Outcome::Failed(i, _) => format!("failed:{i}"),
            }
        ));

        let Some(index) = touched else { continue };
        match invariants::check(&world, &world.repos[index].path) {
            Ok(seen) => {
                if let Some(op) = seen.operation {
                    result.stats.operations.insert(op_name(op));
                }
                for sync in seen.syncs {
                    result.stats.syncs.insert(sync_name(sync));
                }
                result.stats.conflicted_outside_operation |= seen.conflicted_outside_operation;
            }
            Err(broken) => {
                result.failure = Some(Failure {
                    step,
                    action,
                    broken,
                });
                break;
            }
        }
    }
    result
}

fn outcome_index(outcome: &Outcome) -> usize {
    match outcome {
        Outcome::Done(i) | Outcome::Refused(i) | Outcome::Failed(i, _) => *i,
        Outcome::Skipped => 0,
    }
}

fn op_name(op: canopy_core::prelude::Operation) -> &'static str {
    use canopy_core::prelude::Operation::*;
    match op {
        Merging => "merging",
        Rebasing { .. } => "rebasing",
        CherryPicking => "cherry-picking",
        Reverting => "reverting",
        Bisecting => "bisecting",
    }
}

fn sync_name(sync: BranchSync) -> &'static str {
    match sync {
        BranchSync::UpToDate => "up to date",
        BranchSync::Ahead(_) => "ahead",
        BranchSync::Behind(_) => "behind",
        BranchSync::Diverged { .. } => "diverged",
        BranchSync::NoUpstream => "no upstream",
        BranchSync::UpstreamGone => "upstream gone",
    }
}

/// Deletes chunks of actions while the run still fails the same way (the same rule broken),
/// until nothing more can go.
pub fn shrink(seed: u64, actions: Vec<Action>, rule: &str) -> Vec<Action> {
    let fails = |candidate: &[Action]| {
        simulate(seed, 0, Some(candidate))
            .failure
            .is_some_and(|f| f.broken.rule == rule)
    };
    let mut best = actions;
    let mut chunk = (best.len() / 2).max(1);
    loop {
        let mut i = 0;
        let mut removed = false;
        while i < best.len() {
            let end = (i + chunk).min(best.len());
            let candidate: Vec<Action> = best[..i].iter().chain(&best[end..]).cloned().collect();
            if fails(&candidate) {
                best = candidate;
                removed = true;
            } else {
                i += chunk;
            }
        }
        if !removed {
            if chunk == 1 {
                return best;
            }
            chunk /= 2;
        }
    }
}

/// A saved failure: replayed by every `cargo test` (`tests/sim.rs`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Regression {
    pub seed: u64,
    pub rule: String,
    pub message: String,
    pub trace: Vec<String>,
    pub actions: Vec<Action>,
}

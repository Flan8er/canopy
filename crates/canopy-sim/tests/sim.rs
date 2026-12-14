//! The simulation's tests (RULES.md section 8).
//!
//!   SIM_SEEDS, SIM_STEPS   how many runs and how long (defaults: a few short ones, for `cargo test`)
//!   SIM_FIRST              the first seed
//!   SIM_SEED               one seed alone, to replay a failure
//!
//! A failure is shrunk to the fewest actions that still break the same rule and saved in
//! `regressions/`, which every `cargo test` replays: commit it with the fix.

use std::path::PathBuf;

use canopy_sim::{Action, ActionKind, Regression, shrink, simulate};

fn env(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn regressions() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("regressions")
}

#[test]
fn keeps_every_rule_through_seeded_runs() {
    let steps = env("SIM_STEPS", 60) as usize;
    let seeds: Vec<u64> = match std::env::var("SIM_SEED") {
        Ok(seed) => vec![seed.parse().unwrap()],
        Err(_) => {
            let first = env("SIM_FIRST", 1);
            (first..first + env("SIM_SEEDS", 4)).collect()
        }
    };
    for seed in seeds {
        let run = simulate(seed, steps, None);
        let Some(failure) = run.failure else { continue };
        let small = shrink(seed, run.actions, failure.broken.rule);
        let again = simulate(seed, 0, Some(&small));
        let message = again
            .failure
            .as_ref()
            .map_or(failure.broken.to_string(), |f| f.broken.to_string());
        let slug: String = failure
            .broken
            .rule
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .take(40)
            .collect();
        let file = regressions().join(format!("seed-{seed}-{slug}.json"));
        std::fs::create_dir_all(regressions()).unwrap();
        let saved = Regression {
            seed,
            rule: failure.broken.rule.to_owned(),
            message: message.clone(),
            trace: again.trace,
            actions: small.clone(),
        };
        std::fs::write(&file, serde_json::to_string_pretty(&saved).unwrap() + "\n").unwrap();
        panic!(
            "seed {seed}, step {} ({:?}): {message}\n{} action(s) that still break it, saved in {} (replays in cargo test; SIM_SEED={seed} reruns the seed)",
            failure.step,
            failure.action.kind,
            small.len(),
            file.display()
        );
    }
}

#[test]
fn replays_every_saved_failure() {
    let Ok(dir) = std::fs::read_dir(regressions()) else {
        return;
    };
    let mut drifted = Vec::new();
    for entry in dir
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
    {
        let saved: Regression =
            serde_json::from_str(&std::fs::read_to_string(entry.path()).unwrap()).unwrap();
        let run = simulate(saved.seed, 0, Some(&saved.actions));
        if let Some(f) = run.failure {
            panic!(
                "{} fails again: {} (was: {})",
                entry.path().display(),
                f.broken,
                saved.message
            );
        }
        // Up to the step that failed, the replay should follow the path it was saved on. If not,
        // it still runs, but may no longer reach the situation it was saved for (RULES.md SIM-6).
        let last = saved.trace.len().saturating_sub(1);
        if let Some(k) = (0..last).find(|&k| run.trace.get(k) != saved.trace.get(k)) {
            drifted.push(format!(
                "  {}: from step {k} ({} when saved, {:?} now)",
                entry.path().display(),
                saved.trace[k],
                run.trace.get(k)
            ));
        }
    }
    if !drifted.is_empty() {
        eprintln!(
            "\n{} saved failure(s) no longer follow the run they were saved from:\n{}\nThey still run and pass. If the bug matters, give it an example test.\n",
            drifted.len(),
            drifted.join("\n")
        );
    }
}

/// RULES.md SIM-9: the simulation reaches what it claims to.
#[test]
fn exercises_what_it_claims_to() {
    // Round robin: every kind in turn, with random targets, so each one gets many tries in
    // realistic states however many kinds there are and however they're weighted.
    let rounds = |seed: u64| -> Vec<Action> {
        let mut rng = canopy_sim::rng::Rng::new(seed);
        let mut actions = Vec::new();
        for _ in 0..14 {
            // Each round in a shuffled order, so no kind always follows the one that undoes it.
            let mut kinds = ActionKind::ALL.to_vec();
            for i in (1..kinds.len()).rev() {
                kinds.swap(i, (rng.unit() * (i + 1) as f64) as usize);
            }
            actions.extend(kinds.into_iter().map(|kind| Action {
                kind,
                u: std::array::from_fn(|_| rng.unit()),
            }));
        }
        actions
    };
    let runs: Vec<_> = (4242..4244)
        .map(|seed| simulate(seed, 0, Some(&rounds(seed))))
        .collect();
    for run in &runs {
        assert!(run.failure.is_none(), "{:?}", run.failure);
    }
    let ran = |kind: ActionKind| {
        runs.iter()
            .any(|r| r.stats.ran.contains_key(&format!("{kind:?}")))
    };
    let missing: Vec<_> = ActionKind::ALL
        .iter()
        .filter(|k| **k != ActionKind::TimePasses && !ran(**k))
        .collect();
    assert!(missing.is_empty(), "never changed anything: {missing:?}");

    let reached = |set: fn(&canopy_sim::Stats) -> &std::collections::BTreeSet<&'static str>,
                   name: &str| runs.iter().any(|r| set(&r.stats).contains(name));
    for op in [
        "merging",
        "rebasing",
        "cherry-picking",
        "reverting",
        "bisecting",
    ] {
        assert!(reached(|s| &s.operations, op), "no run reached {op}");
    }
    for sync in [
        "up to date",
        "ahead",
        "behind",
        "diverged",
        "no upstream",
        "upstream gone",
    ] {
        assert!(reached(|s| &s.syncs, sync), "no branch was ever {sync}");
    }
    assert!(
        runs.iter().map(|r| r.stats.refused).sum::<u32>() > 10,
        "too few refusals: conflicts and rejected pushes aren't being reached"
    );
}

/// RULES.md SIM-9: every planted bug is caught. `cargo test -p canopy-sim --features plants`.
#[cfg(feature = "plants")]
#[test]
fn every_planted_bug_is_caught() {
    use canopy_core::plants::{Plant, with_plant};
    for plant in Plant::ALL {
        let caught = (1..=20u64)
            .find(|&seed| with_plant(plant, || simulate(seed, 150, None).failure.is_some()));
        assert!(
            caught.is_some(),
            "{plant:?} survived 20 seeds: an invariant is missing, or the actions never reach it"
        );
        eprintln!("{plant:?}: caught on seed {}", caught.unwrap());
    }
}

/// Shrinking works: a planted bug's failure comes down to a few actions that still break it.
#[cfg(feature = "plants")]
#[test]
fn a_failure_shrinks_to_a_few_actions() {
    use canopy_core::plants::{Plant, with_plant};
    with_plant(Plant::UntrackedNotCounted, || {
        let run = simulate(1, 150, None);
        let failure = run.failure.expect("the planted bug is caught");
        let small = shrink(1, run.actions.clone(), failure.broken.rule);
        eprintln!(
            "{} actions shrunk to {}: {:?}",
            run.actions.len(),
            small.len(),
            small.iter().map(|a| a.kind).collect::<Vec<_>>()
        );
        assert!(small.len() <= 3, "shrunk to {} actions", small.len());
        assert_eq!(
            simulate(1, 0, Some(&small)).failure.unwrap().broken.rule,
            failure.broken.rule
        );
    });
}

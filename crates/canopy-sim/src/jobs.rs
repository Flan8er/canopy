//! `JobQueue`: the job queue's rules under churn, on the pure model (`canopy_core::jobs`), with no
//! git: jobs are asked for in two repositories, started when `next_to_start` says so, and finish,
//! fail or are cancelled at random. A repository never has two jobs running at once, and every
//! job ends.

use canopy_core::prelude::*;

use crate::actions::Outcome;
use crate::rng::Rng;

struct J {
    repo: RepoKey,
    state: JobState,
    steps: usize,
}

impl Queued for J {
    fn repo(&self) -> &RepoKey {
        &self.repo
    }
    fn state(&self) -> &JobState {
        &self.state
    }
}

/// Runs `rounds` of random job traffic from `seed`; fails on two running jobs in one repository,
/// or a job that never ends.
pub fn churn(index: usize, seed: u64, rounds: usize) -> Outcome {
    let mut rng = Rng::new(seed);
    let repos = [RepoKey::new("a"), RepoKey::new("b")];
    let mut jobs: Vec<J> = Vec::new();
    for round in 0..rounds + 200 {
        let asking = round < rounds;
        let roll = rng.unit();
        if asking && roll < 0.3 {
            jobs.push(J {
                repo: repos[(rng.unit() * 2.0) as usize % 2].clone(),
                state: JobState::Queued,
                steps: 1 + (rng.unit() * 3.0) as usize,
            });
        } else if roll < 0.4 && !jobs.is_empty() {
            let i = (rng.unit() * jobs.len() as f64) as usize % jobs.len();
            let steps = jobs[i].steps;
            jobs[i].state = std::mem::replace(&mut jobs[i].state, JobState::Cancelled)
                .on(JobEvent::Cancel, steps)
                .0;
        } else {
            // Running steps end; the queue starts what it may.
            for job in jobs.iter_mut().filter(|j| j.state.is_active()) {
                let event = match (rng.unit(), &job.state) {
                    (_, JobState::Stopping { .. }) => JobEvent::StepStopped,
                    (r, _) if r < 0.1 => JobEvent::StepFailed("no".into()),
                    _ => JobEvent::StepSucceeded,
                };
                job.state = std::mem::replace(&mut job.state, JobState::Cancelled)
                    .on(event, job.steps)
                    .0;
            }
            for repo in &repos {
                let next = next_to_start(&jobs, repo).map(|j| j as *const J);
                if let Some(next) = next
                    && let Some(job) = jobs.iter_mut().find(|j| std::ptr::eq(*j, next))
                {
                    job.state = std::mem::replace(&mut job.state, JobState::Cancelled)
                        .on(JobEvent::Start, job.steps)
                        .0;
                }
            }
        }
        for repo in &repos {
            let running = jobs
                .iter()
                .filter(|j| &j.repo == repo && j.state.is_active())
                .count();
            if running > 1 {
                return Outcome::Failed(index, format!("{running} jobs running at once in {repo}"));
            }
        }
    }
    let stuck = jobs.iter().filter(|j| !j.state.is_over()).count();
    if stuck > 0 {
        return Outcome::Failed(index, format!("{stuck} jobs never ended"));
    }
    Outcome::Done(index)
}

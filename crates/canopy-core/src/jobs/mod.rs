//! Jobs: every git command Canopy runs to change something goes through one, so writes to one
//! repository run one at a time (git's `index.lock` would refuse a second), each can be cancelled,
//! and each is recorded in the activity log (`activity.rs`). Undo journal entries (`journal.rs`)
//! are made from finished jobs.
//!
//! A job's state is a machine (RULES.md SM-5): [`JobState::on`] decides every move, and the app
//! runs the effects. docs/model.md has the table.

mod activity;
mod journal;
#[cfg(test)]
mod tests;

pub use activity::{ActivityEntry, Exit, OUTPUT_LIMIT, cap_output, day_expired};
pub use journal::{JournalEntry, keep_in_journal, undoable};

use serde::{Deserialize, Serialize};

use crate::fleet::RepoKey;

/// A job's number, unique for the run of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct JobId(pub u64);

/// Where a job is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobState {
    /// Waiting for the repository's other job to finish.
    Queued,
    /// Running step `step` (from 0).
    Running {
        step: usize,
    },
    /// Asked to stop while running `step`; waiting for git to exit.
    Stopping {
        step: usize,
    },
    Succeeded,
    Failed {
        step: usize,
        reason: String,
    },
    Cancelled,
}

/// What can happen to a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobEvent {
    /// The repository is free: begin.
    Start,
    /// The running step exited 0.
    StepSucceeded,
    /// The running step failed.
    StepFailed(String),
    /// The running step was stopped, as asked.
    StepStopped,
    /// The user asked to cancel.
    Cancel,
}

/// What the app must do after a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobEffect {
    /// Run step `n` (from 0).
    RunStep(usize),
    /// Stop the running git process.
    StopProcess,
    /// The job is over: read the repository again, record the exit, start the next job.
    Finished,
}

impl JobState {
    /// Every move a job makes. `steps` is how many steps the job has. Pairs not listed change
    /// nothing (docs/model.md says why each is ignored).
    pub fn on(self, event: JobEvent, steps: usize) -> (JobState, Option<JobEffect>) {
        use JobEffect::*;
        use JobEvent::*;
        use JobState::*;
        match (self, event) {
            (Queued, Start) if steps == 0 => (Succeeded, Some(Finished)),
            (Queued, Start) => (Running { step: 0 }, Some(RunStep(0))),
            (Queued, Cancel) => (Cancelled, Some(Finished)),
            (Running { step }, StepSucceeded) if step + 1 < steps => {
                (Running { step: step + 1 }, Some(RunStep(step + 1)))
            }
            (Running { .. }, StepSucceeded) => (Succeeded, Some(Finished)),
            (Running { step }, StepFailed(reason)) => (Failed { step, reason }, Some(Finished)),
            (Running { step }, Cancel) => (Stopping { step }, Some(StopProcess)),
            // Stopped without being asked (it can't happen, but if it does, it's a cancel).
            (Running { .. }, StepStopped) => (Cancelled, Some(Finished)),
            // The step finished before the stop reached it: the rest are not run.
            (Stopping { .. }, StepSucceeded | StepStopped) => (Cancelled, Some(Finished)),
            (Stopping { step }, StepFailed(reason)) => (Failed { step, reason }, Some(Finished)),
            // Already stopping: asking again does nothing more.
            (state @ Stopping { .. }, Cancel) => (state, None),
            // Over: nothing moves it.
            (state @ (Succeeded | Failed { .. } | Cancelled), _) => (state, None),
            // A queued job has no step to finish; a running one is already started.
            (state @ Queued, StepSucceeded | StepFailed(_) | StepStopped) => (state, None),
            (state @ (Running { .. } | Stopping { .. }), Start) => (state, None),
        }
    }

    pub fn is_over(&self) -> bool {
        matches!(
            self,
            JobState::Succeeded | JobState::Failed { .. } | JobState::Cancelled
        )
    }

    pub fn is_active(&self) -> bool {
        matches!(self, JobState::Running { .. } | JobState::Stopping { .. })
    }
}

/// A job as the queue sees it.
pub trait Queued {
    fn repo(&self) -> &RepoKey;
    fn state(&self) -> &JobState;
}

/// The next job to start for `repo`: its oldest queued job, if none of its jobs is running.
/// `jobs` are in the order they were asked for.
pub fn next_to_start<'a, J: Queued>(jobs: &'a [J], repo: &RepoKey) -> Option<&'a J> {
    let mine = || jobs.iter().filter(|j| j.repo() == repo);
    if mine().any(|j| j.state().is_active())
        && !crate::plants::planted(crate::plants::Plant::QueueStartsTwo)
    {
        return None;
    }
    mine().find(|j| *j.state() == JobState::Queued)
}

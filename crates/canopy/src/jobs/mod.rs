//! Running jobs: the shell around `canopy_core::jobs` (RULES.md SM-5). Every git command that
//! changes something is a job here: queued per repository, run one at a time there, cancellable,
//! written to the activity log, and, when it can be undone, written to the undo journal. Every move
//! is `JobState::on`'s; this file runs the effects.

mod files;

use std::path::PathBuf;
use std::time::Instant;

use canopy_core::prelude::*;
use git_cli::prelude::*;
use gpui::{Context, EventEmitter};

use crate::clock;

/// What to run, and what it's for.
#[derive(Debug, Clone)]
pub struct JobRequest {
    pub repo: RepoKey,
    /// Where its commands run: the repository, or the root for a clone.
    pub path: PathBuf,
    /// What it's for, in words: "Push main".
    pub title: String,
    /// What to say when it has worked: "Pushed main to origin".
    pub done: String,
    pub steps: Vec<Step>,
    /// The offer it runs, for its undo.
    pub offer: Option<Offer>,
    /// What was true just before (HEAD, and the pin it may use).
    pub before: Before,
    /// Started by Canopy itself (a background fetch): kept on disk only if it fails.
    pub background: bool,
}

pub struct Job {
    pub id: JobId,
    pub request: JobRequest,
    pub state: JobState,
    stop: Stop,
    started: Option<Instant>,
}

impl Queued for Job {
    fn repo(&self) -> &RepoKey {
        &self.request.repo
    }
    fn state(&self) -> &JobState {
        &self.state
    }
}

/// A job ended.
#[derive(Debug, Clone)]
pub struct JobFinished {
    pub repo: RepoKey,
    /// `Ok(done)`, or `Err(why)`: git's reason, or "Cancelled".
    pub result: Result<String, String>,
    pub background: bool,
    pub offer: Option<Offer>,
}

pub struct Jobs {
    jobs: Vec<Job>,
    next_id: u64,
    /// The newest log entries, oldest first (all of today's run, and some from before).
    pub activity: Vec<ActivityEntry>,
    pub journal: Vec<JournalEntry>,
    /// Why the log or the journal couldn't be written, if it couldn't.
    pub file_error: Option<String>,
    git: Git,
}

impl EventEmitter<JobFinished> for Jobs {}

/// The most finished jobs kept in memory (the log on disk keeps them all).
const KEEP_FINISHED: usize = 50;

impl Jobs {
    /// Loads the log and the journal, forgetting what's older than `keep_days`.
    pub fn new(keep_days: u32) -> Self {
        let now = clock::now();
        let mut jobs = Jobs {
            jobs: Vec::new(),
            next_id: 1,
            activity: files::load(now, keep_days),
            journal: files::load_journal(),
            file_error: None,
            // A job may take as long as it needs (a clone, a push over a slow link); it can be
            // cancelled instead.
            git: Git::new().timeout(None),
        };
        jobs.forget_old(keep_days, None);
        jobs
    }

    /// Drops journal entries that are too old (or too many), letting go of their pins in
    /// repositories under `root` (when known).
    pub fn forget_old(&mut self, keep_days: u32, root: Option<&std::path::Path>) {
        let keep = keep_in_journal(&self.journal, clock::now(), keep_days);
        let (kept, forgotten): (Vec<_>, Vec<_>) = std::mem::take(&mut self.journal)
            .into_iter()
            .zip(keep)
            .partition(|(_, k)| *k);
        self.journal = kept.into_iter().map(|(e, _)| e).collect();
        if !forgotten.is_empty() {
            self.save_journal();
        }
        if let Some(root) = root {
            for (entry, _) in forgotten {
                if let Some(pin) = entry.restore.pin() {
                    let _ = self.git.run(
                        &root.join(entry.repo.as_str()),
                        &DeleteRef {
                            name: Some(pin.to_owned()),
                        }
                        .into(),
                    );
                }
            }
        }
    }

    /// A fresh pin for an undo: `refs/canopy/undo/<seconds>-<job>`.
    pub fn new_pin(&self) -> String {
        format!("{UNDO_REFS}{}-{}", clock::now().0, self.next_id)
    }

    /// Queues a job; it starts as soon as its repository is free.
    pub fn submit(&mut self, request: JobRequest, cx: &mut Context<Self>) -> JobId {
        let id = JobId(self.next_id);
        self.next_id += 1;
        let repo = request.repo.clone();
        self.jobs.push(Job {
            id,
            request,
            state: JobState::Queued,
            stop: Stop::new(),
            started: None,
        });
        self.pump(&repo, cx);
        cx.notify();
        id
    }

    pub fn cancel(&mut self, id: JobId, cx: &mut Context<Self>) {
        self.send(id, JobEvent::Cancel, cx);
    }

    /// The job running or waiting for `repo`, if any.
    pub fn current(&self, repo: &RepoKey) -> Option<&Job> {
        self.jobs
            .iter()
            .find(|j| &j.request.repo == repo && !j.state.is_over())
    }

    /// Every job not yet over, oldest first.
    pub fn unfinished(&self) -> impl Iterator<Item = &Job> {
        self.jobs.iter().filter(|j| !j.state.is_over())
    }

    /// Whether a job matching `which` is running or waiting for `repo`.
    pub fn has(&self, repo: &RepoKey, which: impl Fn(&JobRequest) -> bool) -> bool {
        self.jobs
            .iter()
            .any(|j| &j.request.repo == repo && !j.state.is_over() && which(&j.request))
    }

    pub fn clear_activity(&mut self, cx: &mut Context<Self>) {
        self.activity.clear();
        self.file_error = files::clear().err();
        cx.notify();
    }

    /// Forgets a journal entry (after its undo has run, or when it no longer applies).
    pub fn forget(&mut self, id: &str, cx: &mut Context<Self>) {
        self.journal.retain(|e| e.id != id);
        self.save_journal();
        cx.notify();
    }

    fn save_journal(&mut self) {
        if let Err(e) = files::save_journal(&self.journal) {
            self.file_error = Some(e);
        }
    }

    fn start_next(&mut self, repo: &RepoKey) -> Option<JobId> {
        next_to_start(&self.jobs, repo).map(|j| j.id)
    }

    fn pump(&mut self, repo: &RepoKey, cx: &mut Context<Self>) {
        if let Some(id) = self.start_next(repo) {
            self.send(id, JobEvent::Start, cx);
        }
    }

    /// Moves one job, and runs what the move asks for.
    fn send(&mut self, id: JobId, event: JobEvent, cx: &mut Context<Self>) {
        let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) else {
            return;
        };
        let steps = job.request.steps.len();
        let (next, effect) =
            std::mem::replace(&mut job.state, JobState::Cancelled).on(event, steps);
        job.state = next;
        match effect {
            Some(JobEffect::RunStep(n)) => {
                if job.started.is_none() {
                    job.started = Some(Instant::now());
                }
                self.run_step(id, n, cx);
            }
            Some(JobEffect::StopProcess) => job.stop.stop(),
            Some(JobEffect::Finished) => self.finished(id, cx),
            None => {}
        }
        cx.notify();
    }

    /// Runs step `n` of a job in the background, logs it, and moves the job on. A job whose offer
    /// saves the working tree saves and pins it before its first step.
    fn run_step(&mut self, id: JobId, n: usize, cx: &mut Context<Self>) {
        let Some(job) = self.jobs.iter().find(|j| j.id == id) else {
            return;
        };
        let request = job.request.clone();
        let stop = job.stop.clone();
        let git = self.git.clone();
        let save_first = n == 0 && request.offer.as_ref().is_some_and(Offer::saves_worktree);
        cx.spawn(async move |this, cx| {
            let (results, saved) = cx
                .background_executor()
                .spawn(async move {
                    let mut results = Vec::new();
                    let mut saved = None;
                    let run = |step: &Step| {
                        let began = Instant::now();
                        let result = git.run_stoppable(
                            &request.path,
                            &step.command,
                            step.input.as_deref(),
                            &stop,
                        );
                        (step.command.to_string(), result, began.elapsed())
                    };
                    if save_first {
                        let save = Step::from(Command::from(StashCreate::default()));
                        let (line, result, took) = run(&save);
                        if let Ok(out) = &result
                            && let Ok(Some(id)) = StashCreate::parse(&out.stdout)
                        {
                            let pin = Step::from(Command::from(UpdateRef {
                                name: Some(request.before.pin.clone()),
                                value: Some(id.clone().into()),
                            }));
                            results.push((line, result, took));
                            results.push(run(&pin));
                            saved = Some(id);
                        } else {
                            results.push((line, result, took));
                        }
                    }
                    results.push(run(&request.steps[n]));
                    (results, saved)
                })
                .await;
            this.update(cx, |jobs, cx| {
                if let Some(job) = jobs.jobs.iter_mut().find(|j| j.id == id)
                    && saved.is_some()
                {
                    job.request.before.saved = saved;
                }
                let mut event = JobEvent::StepSucceeded;
                for (line, result, took) in results {
                    let (exit, output) = match &result {
                        Ok(out) => (Exit::Succeeded, format!("{}{}", out.stdout, out.stderr)),
                        Err(GitError::Stopped { .. }) => (Exit::Cancelled, String::new()),
                        Err(GitError::Failed { stdout, stderr, .. }) => (
                            Exit::Failed(result.as_ref().unwrap_err().reason()),
                            format!("{stdout}{stderr}"),
                        ),
                        Err(e) => (Exit::Failed(e.reason()), e.to_string()),
                    };
                    event = match &exit {
                        Exit::Succeeded => JobEvent::StepSucceeded,
                        Exit::Cancelled => JobEvent::StepStopped,
                        Exit::Failed(why) => JobEvent::StepFailed(why.clone()),
                    };
                    jobs.log(id, line, exit, output, took.as_millis() as u64);
                }
                jobs.send(id, event, cx);
            })
            .ok();
        })
        .detach();
    }

    fn log(&mut self, id: JobId, command: String, exit: Exit, output: String, millis: u64) {
        let Some(job) = self.jobs.iter().find(|j| j.id == id) else {
            return;
        };
        let entry = ActivityEntry {
            at: clock::now(),
            repo: job.request.repo.clone(),
            job: id,
            title: job.request.title.clone(),
            command,
            exit: exit.clone(),
            output: cap_output(output.trim_end(), OUTPUT_LIMIT),
            millis,
        };
        let quiet = job.request.background && exit == Exit::Succeeded;
        if !quiet && let Err(e) = files::append(&entry) {
            self.file_error = Some(e);
        }
        self.activity.push(entry);
    }

    /// A job is over: tell whoever's listening, journal its undo, and start the repository's next.
    fn finished(&mut self, id: JobId, cx: &mut Context<Self>) {
        let Some(job) = self.jobs.iter().find(|j| j.id == id) else {
            return;
        };
        let request = job.request.clone();
        let result = match &job.state {
            JobState::Succeeded => Ok(request.done.clone()),
            JobState::Failed { reason, .. } => Err(reason.clone()),
            _ => Err("Cancelled".to_owned()),
        };
        if result.is_ok()
            && let Some(restore) = request.offer.as_ref().and_then(|o| o.undo(&request.before))
        {
            self.journal_entry(id, &request, restore, cx);
        }
        // An undo that worked is done with.
        if result.is_ok()
            && let Some(Offer::Undo(restore)) = &request.offer
        {
            let undone: Vec<String> = self
                .journal
                .iter()
                .filter(|e| e.repo == request.repo && &e.restore == restore)
                .map(|e| e.id.clone())
                .collect();
            for entry in undone {
                self.forget(&entry, cx);
            }
        }
        cx.emit(JobFinished {
            repo: request.repo.clone(),
            result,
            background: request.background,
            offer: request.offer.clone(),
        });
        // Keep only recent finished jobs in memory.
        let over = self.jobs.iter().filter(|j| j.state.is_over()).count();
        if over > KEEP_FINISHED {
            let mut drop = over - KEEP_FINISHED;
            self.jobs.retain(|j| {
                if drop > 0 && j.state.is_over() {
                    drop -= 1;
                    false
                } else {
                    true
                }
            });
        }
        self.pump(&request.repo, cx);
    }

    /// Records an undo, with where HEAD ended up (so it's only offered while nothing has moved it).
    fn journal_entry(
        &mut self,
        id: JobId,
        request: &JobRequest,
        restore: Restore,
        cx: &mut Context<Self>,
    ) {
        let git = self.git.clone();
        let path = request.path.clone();
        let entry = JournalEntry {
            id: request
                .before
                .pin
                .strip_prefix(UNDO_REFS)
                .map_or_else(|| format!("{}-{}", clock::now().0, id.0), str::to_owned),
            repo: request.repo.clone(),
            at: clock::now(),
            done: request.done.clone(),
            restore,
            head_after: None,
        };
        cx.spawn(async move |this, cx| {
            let head = cx
                .background_executor()
                .spawn(async move {
                    git.read(
                        &path,
                        RevParse {
                            revision: Some(Revision::new("HEAD")),
                        },
                    )
                    .ok()
                })
                .await;
            this.update(cx, |jobs, cx| {
                jobs.journal.push(JournalEntry {
                    head_after: head,
                    ..entry
                });
                jobs.save_journal();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

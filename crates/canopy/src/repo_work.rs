//! A repository's working tabs (Changes, History, Stashes) and running Canopy's offers.
//!
//! Every change runs through git (`git-cli`); afterwards the repository is read again, and what's
//! shown follows from that reading. Diffs and the log are loaded for the reading (or the commit)
//! they belong to, and loaded again when that changes. What can be done to a stash, a branch, a
//! commit or a worktree comes from `canopy_core::offers`: this file only shows the offers, asks
//! before the destructive ones, runs their steps, and offers their undo.

use std::path::PathBuf;

use canopy_core::prelude::*;
use git_cli::prelude::*;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, FontWeight, SharedString, WeakEntity, div, px};

use crate::clock;
use crate::fleet::present;
use crate::forms::{FormKind, form_button};
use crate::icons::{Icon, icon};
use crate::input::{InputEvent, TextInput};
use crate::jobs::{JobFinished, JobRequest};
use crate::shell::Shell;
use crate::theme::{MONO, theme};
use crate::ui::{Tone, badge, card, copy_button, copyable, icon_button, section_label, switch};

/// The most of a file's text shown as "added" for an untracked file.
const UNTRACKED_LIMIT: usize = 200_000;

/// Something done to the shell when a control is used.
type ShellAction = Box<dyn Fn(&mut Shell, &mut Context<Shell>)>;

/// Which file, side and reading a diff was loaded for.
type DiffFor = (FilePath, Side, Timestamp);

/// Something loaded in the background.
#[derive(Debug, Clone)]
pub enum Load<T> {
    Loading,
    Loaded(T),
    Failed(String),
}

/// A destructive offer waiting for the user to confirm it.
pub struct Pending {
    pub offer: Offer,
    /// For offers that need a second confirmation: the first was given.
    pub confirmed_once: bool,
}

/// The working tabs' state, for the open repository.
pub struct RepoWork {
    pub key: RepoKey,
    pub path: PathBuf,
    git: Git,
    // Changes
    selected: Option<(FilePath, Side)>,
    diff: Option<(DiffFor, Load<Vec<FileDiff>>)>,
    subject: Entity<TextInput>,
    body: Entity<TextInput>,
    // History
    log: Option<(Timestamp, Load<Vec<LogEntry>>)>,
    selected_commit: Option<CommitId>,
    commit_diff: Option<(CommitId, Load<Vec<FileDiff>>)>,
    // Stashes
    selected_stash: Option<CommitId>,
    stash_diff: Option<(CommitId, Load<Vec<FileDiff>>)>,
    // Branches
    pub new_branch: Entity<TextInput>,
    // Changes: amending instead of committing
    pub amend: bool,
    // Running offers
    pub notice: Option<Result<String, String>>,
    pending: Option<Pending>,
}

impl RepoWork {
    /// A confirmation is showing.
    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn new(key: RepoKey, path: PathBuf, cx: &mut Context<Shell>) -> Self {
        let subject = cx.new(|cx| TextInput::new(cx).placeholder("Summary"));
        let body = cx.new(|cx| TextInput::new(cx).placeholder("Description (optional)"));
        let new_branch = cx.new(|cx| TextInput::new(cx).mono(true).placeholder("new-branch-name"));
        cx.subscribe(&subject, |shell, _, event, cx| {
            if *event == InputEvent::Submit {
                shell.commit(cx);
            }
        })
        .detach();
        cx.subscribe(&new_branch, |shell, _, event, cx| {
            if *event == InputEvent::Submit {
                shell.create_branch(cx);
            }
        })
        .detach();
        RepoWork {
            key,
            path,
            git: Git::new(),
            selected: None,
            diff: None,
            subject,
            body,
            log: None,
            selected_commit: None,
            commit_diff: None,
            selected_stash: None,
            stash_diff: None,
            new_branch,
            amend: false,
            notice: None,
            pending: None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Running things

impl Shell {
    fn work(&mut self) -> Option<&mut RepoWork> {
        self.repo_work.as_mut()
    }

    /// The open repository's facts, as last read.
    pub fn open_facts(&self, cx: &App) -> Option<Snapshot> {
        let key = &self.repo_work.as_ref()?.key;
        self.fleet
            .read(cx)
            .repos
            .get(key)?
            .reading
            .snapshot()
            .cloned()
    }

    /// Runs an offer as a job on the open repository (or, for a clone, in the root folder). What
    /// it says when it ends is set by `job_finished`.
    pub fn submit_offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        let (repo, path) = if offer.runs_in_root() {
            (RepoKey::new(""), self.fleet.read(cx).root().to_path_buf())
        } else {
            let Some(work) = self.repo_work.as_ref() else {
                return;
            };
            (work.key.clone(), work.path.clone())
        };
        if let Some(work) = self.work() {
            work.notice = None;
        }
        self.submit_offer_to(repo, path, offer, cx);
    }

    /// Runs an offer as a job on any repository.
    pub fn submit_offer_to(
        &mut self,
        repo: RepoKey,
        path: PathBuf,
        offer: Offer,
        cx: &mut Context<Self>,
    ) {
        let done = present::offer_done(&offer);
        self.submit_offer_saying(repo, path, offer, done, cx);
    }

    /// Runs an offer as a job, saying `done` when it has worked.
    fn submit_offer_saying(
        &mut self,
        repo: RepoKey,
        path: PathBuf,
        offer: Offer,
        done: String,
        cx: &mut Context<Self>,
    ) {
        let head = self
            .fleet
            .read(cx)
            .repos
            .get(&repo)
            .and_then(|e| e.reading.snapshot())
            .and_then(|s| s.facts.status.head.commit.clone());
        let pin = self.jobs.read(cx).new_pin();
        let request = JobRequest {
            repo,
            path,
            title: offer.label(),
            done,
            steps: offer.steps(&pin),
            before: Before {
                head,
                saved: None,
                pin,
            },
            offer: Some(offer),
            background: false,
        };
        self.jobs.update(cx, |jobs, cx| jobs.submit(request, cx));
        cx.notify();
    }

    /// Undoes a change in any repository (from the activity drawer).
    pub fn undo_anywhere(&mut self, entry: JournalEntry, cx: &mut Context<Self>) {
        let Some(path) = self
            .fleet
            .read(cx)
            .repos
            .get(&entry.repo)
            .map(|e| e.path.clone())
        else {
            return;
        };
        if let Some(work) = self.work() {
            work.notice = None;
        }
        // Moving the branch back keeps every edit but may unstage it (`Restore::MoveHead`): say so
        // when there's something staged to lose its staging.
        let staged = self
            .fleet
            .read(cx)
            .repos
            .get(&entry.repo)
            .and_then(|e| e.reading.snapshot())
            .is_some_and(|s| !changes(&s.facts.status).staged.is_empty());
        let unstages = matches!(
            entry.restore,
            Restore::MoveHead { saved: None, .. } | Restore::ResetBack { soft: false, .. }
        ) && staged;
        let done = if unstages {
            format!(
                "Undone: {}. Your staged edits are kept, now unstaged.",
                entry.done
            )
        } else {
            format!("Undone: {}", entry.done)
        };
        self.submit_offer_saying(entry.repo, path, Offer::Undo(entry.restore), done, cx);
    }

    /// One git command that isn't an offer (staging, committing), as a job.
    fn change(
        &mut self,
        title: &str,
        command: Command,
        input: Option<String>,
        done: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(work) = self.repo_work.as_mut() else {
            return;
        };
        work.notice = None;
        let request = JobRequest {
            repo: work.key.clone(),
            path: work.path.clone(),
            title: title.to_owned(),
            done: done.unwrap_or_default(),
            steps: vec![Step { command, input }],
            offer: None,
            before: Before::default(),
            background: false,
        };
        self.jobs.update(cx, |jobs, cx| jobs.submit(request, cx));
        cx.notify();
    }

    /// A job ended: if it's the open repository's, say how it went.
    pub fn job_finished(&mut self, done: &JobFinished, cx: &mut Context<Self>) {
        if done.background {
            return;
        }
        if let Some(Offer::CloneRepo { folder, .. } | Offer::InitRepo { folder }) = &done.offer {
            // Opened as soon as the rescan finds it.
            if done.result.is_ok() {
                self.open_when_found = Some(RepoKey::new(folder.to_string_lossy()));
            }
            self.dashboard_notice = Some(done.result.clone());
            cx.notify();
            return;
        }
        if let Some(work) = self.work()
            && work.key == done.repo
        {
            work.notice = match &done.result {
                Ok(text) if text.is_empty() => None,
                Ok(text) => Some(Ok(text.clone())),
                Err(reason) => Some(Err(reason.clone())),
            };
            cx.notify();
        }
    }

    /// Runs an offer: destructive ones ask first (twice for a protected branch).
    pub fn run_offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        if offer.destructive() {
            if let Some(work) = self.work() {
                work.pending = Some(Pending {
                    offer,
                    confirmed_once: false,
                });
            }
            cx.notify();
            return;
        }
        self.submit_offer(offer, cx);
    }

    pub fn confirm_pending(&mut self, cx: &mut Context<Self>) {
        let Some(work) = self.work() else { return };
        let Some(pending) = work.pending.as_mut() else {
            return;
        };
        if pending.offer.needs_second_confirmation() && !pending.confirmed_once {
            pending.confirmed_once = true;
            cx.notify();
            return;
        }
        let offer = work.pending.take().unwrap().offer;
        self.submit_offer(offer, cx);
    }

    pub fn cancel_pending(&mut self, cx: &mut Context<Self>) {
        if let Some(work) = self.work() {
            work.pending = None;
            cx.notify();
        }
    }

    /// The open repository's newest change that can still be undone.
    fn latest_undo(&self, cx: &App) -> Option<JournalEntry> {
        let key = &self.repo_work.as_ref()?.key;
        let snapshot = self.open_facts(cx)?;
        undoable(&self.jobs.read(cx).journal, key, &snapshot.facts)
            .first()
            .map(|e| (*e).clone())
    }

    pub fn undo_entry(&mut self, entry: JournalEntry, cx: &mut Context<Self>) {
        self.undo_anywhere(entry, cx);
    }

    fn select_file(&mut self, file: (FilePath, Side), cx: &mut Context<Self>) {
        if let Some(work) = self.work() {
            work.selected = Some(file);
            cx.notify();
        }
    }

    fn select_commit(&mut self, id: CommitId, cx: &mut Context<Self>) {
        if let Some(work) = self.work() {
            work.selected_commit = Some(id);
            cx.notify();
        }
    }

    fn select_stash(&mut self, id: CommitId, cx: &mut Context<Self>) {
        if let Some(work) = self.work() {
            work.selected_stash = Some(id);
            cx.notify();
        }
    }

    fn stage(&mut self, paths: Vec<FilePath>, cx: &mut Context<Self>) {
        self.change(
            "Staging…",
            Stage {
                paths,
                ..Default::default()
            }
            .into(),
            None,
            None,
            cx,
        );
    }

    fn stage_all(&mut self, cx: &mut Context<Self>) {
        self.change(
            "Staging…",
            Stage {
                all: true,
                ..Default::default()
            }
            .into(),
            None,
            None,
            cx,
        );
    }

    fn unstage(&mut self, paths: Vec<FilePath>, first_commit: bool, cx: &mut Context<Self>) {
        let command: Command = if first_commit {
            UnstageNew { paths }.into()
        } else {
            Unstage { paths }.into()
        };
        self.change("Unstaging…", command, None, None, cx);
    }

    fn apply_hunk(&mut self, patch: String, reverse: bool, cx: &mut Context<Self>) {
        let label = if reverse {
            "Unstaging…"
        } else {
            "Staging…"
        };
        self.change(
            label,
            ApplyPatch {
                cached: true,
                reverse,
            }
            .into(),
            Some(patch),
            None,
            cx,
        );
    }

    fn commit(&mut self, cx: &mut Context<Self>) {
        let Some(work) = self.repo_work.as_ref() else {
            return;
        };
        let subject = work.subject.read(cx).text().trim().to_owned();
        let body = work.body.read(cx).text().trim().to_owned();
        let staged = self
            .fleet
            .read(cx)
            .repos
            .get(&work.key)
            .and_then(|e| e.reading.snapshot())
            .is_some_and(|s| !changes(&s.facts.status).staged.is_empty());
        let amending = work.amend;
        let problem = if !staged && !amending {
            Some("Stage something to commit first.")
        } else if subject.is_empty() {
            Some("Write a summary first.")
        } else {
            None
        };
        if let Some(problem) = problem {
            if let Some(work) = self.work() {
                work.notice = Some(Err(problem.to_owned()));
            }
            cx.notify();
            return;
        }
        let message = if body.is_empty() {
            format!("{subject}\n")
        } else {
            format!("{subject}\n\n{body}\n")
        };
        let (subject_input, body_input) = (work.subject.clone(), work.body.clone());
        if amending {
            let facts = self.open_facts(cx).map(|s| s.facts);
            match facts.as_ref().map(|f| amend(f, &message)) {
                Some(Ok(offer)) => {
                    subject_input.update(cx, |i, cx| i.set_text("", cx));
                    body_input.update(cx, |i, cx| i.set_text("", cx));
                    if let Some(work) = self.work() {
                        work.amend = false;
                    }
                    self.run_offer(offer, cx);
                }
                Some(Err(e)) => {
                    if let Some(work) = self.work() {
                        work.notice = Some(Err(e.to_string()));
                    }
                    cx.notify();
                }
                None => {}
            }
            return;
        }
        subject_input.update(cx, |i, cx| i.set_text("", cx));
        body_input.update(cx, |i, cx| i.set_text("", cx));
        self.change(
            "Committing…",
            Commit::default().into(),
            Some(message),
            Some(format!("Committed \"{subject}\"")),
            cx,
        );
    }

    /// Amending: the summary starts as the last commit's, if nothing's been typed.
    fn set_amend(&mut self, on: bool, cx: &mut Context<Self>) {
        let last = self
            .open_facts(cx)
            .and_then(|s| s.facts.head_commit.map(|c| c.subject));
        let Some(work) = self.work() else { return };
        work.amend = on;
        let subject = work.subject.clone();
        if on
            && subject.read(cx).text().is_empty()
            && let Some(last) = last
        {
            subject.update(cx, |i, cx| i.set_text(last, cx));
        }
        cx.notify();
    }

    pub fn create_branch(&mut self, cx: &mut Context<Self>) {
        let Some(work) = self.repo_work.as_ref() else {
            return;
        };
        let input = work.new_branch.clone();
        let text = input.read(cx).text().trim().to_owned();
        match text.parse::<BranchName>() {
            Ok(name) => {
                input.update(cx, |i, cx| i.set_text("", cx));
                self.change(
                    "Creating…",
                    SwitchCreate {
                        name: Some(name.clone()),
                        start: None,
                    }
                    .into(),
                    None,
                    Some(format!("On new branch {name}")),
                    cx,
                );
            }
            Err(_) => {
                if let Some(work) = self.work() {
                    work.notice = Some(Err(format!("\"{text}\" isn't a branch name git accepts.")));
                }
                cx.notify();
            }
        }
    }

    /// Starts loading whatever the open tab shows that's missing or out of date.
    fn ensure_loaded(&mut self, read_at: Timestamp, want_log: bool, cx: &mut Context<Self>) {
        let Some(work) = self.repo_work.as_mut() else {
            return;
        };
        let (git, repo) = (work.git.clone(), work.path.clone());

        if let Some((path, side)) = work.selected.clone() {
            let wanted = (path.clone(), side, read_at);
            if work.diff.as_ref().is_none_or(|(for_, _)| *for_ != wanted) {
                work.diff = Some((wanted.clone(), Load::Loading));
                let (git, repo) = (git.clone(), repo.clone());
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move { load_diff(&git, &repo, &path, side) })
                        .await;
                    this.update(cx, |shell, cx| {
                        if let Some(work) = shell.work()
                            && work.diff.as_ref().is_some_and(|(for_, _)| *for_ == wanted)
                        {
                            work.diff =
                                Some((wanted, result.map_or_else(Load::Failed, Load::Loaded)));
                            cx.notify();
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }

        if want_log && work.log.as_ref().is_none_or(|(for_, _)| *for_ != read_at) {
            work.log = Some((read_at, Load::Loading));
            let (git, repo) = (git.clone(), repo.clone());
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        git.read(
                            &repo,
                            Log {
                                max_count: Some(300),
                                ..Default::default()
                            },
                        )
                        .map_err(|e| e.reason())
                    })
                    .await;
                this.update(cx, |shell, cx| {
                    if let Some(work) = shell.work()
                        && work.log.as_ref().is_some_and(|(for_, _)| *for_ == read_at)
                    {
                        work.log = Some((read_at, result.map_or_else(Load::Failed, Load::Loaded)));
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }

        // A commit's or a stash's changes never change, so each is loaded once.
        let commit_wanted = work
            .selected_commit
            .clone()
            .filter(|id| work.commit_diff.as_ref().is_none_or(|(for_, _)| for_ != id));
        if let Some(id) = commit_wanted {
            work.commit_diff = Some((id.clone(), Load::Loading));
            let (git, repo) = (git.clone(), repo.clone());
            cx.spawn(async move |this, cx| {
                let rev = Revision::new(id.as_str());
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        git.read(&repo, Show { commit: Some(rev) })
                            .map_err(|e| e.reason())
                    })
                    .await;
                this.update(cx, |shell, cx| {
                    if let Some(work) = shell.work()
                        && work
                            .commit_diff
                            .as_ref()
                            .is_some_and(|(for_, _)| *for_ == id)
                    {
                        work.commit_diff =
                            Some((id, result.map_or_else(Load::Failed, Load::Loaded)));
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        let stash_wanted = work
            .selected_stash
            .clone()
            .filter(|id| work.stash_diff.as_ref().is_none_or(|(for_, _)| for_ != id));
        if let Some(id) = stash_wanted {
            work.stash_diff = Some((id.clone(), Load::Loading));
            cx.spawn(async move |this, cx| {
                let rev = Revision::new(id.as_str());
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        git.read(&repo, StashShow { stash: Some(rev) })
                            .map_err(|e| e.reason())
                    })
                    .await;
                this.update(cx, |shell, cx| {
                    if let Some(work) = shell.work()
                        && work
                            .stash_diff
                            .as_ref()
                            .is_some_and(|(for_, _)| *for_ == id)
                    {
                        work.stash_diff =
                            Some((id, result.map_or_else(Load::Failed, Load::Loaded)));
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Shared pieces

/// A button for each offer.
pub fn offer_buttons(
    offers: Vec<Offer>,
    this: &WeakEntity<Shell>,
    id: &str,
    cx: &App,
) -> Vec<AnyElement> {
    let t = theme(cx);
    offers
        .into_iter()
        .enumerate()
        .map(|(i, offer)| {
            let this = this.clone();
            let destructive = offer.destructive();
            let label = offer.label();
            let hover = t.hover;
            div()
                .id(SharedString::from(format!("{id}-offer-{i}")))
                .flex_shrink_0()
                .px_2()
                .py(px(2.))
                .rounded(px(2.))
                .border_1()
                .border_color(t.border)
                .bg(t.surface)
                .text_xs()
                .text_color(if destructive { t.fail } else { t.text })
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    let offer = offer.clone();
                    this.update(cx, |s, cx| s.run_offer(offer, cx)).ok();
                })
                .child(label)
                .into_any_element()
        })
        .collect()
}

impl Shell {
    /// What's running (with Cancel), what the last change said, and Undo for the newest change
    /// that can still be undone: shown above every tab.
    pub fn render_notice(&self, this: &WeakEntity<Shell>, cx: &App) -> Option<AnyElement> {
        let t = theme(cx);
        let work = self.repo_work.as_ref()?;
        let jobs = self.jobs.read(cx);
        let running = jobs
            .current(&work.key)
            .map(|j| (j.id, j.request.title.clone()));
        let undo = self.latest_undo(cx);
        let (text, color) = match (&running, &work.notice) {
            (Some((_, title)), _) => (format!("{title}…"), t.text_muted),
            (None, Some(Ok(done))) => (done.clone(), t.ok),
            (None, Some(Err(reason))) => (reason.clone(), t.fail),
            (None, None) => (undo.as_ref()?.done.clone(), t.text_muted),
        };
        let link = |id: &'static str, label: &'static str, color, on: ShellAction| {
            let this = this.clone();
            div()
                .id(id)
                .text_sm()
                .text_color(color)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    this.update(cx, |s, cx| on(s, cx)).ok();
                })
                .child(label)
        };
        let cancel = running.map(|(id, _)| {
            link(
                "cancel-job",
                "Cancel",
                t.fail,
                Box::new(move |s, cx| s.jobs.update(cx, |j, cx| j.cancel(id, cx))),
            )
        });
        let undo = undo.filter(|_| cancel.is_none()).map(|entry| {
            link(
                "undo",
                "Undo",
                t.accent,
                Box::new(move |s, cx| s.undo_entry(entry.clone(), cx)),
            )
        });
        Some(
            div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .rounded(px(2.))
                .bg(t.surface)
                .border_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .text_color(color)
                        .child(text),
                )
                .children(cancel)
                .children(undo)
                .into_any_element(),
        )
    }

    /// The confirmation for a destructive offer, over the whole window.
    pub fn render_confirm(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = theme(cx);
        let pending = self.repo_work.as_ref()?.pending.as_ref()?;
        let (title, body) = present::offer_confirmation(&pending.offer, pending.confirmed_once);
        let this = cx.entity().downgrade();
        let (cancel_this, confirm_this) = (this.clone(), this);
        let action = if pending.offer.needs_second_confirmation() && !pending.confirmed_once {
            "Continue".to_owned()
        } else {
            pending.offer.label()
        };
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.35))
                .child(
                    card(cx)
                        .w(px(420.))
                        .p_5()
                        .gap_3()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(div().text_sm().text_color(t.text_muted).child(body))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(icon_button(
                                    "confirm-cancel",
                                    Icon::Close,
                                    "Cancel",
                                    cx,
                                    move |_, _, cx| {
                                        cancel_this.update(cx, |s, cx| s.cancel_pending(cx)).ok();
                                    },
                                ))
                                .child(
                                    div()
                                        .id("confirm-go")
                                        .px_3()
                                        .py(px(5.))
                                        .rounded(px(2.))
                                        .bg(t.fail)
                                        .text_color(gpui::white())
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            confirm_this
                                                .update(cx, |s, cx| s.confirm_pending(cx))
                                                .ok();
                                        })
                                        .child(action),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// Files' diffs, hunk by hunk. With `hunks`, each hunk gets its Stage or Unstage action.
fn files_view(
    files: &[FileDiff],
    hunks: Option<(Side, WeakEntity<Shell>)>,
    cx: &App,
) -> AnyElement {
    let t = theme(cx);
    if files.is_empty() {
        return div()
            .p_4()
            .text_sm()
            .text_color(t.text_faint)
            .child("No differences to show.")
            .into_any_element();
    }
    let hunk_action = |file: &FileDiff, i: usize| -> Option<AnyElement> {
        let (side, this) = hunks.clone()?;
        let (label, reverse) = match side {
            Side::Unstaged => ("Stage hunk", false),
            Side::Staged => ("Unstage hunk", true),
            Side::Untracked | Side::Conflicted => return None,
        };
        let patch = file.patch_for(i)?;
        let changed = ChangedFile {
            path: file.path.clone(),
            side,
            change: Change::Modified,
        };
        let discard = hunk_offer(&changed, patch.clone()).map(|offer| {
            let this = this.clone();
            div()
                .id(SharedString::from(format!(
                    "hunk-discard-{}-{i}",
                    file.path
                )))
                .text_xs()
                .text_color(t.fail)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    let offer = offer.clone();
                    this.update(cx, |s, cx| s.run_offer(offer, cx)).ok();
                })
                .child("Discard")
        });
        Some(
            div()
                .flex()
                .gap_3()
                .child(
                    div()
                        .id(SharedString::from(format!("hunk-{}-{i}", file.path)))
                        .text_xs()
                        .text_color(t.accent)
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            this.update(cx, |s, cx| s.apply_hunk(patch.clone(), reverse, cx))
                                .ok();
                        })
                        .child(label),
                )
                .children(discard)
                .into_any_element(),
        )
    };
    let several = files.len() > 1;
    div()
        .flex()
        .flex_col()
        .children(files.iter().flat_map(|file| {
            let title = several.then(|| {
                let (added, removed) = file.counts();
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(t.border)
                    .child(icon(Icon::File).text_color(t.text_faint))
                    .child(
                        div()
                            .flex_1()
                            .font_family(MONO)
                            .text_sm()
                            .truncate()
                            .child(file.path.to_string()),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.ok)
                            .child(format!("+{added}")),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.fail)
                            .child(format!("-{removed}")),
                    )
                    .into_any_element()
            });
            let binary = file.binary.then(|| {
                div()
                    .px_4()
                    .py_2()
                    .text_sm()
                    .text_color(t.text_faint)
                    .child("A binary file: no text to show.")
                    .into_any_element()
            });
            let hunk_views = file.hunks.iter().enumerate().map(|(i, hunk)| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_1()
                            .bg(t.surface_alt)
                            .border_b_1()
                            .border_color(t.border)
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(format!(
                                        "@@ -{},{} +{},{} @@",
                                        hunk.old_start,
                                        hunk.old_count,
                                        hunk.new_start,
                                        hunk.new_count
                                    )),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_muted)
                                    .child(hunk.section.clone()),
                            )
                            .children(hunk_action(file, i)),
                    )
                    .children(hunk.lines.iter().map(|line| diff_line(line, cx)))
                    .into_any_element()
            });
            title
                .into_iter()
                .chain(binary)
                .chain(hunk_views)
                .collect::<Vec<_>>()
        }))
        .into_any_element()
}

fn load_view<T>(
    load: Option<&Load<T>>,
    cx: &App,
    loaded: impl FnOnce(&T) -> AnyElement,
) -> AnyElement {
    let t = theme(cx);
    match load {
        None | Some(Load::Loading) => div()
            .p_4()
            .text_sm()
            .text_color(t.text_faint)
            .child("Loading…")
            .into_any_element(),
        Some(Load::Failed(e)) => div()
            .p_4()
            .text_sm()
            .text_color(t.fail)
            .child(e.clone())
            .into_any_element(),
        Some(Load::Loaded(value)) => loaded(value),
    }
}

/// A two-pane layout: a list on the left, the selected thing on the right; each scrolls itself.
fn split(
    id: &'static str,
    left: AnyElement,
    right: AnyElement,
    width: f32,
    cx: &App,
) -> AnyElement {
    div()
        .flex()
        .gap_4()
        .size_full()
        .child(
            card(cx).w(px(width)).flex_shrink_0().h_full().child(
                div()
                    .id(id)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(left),
            ),
        )
        .child(right)
        .into_any_element()
}

fn detail_card(header: AnyElement, body: AnyElement, cx: &App) -> AnyElement {
    let t = theme(cx);
    card(cx)
        .flex_1()
        .min_w_0()
        .h_full()
        .child(
            div()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(t.border)
                .child(header),
        )
        .child(
            div()
                .id("detail-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(body),
        )
        .into_any_element()
}

fn empty(icon_kind: Icon, title: &'static str, body: &'static str, cx: &App) -> AnyElement {
    let t = theme(cx);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_16()
        .child(icon(icon_kind).size(px(32.)).text_color(t.text_faint))
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().text_sm().text_color(t.text_muted).child(body))
        .into_any_element()
}

// ---------------------------------------------------------------------------------------------
// Changes

impl Shell {
    pub fn render_changes(
        &mut self,
        facts: &RepoFacts,
        read_at: Timestamp,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme(cx);
        let this = cx.entity().downgrade();
        let groups = changes(&facts.status);
        let first_commit = facts.status.head.commit.is_none();
        if let Some(work) = self.work() {
            let still_there = work
                .selected
                .as_ref()
                .is_some_and(|(p, s)| groups.all().any(|f| &f.path == p && f.side == *s));
            if !still_there {
                work.selected = groups.all().next().map(|f| (f.path.clone(), f.side));
            }
        }
        self.ensure_loaded(read_at, false, cx);
        let Some(work) = self.repo_work.as_ref() else {
            return div().into_any_element();
        };
        if groups.is_empty() {
            return empty(
                Icon::Clean,
                "No changes",
                "Everything here is committed.",
                cx,
            );
        }

        let selected = work.selected.clone();
        let file_row = |f: &ChangedFile| -> AnyElement {
            let (dir, name) = f
                .path
                .as_str()
                .rsplit_once('/')
                .map_or(("", f.path.as_str()), |(d, n)| (d, n));
            let (change_icon, tone) = match (f.side, f.change) {
                (Side::Conflicted, _) => (Icon::HalfDone, Tone::Fail),
                (Side::Untracked, _) => (Icon::FileUntracked, Tone::Idle),
                (_, Change::Added | Change::Copied) => (Icon::FileAdded, Tone::Ok),
                (_, Change::Deleted) => (Icon::FileDeleted, Tone::Fail),
                (_, Change::Renamed) => (Icon::FileRenamed, Tone::Idle),
                _ => (Icon::FileModified, Tone::Warn),
            };
            let (_, color) = tone.colors(&t);
            let is_selected = selected.as_ref() == Some(&(f.path.clone(), f.side));
            let (this_select, this_act) = (this.clone(), this.clone());
            let key = (f.path.clone(), f.side);
            let (path, side) = (f.path.clone(), f.side);
            let (action, label): (ShellAction, &str) = match side {
                Side::Staged => (
                    Box::new(move |s, cx| s.unstage(vec![path.clone()], first_commit, cx)),
                    "Unstage",
                ),
                Side::Conflicted => (
                    Box::new(move |s, cx| s.stage(vec![path.clone()], cx)),
                    "Mark resolved",
                ),
                Side::Unstaged | Side::Untracked => (
                    Box::new(move |s, cx| s.stage(vec![path.clone()], cx)),
                    "Stage",
                ),
            };
            let hover = t.hover;
            div()
                .id(SharedString::from(format!("file-{side:?}-{}", f.path)))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py(px(6.))
                .cursor_pointer()
                .when(is_selected, |d| d.bg(t.selected))
                .when(!is_selected, |d| d.hover(move |s| s.bg(hover)))
                .on_click(move |_, _, cx| {
                    this_select
                        .update(cx, |s, cx| s.select_file(key.clone(), cx))
                        .ok();
                })
                .child(icon(change_icon).size(px(14.)).text_color(color))
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .truncate()
                        .text_sm()
                        .child(div().child(name.to_owned()))
                        .when(!dir.is_empty(), |d| {
                            d.child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(dir.to_owned()),
                            )
                        }),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("act-{side:?}-{}", f.path)))
                        .px_2()
                        .rounded(px(2.))
                        .text_xs()
                        .text_color(t.text_muted)
                        .border_1()
                        .border_color(t.border)
                        .bg(t.surface)
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            this_act.update(cx, |s, cx| action(s, cx)).ok();
                        })
                        .child(label),
                )
                .into_any_element()
        };
        let small_action = |id: &'static str, label: &'static str, run: ShellAction| {
            let this = this.clone();
            div()
                .id(id)
                .text_xs()
                .text_color(t.accent)
                .cursor_pointer()
                .on_click(move |_, _, cx| {
                    this.update(cx, |s, cx| run(s, cx)).ok();
                })
                .child(label)
                .into_any_element()
        };
        let group = |title: &'static str,
                     files: &[ChangedFile],
                     action: Option<AnyElement>|
         -> Option<AnyElement> {
            (!files.is_empty()).then(|| {
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .pt_3()
                            .pb_1()
                            .child(section_label(title, cx))
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(files.len().to_string()),
                            )
                            .child(div().flex_1())
                            .children(action),
                    )
                    .children(files.iter().map(&file_row))
                    .into_any_element()
            })
        };
        let staged_paths: Vec<FilePath> = groups.staged.iter().map(|f| f.path.clone()).collect();
        let unstage_all = small_action(
            "unstage-all",
            "Unstage all",
            Box::new(move |s, cx| s.unstage(staged_paths.clone(), first_commit, cx)),
        );
        let stage_all = small_action("stage-all", "Stage all", Box::new(|s, cx| s.stage_all(cx)));
        let toolbar: Vec<AnyElement> = change_offers(facts)
            .into_iter()
            .filter_map(|offer| match offer {
                Offer::StashChanges { .. } => form_button(
                    "stash-form",
                    "Stash…",
                    FormKind::StashChanges,
                    facts,
                    &this,
                    cx,
                ),
                other => offer_buttons(vec![other], &this, "changes", cx).pop(),
            })
            .collect();
        let toolbar = (!toolbar.is_empty()).then(|| {
            div()
                .flex()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(t.border)
                .children(toolbar)
        });
        let list = div()
            .id("changes-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(group("Conflicted", &groups.conflicted, None))
            .children(group("Staged", &groups.staged, Some(unstage_all)))
            .children(group("Changes", &groups.unstaged, Some(stage_all)))
            .children(group("Untracked", &groups.untracked, None));

        let amending = work.amend;
        let commit_button = {
            let this = this.clone();
            icon_button(
                "commit",
                Icon::Commit,
                if amending {
                    "Amend last commit".to_owned()
                } else {
                    format!("Commit {} staged", groups.staged.len())
                },
                cx,
                move |_, _, cx| {
                    this.update(cx, |s, cx| s.commit(cx)).ok();
                },
            )
        };
        let amend_switch = form_open(Form::Amend, facts).is_ok().then(|| {
            let this = this.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_xs()
                .text_color(t.text_muted)
                .child("Amend last commit")
                .child(switch("amend", amending, false, cx, move |on, _, cx| {
                    this.update(cx, |s, cx| s.set_amend(on, cx)).ok();
                }))
        });
        let commit_box = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .border_t_1()
            .border_color(t.border)
            .child(work.subject.clone())
            .child(work.body.clone())
            .children(amend_switch)
            .child(commit_button);
        let left = card(cx)
            .w(px(360.))
            .flex_shrink_0()
            .h_full()
            .children(toolbar)
            .child(list)
            .child(commit_box);

        let right = match work.diff.as_ref() {
            None => card(cx).flex_1().into_any_element(),
            Some(((path, side, _), load)) => {
                let header = div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(Icon::Diff).text_color(t.text_faint))
                    .child(copyable("diff-path", path.to_string(), cx).text_sm())
                    .children(match load {
                        Load::Loaded(files) if !files.is_empty() => {
                            Some(copy_button("copy-diff", patch_text(files), cx))
                        }
                        _ => None,
                    })
                    .child(badge(
                        match side {
                            Side::Staged => "staged",
                            Side::Unstaged => "unstaged",
                            Side::Untracked => "new file",
                            Side::Conflicted => "conflicted",
                        },
                        Tone::Idle,
                        cx,
                    ))
                    .child(div().flex_1())
                    .children(
                        groups
                            .all()
                            .find(|f| &f.path == path && f.side == *side)
                            .map(|f| offer_buttons(file_offers(facts, f), &this, "file", cx))
                            .unwrap_or_default(),
                    )
                    .into_any_element();
                let side = *side;
                let body = load_view(Some(load), cx, |files| {
                    files_view(files, Some((side, this.clone())), cx)
                });
                detail_card(header, body, cx)
            }
        };
        div()
            .flex()
            .gap_4()
            .size_full()
            .child(left)
            .child(right)
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------------------------
// History

impl Shell {
    pub fn render_history(
        &mut self,
        facts: &RepoFacts,
        read_at: Timestamp,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // Select the newest commit by default, once the log is in.
        let newest = self.repo_work.as_ref().and_then(|w| match &w.log {
            Some((_, Load::Loaded(entries))) => entries.first().map(|e| e.id.clone()),
            _ => None,
        });
        if let Some(work) = self.work()
            && work.selected_commit.is_none()
        {
            work.selected_commit = newest;
        }
        self.ensure_loaded(read_at, true, cx);
        let t = theme(cx);
        let now = clock::now();
        let this = cx.entity().downgrade();
        let Some(work) = self.repo_work.as_ref() else {
            return div().into_any_element();
        };
        let entries: &[LogEntry] = match &work.log {
            Some((_, Load::Loaded(entries))) => entries,
            Some((_, Load::Failed(e))) if e.contains("does not have any commits") => {
                return empty(
                    Icon::History,
                    "No commits yet",
                    "Commit something on the Changes tab.",
                    cx,
                );
            }
            other => {
                return load_view::<Vec<LogEntry>>(other.as_ref().map(|(_, l)| l), cx, |_| {
                    div().into_any_element()
                });
            }
        };
        let selected = work.selected_commit.clone();
        let hover = t.hover;
        let rows = entries.iter().map(|e| {
            let this = this.clone();
            let id = e.id.clone();
            let is_selected = selected.as_ref() == Some(&e.id);
            div()
                .id(SharedString::from(format!("commit-{}", e.id)))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(t.border)
                .cursor_pointer()
                .when(is_selected, |d| d.bg(t.selected))
                .when(!is_selected, |d| d.hover(move |s| s.bg(hover)))
                .on_click(move |_, _, cx| {
                    this.update(cx, |s, cx| s.select_commit(id.clone(), cx))
                        .ok();
                })
                .child(
                    icon(if e.is_merge() {
                        Icon::Merge
                    } else {
                        Icon::Commit
                    })
                    .size(px(14.))
                    .text_color(t.text_faint),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_sm().child(e.subject.clone()))
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(div().font_family(MONO).child(e.id.short().to_owned()))
                                .child(div().truncate().child(e.author.clone())),
                        ),
                )
                .children(e.refs.iter().take(2).map(|r| {
                    badge(
                        r.trim_start_matches("HEAD -> ").to_owned(),
                        if r.starts_with("HEAD") {
                            Tone::Ok
                        } else {
                            Tone::Idle
                        },
                        cx,
                    )
                }))
                .child(
                    div()
                        .w(px(36.))
                        .flex_shrink_0()
                        .flex()
                        .justify_end()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(present::age(e.committed, now)),
                )
                .into_any_element()
        });
        let left = div().flex().flex_col().children(rows).into_any_element();

        let right = match selected
            .as_ref()
            .and_then(|id| entries.iter().find(|e| &e.id == id))
        {
            None => card(cx).flex_1().into_any_element(),
            Some(entry) => {
                let header = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child(entry.subject.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(copyable("commit-id", entry.id.to_string(), cx))
                            .child(entry.author.clone())
                            .child(present::ago(entry.committed, now))
                            .children(entry.refs.iter().map(|r| badge(r.clone(), Tone::Idle, cx))),
                    )
                    .child({
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_2()
                            .children(offer_buttons(
                                commit_offers(facts, entry),
                                &this,
                                "commit",
                                cx,
                            ))
                            .children(form_button(
                                "branch-from",
                                "Branch from here…",
                                FormKind::BranchFrom(entry.id.clone()),
                                facts,
                                &this,
                                cx,
                            ))
                            .children(form_button(
                                "tag-commit",
                                "Tag…",
                                FormKind::CreateTag(entry.id.clone()),
                                facts,
                                &this,
                                cx,
                            ))
                    })
                    .into_any_element();
                let load = work
                    .commit_diff
                    .as_ref()
                    .filter(|(id, _)| *id == entry.id)
                    .map(|(_, l)| l);
                detail_card(
                    header,
                    load_view(load, cx, |files| files_view(files, None, cx)),
                    cx,
                )
            }
        };
        split("history-list", left, right, 420., cx)
    }
}

// ---------------------------------------------------------------------------------------------
// Stashes

impl Shell {
    pub fn render_stashes(
        &mut self,
        facts: &RepoFacts,
        read_at: Timestamp,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if facts.stashes.is_empty() {
            return empty(
                Icon::Stash,
                "No stashes",
                "Stashed changes show here, to look at, apply or drop.",
                cx,
            );
        }
        if let Some(work) = self.work() {
            let still_there = work
                .selected_stash
                .as_ref()
                .is_some_and(|id| facts.stashes.iter().any(|s| &s.commit == id));
            if !still_there {
                work.selected_stash = facts.stashes.first().map(|s| s.commit.clone());
            }
        }
        self.ensure_loaded(read_at, false, cx);
        let t = theme(cx);
        let now = clock::now();
        let this = cx.entity().downgrade();
        let Some(work) = self.repo_work.as_ref() else {
            return div().into_any_element();
        };
        let selected = work.selected_stash.clone();
        let hover = t.hover;
        let rows = facts.stashes.iter().map(|s| {
            let this = this.clone();
            let id = s.commit.clone();
            let is_selected = selected.as_ref() == Some(&s.commit);
            div()
                .id(SharedString::from(format!("stash-{}", s.commit)))
                .flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .border_b_1()
                .border_color(t.border)
                .cursor_pointer()
                .when(is_selected, |d| d.bg(t.selected))
                .when(!is_selected, |d| d.hover(move |s| s.bg(hover)))
                .on_click(move |_, _, cx| {
                    this.update(cx, |s, cx| s.select_stash(id.clone(), cx)).ok();
                })
                .child(icon(Icon::Stash).size(px(14.)).text_color(t.text_faint))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().text_sm().child(s.message.clone()))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(format!("stash@{{{}}}", s.index)),
                        ),
                )
                .child(
                    div()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(present::age(s.created, now)),
                )
                .into_any_element()
        });
        let left = div().flex().flex_col().children(rows).into_any_element();
        let right = match selected
            .as_ref()
            .and_then(|id| facts.stashes.iter().find(|s| &s.commit == id))
        {
            None => card(cx).flex_1().into_any_element(),
            Some(stash) => {
                let header = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child(stash.message.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(format!("Stashed {}", present::ago(stash.created, now))),
                    )
                    .child(div().flex().flex_wrap().gap_2().children(offer_buttons(
                        stash_offers(facts, stash),
                        &this,
                        "stash",
                        cx,
                    )))
                    .into_any_element();
                let load = work
                    .stash_diff
                    .as_ref()
                    .filter(|(id, _)| *id == stash.commit)
                    .map(|(_, l)| l);
                detail_card(
                    header,
                    load_view(load, cx, |files| files_view(files, None, cx)),
                    cx,
                )
            }
        };
        split("stash-list", left, right, 360., cx)
    }
}

fn diff_line(line: &DiffLine, cx: &App) -> AnyElement {
    let t = theme(cx);
    let (bg, sign, color) = match line.kind {
        LineKind::Added => (Some(t.ok_soft), "+", t.text),
        LineKind::Removed => (Some(t.fail_soft), "-", t.text),
        LineKind::Context => (None, " ", t.text_muted),
        LineKind::NoNewline => (None, " ", t.text_faint),
    };
    let number = |n: Option<u32>| {
        div()
            .w(px(40.))
            .flex_shrink_0()
            .flex()
            .justify_end()
            .pr_2()
            .text_color(t.text_faint)
            .child(n.map(|n| n.to_string()).unwrap_or_default())
    };
    div()
        .flex()
        .font_family(MONO)
        .text_xs()
        .when_some(bg, |d, bg| d.bg(bg))
        .child(number(line.old))
        .child(number(line.new))
        .child(
            div()
                .w(px(14.))
                .flex_shrink_0()
                .text_color(t.text_faint)
                .child(sign),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(color)
                .whitespace_nowrap()
                .child(line.text.replace('\t', "    ")),
        )
        .into_any_element()
}

/// A file's diff for one side; for an untracked file, its text as all added.
fn load_diff(
    git: &Git,
    repo: &std::path::Path,
    path: &FilePath,
    side: Side,
) -> Result<Vec<FileDiff>, String> {
    match side {
        Side::Staged => git
            .read(
                repo,
                Diff {
                    cached: true,
                    paths: vec![path.clone()],
                    ..Default::default()
                },
            )
            .map_err(|e| e.reason()),
        Side::Unstaged | Side::Conflicted => git
            .read(
                repo,
                Diff {
                    paths: vec![path.clone()],
                    ..Default::default()
                },
            )
            .map_err(|e| e.reason()),
        Side::Untracked => {
            let bytes = std::fs::read(repo.join(path.as_str())).map_err(|e| e.to_string())?;
            if bytes.len() > UNTRACKED_LIMIT || bytes.contains(&0) {
                return Ok(vec![FileDiff {
                    path: path.clone(),
                    header: String::new(),
                    hunks: Vec::new(),
                    binary: true,
                    combined: false,
                }]);
            }
            let text = String::from_utf8_lossy(&bytes);
            let lines: Vec<DiffLine> = text
                .lines()
                .enumerate()
                .map(|(i, l)| DiffLine {
                    kind: LineKind::Added,
                    text: l.to_owned(),
                    old: None,
                    new: Some(i as u32 + 1),
                })
                .collect();
            let hunk = Hunk {
                old_start: 0,
                old_count: 0,
                new_start: 1,
                new_count: lines.len() as u32,
                section: String::new(),
                lines,
                raw: String::new(),
            };
            Ok(vec![FileDiff {
                path: path.clone(),
                header: String::new(),
                hunks: vec![hunk],
                binary: false,
                combined: false,
            }])
        }
    }
}

/// A diff as git printed it, for copying.
fn patch_text(files: &[FileDiff]) -> String {
    files
        .iter()
        .map(|f| {
            format!(
                "{}{}",
                f.header,
                f.hunks.iter().map(|h| h.raw.as_str()).collect::<String>()
            )
        })
        .collect()
}

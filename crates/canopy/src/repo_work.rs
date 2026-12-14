//! A repository's Changes and History tabs: staging files and hunks, committing, and the log.
//!
//! Every change runs through git (`git-cli`); afterwards the repository is read again, and what's
//! shown follows from that reading. Diffs and the log are loaded for the reading they belong to,
//! and loaded again when the reading changes.

use std::path::PathBuf;

use canopy_core::prelude::*;
use git_cli::prelude::*;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, FontWeight, SharedString, WeakEntity, div, px};

use crate::clock;
use crate::fleet::present;
use crate::icons::{Icon, icon};
use crate::input::{InputEvent, TextInput};
use crate::shell::Shell;
use crate::theme::{MONO, theme};
use crate::ui::{Tone, badge, card, icon_button, section_label};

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

/// The Changes and History tabs' state, for the open repository.
pub struct RepoWork {
    key: RepoKey,
    path: PathBuf,
    git: Git,
    selected: Option<(FilePath, Side)>,
    /// The selected file's diff, and which file, side and reading it's for.
    diff: Option<(DiffFor, Load<Vec<FileDiff>>)>,
    /// The log, and which reading it's for.
    log: Option<(Timestamp, Load<Vec<LogEntry>>)>,
    subject: Entity<TextInput>,
    body: Entity<TextInput>,
    /// What's running, while something is ("Staging…").
    busy: Option<&'static str>,
    /// What the last change said: done, or why it failed.
    notice: Option<Result<String, String>>,
}

impl RepoWork {
    pub fn new(key: RepoKey, path: PathBuf, cx: &mut Context<Shell>) -> Self {
        let subject = cx.new(|cx| TextInput::new(cx).placeholder("Summary"));
        let body = cx.new(|cx| TextInput::new(cx).placeholder("Description (optional)"));
        cx.subscribe(&subject, |shell, _, event, cx| {
            if *event == InputEvent::Submit {
                shell.commit(cx);
            }
        })
        .detach();
        RepoWork {
            key,
            path,
            git: Git::new(),
            selected: None,
            diff: None,
            log: None,
            subject,
            body,
            busy: None,
            notice: None,
        }
    }
}

impl Shell {
    fn work(&mut self) -> Option<&mut RepoWork> {
        self.repo_work.as_mut()
    }

    /// Runs a git command that changes the repository, then reads it again.
    fn change(
        &mut self,
        label: &'static str,
        command: Command,
        input: Option<String>,
        done: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(work) = self.work() else { return };
        if work.busy.is_some() {
            return;
        }
        work.busy = Some(label);
        work.notice = None;
        let (git, path, key) = (work.git.clone(), work.path.clone(), work.key.clone());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { git.run_with_input(&path, &command, input.as_deref()) })
                .await;
            this.update(cx, |shell, cx| {
                if let Some(work) = shell.work() {
                    work.busy = None;
                    work.notice = match result {
                        Ok(_) => done.map(Ok),
                        Err(e) => Some(Err(e.reason())),
                    };
                }
                shell.fleet.update(cx, |fleet, cx| fleet.refresh(&key, cx));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select_file(&mut self, file: (FilePath, Side), cx: &mut Context<Self>) {
        if let Some(work) = self.work() {
            work.selected = Some(file);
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
        let problem = if !staged {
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

    /// Starts loading the selected file's diff and the log, when they're missing or belong to an
    /// older reading.
    fn ensure_loaded(&mut self, read_at: Timestamp, want_log: bool, cx: &mut Context<Self>) {
        let Some(work) = self.repo_work.as_mut() else {
            return;
        };
        if let Some((path, side)) = work.selected.clone() {
            let wanted = (path.clone(), side, read_at);
            if work.diff.as_ref().is_none_or(|(for_, _)| *for_ != wanted) {
                work.diff = Some((wanted.clone(), Load::Loading));
                let (git, repo) = (work.git.clone(), work.path.clone());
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
            let (git, repo) = (work.git.clone(), work.path.clone());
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
    }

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
        // Keep a selection that still exists; otherwise select the first file.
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
            return div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .py_16()
                .child(icon(Icon::Clean).size(px(32.)).text_color(t.text_faint))
                .child(div().font_weight(FontWeight::MEDIUM).child("No changes"))
                .child(
                    div()
                        .text_sm()
                        .text_color(t.text_muted)
                        .child("Everything here is committed."),
                )
                .children(
                    work.notice
                        .clone()
                        .and_then(Result::ok)
                        .map(|n| div().text_sm().text_color(t.ok).child(n)),
                )
                .into_any_element();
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
            let path = f.path.clone();
            let side = f.side;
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

        let group = |title: &'static str,
                     files: &[ChangedFile],
                     action: Option<AnyElement>,
                     cx: &App|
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
        let small_action = |id: &'static str,
                            label: &'static str,
                            run: ShellAction,
                            this: WeakEntity<Shell>| {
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
        let staged_paths: Vec<FilePath> = groups.staged.iter().map(|f| f.path.clone()).collect();
        let unstage_all = small_action(
            "unstage-all",
            "Unstage all",
            Box::new(move |s, cx| s.unstage(staged_paths.clone(), first_commit, cx)),
            this.clone(),
        );
        let stage_all = small_action(
            "stage-all",
            "Stage all",
            Box::new(|s, cx| s.stage_all(cx)),
            this.clone(),
        );

        let list = div()
            .id("changes-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .children(group("Conflicted", &groups.conflicted, None, cx))
            .children(group("Staged", &groups.staged, Some(unstage_all), cx))
            .children(group("Changes", &groups.unstaged, Some(stage_all), cx))
            .children(group("Untracked", &groups.untracked, None, cx));

        let commit_button = {
            let this = this.clone();
            icon_button(
                "commit",
                Icon::Commit,
                format!("Commit {} staged", groups.staged.len()),
                cx,
                move |_, _, cx| {
                    this.update(cx, |s, cx| s.commit(cx)).ok();
                },
            )
        };
        let commit_box = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .border_t_1()
            .border_color(t.border)
            .child(work.subject.clone())
            .child(work.body.clone())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(commit_button)
                    .children(
                        work.busy
                            .map(|b| div().text_xs().text_color(t.text_faint).child(b)),
                    ),
            )
            .children(work.notice.clone().map(|n| match n {
                Ok(text) => div().text_xs().text_color(t.ok).child(text),
                Err(text) => div().text_xs().text_color(t.fail).child(text),
            }));

        let left = card(cx)
            .w(px(360.))
            .flex_shrink_0()
            .h_full()
            .child(list)
            .child(commit_box);
        let right = self.render_diff(this, cx);
        div()
            .flex()
            .gap_4()
            .size_full()
            .child(left)
            .child(right)
            .into_any_element()
    }

    fn render_diff(&self, this: WeakEntity<Shell>, cx: &App) -> AnyElement {
        let t = theme(cx);
        let Some(work) = self.repo_work.as_ref() else {
            return div().into_any_element();
        };
        let Some(((path, side, _), load)) = work.diff.as_ref() else {
            return card(cx).flex_1().into_any_element();
        };
        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(t.border)
            .child(icon(Icon::Diff).text_color(t.text_faint))
            .child(
                div()
                    .font_family(MONO)
                    .text_sm()
                    .truncate()
                    .child(path.to_string()),
            )
            .child(badge(
                match side {
                    Side::Staged => "staged",
                    Side::Unstaged => "unstaged",
                    Side::Untracked => "new file",
                    Side::Conflicted => "conflicted",
                },
                Tone::Idle,
                cx,
            ));
        let content: AnyElement = match load {
            Load::Loading => div()
                .p_4()
                .text_sm()
                .text_color(t.text_faint)
                .child("Loading…")
                .into_any_element(),
            Load::Failed(e) => div()
                .p_4()
                .text_sm()
                .text_color(t.fail)
                .child(e.clone())
                .into_any_element(),
            Load::Loaded(files) if files.is_empty() => div()
                .p_4()
                .text_sm()
                .text_color(t.text_faint)
                .child("No differences to show.")
                .into_any_element(),
            Load::Loaded(files) => {
                let hunk_action = |file: &FileDiff, i: usize| -> Option<AnyElement> {
                    let (label, reverse) = match side {
                        Side::Unstaged => ("Stage hunk", false),
                        Side::Staged => ("Unstage hunk", true),
                        Side::Untracked | Side::Conflicted => return None,
                    };
                    let patch = file.patch_for(i)?;
                    let this = this.clone();
                    Some(
                        div()
                            .id(SharedString::from(format!("hunk-{i}")))
                            .text_xs()
                            .text_color(t.accent)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                this.update(cx, |s, cx| s.apply_hunk(patch.clone(), reverse, cx))
                                    .ok();
                            })
                            .child(label)
                            .into_any_element(),
                    )
                };
                div()
                    .flex()
                    .flex_col()
                    .children(files.iter().flat_map(|file| {
                        let binary = file.binary.then(|| {
                            div()
                                .p_4()
                                .text_sm()
                                .text_color(t.text_faint)
                                .child("A binary file: no text to show.")
                                .into_any_element()
                        });
                        let hunks = file.hunks.iter().enumerate().map(|(i, hunk)| {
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
                        binary.into_iter().chain(hunks).collect::<Vec<_>>()
                    }))
                    .into_any_element()
            }
        };
        card(cx)
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(
                div()
                    .id("diff-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(content),
            )
            .into_any_element()
    }

    pub fn render_history(&mut self, read_at: Timestamp, cx: &mut Context<Self>) -> AnyElement {
        self.ensure_loaded(read_at, true, cx);
        let t = theme(cx);
        let now = clock::now();
        let Some((_, load)) = self.repo_work.as_ref().and_then(|w| w.log.as_ref()) else {
            return div().into_any_element();
        };
        match load {
            Load::Loading => div()
                .text_sm()
                .text_color(t.text_faint)
                .child("Loading…")
                .into_any_element(),
            Load::Failed(e) => div()
                .text_sm()
                .text_color(t.text_faint)
                .child(if e.contains("does not have any commits") {
                    "No commits yet.".to_owned()
                } else {
                    e.clone()
                })
                .into_any_element(),
            Load::Loaded(entries) => {
                let last = entries.len().saturating_sub(1);
                card(cx)
                    .children(entries.iter().enumerate().map(|(i, e)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .px_4()
                            .py_2()
                            .when(i < last, |d| d.border_b_1().border_color(t.border))
                            .child(
                                icon(if e.is_merge() {
                                    Icon::Merge
                                } else {
                                    Icon::Commit
                                })
                                .text_color(t.text_faint),
                            )
                            .child(
                                div()
                                    .w(px(64.))
                                    .flex_shrink_0()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_muted)
                                    .child(e.id.short().to_owned()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .child(div().truncate().text_sm().child(e.subject.clone()))
                                    .children(e.refs.iter().map(|r| {
                                        badge(
                                            r.trim_start_matches("HEAD -> ").to_owned(),
                                            if r.starts_with("HEAD") {
                                                Tone::Ok
                                            } else {
                                                Tone::Idle
                                            },
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                div()
                                    .w(px(120.))
                                    .flex_shrink_0()
                                    .truncate()
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(e.author.clone()),
                            )
                            .child(
                                div()
                                    .w(px(40.))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_end()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(present::age(e.committed, now)),
                            )
                    }))
                    .into_any_element()
            }
        }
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

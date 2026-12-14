//! The activity drawer, at the bottom of every page: a strip with what's running (and Cancel) or
//! the last command Canopy ran; opened, the log of every command (newest first, each with what it
//! printed), the changes that can still be undone, and Clear.

use canopy_core::prelude::*;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FontWeight, SharedString, div, px};

use crate::clock;
use crate::fleet::present;
use crate::icons::{Icon, icon};
use crate::shell::Shell;
use crate::theme::{MONO, theme};
use crate::ui::{copy_button, copyable, icon_button};

/// The open drawer's height.
const OPEN_HEIGHT: f32 = 280.;

fn exit_icon(exit: &Exit) -> Icon {
    match exit {
        Exit::Succeeded => Icon::Check,
        Exit::Failed(_) => Icon::Warning,
        Exit::Cancelled => Icon::Cancel,
    }
}

impl Shell {
    fn toggle_drawer(&mut self, cx: &mut Context<Self>) {
        self.drawer.open = !self.drawer.open;
        cx.notify();
    }

    fn expand_entry(&mut self, index: usize, cx: &mut Context<Self>) {
        self.drawer.expanded = if self.drawer.expanded == Some(index) {
            None
        } else {
            Some(index)
        };
        cx.notify();
    }

    /// Every repository's changes that can still be undone, newest first.
    fn undoable_everywhere(&self, cx: &App) -> Vec<JournalEntry> {
        let fleet = self.fleet.read(cx);
        let journal = &self.jobs.read(cx).journal;
        let mut found: Vec<JournalEntry> = journal
            .iter()
            .rev()
            .filter(|e| {
                fleet
                    .repos
                    .get(&e.repo)
                    .and_then(|r| r.reading.snapshot())
                    .is_some_and(|s| e.restore.applies(&s.facts, e.head_after.as_ref()))
            })
            .cloned()
            .collect();
        found.truncate(10);
        found
    }

    pub fn render_drawer(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme(cx);
        let this = cx.entity().downgrade();
        let now = clock::now();
        let jobs = self.jobs.read(cx);
        let running: Vec<(JobId, String, RepoKey)> = jobs
            .unfinished()
            .map(|j| (j.id, j.request.title.clone(), j.request.repo.clone()))
            .collect();
        let last = jobs.activity.last().cloned();
        let file_error = jobs.file_error.clone();
        let count = jobs.activity.len();

        // The strip: always there.
        let summary: AnyElement = match (running.first(), &last) {
            (Some((id, title, repo)), _) => {
                let (this, id) = (this.clone(), *id);
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(icon(Icon::Reading).size(px(14.)).text_color(t.accent))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text)
                            .child(format!("{title}…")),
                    )
                    .when(!repo.as_str().is_empty(), |d| {
                        d.child(
                            div()
                                .font_family(MONO)
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(repo.to_string()),
                        )
                    })
                    .when(running.len() > 1, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(format!("and {} more", running.len() - 1)),
                        )
                    })
                    .child(
                        div()
                            .id("drawer-cancel")
                            .text_xs()
                            .text_color(t.fail)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                this.update(cx, |s, cx| {
                                    s.jobs.update(cx, |j, cx| j.cancel(id, cx))
                                })
                                .ok();
                            })
                            .child("Cancel"),
                    )
                    .into_any_element()
            }
            (None, Some(entry)) => {
                let color = exit_color(&entry.exit, cx);
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(icon(exit_icon(&entry.exit)).size(px(14.)).text_color(color))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_muted)
                            .flex_shrink_0()
                            .child(entry.title.clone()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(entry.command.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint)
                            .flex_shrink_0()
                            .child(present::age(entry.at, now)),
                    )
                    .into_any_element()
            }
            (None, None) => div()
                .text_xs()
                .text_color(t.text_faint)
                .child("Nothing run yet")
                .into_any_element(),
        };
        let strip = {
            let this = this.clone();
            let hover = t.hover;
            div()
                .id("drawer-strip")
                .flex()
                .items_center()
                .gap_3()
                .h(px(30.))
                .px_4()
                .border_t_1()
                .border_color(t.border)
                .bg(t.surface)
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .on_click(move |_, _, cx| {
                    this.update(cx, |s, cx| s.toggle_drawer(cx)).ok();
                })
                .child(icon(Icon::Activity).size(px(14.)).text_color(t.text_faint))
                .child(div().flex_1().min_w_0().overflow_hidden().child(summary))
                .when_some(file_error.clone(), |d, e| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(t.fail)
                            .child(format!("Log not saved: {e}")),
                    )
                })
                .child(
                    icon(if self.drawer.open {
                        Icon::CaretDown
                    } else {
                        Icon::CaretUp
                    })
                    .size(px(14.))
                    .text_color(t.text_faint),
                )
        };
        if !self.drawer.open {
            return strip.into_any_element();
        }

        // Open: what can be undone, then the log, newest first.
        let undo_rows: Vec<AnyElement> = self
            .undoable_everywhere(cx)
            .into_iter()
            .enumerate()
            .map(|(i, entry)| {
                let this = this.clone();
                let label = entry.done.clone();
                let repo = entry.repo.to_string();
                let age = present::age(entry.at, now);
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_1()
                    .child(icon(Icon::Undo).size(px(14.)).text_color(t.text_faint))
                    .child(div().text_xs().child(label))
                    .child(
                        div()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(repo),
                    )
                    .child(div().text_xs().text_color(t.text_faint).child(age))
                    .child(div().flex_1())
                    .child(
                        div()
                            .id(SharedString::from(format!("drawer-undo-{i}")))
                            .text_xs()
                            .text_color(t.accent)
                            .cursor_pointer()
                            .on_click(move |_, _, cx| {
                                let entry = entry.clone();
                                this.update(cx, |s, cx| s.undo_anywhere(entry, cx)).ok();
                            })
                            .child("Undo"),
                    )
                    .into_any_element()
            })
            .collect();
        let jobs = self.jobs.read(cx);
        let rows: Vec<AnyElement> = jobs
            .activity
            .iter()
            .enumerate()
            .rev()
            .take(200)
            .map(|(i, entry)| {
                let this = this.clone();
                let color = exit_color(&entry.exit, cx);
                let expanded = self.drawer.expanded == Some(i);
                let hover = t.hover;
                let output = expanded.then(|| {
                    let text = match (&entry.exit, entry.output.is_empty()) {
                        (_, false) => entry.output.clone(),
                        (Exit::Failed(why), true) => why.clone(),
                        _ => "(printed nothing)".to_owned(),
                    };
                    div()
                        .mx_4()
                        .mb_2()
                        .p_2()
                        .rounded(px(2.))
                        .bg(t.bg)
                        .border_1()
                        .border_color(t.border)
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    copyable(
                                        SharedString::from(format!("activity-command-{i}")),
                                        entry.command.clone(),
                                        cx,
                                    )
                                    .flex_1()
                                    .text_xs()
                                    .text_color(t.text),
                                )
                                .child(copy_button(
                                    SharedString::from(format!("activity-copy-{i}")),
                                    text.clone(),
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .font_family(MONO)
                                .text_xs()
                                .text_color(t.text_muted)
                                .children(
                                    text.lines()
                                        .map(|l| div().child(l.to_owned()))
                                        .collect::<Vec<_>>(),
                                ),
                        )
                });
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id(SharedString::from(format!("activity-{i}")))
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_4()
                            .py_1()
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover))
                            .on_click(move |_, _, cx| {
                                this.update(cx, |s, cx| s.expand_entry(i, cx)).ok();
                            })
                            .child(icon(exit_icon(&entry.exit)).size(px(14.)).text_color(color))
                            .child(
                                div()
                                    .w(px(36.))
                                    .flex_shrink_0()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(present::age(entry.at, now)),
                            )
                            .child(div().text_xs().flex_shrink_0().child(entry.title.clone()))
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(entry.repo.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_muted)
                                    .child(entry.command.clone()),
                            ),
                    )
                    .children(output)
                    .into_any_element()
            })
            .collect();
        let clear = {
            let this = this.clone();
            icon_button(
                "activity-clear",
                Icon::Clear,
                "Clear",
                cx,
                move |_, _, cx| {
                    this.update(cx, |s, cx| s.jobs.update(cx, |j, cx| j.clear_activity(cx)))
                        .ok();
                },
            )
        };
        let keep_days = self.fleet.read(cx).settings.activity_days;
        let panel = div()
            .flex()
            .flex_col()
            .h(px(OPEN_HEIGHT))
            .border_t_1()
            .border_color(t.border)
            .bg(t.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(t.border)
                    .child(div().text_sm().font_weight(FontWeight::SEMIBOLD).child("Activity"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(format!("{count} commands, kept {keep_days} days")),
                    )
                    .child(div().flex_1())
                    .child(clear),
            )
            .child(
                div()
                    .id("activity-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .when(!undo_rows.is_empty(), |d| {
                        d.child(
                            div()
                                .px_4()
                                .pt_2()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_muted)
                                .child("Can be undone"),
                        )
                        .children(undo_rows)
                        .child(
                            div()
                                .px_4()
                                .pt_2()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(t.text_muted)
                                .child("Commands"),
                        )
                    })
                    .children(rows)
                    .when(count == 0, |d| {
                        d.child(
                            div()
                                .px_4()
                                .py_3()
                                .text_sm()
                                .text_color(t.text_faint)
                                .child("Every git command Canopy runs is listed here, with what it printed."),
                        )
                    }),
            );
        div()
            .flex()
            .flex_col()
            .child(panel)
            .child(strip)
            .into_any_element()
    }
}

fn exit_color(exit: &Exit, cx: &App) -> gpui::Hsla {
    let t = theme(cx);
    match exit {
        Exit::Succeeded => t.ok,
        Exit::Failed(_) => t.fail,
        Exit::Cancelled => t.text_faint,
    }
}

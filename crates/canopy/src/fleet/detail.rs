//! The selected repository's panel: its state, what needs attention, branches, stashes and
//! worktrees. Phase 1 reads and fetches; deciding and changing things comes with the repo view.

use canopy_core::prelude::*;
use gpui::prelude::*;
use gpui::{AnyElement, App, Entity, FontWeight, SharedString, div, px};

use super::present;
use super::store::{FetchState, Fleet, RepoEntry};
use crate::clock;
use crate::theme::{MONO, theme};
use crate::ui::{badge, button, dot, section_label};

pub fn detail(fleet: &Entity<Fleet>, key: &RepoKey, entry: &RepoEntry, cx: &App) -> AnyElement {
    let t = theme(cx);
    let now = clock::now();
    let (refresh_fleet, fetch_fleet) = (fleet.clone(), fleet.clone());
    let (refresh_key, fetch_key) = (key.clone(), key.clone());

    let mut panel = div()
        .id("detail")
        .w(px(400.))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .border_l_1()
        .border_color(t.border)
        .bg(t.surface_alt)
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(key.name().to_owned()),
                )
                .child(
                    div()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(entry.path.display().to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(button("refresh", "Refresh", cx, move |_, _, cx| {
                    refresh_fleet.update(cx, |f, cx| f.refresh(&refresh_key, cx))
                }))
                .child(button(
                    "fetch",
                    if entry.fetch == FetchState::Running {
                        "Fetching…"
                    } else {
                        "Fetch"
                    },
                    cx,
                    move |_, _, cx| fetch_fleet.update(cx, |f, cx| f.fetch(&fetch_key, cx)),
                )),
        );

    if let FetchState::Failed(reason) = &entry.fetch {
        panel = panel.child(
            div()
                .text_sm()
                .text_color(t.fail)
                .child(format!("Fetch failed: {reason}")),
        );
    }

    let Some(snapshot) = entry.reading.snapshot() else {
        let text = match &entry.reading {
            Reading::Unreadable { error, .. } => format!("Couldn't read it: {error}"),
            _ => "Reading…".to_owned(),
        };
        return panel
            .child(div().text_sm().text_color(t.text_muted).child(text))
            .into_any_element();
    };
    let facts = &snapshot.facts;

    // State and attention.
    let found = attention(facts);
    panel = panel.child(
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section_label("State", cx))
            .child(div().text_sm().child(present::state(repo_state(facts))))
            .children(found.iter().map(|a| {
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .child(dot(present::tone(Some(a.level())), cx))
                    .child(present::sentence(a))
            }))
            .when(found.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .child(dot(present::tone(None), cx))
                        .child("Nothing needs attention."),
                )
            }),
    );

    // Branches.
    panel = panel.child(
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(section_label("Branches", cx))
            .children(facts.branches.iter().map(|b| {
                let (sync_text, sync_tone) = present::sync(branch_sync(b));
                div()
                    .flex()
                    .flex_col()
                    .py_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_sm()
                                    .when(b.is_head, |d| d.font_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(b.name.to_string()),
                            )
                            .when(b.is_head, |d| {
                                d.child(badge("HEAD", crate::ui::Tone::Idle, cx))
                            })
                            .child(div().flex_1())
                            .child(badge(sync_text, sync_tone, cx))
                            .child(
                                div()
                                    .w(px(36.))
                                    .flex()
                                    .justify_end()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(present::age(b.committed, now)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint)
                            .truncate()
                            .child(b.subject.clone()),
                    )
            })),
    );

    // Stashes.
    if !facts.stashes.is_empty() {
        panel = panel.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(section_label("Stashes", cx))
                .children(facts.stashes.iter().map(|s| {
                    div()
                        .flex()
                        .gap_2()
                        .text_sm()
                        .child(div().flex_1().truncate().child(s.message.clone()))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(present::age(s.created, now)),
                        )
                })),
        );
    }

    // Worktrees beyond the main one.
    if facts.worktrees.len() > 1 {
        panel = panel.child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(section_label("Worktrees", cx))
                .children(facts.worktrees.iter().skip(1).map(|w| {
                    let label: SharedString = w
                        .branch
                        .as_ref()
                        .map_or("detached".into(), |b| b.to_string().into());
                    div()
                        .flex()
                        .gap_2()
                        .text_sm()
                        .child(div().font_family(MONO).child(label))
                        .child(
                            div()
                                .flex_1()
                                .truncate()
                                .text_xs()
                                .text_color(t.text_faint)
                                .child(w.path.display().to_string()),
                        )
                        .when(w.prunable.is_some(), |d| {
                            d.child(badge("folder gone", crate::ui::Tone::Idle, cx))
                        })
                })),
        );
    }

    // When it was read, and last fetched.
    let fetched = facts
        .last_fetch
        .map_or("never".to_owned(), |at| present::ago(at, now));
    panel
        .child(div().text_xs().text_color(t.text_faint).child(format!(
            "Last fetched {fetched}. Read {}.",
            present::ago(snapshot.read_at, now)
        )))
        .into_any_element()
}

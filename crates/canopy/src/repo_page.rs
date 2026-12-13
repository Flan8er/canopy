//! A repository's own page: its header, anything half-done, and tabs. Phase 2 adds the Changes and
//! History tabs here.

use canopy_core::prelude::*;
use git_cli::prelude::RepoFacts;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FontWeight, SharedString, Window, div, px};

use crate::clock;
use crate::fleet::FetchState;
use crate::fleet::present;
use crate::icons::{Icon, icon};
use crate::shell::{RepoTab, Shell};
use crate::theme::{MONO, theme};
use crate::ui::{Tone, badge, card, icon_badge, icon_button, section_label, tab};

impl Shell {
    pub fn render_repo(
        &mut self,
        key: &RepoKey,
        current: RepoTab,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = theme(cx);
        let this = cx.entity().downgrade();
        let fleet = self.fleet.read(cx);
        let Some(entry) = fleet.repos.get(key) else {
            return div()
                .p_6()
                .child("This repository is gone.")
                .into_any_element();
        };
        let facts = entry.reading.snapshot().map(|s| &s.facts);
        let found = facts.map(attention).unwrap_or_default();

        let back = {
            let this = this.clone();
            icon_button("back", Icon::Back, "Fleet", cx, move |_, _, cx| {
                this.update(cx, |s, cx| s.back(cx)).ok();
            })
        };
        let (refresh_fleet, fetch_fleet) = (self.fleet.clone(), self.fleet.clone());
        let (refresh_key, fetch_key) = (key.clone(), key.clone());
        let fetching = entry.fetch == FetchState::Running;

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_3()
            .border_b_1()
            .border_color(t.border)
            .bg(t.surface)
            .child(back)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .when(!key.group().is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_sm()
                                        .text_color(t.text_faint)
                                        .child(format!("{} /", key.group())),
                                )
                            })
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(key.name().to_owned()),
                            ),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.text_faint)
                            .truncate()
                            .child(entry.path.display().to_string()),
                    ),
            )
            .when_some(facts, |d, f| {
                let branch: SharedString = f
                    .status
                    .head
                    .branch
                    .as_ref()
                    .map_or("detached".into(), |b| b.to_string().into());
                d.child(icon_badge(Icon::Branch, branch, Tone::Idle, cx))
                    .child(badge(
                        present::state(repo_state(f)),
                        present::tone(found.first().map(Attention::level)),
                        cx,
                    ))
            })
            .child(div().flex_1())
            .child(icon_button(
                "refresh",
                Icon::Refresh,
                "Refresh",
                cx,
                move |_, _, cx| refresh_fleet.update(cx, |f, cx| f.refresh(&refresh_key, cx)),
            ))
            .child(icon_button(
                "fetch",
                Icon::Fetch,
                if fetching { "Fetching…" } else { "Fetch" },
                cx,
                move |_, _, cx| fetch_fleet.update(cx, |f, cx| f.fetch(&fetch_key, cx)),
            ));

        let Some(facts) = facts else {
            let text = match &entry.reading {
                Reading::Unreadable { error, .. } => {
                    format!("Couldn't read this repository: {error}")
                }
                _ => "Reading…".to_owned(),
            };
            return div()
                .flex()
                .flex_col()
                .size_full()
                .child(header)
                .child(div().p_6().text_sm().text_color(t.text_muted).child(text))
                .into_any_element();
        };

        let counts = [
            (RepoTab::Branches, facts.branches.len()),
            (RepoTab::Stashes, facts.stashes.len()),
            (RepoTab::Worktrees, facts.worktrees.len().saturating_sub(1)),
        ];
        let tabs = div()
            .flex()
            .gap_5()
            .px_6()
            .pt_2()
            .border_b_1()
            .border_color(t.border)
            .bg(t.surface)
            .children(RepoTab::ALL.map(|which| {
                let this = this.clone();
                let n = counts.iter().find(|(c, _)| *c == which).map(|(_, n)| *n);
                tab(
                    SharedString::from(format!("tab-{}", which.label())),
                    which.label(),
                    n,
                    which == current,
                    cx,
                    move |_, _, cx| {
                        this.update(cx, |s, cx| s.show_tab(which, cx)).ok();
                    },
                )
            }));

        let urgent: Vec<&Attention> = found
            .iter()
            .filter(|a| a.level() == Level::Urgent)
            .collect();
        let banner = (!urgent.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .px_4()
                .py_3()
                .rounded(px(2.))
                .bg(t.fail_soft)
                .text_color(t.fail)
                .children(urgent.iter().map(|a| {
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .child(icon(present::attention_icon(a)).text_color(t.fail))
                        .child(present::sentence(a))
                }))
        });

        let body = match current {
            RepoTab::Overview => overview(facts, &found, cx),
            RepoTab::Branches => branches(facts, cx),
            RepoTab::Stashes => stashes(facts, cx),
            RepoTab::Worktrees => worktrees(facts, cx),
        };
        let fetch_error = match &entry.fetch {
            FetchState::Failed(reason) => Some(
                div()
                    .text_sm()
                    .text_color(t.fail)
                    .child(format!("Fetch failed: {reason}")),
            ),
            _ => None,
        };

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(tabs)
            .child(
                div()
                    .id("repo-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(fetch_error)
                    .children(banner)
                    .child(body),
            )
            .into_any_element()
    }
}

/// A labelled card.
fn panel(title: &'static str, cx: &App) -> gpui::Div {
    card(cx).p_4().gap_3().child(section_label(title, cx))
}

fn overview(facts: &RepoFacts, found: &[Attention], cx: &App) -> AnyElement {
    let t = theme(cx);
    let now = clock::now();
    let counts = repo_state(facts).counts();
    let metric = |label: &'static str, n: u32, tone: Tone| {
        let (_, color) = tone.colors(&t);
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded(px(2.))
            .bg(t.surface_alt)
            .child(div().text_xs().text_color(t.text_muted).child(label))
            .child(
                div()
                    .text_xl()
                    .font_family(MONO)
                    .text_color(if n > 0 { color } else { t.text_faint })
                    .child(n.to_string()),
            )
    };

    let working = panel("Working tree", cx).child(
        div()
            .flex()
            .gap_2()
            .child(metric("Staged", counts.staged, Tone::Ok))
            .child(metric("Unstaged", counts.unstaged, Tone::Warn))
            .child(metric("Untracked", counts.untracked, Tone::Warn))
            .child(metric("Conflicted", counts.conflicted, Tone::Fail)),
    );

    let attention_panel = panel("Needs attention", cx)
        .children(found.iter().map(|a| {
            let (_, color) = present::tone(Some(a.level())).colors(&t);
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .child(icon(present::attention_icon(a)).text_color(color))
                .child(present::sentence(a))
        }))
        .when(found.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(t.ok)
                    .child(icon(Icon::Clean))
                    .child("Nothing needs attention."),
            )
        });

    let latest = panel("Latest commit", cx).child(match &facts.head_commit {
        Some(c) => div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::MEDIUM)
                    .child(c.subject.clone()),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .text_xs()
                    .text_color(t.text_faint)
                    .child(div().font_family(MONO).child(c.id.short().to_owned()))
                    .child(c.author.clone())
                    .child(present::ago(c.committed, now)),
            ),
        None => div()
            .text_sm()
            .text_color(t.text_faint)
            .child("No commits yet."),
    });

    let fetched = facts
        .last_fetch
        .map_or("never".to_owned(), |at| present::ago(at, now));
    let remotes = panel("Remotes", cx)
        .children(facts.remotes.iter().map(|r| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .child(icon(Icon::PullRequest).text_color(t.text_faint))
                .child(div().font_family(MONO).child(r.to_string()))
        }))
        .when(facts.remotes.is_empty(), |d| {
            d.child(
                div()
                    .text_sm()
                    .text_color(t.text_faint)
                    .child("None: this repository exists only here."),
            )
        })
        .child(
            div()
                .text_xs()
                .text_color(t.text_faint)
                .child(format!("Last fetched {fetched}")),
        );

    div()
        .grid()
        .grid_cols(2)
        .gap_4()
        .child(working)
        .child(attention_panel)
        .child(latest)
        .child(remotes)
        .into_any_element()
}

/// Rows in a card, each separated by a hairline.
fn rows(items: Vec<AnyElement>, empty: &'static str, cx: &App) -> AnyElement {
    let t = theme(cx);
    if items.is_empty() {
        return div()
            .py_8()
            .flex()
            .justify_center()
            .text_sm()
            .text_color(t.text_faint)
            .child(empty)
            .into_any_element();
    }
    let last = items.len() - 1;
    card(cx)
        .children(items.into_iter().enumerate().map(|(i, item)| {
            div()
                .px_4()
                .py_3()
                .when(i < last, |d| d.border_b_1().border_color(t.border))
                .child(item)
        }))
        .into_any_element()
}

fn branches(facts: &RepoFacts, cx: &App) -> AnyElement {
    let t = theme(cx);
    let now = clock::now();
    let items = facts
        .branches
        .iter()
        .map(|b| {
            let sync = branch_sync(b);
            let (text, tone) = present::sync(sync);
            let sync_icon = match sync {
                BranchSync::UpToDate => Icon::Check,
                BranchSync::Ahead(_) | BranchSync::NoUpstream => Icon::Unpushed,
                BranchSync::Behind(_) => Icon::Behind,
                BranchSync::Diverged { .. } => Icon::Diverged,
                BranchSync::UpstreamGone => Icon::UpstreamGone,
            };
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(icon(Icon::Branch).text_color(if b.is_head {
                    t.accent
                } else {
                    t.text_faint
                }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .flex_1()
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
                                        .child(b.name.to_string()),
                                )
                                .when(b.is_head, |d| d.child(badge("HEAD", Tone::Idle, cx)))
                                .when_some(b.upstream.as_ref(), |d, u| {
                                    d.child(
                                        div()
                                            .font_family(MONO)
                                            .text_xs()
                                            .text_color(t.text_faint)
                                            .child(
                                                u.name
                                                    .as_str()
                                                    .trim_start_matches("refs/remotes/")
                                                    .to_owned(),
                                            ),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint)
                                .truncate()
                                .child(b.subject.clone()),
                        ),
                )
                .child(icon_badge(sync_icon, text, tone, cx))
                .child(
                    div()
                        .w(px(40.))
                        .flex()
                        .justify_end()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(present::age(b.committed, now)),
                )
                .into_any_element()
        })
        .collect();
    rows(items, "No branches yet.", cx)
}

fn stashes(facts: &RepoFacts, cx: &App) -> AnyElement {
    let t = theme(cx);
    let now = clock::now();
    let items = facts
        .stashes
        .iter()
        .map(|s| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(icon(Icon::Stash).text_color(t.text_faint))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(s.message.clone()),
                )
                .child(
                    div()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(format!("stash@{{{}}}", s.index)),
                )
                .child(
                    div()
                        .w(px(40.))
                        .flex()
                        .justify_end()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(present::age(s.created, now)),
                )
                .into_any_element()
        })
        .collect();
    rows(items, "No stashes.", cx)
}

fn worktrees(facts: &RepoFacts, cx: &App) -> AnyElement {
    let t = theme(cx);
    let items = facts
        .worktrees
        .iter()
        .skip(1)
        .map(|w| {
            let branch: SharedString = w
                .branch
                .as_ref()
                .map_or("detached".into(), |b| b.to_string().into());
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(icon(Icon::Worktrees).text_color(t.text_faint))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_family(MONO).text_sm().child(branch))
                        .child(
                            div()
                                .font_family(MONO)
                                .text_xs()
                                .text_color(t.text_faint)
                                .truncate()
                                .child(w.path.display().to_string()),
                        ),
                )
                .when(w.locked.is_some(), |d| {
                    d.child(badge("locked", Tone::Idle, cx))
                })
                .when(w.prunable.is_some(), |d| {
                    d.child(icon_badge(Icon::Warning, "folder gone", Tone::Warn, cx))
                })
                .into_any_element()
        })
        .collect();
    rows(items, "No other worktrees.", cx)
}

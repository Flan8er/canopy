//! A repository's own page: its header, anything half-done, and tabs. Phase 2 adds the Changes and
//! History tabs here.

use canopy_core::prelude::*;
use git_cli::prelude::RepoFacts;
use gpui::prelude::*;
use gpui::{AnyElement, App, Context, FontWeight, SharedString, WeakEntity, Window, div, px};

use crate::clock;
use crate::fleet::present;
use crate::forms::{FormKind, form_button};
use crate::icons::{Icon, icon};
use crate::input::{InputEvent, TextInput};
use crate::open;
use crate::repo_work::offer_buttons;
use crate::shell::{RepoTab, Shell};
use crate::theme::{MONO, theme};
use crate::ui::{
    Tone, badge, card, copyable, icon_badge, icon_button, icon_only, section_label, switch, tab,
};

/// Where a repository can be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenIn {
    Editor,
    Terminal,
    Folder,
    Web,
}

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
        // Changes and History need the context mutably (they load in the background), so they're
        // rendered first, from a copy of the reading, before the fleet is borrowed for the rest.
        let reading = self
            .fleet
            .read(cx)
            .repos
            .get(key)
            .and_then(|e| e.reading.snapshot().cloned());
        let work_body = match (current, &reading) {
            (RepoTab::Changes, Some(s)) => Some(self.render_changes(&s.facts, s.read_at, cx)),
            (RepoTab::History, Some(s)) => Some(self.render_history(&s.facts, s.read_at, cx)),
            (RepoTab::Stashes, Some(s)) => Some(self.render_stashes(&s.facts, s.read_at, cx)),
            _ => None,
        };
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
        let fetching = fleet.fetching(key, cx);
        // Pull, Push or Publish for the current branch, right in the header.
        let head_offers: Vec<Offer> = facts
            .and_then(|f| {
                f.branches
                    .iter()
                    .find(|b| b.is_head)
                    .map(|b| branch_offers(&fleet.settings, key, f, b))
            })
            .unwrap_or_default();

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
                        copyable("repo-path", entry.path.display().to_string(), cx)
                            .text_xs()
                            .text_color(t.text_faint),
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
                        present::state_tone(repo_state(f)),
                        cx,
                    ))
            })
            .child(div().flex_1())
            .children(head_offers.into_iter().map(|offer| {
                let this = this.clone();
                let icon_kind = match offer {
                    Offer::Pull | Offer::PullRebase => Icon::Behind,
                    Offer::ForcePush { .. } => Icon::Diverged,
                    _ => Icon::Unpushed,
                };
                icon_button(
                    SharedString::from(format!("head-{}", offer.label())),
                    icon_kind,
                    offer.label(),
                    cx,
                    move |_, _, cx| {
                        let offer = offer.clone();
                        this.update(cx, |s, cx| s.run_offer(offer, cx)).ok();
                    },
                )
            }))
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
                move |_, _, cx| fetch_fleet.update(cx, |f, cx| f.fetch(&fetch_key, false, cx)),
            ))
            .child({
                let web = facts
                    .and_then(|f| f.remotes.first())
                    .and_then(|r| open::web_url(&r.url));
                let place = |id: &'static str, kind: Icon, tip: &'static str, to: OpenIn| {
                    let this = this.clone();
                    icon_only(id, kind, tip, cx, move |_, _, cx| {
                        this.update(cx, |s, cx| s.open_in(to, cx)).ok();
                    })
                };
                div()
                    .flex()
                    .gap_1()
                    .pl_2()
                    .border_l_1()
                    .border_color(t.border)
                    .child(place(
                        "open-editor",
                        Icon::Editor,
                        "Open in editor",
                        OpenIn::Editor,
                    ))
                    .child(place(
                        "open-terminal",
                        Icon::Terminal,
                        "Open in terminal",
                        OpenIn::Terminal,
                    ))
                    .child(place(
                        "open-folder",
                        Icon::FolderOpen,
                        "Show in folder",
                        OpenIn::Folder,
                    ))
                    .when(web.is_some(), |d| {
                        d.child(place(
                            "open-web",
                            Icon::GitHub,
                            "Open the remote's web page",
                            OpenIn::Web,
                        ))
                    })
            });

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
            (RepoTab::Changes, changes(&facts.status).all().count()),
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
                .child(div().flex().gap_2().pt_1().children(offer_buttons(
                    operation_offers(facts),
                    &this,
                    "operation",
                    cx,
                )))
        });

        let body = match current {
            RepoTab::Overview => {
                let own = self.repo_settings_panel(this.clone(), &fleet.settings, key, cx);
                overview(&this, facts, &found, own, cx)
            }
            RepoTab::Changes | RepoTab::History | RepoTab::Stashes => {
                work_body.unwrap_or_else(|| div().into_any_element())
            }
            RepoTab::Branches => self.branches(&this, &fleet.settings, key, facts, cx),
            RepoTab::Worktrees => worktrees(&this, facts, cx),
        };
        // The two-pane tabs fill the space and scroll inside their panes; the rest scroll as one page.
        let fills = matches!(
            current,
            RepoTab::Changes | RepoTab::History | RepoTab::Stashes
        );
        let notice = self.render_notice(&this, cx);
        let fetch_error = entry.fetch_error.as_ref().map(|reason| {
            div()
                .text_sm()
                .text_color(t.fail)
                .child(format!("Fetch failed: {reason}"))
        });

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
                    .when(!fills, |d| d.overflow_y_scroll())
                    .p_6()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(notice)
                    .children(fetch_error)
                    .children(banner)
                    .child(div().flex_1().min_h_0().child(body)),
            )
            .into_any_element()
    }
}

/// A labelled card.
fn panel(title: &'static str, cx: &App) -> gpui::Div {
    card(cx).p_4().gap_3().child(section_label(title, cx))
}

fn overview(
    this: &WeakEntity<Shell>,
    facts: &RepoFacts,
    found: &[Attention],
    own: AnyElement,
    cx: &App,
) -> AnyElement {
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
                    .child(icon(Icon::Clean).text_color(t.ok))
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
        .children(facts.remotes.iter().enumerate().map(|(i, r)| {
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_sm()
                        .child(icon(Icon::Remote).text_color(t.text_faint))
                        .child(div().font_family(MONO).child(r.name.to_string()))
                        .child(div().flex_1())
                        .children(form_button(
                            SharedString::from(format!("remote-url-{i}")),
                            "Change URL…",
                            FormKind::SetRemoteUrl(r.clone()),
                            facts,
                            this,
                            cx,
                        ))
                        .children(form_button(
                            SharedString::from(format!("remote-rename-{i}")),
                            "Rename…",
                            FormKind::RenameRemote(r.name.clone()),
                            facts,
                            this,
                            cx,
                        ))
                        .children(offer_buttons(
                            remote_offers(r),
                            this,
                            &format!("remote-{i}"),
                            cx,
                        )),
                )
                .child(
                    div().pl_6().child(
                        copyable(
                            SharedString::from(format!("remote-url-text-{i}")),
                            r.url.clone(),
                            cx,
                        )
                        .text_xs()
                        .text_color(t.text_faint),
                    ),
                )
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
                .flex()
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(format!("Last fetched {fetched}")),
                )
                .children(form_button(
                    "add-remote",
                    "Add remote…",
                    FormKind::AddRemote,
                    facts,
                    this,
                    cx,
                )),
        );

    div()
        .grid()
        .grid_cols(2)
        .gap_4()
        .child(working)
        .child(attention_panel)
        .child(latest)
        .child(remotes)
        .child(own)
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

impl Shell {
    /// Every local branch with what can be done to it, and a field to make a new one.
    fn branches(
        &self,
        this: &WeakEntity<Shell>,
        settings: &Settings,
        key: &RepoKey,
        facts: &RepoFacts,
        cx: &App,
    ) -> AnyElement {
        let t = theme(cx);
        let now = clock::now();
        let create = {
            let this = this.clone();
            icon_button(
                "create-branch",
                Icon::Plus,
                "Create and switch",
                cx,
                move |_, _, cx| {
                    this.update(cx, |s, cx| s.create_branch(cx)).ok();
                },
            )
        };
        let new_branch = self.repo_work.as_ref().map(|w| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(t.text_muted)
                        .child("New branch from here"),
                )
                .child(div().w(px(260.)).child(w.new_branch.clone()))
                .child(create)
        });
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
                                    .when(b.is_head, |d| d.child(badge("HEAD", Tone::Ok, cx)))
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
                            .child(div().text_xs().text_color(t.text_faint).truncate().child(
                                format!("{} · {}", b.subject, present::ago(b.committed, now)),
                            )),
                    )
                    .child(icon_badge(sync_icon, text, tone, cx))
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .children(form_button(
                                SharedString::from(format!("rename-{}", b.name)),
                                "Rename…",
                                FormKind::RenameBranch(b.name.clone()),
                                facts,
                                this,
                                cx,
                            ))
                            .children(offer_buttons(
                                branch_offers(settings, key, facts, b),
                                this,
                                &format!("branch-{}", b.name),
                                cx,
                            )),
                    )
                    .into_any_element()
            })
            .collect();
        let remote_items: Vec<AnyElement> = facts
            .remote_branches
            .iter()
            .enumerate()
            .map(|(i, rb)| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icon(Icon::Remote).text_color(t.text_faint))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(MONO)
                            .text_sm()
                            .child(format!("{}/{}", rb.remote, rb.name)),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(rb.commit.short().to_owned()),
                    )
                    .child(div().flex().gap_1().children(offer_buttons(
                        remote_branch_offers(settings, key, facts, rb),
                        this,
                        &format!("remote-branch-{i}"),
                        cx,
                    )))
                    .into_any_element()
            })
            .collect();
        let tag_items: Vec<AnyElement> = facts
            .tags
            .iter()
            .enumerate()
            .map(|(i, tag)| {
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(icon(Icon::Tag).text_color(t.text_faint))
                    .child(
                        div()
                            .font_family(MONO)
                            .text_sm()
                            .child(tag.name.to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(format!(
                                "{}{}",
                                tag.commit.short(),
                                tag.message
                                    .as_ref()
                                    .map(|m| format!(" · {m}"))
                                    .unwrap_or_default()
                            )),
                    )
                    .child(div().flex().gap_1().children(offer_buttons(
                        tag_offers(facts, tag),
                        this,
                        &format!("tag-{i}"),
                        cx,
                    )))
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .children(new_branch)
            .child(rows(items, "No branches yet.", cx))
            .when(!remote_items.is_empty(), |d| {
                d.child(section_label("On the remotes", cx))
                    .child(rows(remote_items, "", cx))
            })
            .when(!tag_items.is_empty(), |d| {
                d.child(section_label("Tags", cx))
                    .child(rows(tag_items, "", cx))
            })
            .into_any_element()
    }
}

/// The repository's other worktrees, with what can be done to each.
fn worktrees(this: &WeakEntity<Shell>, facts: &RepoFacts, cx: &App) -> AnyElement {
    let t = theme(cx);
    let items = facts
        .worktrees
        .iter()
        .skip(1)
        .enumerate()
        .map(|(i, w)| {
            let branch: SharedString = w
                .branch
                .as_ref()
                .map_or("detached".into(), |b| b.to_string().into());
            let path = w.path.clone();
            let reveal = (w.prunable.is_none()).then(|| {
                icon_button(
                    SharedString::from(format!("reveal-{i}")),
                    Icon::FolderOpen,
                    "Show in folder",
                    cx,
                    move |_, _, cx| cx.reveal_path(&path),
                )
            });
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
                .children(reveal)
                .child(div().flex().gap_1().children(offer_buttons(
                    worktree_offers(facts, w),
                    this,
                    &format!("worktree-{i}"),
                    cx,
                )))
                .into_any_element()
        })
        .collect();
    rows(items, "No other worktrees.", cx)
}

impl Shell {
    /// Opens the open repository in the editor, a terminal, the file manager, or its remote's web
    /// page. A failure is said in the notice.
    pub fn open_in(&mut self, place: OpenIn, cx: &mut Context<Self>) {
        let Some(work) = self.repo_work.as_ref() else {
            return;
        };
        let path = work.path.clone();
        let settings = self.fleet.read(cx).settings.clone();
        let result = match place {
            OpenIn::Editor => open::in_editor(&settings.editor, &path),
            OpenIn::Terminal => open::in_terminal(&settings.terminal, &path),
            OpenIn::Folder => {
                cx.open_with_system(&path);
                Ok(())
            }
            OpenIn::Web => {
                let url = self
                    .open_facts(cx)
                    .and_then(|s| s.facts.remotes.first().and_then(|r| open::web_url(&r.url)));
                match url {
                    Some(url) => {
                        cx.open_url(&url);
                        Ok(())
                    }
                    None => Err("The remote has no web page.".to_owned()),
                }
            }
        };
        if let Err(reason) = result
            && let Some(work) = self.repo_work.as_mut()
        {
            work.notice = Some(Err(reason));
            cx.notify();
        }
    }
}

/// A repository's own settings, which narrow the fleet's (RULES.md HIER-3).
pub struct RepoForm {
    key: RepoKey,
    protected: gpui::Entity<TextInput>,
    edits: u64,
}

impl RepoForm {
    pub fn new(key: RepoKey, settings: &Settings, cx: &mut Context<Shell>) -> Self {
        let extra = settings
            .repos
            .get(&key)
            .map(|r| r.protected_branches.join(", "))
            .unwrap_or_default();
        let protected = cx.new(|cx| {
            TextInput::new(cx)
                .mono(true)
                .placeholder("feature/*, hotfix")
                .with_text(extra)
        });
        cx.subscribe(&protected, |shell, _, event, cx| {
            if *event == InputEvent::Changed {
                shell.repo_protected_edited(cx);
            }
        })
        .detach();
        RepoForm {
            key,
            protected,
            edits: 0,
        }
    }
}

impl Shell {
    /// Changes this repository's own settings, through the fleet (which saves them).
    pub(crate) fn change_repo(
        &mut self,
        key: &RepoKey,
        change: impl FnOnce(&mut RepoSettings),
        cx: &mut Context<Self>,
    ) {
        let mut new = self.fleet.read(cx).settings.clone();
        let mut own = new.repos.get(key).cloned().unwrap_or_default();
        change(&mut own);
        if own == RepoSettings::default() {
            new.repos.remove(key);
        } else {
            new.repos.insert(key.clone(), own);
        }
        self.fleet
            .update(cx, |fleet, cx| fleet.change_settings(new, cx));
    }

    fn repo_protected_edited(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.repo_form.as_mut() else {
            return;
        };
        form.edits += 1;
        let edits = form.edits;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(600))
                .await;
            this.update(cx, |shell, cx| {
                let Some(form) = shell.repo_form.as_ref().filter(|f| f.edits == edits) else {
                    return;
                };
                let key = form.key.clone();
                let names: Vec<String> = form
                    .protected
                    .read(cx)
                    .text()
                    .split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect();
                shell.change_repo(&key, |own| own.protected_branches = names, cx);
            })
            .ok();
        })
        .detach();
    }

    fn repo_settings_panel(
        &self,
        this: gpui::WeakEntity<Shell>,
        settings: &Settings,
        key: &RepoKey,
        cx: &App,
    ) -> AnyElement {
        let t = theme(cx);
        let hidden_by_fleet = settings
            .hidden
            .iter()
            .find(|p| canopy_core::settings::matches_pattern(p, key.as_str()))
            .cloned();
        let hide = {
            let (this, key) = (this.clone(), key.clone());
            switch(
                "repo-hidden",
                is_hidden(settings, &key),
                hidden_by_fleet.is_some(),
                cx,
                move |on, _, cx| {
                    this.update(cx, |s, cx| s.change_repo(&key, |own| own.hidden = on, cx))
                        .ok();
                },
            )
        };
        let fetch = {
            let (this, key) = (this.clone(), key.clone());
            switch(
                "repo-fetch",
                auto_fetch(settings, &key),
                !settings.auto_fetch,
                cx,
                move |on, _, cx| {
                    this.update(cx, |s, cx| {
                        s.change_repo(&key, |own| own.auto_fetch = on, cx)
                    })
                    .ok();
                },
            )
        };
        let line = |label: &'static str, note: Option<String>, control: gpui::AnyElement| {
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(div().text_sm().child(label))
                        .when_some(note, |d, n| {
                            d.child(div().text_xs().text_color(t.text_faint).child(n))
                        }),
                )
                .child(control)
        };
        panel("This repository", cx)
            .child(line(
                "Hide from the dashboard",
                hidden_by_fleet.map(|p| format!("Hidden by the fleet's pattern {p}")),
                hide.into_any_element(),
            ))
            .child(line(
                "Fetch in the background",
                (!settings.auto_fetch).then(|| "Off for every repository in Settings".to_owned()),
                fetch.into_any_element(),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_sm().child("Protected branches"))
                    .child(
                        div().flex().flex_wrap().gap_1().children(
                            settings
                                .protected_branches
                                .iter()
                                .map(|p| badge(format!("{p} (all repositories)"), Tone::Idle, cx)),
                        ),
                    )
                    .children(
                        self.repo_form
                            .as_ref()
                            .filter(|f| &f.key == key)
                            .map(|f| f.protected.clone()),
                    ),
            )
            .into_any_element()
    }
}

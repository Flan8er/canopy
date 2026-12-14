//! The dashboard: summary tiles that filter, over every repository as a card, grouped by folder.

use canopy_core::prelude::*;
use git_cli::prelude::RepoFacts;
use gpui::prelude::*;
use gpui::{App, Context, FontWeight, SharedString, WeakEntity, Window, div, px};

use crate::clock;
use crate::fleet::RepoEntry;
use crate::fleet::present;
use crate::forms::FormKind;
use crate::icons::{Icon, icon};
use crate::shell::Shell;
use crate::theme::{MONO, theme};
use crate::ui::{Tone, card, icon_badge, icon_button};

/// A card's narrowest width; the grid fits as many columns as it can.
const CARD_MIN: f32 = 280.;
const GAP: f32 = 12.;
const PAD: f32 = 24.;

impl Shell {
    pub fn render_dashboard(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = theme(cx);
        let this = cx.entity().downgrade();
        let fleet_entity = self.fleet.clone();
        let fleet = self.fleet.read(cx);
        let root = fleet.root().display().to_string();
        let scanning = fleet.scanning;

        let entries: Vec<(&RepoKey, &RepoEntry, Option<&RepoFacts>)> = fleet
            .visible()
            .map(|(k, e)| (k, e, e.reading.snapshot().map(|s| &s.facts)))
            .collect();
        let count = |c: Concern| {
            entries
                .iter()
                .filter(|(_, _, f)| f.is_some_and(|f| concerns(f).contains(&c)))
                .count()
        };
        let query = self.filter.query.to_lowercase();
        let hidden: Vec<&RepoKey> = fleet
            .hidden()
            .map(|(k, _)| k)
            .filter(|k| query.is_empty() || k.as_str().to_lowercase().contains(&query))
            .collect();
        let hidden_count = fleet.hidden().count();
        let show_hidden = self.filter.show_hidden;
        let shown: Vec<_> = entries
            .iter()
            .filter(|(k, _, f)| {
                let matches_tile = self
                    .filter
                    .concern
                    .is_none_or(|c| f.is_some_and(|f| concerns(f).contains(&c)));
                matches_tile && (query.is_empty() || k.as_str().to_lowercase().contains(&query))
            })
            .collect();

        // Groups by folder, in the order of their most urgent repository (the fleet's order),
        // and each group's cards in that order too.
        let order = fleet_order(shown.iter().map(|(k, _, f)| (*k, *f)));
        let mut groups: Vec<&str> = Vec::new();
        for key in &order {
            if !groups.contains(&key.group()) {
                groups.push(key.group());
            }
        }
        let width = f32::from(window.viewport_size().width) - 2. * PAD;
        let columns = (((width + GAP) / (CARD_MIN + GAP)).floor() as u16).max(1);

        let sections: Vec<_> = groups
            .iter()
            .map(|group| {
                let cards: Vec<_> = order
                    .iter()
                    .filter(|k| k.group() == *group)
                    .filter_map(|k| {
                        fleet
                            .repos
                            .get(*k)
                            .map(|e| repo_card(&this, k, e, cx).into_any_element())
                    })
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_sm()
                            .text_color(t.text_muted)
                            .child(icon(Icon::Folder).text_color(t.text_faint))
                            .child(div().font_weight(FontWeight::MEDIUM).child(
                                if group.is_empty() {
                                    "Top level".to_owned()
                                } else {
                                    group.to_string()
                                },
                            ))
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_xs()
                                    .text_color(t.text_faint)
                                    .child(cards.len().to_string()),
                            ),
                    )
                    .child(div().grid().grid_cols(columns).gap_3().children(cards))
            })
            .collect();

        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px(px(PAD))
            .py_3()
            .border_b_1()
            .border_color(t.border)
            .bg(t.surface)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(icon(Icon::Branch).size(px(20.)).text_color(t.accent))
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Canopy"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .min_w_0()
                    .text_color(t.text_faint)
                    .child(icon(Icon::FolderOpen).text_color(t.text_faint))
                    .child(div().font_family(MONO).text_xs().truncate().child(root)),
            )
            .child(div().flex_1())
            .child(search_field(&self.filter_input, cx))
            .when(scanning, |d| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_sm()
                        .text_color(t.text_faint)
                        .child(icon(Icon::Reading).text_color(t.text_faint))
                        .child("Looking…"),
                )
            })
            .child(icon_button(
                "rescan",
                Icon::Refresh,
                "Rescan",
                cx,
                move |_, _, cx| fleet_entity.update(cx, |f, cx| f.rescan(cx)),
            ))
            .child({
                let this = this.clone();
                icon_button("clone", Icon::Clone, "Clone…", cx, move |_, _, cx| {
                    this.update(cx, |s, cx| s.open_form(FormKind::CloneRepo, cx))
                        .ok();
                })
            })
            .child({
                let this = this.clone();
                icon_button("new-repo", Icon::NewRepo, "New…", cx, move |_, _, cx| {
                    this.update(cx, |s, cx| s.open_form(FormKind::InitRepo, cx))
                        .ok();
                })
            })
            .child({
                let this = this.clone();
                icon_button(
                    "settings",
                    Icon::Settings,
                    "Settings",
                    cx,
                    move |_, _, cx| {
                        this.update(cx, |s, cx| s.open_settings(cx)).ok();
                    },
                )
            });

        let tiles = div()
            .flex()
            .gap_3()
            .child(tile(
                &this,
                None,
                "All repositories",
                Icon::Grid,
                Tone::Idle,
                entries.len(),
                self.filter.concern.is_none(),
                cx,
            ))
            .children(Concern::ALL.map(|c| {
                let (label, icon_kind, tone) = present::concern(c);
                tile(
                    &this,
                    Some(c),
                    label,
                    icon_kind,
                    tone,
                    count(c),
                    self.filter.concern == Some(c),
                    cx,
                )
            }));

        let hidden_section = (show_hidden && !hidden.is_empty()).then(|| {
            let cards: Vec<_> = hidden
                .iter()
                .filter_map(|k| {
                    fleet.repos.get(*k).map(|e| {
                        div()
                            .opacity(0.6)
                            .child(repo_card(&this, k, e, cx))
                            .into_any_element()
                    })
                })
                .collect();
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_sm()
                        .text_color(t.text_muted)
                        .child(icon(Icon::Hidden).text_color(t.text_faint))
                        .child(div().font_weight(FontWeight::MEDIUM).child("Hidden"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint)
                                .child("Open one to show it again"),
                        ),
                )
                .child(div().grid().grid_cols(columns).gap_3().children(cards))
        });
        let hidden_toggle = (hidden_count > 0).then(|| {
            let this = this.clone();
            let hover = t.text;
            div()
                .id("toggle-hidden")
                .flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .text_color(t.text_faint)
                .cursor_pointer()
                .hover(move |s| s.text_color(hover))
                .on_click(move |_, _, cx| {
                    this.update(cx, |s, cx| s.toggle_hidden(cx)).ok();
                })
                .child(icon(Icon::Hidden).size(px(14.)).text_color(t.text_faint))
                .child(if show_hidden {
                    format!("Hide the {hidden_count} hidden")
                } else if hidden_count == 1 {
                    "1 hidden repository: show".to_owned()
                } else {
                    format!("{hidden_count} hidden repositories: show")
                })
        });

        let cloning = self
            .jobs
            .read(cx)
            .current(&RepoKey::new(""))
            .map(|j| format!("{}…", j.request.title));
        let notice = match (cloning, &self.dashboard_notice) {
            (Some(running), _) => Some((running, t.text_muted)),
            (None, Some(Ok(done))) => Some((done.clone(), t.ok)),
            (None, Some(Err(why))) => Some((why.clone(), t.fail)),
            (None, None) => None,
        }
        .map(|(text, color)| {
            div()
                .px_4()
                .py_2()
                .rounded(px(2.))
                .bg(t.surface)
                .border_1()
                .border_color(t.border)
                .text_sm()
                .text_color(color)
                .child(text)
        });

        let empty = shown.is_empty() && !scanning;
        div().flex().flex_col().size_full().child(header).child(
            div()
                .id("dashboard")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(PAD))
                .flex()
                .flex_col()
                .gap_6()
                .children(notice)
                .child(tiles)
                .children(sections)
                .when(empty, |d| {
                    d.child(empty_state(
                        entries.is_empty(),
                        !self.filter.query.is_empty(),
                        cx,
                    ))
                })
                .children(hidden_section)
                .children(hidden_toggle),
        )
    }
}

/// The filter field, with a search icon before it.
fn search_field(input: &gpui::Entity<crate::input::TextInput>, cx: &App) -> impl IntoElement {
    let t = theme(cx);
    div()
        .flex()
        .items_center()
        .gap_2()
        .w(px(280.))
        .child(icon(Icon::Search).text_color(t.text_faint))
        .child(input.clone())
}

#[allow(clippy::too_many_arguments)]
fn tile(
    this: &WeakEntity<Shell>,
    concern: Option<Concern>,
    label: &'static str,
    icon_kind: Icon,
    tone: Tone,
    n: usize,
    chosen: bool,
    cx: &App,
) -> impl IntoElement {
    let t = theme(cx);
    let (_, color) = tone.colors(&t);
    let this = this.clone();
    let hover = t.hover;
    div()
        .id(SharedString::from(format!("tile-{label}")))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded(px(2.))
        .border_1()
        .cursor_pointer()
        .when(chosen, |d| d.border_color(t.accent).bg(t.selected))
        .when(!chosen, |d| {
            d.border_color(t.border)
                .bg(t.surface)
                .hover(move |s| s.bg(hover))
        })
        .on_click(move |_, _, cx| {
            this.update(cx, |shell, cx| shell.choose_concern(concern, cx))
                .ok();
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .text_sm()
                .text_color(t.text_muted)
                .child(icon(icon_kind).text_color(if n > 0 { color } else { t.text_faint }))
                .child(div().truncate().child(label)),
        )
        .child(
            div()
                .text_2xl()
                .font_family(MONO)
                .text_color(if n > 0 && concern.is_some() {
                    color
                } else {
                    t.text
                })
                .child(n.to_string()),
        )
}

fn repo_card(
    this: &WeakEntity<Shell>,
    key: &RepoKey,
    entry: &RepoEntry,
    cx: &App,
) -> impl IntoElement {
    let t = theme(cx);
    let now = clock::now();
    let facts = entry.reading.snapshot().map(|s| &s.facts);
    let found = facts.map(attention).unwrap_or_default();
    let level = found.first().map(Attention::level);
    let (_, level_color) = present::tone(level).colors(&t);
    let branch: SharedString = match facts.map(|f| &f.status.head) {
        Some(head) => head
            .branch
            .as_ref()
            .map_or("detached".into(), |b| b.to_string().into()),
        None => "".into(),
    };
    let status: Option<SharedString> = match &entry.reading {
        Reading::Unread | Reading::Reading { previous: None, .. } => Some("Reading…".into()),
        Reading::Unreadable { error, .. } => Some(error.clone().into()),
        _ => None,
    };
    let age = facts
        .and_then(last_activity)
        .map(|at| present::age(at, now))
        .unwrap_or_default();
    let (this, open) = (this.clone(), key.clone());
    let hover = t.hover;
    let extra = found.len().saturating_sub(3);

    card(cx)
        .id(SharedString::from(format!("card-{key}")))
        .gap_2()
        .p_3()
        .min_w_0()
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(move |_, _, cx| {
            this.update(cx, |shell, cx| shell.open(open.clone(), cx))
                .ok();
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    icon(present::level_icon(level)).text_color(if facts.is_some() {
                        level_color
                    } else {
                        t.text_faint
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(key.name().to_owned()),
                )
                .child(
                    div()
                        .font_family(MONO)
                        .text_xs()
                        .text_color(t.text_faint)
                        .child(age),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .text_color(t.text_muted)
                .child(icon(Icon::Branch).size(px(14.)).text_color(t.text_faint))
                .child(div().font_family(MONO).truncate().child(branch)),
        )
        .child(match status {
            Some(text) => div()
                .text_xs()
                .text_color(t.text_faint)
                .truncate()
                .child(text),
            None if found.is_empty() => div()
                .flex()
                .items_center()
                .gap_1()
                .text_xs()
                .text_color(t.ok)
                .child(icon(Icon::Check).size(px(12.)).text_color(t.ok))
                .child("Nothing needs attention"),
            None => div()
                .flex()
                .flex_wrap()
                .gap_1()
                .children(found.iter().take(3).map(|a| {
                    icon_badge(
                        present::attention_icon(a),
                        present::badge(a),
                        present::tone(Some(a.level())),
                        cx,
                    )
                }))
                .when(extra > 0, |d| {
                    d.child(
                        div()
                            .text_xs()
                            .font_family(MONO)
                            .text_color(t.text_faint)
                            .child(format!("+{extra}")),
                    )
                }),
        })
}

fn empty_state(no_repos: bool, filtering: bool, cx: &App) -> impl IntoElement {
    let t = theme(cx);
    let (title, body) = if no_repos {
        (
            "No repositories here",
            "Canopy looks for folders with a .git inside, below the root folder.",
        )
    } else if filtering {
        ("Nothing matches", "Press Escape to clear the filter.")
    } else {
        ("All clear", "Nothing here needs attention.")
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_2()
        .py_16()
        .child(
            icon(if no_repos { Icon::Folder } else { Icon::Clean })
                .size(px(32.))
                .text_color(t.text_faint),
        )
        .child(div().font_weight(FontWeight::MEDIUM).child(title))
        .child(div().text_sm().text_color(t.text_muted).child(body))
}

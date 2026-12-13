//! The fleet view: every repository, what needs attention first, and the selected one's detail.

use canopy_core::prelude::*;
use git_cli::prelude::RepoFacts;
use gpui::prelude::*;
use gpui::{App, Context, Entity, FontWeight, SharedString, WeakEntity, Window, div, px};

use super::detail::detail;
use super::present;
use super::store::{Fleet, RepoEntry};
use crate::clock;
use crate::theme::{MONO, SANS, theme};
use crate::ui::{badge, button, dot, list_row, segmented};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// Only repositories with work that exists only here, or something half-done.
    NeedsAttention,
    All,
}

pub struct FleetView {
    fleet: Entity<Fleet>,
    filter: Filter,
    selected: Option<RepoKey>,
}

impl FleetView {
    pub fn new(fleet: Entity<Fleet>, cx: &mut Context<Self>) -> Self {
        cx.observe(&fleet, |_, _, cx| cx.notify()).detach();
        FleetView {
            fleet,
            filter: Filter::All,
            selected: None,
        }
    }

    /// One repository's row. Takes the view by weak handle, so it needs only shared access to
    /// the app while the fleet is borrowed from it.
    fn row(
        view: &WeakEntity<FleetView>,
        selected: bool,
        key: &RepoKey,
        entry: &RepoEntry,
        cx: &App,
    ) -> impl IntoElement {
        let t = theme(cx);
        let now = clock::now();
        let facts = entry.reading.snapshot().map(|s| &s.facts);
        let found = facts.map(attention).unwrap_or_default();
        let tone = present::tone(found.first().map(Attention::level));
        let branch: SharedString = match facts.map(|f| &f.status.head) {
            Some(head) => head
                .branch
                .as_ref()
                .map_or("detached".into(), |b| b.to_string().into()),
            None => "".into(),
        };
        let age = facts
            .and_then(last_activity)
            .map(|at| present::age(at, now))
            .unwrap_or_default();
        let status: Option<SharedString> = match &entry.reading {
            Reading::Unread | Reading::Reading { previous: None, .. } => Some("reading…".into()),
            Reading::Unreadable { error, .. } => Some(error.clone().into()),
            _ => None,
        };
        let clicked = key.clone();
        let view = view.clone();

        list_row(SharedString::from(format!("repo-{key}")), selected, cx)
            .on_click(move |_, _, cx| {
                view.update(cx, |v, cx| {
                    v.selected = Some(clicked.clone());
                    cx.notify();
                })
                .ok();
            })
            .child(dot(tone, cx))
            .child(
                div()
                    .w(px(240.))
                    .flex_shrink_0()
                    .flex()
                    .gap_1()
                    .truncate()
                    .when(!key.group().is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(t.text_faint)
                                .child(format!("{}/", key.group())),
                        )
                    })
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text)
                            .child(key.name().to_owned()),
                    ),
            )
            .child(
                div()
                    .w(px(150.))
                    .flex_shrink_0()
                    .truncate()
                    .font_family(MONO)
                    .text_xs()
                    .text_color(t.text_muted)
                    .child(branch),
            )
            .child(match status {
                Some(text) => div()
                    .flex_1()
                    .truncate()
                    .text_xs()
                    .text_color(t.text_faint)
                    .child(text),
                None => div().flex_1().flex().gap_1().overflow_hidden().children(
                    found
                        .iter()
                        .take(4)
                        .map(|a| badge(present::badge(a), present::tone(Some(a.level())), cx)),
                ),
            })
            .child(
                div()
                    .w(px(44.))
                    .flex_shrink_0()
                    .flex()
                    .justify_end()
                    .font_family(MONO)
                    .text_xs()
                    .text_color(t.text_faint)
                    .child(age),
            )
    }
}

impl Render for FleetView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        let view = cx.entity().downgrade();
        let fleet = self.fleet.read(cx);
        let root = fleet.settings.root.display().to_string();
        let scanning = fleet.scanning;

        let visible: Vec<(RepoKey, Option<&RepoFacts>)> = fleet
            .visible()
            .map(|(k, e)| (k.clone(), e.reading.snapshot().map(|s| &s.facts)))
            .collect();
        let total = visible.len();
        let needing = visible
            .iter()
            .filter(|(_, f)| f.is_some_and(needs_attention))
            .count();
        let shown: Vec<RepoKey> = fleet_order(
            visible
                .into_iter()
                .filter(|(_, f)| self.filter == Filter::All || f.is_some_and(needs_attention)),
        );

        let rows: Vec<_> = shown
            .iter()
            .filter_map(|k| fleet.repos.get(k).map(|e| (k.clone(), e)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(k, e)| {
                Self::row(&view, self.selected.as_ref() == Some(&k), &k, e, cx).into_any_element()
            })
            .collect();
        let selected_detail = self
            .selected
            .as_ref()
            .and_then(|k| fleet.repos.get(k).map(|e| detail(&self.fleet, k, e, cx)));

        let fleet_entity = self.fleet.clone();
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(t.border)
            .bg(t.surface)
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Canopy"),
            )
            .child(
                div()
                    .font_family(MONO)
                    .text_xs()
                    .text_color(t.text_faint)
                    .truncate()
                    .child(root),
            )
            .child(div().flex_1())
            .child(div().text_sm().text_color(t.text_muted).child(if scanning {
                "Looking for repositories…".to_owned()
            } else {
                format!("{total} repositories, {needing} need attention")
            }))
            .child(segmented(
                "filter",
                &[
                    (Filter::NeedsAttention, "Needs attention".into()),
                    (Filter::All, "All".into()),
                ],
                self.filter,
                cx,
                {
                    let view = view.clone();
                    move |filter, _, cx| {
                        view.update(cx, |v, cx| {
                            v.filter = filter;
                            cx.notify();
                        })
                        .ok();
                    }
                },
            ))
            .child(button("rescan", "Rescan", cx, move |_, _, cx| {
                fleet_entity.update(cx, |f, cx| f.rescan(cx))
            }));

        let list = div()
            .id("fleet-list")
            .flex_1()
            .min_w_0()
            .overflow_y_scroll()
            .bg(t.surface)
            .children(rows)
            .when(shown.is_empty() && !scanning, |d| {
                d.child(
                    div()
                        .p_8()
                        .text_sm()
                        .text_color(t.text_faint)
                        .child(if total == 0 {
                            "No repositories found below this folder."
                        } else {
                            "Nothing needs attention."
                        }),
                )
            });

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .font_family(SANS)
            .text_color(t.text)
            .child(header)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(list)
                    .children(selected_detail),
            )
    }
}

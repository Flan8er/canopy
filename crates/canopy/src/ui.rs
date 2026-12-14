//! Small reusable pieces: buttons, badges, dots, rows and labels.

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Window, div, px,
};

use crate::icons::{Icon, icon};
use crate::theme::{MONO, Theme, theme};

/// What a badge or dot means: one of the state colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Fail,
    Idle,
}

impl Tone {
    pub fn colors(self, t: &Theme) -> (Hsla, Hsla) {
        match self {
            Tone::Ok => (t.ok_soft, t.ok),
            Tone::Warn => (t.warn_soft, t.warn),
            Tone::Fail => (t.fail_soft, t.fail),
            Tone::Idle => (t.idle_soft, t.idle),
        }
    }
}

/// A short label in a state colour. Mono, since badges hold counts and branch names.
pub fn badge(text: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
    let (bg, fg) = tone.colors(&theme(cx));
    div()
        .flex_shrink_0()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(2.))
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_family(MONO)
        .whitespace_nowrap()
        .child(text.into())
}

/// A muted label above a group of rows.
pub fn section_label(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme(cx).text_faint)
        .child(text.into())
}

/// A button with an icon before its label.
pub fn icon_button(
    id: impl Into<ElementId>,
    icon_kind: Icon,
    label: impl Into<SharedString>,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme(cx);
    let hover = t.hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1p5()
        .flex_shrink_0()
        .px_3()
        .py(px(5.))
        .rounded(px(2.))
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(t.text)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .on_click(on_click)
        .child(icon(icon_kind).text_color(t.text_muted))
        .child(label.into())
}

/// A bordered surface.
pub fn card(cx: &App) -> Div {
    let t = theme(cx);
    div()
        .flex()
        .flex_col()
        .rounded(px(2.))
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
}

/// A badge with an icon, in a state colour.
pub fn icon_badge(icon_kind: Icon, text: impl Into<SharedString>, tone: Tone, cx: &App) -> Div {
    let (bg, fg) = tone.colors(&theme(cx));
    div()
        .flex()
        .items_center()
        .gap_1()
        .flex_shrink_0()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(2.))
        .bg(bg)
        .text_color(fg)
        .text_xs()
        .font_family(MONO)
        .whitespace_nowrap()
        .child(icon(icon_kind).size(px(12.)).text_color(fg))
        .child(text.into())
}

/// One tab in a row of tabs, with an optional count.
pub fn tab(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    count: Option<usize>,
    active: bool,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme(cx);
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_1p5()
        .px_1()
        .pb_2()
        .pt_1()
        .border_b_2()
        .text_sm()
        .cursor_pointer()
        .when(active, |d| {
            d.border_color(t.accent)
                .text_color(t.text)
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!active, |d| {
            d.border_color(gpui::transparent_black())
                .text_color(t.text_muted)
        })
        .on_click(on_click)
        .child(label.into())
        .when_some(count.filter(|n| *n > 0), |d, n| {
            d.child(
                div()
                    .px(px(5.))
                    .rounded(px(2.))
                    .bg(t.hover)
                    .font_family(MONO)
                    .text_xs()
                    .text_color(t.text_muted)
                    .child(n.to_string()),
            )
        })
}

/// An on/off switch. A locked switch shows a value set elsewhere (the fleet's, for a repository's
/// setting) and can't be changed here (RULES.md HIER-3).
pub fn switch(
    id: impl Into<ElementId>,
    on: bool,
    locked: bool,
    cx: &App,
    on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme(cx);
    div()
        .id(id)
        .flex_shrink_0()
        .w(px(34.))
        .h(px(20.))
        .p(px(3.))
        .rounded_full()
        .flex()
        .when(on, |d| d.justify_end().bg(t.accent))
        .when(!on, |d| d.justify_start().bg(t.border))
        .when(locked, |d| d.opacity(0.5))
        .when(!locked, |d| {
            d.cursor_pointer()
                .on_click(move |_, window, cx| on_toggle(!on, window, cx))
        })
        .child(div().size(px(14.)).rounded_full().bg(gpui::white()))
}

/// A tooltip: a line of text.
struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = theme(cx);
        div()
            .px_2()
            .py_1()
            .rounded(px(2.))
            .bg(t.text)
            .text_color(t.surface)
            .text_xs()
            .child(self.0.clone())
    }
}

/// A square button with only an icon; its words show on hover.
pub fn icon_only(
    id: impl Into<ElementId>,
    icon_kind: Icon,
    tip: impl Into<SharedString>,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme(cx);
    let hover = t.hover;
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .size(px(30.))
        .rounded(px(2.))
        .border_1()
        .border_color(t.border)
        .bg(t.surface)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into())
        .on_click(on_click)
        .child(icon(icon_kind).text_color(t.text_muted))
}

/// Text that copies itself when clicked: commit hashes, paths, URLs, commands. A copy icon shows
/// on hover, and the tooltip says so.
pub fn copyable(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let t = theme(cx);
    let text: SharedString = text.into();
    let copy = text.clone();
    let group: SharedString = SharedString::from(format!("copy-{text}"));
    div()
        .id(id)
        .group(group.clone())
        .flex()
        .items_center()
        .gap_1()
        .min_w_0()
        .font_family(MONO)
        .cursor_pointer()
        .tooltip(|_, cx| cx.new(|_| Tip("Click to copy".into())).into())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.to_string()));
        })
        .child(div().min_w_0().truncate().child(text))
        .child(
            div()
                .opacity(0.)
                .group_hover(group, |s| s.opacity(1.))
                .child(icon(Icon::Copy).size(px(12.)).text_color(t.text_faint)),
        )
}

/// A small Copy button for a block of text (a diff, a command's output).
pub fn copy_button(id: impl Into<ElementId>, text: String, cx: &App) -> Stateful<Div> {
    icon_button(id, Icon::Copy, "Copy", cx, move |_, _, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
    })
}

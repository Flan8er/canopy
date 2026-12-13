//! Small reusable pieces: buttons, badges, dots, rows and labels.

use gpui::prelude::*;
use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Window, div, px,
};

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

/// A state dot.
pub fn dot(tone: Tone, cx: &App) -> Div {
    let (_, color) = tone.colors(&theme(cx));
    div().flex_shrink_0().size(px(8.)).rounded_full().bg(color)
}

/// A muted label above a group of rows.
pub fn section_label(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme(cx).text_faint)
        .child(text.into())
}

/// A row that highlights on hover and shows when it's selected.
pub fn list_row(id: impl Into<ElementId>, selected: bool, cx: &App) -> Stateful<Div> {
    let t = theme(cx);
    let hover = t.hover;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .min_h(px(44.))
        .border_b_1()
        .border_color(t.border)
        .when(selected, |d| d.bg(t.selected))
        .when(!selected, |d| d.hover(move |s| s.bg(hover)))
        .cursor_pointer()
}

/// A plain button.
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let t = theme(cx);
    let hover = t.hover;
    div()
        .id(id)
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
        .child(label.into())
}

/// Two or more options, one chosen.
pub fn segmented<T: Copy + PartialEq + 'static>(
    id: &'static str,
    options: &[(T, SharedString)],
    chosen: T,
    cx: &App,
    on_choose: impl Fn(T, &mut Window, &mut App) + Clone + 'static,
) -> Div {
    let t = theme(cx);
    div()
        .flex()
        .rounded(px(2.))
        .border_1()
        .border_color(t.border)
        .overflow_hidden()
        .children(options.iter().enumerate().map(|(i, (value, label))| {
            let value = *value;
            let on_choose = on_choose.clone();
            let on = value == chosen;
            div()
                .id((id, i))
                .px_3()
                .py(px(4.))
                .text_sm()
                .cursor_pointer()
                .when(i > 0, |d| d.border_l_1().border_color(t.border))
                .when(on, |d| {
                    d.bg(t.selected)
                        .text_color(t.text)
                        .font_weight(FontWeight::MEDIUM)
                })
                .when(!on, |d| d.bg(t.surface).text_color(t.text_muted))
                .on_click(move |_, window, cx| on_choose(value, window, cx))
                .child(label.clone())
        }))
}

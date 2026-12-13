//! Opens one GPUI window with text, colour and a button, to check that the dev container can
//! render GPUI and show it over VNC. Clicking the button counts, which checks input too.

use gpui::{
    App, AppContext, Bounds, Context, InteractiveElement, IntoElement, MouseButton, ParentElement,
    Render, StatefulInteractiveElement, Styled, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, rgb, size,
};
use gpui_platform::application;

struct Check {
    clicks: u32,
}

impl Render for Check {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_8()
            .bg(rgb(0xf4f6f8))
            .text_color(rgb(0x1b2733))
            .child(div().text_2xl().child("Canopy: window check"))
            .child(div().child("If you can read this over VNC, GPUI renders in the container."))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .w(px(48.))
                            .h(px(24.))
                            .rounded(px(2.))
                            .bg(rgb(0x2f7de1)),
                    )
                    .child(
                        div()
                            .w(px(48.))
                            .h(px(24.))
                            .rounded(px(2.))
                            .bg(rgb(0x2e9e5b)),
                    )
                    .child(
                        div()
                            .w(px(48.))
                            .h(px(24.))
                            .rounded(px(2.))
                            .bg(rgb(0xe0a32e)),
                    ),
            )
            .child(
                div()
                    .id("count")
                    .w(px(220.))
                    .px_4()
                    .py_2()
                    .rounded(px(2.))
                    .bg(rgb(0x1b2733))
                    .text_color(rgb(0xffffff))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.clicks += 1;
                            println!("clicked {}", this.clicks);
                            cx.notify();
                        }),
                    )
                    .child(format!("Clicked {} times", self.clicks)),
            )
            .child(
                div()
                    .id("rows")
                    .h(px(160.))
                    .w(px(320.))
                    .overflow_y_scroll()
                    .border_1()
                    .border_color(rgb(0xc9d1d9))
                    .children((1..=50).map(|n| div().px_2().py_1().child(format!("Row {n}")))),
            )
    }
}

fn main() {
    env_logger::init();
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(720.), px(560.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // container/check.sh finds the window by this name.
                titlebar: Some(TitlebarOptions {
                    title: Some("window-check".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Check { clicks: 0 }),
        );
        cx.spawn(async move |cx| {
            if let Err(e) = window.await {
                eprintln!("couldn't open the window: {e:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}

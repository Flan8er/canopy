//! Canopy: every git repository under one folder, and what needs attention in each.
//!
//! `canopy` uses the root folder from its settings (`~/Developer` by default).
//! `canopy --root <folder>` looks at another folder for this run only (the dev container points
//! it at sample repositories).

mod clock;
mod fleet;
mod settings_file;
mod theme;
mod ui;

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

use crate::fleet::{Fleet, FleetView};
use crate::theme::Theme;

fn main() {
    let mut settings = settings_file::load();
    let args: Vec<String> = std::env::args().collect();
    if let Some(root) = args
        .iter()
        .position(|a| a == "--root")
        .and_then(|i| args.get(i + 1))
    {
        settings.root = PathBuf::from(root);
    }

    application().run(move |cx: &mut App| {
        theme::load_fonts(cx);
        cx.set_global(Theme::light());
        let fleet = cx.new(|_| Fleet::new(settings));
        fleet.update(cx, |f, cx| f.boot(cx));

        let bounds = Bounds::centered(None, size(px(1180.), px(760.)), cx);
        let window = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(720.), px(420.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Canopy".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                cx.set_global(Theme::for_appearance(window.appearance()));
                cx.new(|cx| FleetView::new(fleet, cx))
            },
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

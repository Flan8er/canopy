//! Canopy: every git repository under one folder, and what needs attention in each.
//!
//! `canopy` uses the root folder from its settings (`~/Developer` by default).
//! `canopy --root <folder>` looks at another folder for this run only (the dev container points
//! it at sample repositories). `--appearance light|dark` fixes the theme instead of following the
//! system's (for checking both).

mod clock;
mod dashboard;
mod fleet;
mod icons;
mod repo_page;
mod settings_file;
mod shell;
mod theme;
mod ui;

use std::path::PathBuf;

use gpui::{App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gpui_platform::application;

use crate::fleet::Fleet;
use crate::icons::Assets;
use crate::shell::{Appearance, Shell};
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
    let appearance = match args
        .iter()
        .position(|a| a == "--appearance")
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
    {
        Some("light") => Appearance::Light,
        Some("dark") => Appearance::Dark,
        _ => Appearance::System,
    };

    application().with_assets(Assets).run(move |cx: &mut App| {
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
            move |window, cx| cx.new(|cx| Shell::new(fleet, appearance, window, cx)),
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

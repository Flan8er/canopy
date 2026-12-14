//! The app's menus and app-wide shortcuts, and how they reach the window. Adapted from
//! containerize's `main.rs` (copied and owned here, docs/rules-log.md entry 8).

use gpui::{App, Global, KeyBinding, Menu, MenuItem, OsAction, WindowHandle, actions};

use crate::forms::FormKind;
use crate::input;
use crate::shell::Shell;

actions!(
    canopy,
    [
        Quit,
        ShowSettings,
        ShowFleet,
        CloneRepository,
        NewRepository,
        ToggleActivity
    ]
);

/// The main window, for menu actions to reach.
pub struct MainWindow(pub WindowHandle<Shell>);

impl Global for MainWindow {}

fn with_shell(cx: &mut App, f: impl FnOnce(&mut Shell, &mut gpui::Context<Shell>)) {
    if let Some(window) = cx.try_global::<MainWindow>().map(|w| w.0) {
        window.update(cx, |shell, _, cx| f(shell, cx)).ok();
    }
}

pub fn set_up(cx: &mut App) {
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-,", ShowSettings, None),
        KeyBinding::new("cmd-w", Quit, None),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-q", Quit, None),
        KeyBinding::new("ctrl-,", ShowSettings, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.on_action(|_: &ShowSettings, cx| with_shell(cx, |s, cx| s.open_settings(cx)));
    cx.on_action(|_: &ShowFleet, cx| with_shell(cx, |s, cx| s.back(cx)));
    cx.on_action(|_: &CloneRepository, cx| {
        with_shell(cx, |s, cx| s.open_form(FormKind::CloneRepo, cx))
    });
    cx.on_action(|_: &NewRepository, cx| {
        with_shell(cx, |s, cx| s.open_form(FormKind::InitRepo, cx))
    });
    cx.on_action(|_: &ToggleActivity, cx| {
        with_shell(cx, |s, cx| {
            s.drawer.open = !s.drawer.open;
            cx.notify();
        })
    });
    cx.set_menus([
        Menu::new("Canopy").items([
            MenuItem::action("Settings…", ShowSettings),
            MenuItem::separator(),
            MenuItem::action("Quit Canopy", Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("Clone…", CloneRepository),
            MenuItem::action("New Repository…", NewRepository),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Cut", input::Cut, OsAction::Cut),
            MenuItem::os_action("Copy", input::Copy, OsAction::Copy),
            MenuItem::os_action("Paste", input::Paste, OsAction::Paste),
            MenuItem::os_action("Select All", input::SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([
            MenuItem::action("Fleet", ShowFleet),
            MenuItem::action("Activity", ToggleActivity),
        ]),
    ]);
}

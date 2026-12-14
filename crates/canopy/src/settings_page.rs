//! The Settings page: the fleet's settings, saved as they're changed (no Save button: a field
//! commits a moment after typing stops; a switch at once). A repository's own settings are on its
//! page (`repo_page.rs`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use canopy_core::prelude::*;
use gpui::prelude::*;
use gpui::{App, Context, Entity, FontWeight, PathPromptOptions, SharedString, Window, div, px};

use crate::icons::{Icon, icon};
use crate::input::{InputEvent, TextInput};
use crate::settings_file;
use crate::shell::Shell;
use crate::theme::{MONO, theme};
use crate::ui::{card, icon_button, section_label, switch};

/// How long typing must stop before a field's change is used and saved.
const PAUSE: Duration = Duration::from_millis(600);

/// The Settings page's fields, made when it opens from the settings in force.
pub struct SettingsForm {
    root: Entity<TextInput>,
    depth: Entity<TextInput>,
    skip: Entity<TextInput>,
    hidden: Entity<TextInput>,
    interval: Entity<TextInput>,
    protected: Entity<TextInput>,
    editor: Entity<TextInput>,
    terminal: Entity<TextInput>,
    keep_days: Entity<TextInput>,
    /// Each field's problem, by field, when its text isn't a valid value.
    errors: BTreeMap<&'static str, String>,
    /// Bumped on every edit; a pending commit only runs if nothing was typed since.
    edits: u64,
}

fn list(items: &[String]) -> String {
    items.join(", ")
}

fn parse_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

impl SettingsForm {
    pub fn new(settings: &Settings, cx: &mut Context<Shell>) -> Self {
        let field = |cx: &mut Context<Shell>, text: String, mono: bool| {
            let input = cx.new(|cx| TextInput::new(cx).mono(mono).with_text(text));
            cx.subscribe(&input, |shell, _, event, cx| {
                if *event == InputEvent::Changed {
                    shell.settings_edited(cx);
                }
            })
            .detach();
            input
        };
        SettingsForm {
            root: field(cx, settings.root.display().to_string(), true),
            depth: field(cx, settings.depth.to_string(), true),
            skip: field(cx, list(&settings.skip), true),
            hidden: field(cx, list(&settings.hidden), true),
            interval: field(cx, settings.fetch_every_minutes.to_string(), true),
            protected: field(cx, list(&settings.protected_branches), true),
            editor: field(cx, settings.editor.clone(), true),
            terminal: field(cx, settings.terminal.clone(), true),
            keep_days: field(cx, settings.activity_days.to_string(), true),
            errors: BTreeMap::new(),
            edits: 0,
        }
    }

    /// The settings the fields say, on top of `current` (which supplies the rest). Fields that
    /// don't parse are reported in `errors` and keep their current value.
    fn read(&mut self, current: &Settings, cx: &App) -> Settings {
        self.errors.clear();
        let text = |input: &Entity<TextInput>| input.read(cx).text().trim().to_owned();
        let mut new = current.clone();
        let root = text(&self.root);
        if root.is_empty() {
            self.errors.insert("root", "Choose a folder.".into());
        } else {
            new.root = PathBuf::from(root);
        }
        match text(&self.depth).parse::<u8>() {
            Ok(n) if (1..=8).contains(&n) => new.depth = n,
            _ => {
                self.errors.insert("depth", "A number from 1 to 8.".into());
            }
        }
        match text(&self.interval).parse::<u32>() {
            Ok(n) if n >= 1 => new.fetch_every_minutes = n,
            _ => {
                self.errors
                    .insert("interval", "A whole number of minutes, at least 1.".into());
            }
        }
        match text(&self.keep_days).parse::<u32>() {
            Ok(n) if n <= 3650 => new.activity_days = n,
            _ => {
                self.errors.insert(
                    "keep_days",
                    "A whole number of days (0 keeps only today's).".into(),
                );
            }
        }
        new.editor = text(&self.editor);
        new.terminal = text(&self.terminal);
        new.skip = parse_list(&text(&self.skip));
        new.hidden = parse_list(&text(&self.hidden));
        new.protected_branches = parse_list(&text(&self.protected));
        new
    }
}

impl Shell {
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        let settings = self.fleet.read(cx).settings.clone();
        self.settings_form = Some(SettingsForm::new(&settings, cx));
        self.page = crate::shell::Page::Settings;
        cx.notify();
    }

    /// A field changed: use and save it once typing stops.
    fn settings_edited(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.settings_form.as_mut() else {
            return;
        };
        form.edits += 1;
        let edits = form.edits;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            this.update(cx, |shell, cx| {
                if shell
                    .settings_form
                    .as_ref()
                    .is_some_and(|f| f.edits == edits)
                {
                    shell.commit_settings(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn commit_settings(&mut self, cx: &mut Context<Self>) {
        let current = self.fleet.read(cx).settings.clone();
        let Some(form) = self.settings_form.as_mut() else {
            return;
        };
        let new = form.read(&current, cx);
        self.fleet
            .update(cx, |fleet, cx| fleet.change_settings(new, cx));
        cx.notify();
    }

    fn set_auto_fetch(&mut self, on: bool, cx: &mut Context<Self>) {
        let mut new = self.fleet.read(cx).settings.clone();
        new.auto_fetch = on;
        self.fleet
            .update(cx, |fleet, cx| fleet.change_settings(new, cx));
    }

    fn choose_root(&mut self, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |shell, cx| {
                    if let Some(form) = &shell.settings_form {
                        form.root.update(cx, |input, cx| {
                            input.set_text(path.display().to_string(), cx)
                        });
                    }
                    shell.commit_settings(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    pub fn render_settings(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = theme(cx);
        let this = cx.entity().downgrade();
        let fleet = self.fleet.read(cx);
        let settings = fleet.settings.clone();
        let error = fleet.settings_error.clone();
        let root_override = fleet.root_override.clone();
        let Some(form) = self.settings_form.as_ref() else {
            return div().into_any_element();
        };
        let field_error = |name: &str| form.errors.get(name).cloned();

        let back = {
            let this = this.clone();
            icon_button("back", Icon::Back, "Fleet", cx, move |_, _, cx| {
                this.update(cx, |s, cx| s.back(cx)).ok();
            })
        };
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
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(
                        div()
                            .font_family(MONO)
                            .text_xs()
                            .text_color(t.text_faint)
                            .child(
                                settings_file::path()
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default(),
                            ),
                    ),
            );

        let choose = {
            let this = this.clone();
            icon_button(
                "choose-root",
                Icon::FolderOpen,
                "Choose…",
                cx,
                move |_, _, cx| {
                    this.update(cx, |s, cx| s.choose_root(cx)).ok();
                },
            )
        };
        let toggle_fetch = {
            let this = this.clone();
            switch(
                "auto-fetch",
                settings.auto_fetch,
                false,
                cx,
                move |on, _, cx| {
                    this.update(cx, |s, cx| s.set_auto_fetch(on, cx)).ok();
                },
            )
        };

        let repositories = section(
            "Repositories",
            vec![
                row(
                    "Folder",
                    Some("Canopy shows every repository below it."),
                    div()
                        .flex()
                        .gap_2()
                        .child(div().flex_1().child(form.root.clone()))
                        .child(choose),
                    field_error("root"),
                    cx,
                ),
                row(
                    "Depth",
                    Some("How many folders deep to look."),
                    div().w(px(80.)).child(form.depth.clone()),
                    field_error("depth"),
                    cx,
                ),
                row(
                    "Skip folders",
                    Some("Folder names never looked inside, separated by commas."),
                    form.skip.clone(),
                    None,
                    cx,
                ),
                row(
                    "Hidden",
                    Some("Repositories left off the dashboard, by path: archive/*"),
                    form.hidden.clone(),
                    None,
                    cx,
                ),
                row(
                    "Hidden on their own page",
                    Some("Repositories whose own switch hides them."),
                    self_hidden(&this, &settings, cx),
                    None,
                    cx,
                ),
            ],
            cx,
        );
        let fetching = section(
            "Fetching",
            vec![
                row(
                    "Fetch in the background",
                    Some(
                        "Keeps 'behind' current. Each repository can turn it off on its own page.",
                    ),
                    toggle_fetch,
                    None,
                    cx,
                ),
                row(
                    "Every",
                    Some("Minutes between fetches of the same repository."),
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().w(px(80.)).child(form.interval.clone()))
                        .child(div().text_sm().text_color(t.text_muted).child("minutes")),
                    field_error("interval"),
                    cx,
                ),
            ],
            cx,
        );
        let safety = section(
            "Safety",
            vec![row(
                "Protected branches",
                Some(
                    "Never force-pushed or deleted without a second confirmation: main, release/*",
                ),
                form.protected.clone(),
                None,
                cx,
            )],
            cx,
        );

        let clear = {
            let this = this.clone();
            icon_button(
                "clear-activity",
                Icon::Clear,
                "Clear the log now",
                cx,
                move |_, _, cx| {
                    this.update(cx, |s, cx| s.jobs.update(cx, |j, cx| j.clear_activity(cx)))
                        .ok();
                },
            )
        };
        let opening = section(
            "Opening",
            vec![
                row(
                    "Editor",
                    Some("The command that opens a folder: zed, code, subl."),
                    form.editor.clone(),
                    None,
                    cx,
                ),
                row(
                    "Terminal",
                    Some(if cfg!(target_os = "macos") {
                        "The app: Terminal, iTerm, Ghostty."
                    } else if cfg!(windows) {
                        "wt (Windows Terminal) or a program to start in the folder."
                    } else {
                        "The command: x-terminal-emulator, gnome-terminal, konsole."
                    }),
                    form.terminal.clone(),
                    None,
                    cx,
                ),
            ],
            cx,
        );
        let activity = section(
            "Activity",
            vec![row(
                "Keep",
                Some("Days the command log and undo are kept on this computer."),
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(80.)).child(form.keep_days.clone()))
                    .child(div().text_sm().text_color(t.text_muted).child("days"))
                    .child(div().flex_1())
                    .child(clear),
                field_error("keep_days"),
                cx,
            )],
            cx,
        );

        div()
            .flex()
            .flex_col()
            .size_full()
            .child(header)
            .child(
                div()
                    .id("settings-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_6()
                    .flex()
                    .flex_col()
                    .items_center() // a column: a row would stretch the page to the window and never scroll
                    .child(
                        div()
                            .w_full()
                            .max_w(px(760.))
                            .flex()
                            .flex_col()
                            .gap_4()
                            .when_some(error, |d, e| d.child(div().px_4().py_3().rounded(px(2.)).bg(t.fail_soft).text_color(t.fail).text_sm().child(format!("{e} The last good settings are in use."))))
                            .when_some(root_override, |d, root| {
                                d.child(div().px_4().py_3().rounded(px(2.)).bg(t.idle_soft).text_color(t.text_muted).text_sm().child(format!(
                                    "This run looks at {} (from --root). The folder below is used next time.",
                                    root.display()
                                )))
                            })
                            .child(repositories)
                            .child(fetching)
                            .child(safety)
                            .child(opening)
                            .child(activity),
                    ),
            )
            .into_any_element()
    }
}

/// The repositories hidden by their own switch, each with a way to show it again. (Hidden by a
/// pattern is undone by editing the pattern above.)
fn self_hidden(this: &gpui::WeakEntity<Shell>, settings: &Settings, cx: &App) -> gpui::AnyElement {
    let t = theme(cx);
    let keys: Vec<RepoKey> = settings
        .repos
        .iter()
        .filter(|(_, own)| own.hidden)
        .map(|(k, _)| k.clone())
        .collect();
    if keys.is_empty() {
        return div()
            .text_sm()
            .text_color(t.text_faint)
            .child("None")
            .into_any_element();
    }
    div()
        .flex()
        .flex_col()
        .gap_1()
        .children(keys.into_iter().map(|key| {
            let this = this.clone();
            let id = SharedString::from(format!("unhide-{key}"));
            let label = key.to_string();
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_family(MONO)
                        .text_sm()
                        .child(label),
                )
                .child(icon_button(id, Icon::Shown, "Show", cx, move |_, _, cx| {
                    this.update(cx, |s, cx| {
                        s.change_repo(&key, |own| own.hidden = false, cx)
                    })
                    .ok();
                }))
        }))
        .into_any_element()
}

fn section(title: &'static str, rows: Vec<gpui::AnyElement>, cx: &App) -> impl IntoElement {
    let t = theme(cx);
    let last = rows.len().saturating_sub(1);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(section_label(title, cx))
        .child(
            card(cx).children(rows.into_iter().enumerate().map(|(i, r)| {
                div()
                    .px_4()
                    .py_3()
                    .when(i < last, |d| d.border_b_1().border_color(t.border))
                    .child(r)
            })),
        )
}

fn row(
    label: &'static str,
    help: Option<&'static str>,
    control: impl IntoElement,
    error: Option<String>,
    cx: &App,
) -> gpui::AnyElement {
    let t = theme(cx);
    div()
        .flex()
        .items_start()
        .gap_6()
        .child(
            div()
                .w(px(240.))
                .flex_shrink_0()
                .flex()
                .flex_col()
                .gap_0p5()
                .child(div().text_sm().font_weight(FontWeight::MEDIUM).child(label))
                .when_some(help, |d, h| {
                    d.child(div().text_xs().text_color(t.text_faint).child(h))
                }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(control)
                .when_some(error, |d, e| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(t.fail)
                            .child(icon(Icon::Warning).size(px(12.)).text_color(t.fail))
                            .child(e),
                    )
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use canopy_core::prelude::INHERITED;

    const REPO_PAGE: &str = include_str!("repo_page.rs");
    const DASHBOARD: &str = include_str!("dashboard.rs");
    const SETTINGS_PAGE: &str = include_str!("settings_page.rs");

    /// Every setting a repository can have of its own is changed by a control on its page, in
    /// both directions (a switch, or a field that can be emptied). RULES.md OWN-7.
    #[test]
    fn every_repo_setting_has_a_control() {
        for setting in INHERITED {
            let assigned = format!("own.{} =", setting.name);
            assert!(
                REPO_PAGE.contains(&assigned),
                "the repository page has no control for `{}`",
                setting.name
            );
        }
    }

    /// Hiding a repository takes it off the dashboard, and with it the page its switch is on. So
    /// the dashboard must still list hidden repositories on request, and Settings must be able to
    /// show one again: hiding is never a one-way door.
    #[test]
    fn a_hidden_repository_can_be_shown_again() {
        assert!(
            DASHBOARD.contains(".hidden()"),
            "the dashboard never lists hidden repositories, so their pages can't be reached"
        );
        assert!(
            SETTINGS_PAGE.contains(&["own.hidden", " = false"].concat()),
            "Settings has no way to show a repository hidden by its own switch"
        );
    }
}

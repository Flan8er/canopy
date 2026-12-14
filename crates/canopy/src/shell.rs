//! The window's root: which page is showing, and the keyboard. Each page renders from its own
//! file (`dashboard.rs`, `repo_page.rs`) as an `impl Shell` block.

use canopy_core::prelude::*;
use gpui::prelude::*;
use gpui::{Context, Entity, FocusHandle, KeyDownEvent, Window, div};

use crate::fleet::Fleet;
use crate::forms::OpenForm;
use crate::input::{InputEvent, TextInput};
use crate::jobs::{JobFinished, Jobs};
use crate::repo_page::RepoForm;
use crate::repo_work::RepoWork;
use crate::settings_page::SettingsForm;
use crate::theme::{SANS, Theme, theme};

/// Where the window is (an owned state: nothing else records it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Repo { key: RepoKey, tab: RepoTab },
    Settings,
}

/// The repository page's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoTab {
    Overview,
    Changes,
    History,
    Branches,
    Stashes,
    Worktrees,
}

impl RepoTab {
    pub const ALL: [RepoTab; 6] = [
        RepoTab::Overview,
        RepoTab::Changes,
        RepoTab::History,
        RepoTab::Branches,
        RepoTab::Stashes,
        RepoTab::Worktrees,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RepoTab::Overview => "Overview",
            RepoTab::Changes => "Changes",
            RepoTab::History => "History",
            RepoTab::Branches => "Branches",
            RepoTab::Stashes => "Stashes",
            RepoTab::Worktrees => "Worktrees",
        }
    }
}

/// The dashboard's filter: one tile (or none, for everything) and the typed text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DashboardFilter {
    pub concern: Option<Concern>,
    pub query: String,
    /// Whether hidden repositories are listed too (dimmed, below the rest), so they can be
    /// opened and shown again.
    pub show_hidden: bool,
}

/// The activity drawer at the bottom of every page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Drawer {
    pub open: bool,
    /// The log entry whose output is showing (its index in the log).
    pub expanded: Option<usize>,
}

/// How the theme is chosen: following the system, or fixed (`--appearance`, for checking both).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    System,
    Light,
    Dark,
}

pub struct Shell {
    pub fleet: Entity<Fleet>,
    pub jobs: Entity<Jobs>,
    /// The activity drawer: open, and which entry's output is showing.
    pub drawer: Drawer,
    /// The form dialog that's open (a rename, a tag, a clone…), over the page.
    pub form: Option<OpenForm>,
    /// A repository just cloned or created: opened as soon as the scan finds it.
    pub open_when_found: Option<RepoKey>,
    /// How the last clone or new repository went, shown on the dashboard.
    pub dashboard_notice: Option<Result<String, String>>,
    pub page: Page,
    pub filter: DashboardFilter,
    /// The dashboard's filter field; `filter.query` follows its text.
    pub filter_input: Entity<TextInput>,
    /// The Settings page's fields, while it's open.
    pub settings_form: Option<SettingsForm>,
    /// The open repository's own settings fields.
    pub repo_form: Option<RepoForm>,
    /// The open repository's Changes and History state.
    pub repo_work: Option<RepoWork>,
    appearance: Appearance,
    focus: FocusHandle,
}

impl Shell {
    pub fn new(
        fleet: Entity<Fleet>,
        appearance: Appearance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&fleet, |shell: &mut Shell, fleet, cx| {
            if let Some(key) = shell.open_when_found.clone()
                && fleet.read(cx).repos.contains_key(&key)
            {
                shell.open_when_found = None;
                shell.open(key, cx);
            }
            cx.notify();
        })
        .detach();
        let jobs = fleet.read(cx).jobs.clone();
        cx.observe(&jobs, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&jobs, |shell, _, done: &JobFinished, cx| {
            shell.job_finished(done, cx)
        })
        .detach();
        let focus = cx.focus_handle();
        let filter_input = cx.new(|cx| TextInput::new(cx).placeholder("Filter repositories"));
        cx.subscribe(&filter_input, |shell, input, event, cx| {
            if *event == InputEvent::Changed {
                shell.filter.query = input.read(cx).text().to_owned();
                cx.notify();
            }
        })
        .detach();
        window.focus(&focus, cx);
        Shell {
            fleet,
            jobs,
            drawer: Drawer::default(),
            form: None,
            open_when_found: None,
            dashboard_notice: None,
            page: Page::Dashboard,
            filter: DashboardFilter::default(),
            filter_input,
            settings_form: None,
            repo_form: None,
            repo_work: None,
            appearance,
            focus,
        }
    }

    pub fn open(&mut self, key: RepoKey, cx: &mut Context<Self>) {
        let fleet = self.fleet.read(cx);
        let settings = fleet.settings.clone();
        let entry = fleet.repos.get(&key);
        let path = entry.map(|e| e.path.clone()).unwrap_or_default();
        // Open on Changes when there's uncommitted work: that's what it's opened for.
        let has_changes = entry
            .and_then(|e| e.reading.snapshot())
            .is_some_and(|s| !changes(&s.facts.status).is_empty());
        self.repo_form = Some(RepoForm::new(key.clone(), &settings, cx));
        self.repo_work = Some(RepoWork::new(key.clone(), path, cx));
        self.page = Page::Repo {
            key,
            tab: if has_changes {
                RepoTab::Changes
            } else {
                RepoTab::Overview
            },
        };
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Dashboard;
        self.settings_form = None;
        self.repo_form = None;
        self.repo_work = None;
        cx.notify();
    }

    pub fn show_tab(&mut self, tab: RepoTab, cx: &mut Context<Self>) {
        if let Page::Repo { tab: current, .. } = &mut self.page {
            *current = tab;
            cx.notify();
        }
    }

    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.filter.show_hidden = !self.filter.show_hidden;
        cx.notify();
    }

    pub fn choose_concern(&mut self, concern: Option<Concern>, cx: &mut Context<Self>) {
        // Choosing the chosen tile again shows everything.
        self.filter.concern = if self.filter.concern == concern {
            None
        } else {
            concern
        };
        cx.notify();
    }

    /// Escape: on a repository's page, back to the dashboard; on the dashboard, clear the filter.
    /// (Typing goes to whichever field has focus.)
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key != "escape" {
            return;
        }
        if self.form.is_some() {
            self.close_form(cx);
            return;
        }
        if self.repo_work.as_ref().is_some_and(|w| w.has_pending()) {
            self.cancel_pending(cx);
            return;
        }
        if self.drawer.open {
            self.drawer.open = false;
            cx.notify();
            return;
        }
        match self.page {
            Page::Repo { .. } | Page::Settings => self.back(cx),
            Page::Dashboard => {
                self.filter = DashboardFilter::default();
                self.filter_input
                    .update(cx, |input, cx| input.set_text("", cx));
                window.focus(&self.focus, cx);
                cx.notify();
            }
        }
    }

    fn apply_theme(&self, window: &Window, cx: &mut Context<Self>) {
        let wanted = match self.appearance {
            Appearance::System => Theme::for_appearance(window.appearance()),
            Appearance::Light => Theme::light(),
            Appearance::Dark => Theme::dark(),
        };
        cx.set_global(wanted);
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_theme(window, cx);
        let t = theme(cx);
        let page = match self.page.clone() {
            Page::Dashboard => self.render_dashboard(window, cx).into_any_element(),
            Page::Repo { key, tab } => self.render_repo(&key, tab, window, cx).into_any_element(),
            Page::Settings => self.render_settings(window, cx).into_any_element(),
        };
        let confirm = self.render_confirm(cx);
        let form = self.render_form(window, cx);
        let drawer = self.render_drawer(cx);
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .font_family(SANS)
            .text_color(t.text)
            .relative()
            .child(div().flex_1().min_h_0().flex().flex_col().child(page))
            .child(drawer)
            .children(form)
            .children(confirm)
    }
}

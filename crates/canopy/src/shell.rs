//! The window's root: which page is showing, and the keyboard. Each page renders from its own
//! file (`dashboard.rs`, `repo_page.rs`) as an `impl Shell` block.

use canopy_core::prelude::*;
use gpui::prelude::*;
use gpui::{Context, Entity, FocusHandle, KeyDownEvent, Window, div};

use crate::fleet::Fleet;
use crate::theme::{SANS, Theme, theme};

/// Where the window is (an owned state: nothing else records it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Dashboard,
    Repo { key: RepoKey, tab: RepoTab },
}

/// The repository page's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RepoTab {
    Overview,
    Branches,
    Stashes,
    Worktrees,
}

impl RepoTab {
    pub const ALL: [RepoTab; 4] = [
        RepoTab::Overview,
        RepoTab::Branches,
        RepoTab::Stashes,
        RepoTab::Worktrees,
    ];

    pub fn label(self) -> &'static str {
        match self {
            RepoTab::Overview => "Overview",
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
    pub page: Page,
    pub filter: DashboardFilter,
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
        cx.observe(&fleet, |_, _, cx| cx.notify()).detach();
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Shell {
            fleet,
            page: Page::Dashboard,
            filter: DashboardFilter::default(),
            appearance,
            focus,
        }
    }

    pub fn open(&mut self, key: RepoKey, cx: &mut Context<Self>) {
        self.page = Page::Repo {
            key,
            tab: RepoTab::Overview,
        };
        cx.notify();
    }

    pub fn back(&mut self, cx: &mut Context<Self>) {
        self.page = Page::Dashboard;
        cx.notify();
    }

    pub fn show_tab(&mut self, tab: RepoTab, cx: &mut Context<Self>) {
        if let Page::Repo { tab: current, .. } = &mut self.page {
            *current = tab;
            cx.notify();
        }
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

    /// On the dashboard, typing filters by name; Backspace and Escape edit and clear it. On a
    /// repository's page, Escape goes back.
    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modified =
            keystroke.modifiers.control || keystroke.modifiers.platform || keystroke.modifiers.alt;
        match (&self.page, keystroke.key.as_str()) {
            (Page::Repo { .. }, "escape") => self.back(cx),
            (Page::Dashboard, "escape") => {
                self.filter = DashboardFilter::default();
                cx.notify();
            }
            (Page::Dashboard, "backspace") => {
                self.filter.query.pop();
                cx.notify();
            }
            (Page::Dashboard, _) if !modified => {
                if let Some(text) = keystroke
                    .key_char
                    .as_ref()
                    .filter(|c| c.chars().all(|c| !c.is_control()))
                {
                    self.filter.query.push_str(text);
                    cx.notify();
                }
            }
            _ => {}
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
        };
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .font_family(SANS)
            .text_color(t.text)
            .child(page)
    }
}

//! The form dialog: every offer that needs the user's words (a name, a message, a URL) asks for
//! them here, one dialog for all of them. What the words become is decided by
//! `canopy_core::offers`' form functions; this file only asks, shows their answer, and runs the
//! offer they make.

use git_cli::prelude::*;
use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Entity, Focusable, FontWeight, PathPromptOptions, SharedString,
    Window, div, px,
};

use canopy_core::prelude::*;

use crate::icons::{Icon, icon};
use crate::input::{InputEvent, TextInput};
use crate::shell::Shell;
use crate::theme::theme;
use crate::ui::{card, icon_button, switch};

/// What a form is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormKind {
    RenameBranch(BranchName),
    BranchFrom(CommitId),
    CreateTag(CommitId),
    AddRemote,
    SetRemoteUrl(Remote),
    RenameRemote(RemoteName),
    StashChanges,
    CloneRepo,
    InitRepo,
}

impl FormKind {
    /// The model's name for it, which says when it can be opened. Clone and New work on the root,
    /// so they're always open.
    fn form(&self) -> Option<Form> {
        Some(match self {
            FormKind::RenameBranch(_) => Form::RenameBranch,
            FormKind::BranchFrom(_) => Form::BranchFrom,
            FormKind::CreateTag(_) => Form::CreateTag,
            FormKind::AddRemote => Form::AddRemote,
            FormKind::SetRemoteUrl(_) => Form::SetRemoteUrl,
            FormKind::RenameRemote(_) => Form::RenameRemote,
            FormKind::StashChanges => Form::StashChanges,
            FormKind::CloneRepo | FormKind::InitRepo => return None,
        })
    }

    fn title(&self) -> String {
        match self {
            FormKind::RenameBranch(b) => format!("Rename {b}"),
            FormKind::BranchFrom(c) => format!("New branch at {}", c.short()),
            FormKind::CreateTag(c) => format!("Tag {}", c.short()),
            FormKind::AddRemote => "Add a remote".into(),
            FormKind::SetRemoteUrl(r) => format!("Change {}'s URL", r.name),
            FormKind::RenameRemote(r) => format!("Rename {r}"),
            FormKind::StashChanges => "Stash the changes".into(),
            FormKind::CloneRepo => "Clone a repository".into(),
            FormKind::InitRepo => "New repository".into(),
        }
    }

    fn action(&self) -> &'static str {
        match self {
            FormKind::RenameBranch(_) | FormKind::RenameRemote(_) => "Rename",
            FormKind::BranchFrom(_) => "Create and switch",
            FormKind::CreateTag(_) => "Tag",
            FormKind::AddRemote => "Add",
            FormKind::SetRemoteUrl(_) => "Change",
            FormKind::StashChanges => "Stash",
            FormKind::CloneRepo => "Clone",
            FormKind::InitRepo => "Create",
        }
    }

    /// Each field: its label, placeholder, starting text, and whether it's code-like (mono).
    fn fields(&self) -> Vec<(&'static str, &'static str, String, bool)> {
        match self {
            FormKind::RenameBranch(b) => vec![("New name", "branch-name", b.to_string(), true)],
            FormKind::BranchFrom(_) => vec![("Name", "new-branch-name", String::new(), true)],
            FormKind::CreateTag(_) => vec![
                ("Name", "v1.0.0", String::new(), true),
                (
                    "Message",
                    "Optional: makes an annotated tag",
                    String::new(),
                    false,
                ),
            ],
            FormKind::AddRemote => vec![
                ("Name", "origin", "origin".into(), true),
                ("URL", "git@github.com:you/repo.git", String::new(), true),
            ],
            FormKind::SetRemoteUrl(r) => {
                vec![("URL", "git@github.com:you/repo.git", r.url.clone(), true)]
            }
            FormKind::RenameRemote(r) => vec![("New name", "upstream", r.to_string(), true)],
            FormKind::StashChanges => vec![("Message", "Optional", String::new(), false)],
            FormKind::CloneRepo => vec![
                ("From", "A URL, or local folder", String::new(), true),
                ("Into", "folder-name (inside the root)", String::new(), true),
            ],
            FormKind::InitRepo => vec![(
                "Folder",
                "folder-name (inside the root)",
                String::new(),
                true,
            )],
        }
    }

    /// A short line under the fields, when there's something worth knowing.
    fn note(&self) -> Option<&'static str> {
        match self {
            FormKind::CloneRepo => {
                Some("A clone of a folder keeps that folder as its origin: pushes go back to it.")
            }
            FormKind::AddRemote => Some("Make the repository on GitHub first, empty."),
            _ => None,
        }
    }
}

/// The open form.
pub struct OpenForm {
    pub kind: FormKind,
    fields: Vec<(&'static str, Entity<TextInput>)>,
    /// The stash form's "untracked files too" switch.
    untracked: bool,
    /// The clone form's folder was typed by hand (so the URL no longer fills it in).
    folder_typed: bool,
    error: Option<String>,
    focus_first: bool,
}

impl Shell {
    pub fn open_form(&mut self, kind: FormKind, cx: &mut Context<Self>) {
        let fields: Vec<(&'static str, Entity<TextInput>)> = kind
            .fields()
            .into_iter()
            .map(|(label, placeholder, text, mono)| {
                let input = cx.new(|cx| {
                    TextInput::new(cx)
                        .placeholder(placeholder)
                        .mono(mono)
                        .with_text(text)
                });
                (label, input)
            })
            .collect();
        for (i, (_, input)) in fields.iter().enumerate() {
            cx.subscribe(input, move |shell: &mut Shell, _, event, cx| match event {
                InputEvent::Submit => shell.submit_form(cx),
                InputEvent::Changed => shell.form_changed(i, cx),
            })
            .detach();
        }
        self.form = Some(OpenForm {
            untracked: true,
            kind,
            fields,
            folder_typed: false,
            error: None,
            focus_first: true,
        });
        cx.notify();
    }

    pub fn close_form(&mut self, cx: &mut Context<Self>) {
        self.form = None;
        cx.notify();
    }

    fn form_changed(&mut self, field: usize, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        form.error = None;
        if form.kind == FormKind::CloneRepo {
            if field == 1 {
                form.folder_typed = true;
            } else if !form.folder_typed {
                let from = form.fields[0].1.read(cx).text().to_owned();
                let folder = form.fields[1].1.clone();
                folder.update(cx, |i, cx| i.set_text(clone_folder_for(&from), cx));
            }
        }
        cx.notify();
    }

    fn text(&self, field: usize, cx: &App) -> String {
        self.form
            .as_ref()
            .and_then(|f| f.fields.get(field))
            .map(|(_, input)| input.read(cx).text().to_owned())
            .unwrap_or_default()
    }

    /// Makes the form's offer from its words; runs it, or says what's wrong.
    pub fn submit_form(&mut self, cx: &mut Context<Self>) {
        let Some(form) = self.form.as_ref() else {
            return;
        };
        let kind = form.kind.clone();
        let untracked = form.untracked;
        let (a, b) = (self.text(0, cx), self.text(1, cx));
        let root = self.fleet.read(cx).root().to_path_buf();
        let exists = |p: &std::path::Path| root.join(p).exists();
        let facts = self.open_facts(cx).map(|s| s.facts.clone());
        let need = || {
            facts
                .clone()
                .ok_or(FormError::NotNow("The repository hasn't been read yet."))
        };
        let made: Result<Offer, FormError> = (|| match &kind {
            FormKind::RenameBranch(from) => rename_branch(&need()?, from, &a),
            FormKind::BranchFrom(commit) => branch_from(&need()?, commit, &a),
            FormKind::CreateTag(commit) => create_tag(&need()?, commit, &a, &b),
            FormKind::AddRemote => add_remote(&need()?, &a, &b),
            FormKind::SetRemoteUrl(remote) => set_remote_url(&need()?, remote, &a),
            FormKind::RenameRemote(from) => rename_remote(&need()?, from, &a),
            FormKind::StashChanges => stash_changes(&need()?, &a, untracked),
            FormKind::CloneRepo => clone_repo(&a, &b, exists),
            FormKind::InitRepo => init_repo(&a, exists),
        })();
        match made {
            Ok(offer) => {
                self.form = None;
                self.run_offer(offer, cx);
            }
            Err(e) => {
                if let Some(form) = self.form.as_mut() {
                    form.error = Some(e.to_string());
                }
                cx.notify();
            }
        }
    }

    fn set_untracked(&mut self, on: bool, cx: &mut Context<Self>) {
        if let Some(form) = self.form.as_mut() {
            form.untracked = on;
            cx.notify();
        }
    }

    /// The clone form's Choose…: a folder on this computer to clone from.
    fn choose_clone_source(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Clone".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                this.update(cx, |shell, cx| {
                    if let Some(form) = shell.form.as_ref() {
                        let from = form.fields[0].1.clone();
                        from.update(cx, |i, cx| i.set_text(path.display().to_string(), cx));
                        shell.form_changed(0, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// The open form, over the whole window.
    pub fn render_form(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let t = theme(cx);
        let form = self.form.as_mut()?;
        if form.focus_first {
            form.focus_first = false;
            if let Some((_, input)) = form.fields.first() {
                window.focus(&input.focus_handle(cx), cx);
            }
        }
        let this = cx.entity().downgrade();
        let kind = form.kind.clone();
        let fields: Vec<AnyElement> = form
            .fields
            .iter()
            .enumerate()
            .map(|(i, (label, input))| {
                let choose = (kind == FormKind::CloneRepo && i == 0).then(|| {
                    let this = this.clone();
                    icon_button(
                        "clone-choose",
                        Icon::FolderOpen,
                        "Choose…",
                        cx,
                        move |_, _, cx| {
                            this.update(cx, |s, cx| s.choose_clone_source(cx)).ok();
                        },
                    )
                });
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_muted)
                            .child(*label),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(div().flex_1().min_w_0().child(input.clone()))
                            .children(choose),
                    )
                    .into_any_element()
            })
            .collect();
        let untracked = (kind == FormKind::StashChanges).then(|| {
            let this = this.clone();
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_sm()
                .child("Untracked files too")
                .child(switch(
                    "stash-untracked",
                    form.untracked,
                    false,
                    cx,
                    move |on, _, cx| {
                        this.update(cx, |s, cx| s.set_untracked(on, cx)).ok();
                    },
                ))
        });
        let error = form.error.clone();
        let (cancel_this, go_this) = (this.clone(), this);
        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::black().opacity(0.35))
                .child(
                    card(cx)
                        .w(px(460.))
                        .p_5()
                        .gap_3()
                        .child(
                            div()
                                .text_base()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(kind.title()),
                        )
                        .children(fields)
                        .children(untracked)
                        .when_some(kind.note(), |d, note| {
                            d.child(div().text_xs().text_color(t.text_faint).child(note))
                        })
                        .when_some(error, |d, e| {
                            d.child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap_1()
                                    .text_sm()
                                    .text_color(t.fail)
                                    .child(
                                        icon(Icon::Warning)
                                            .size(px(14.))
                                            .mt(px(2.))
                                            .text_color(t.fail),
                                    )
                                    .child(div().flex_1().min_w_0().child(e)),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(icon_button(
                                    "form-cancel",
                                    Icon::Close,
                                    "Cancel",
                                    cx,
                                    move |_, _, cx| {
                                        cancel_this.update(cx, |s, cx| s.close_form(cx)).ok();
                                    },
                                ))
                                .child(
                                    div()
                                        .id(SharedString::from("form-go"))
                                        .px_3()
                                        .py(px(5.))
                                        .rounded(px(2.))
                                        .bg(t.accent)
                                        .text_color(gpui::white())
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| {
                                            go_this.update(cx, |s, cx| s.submit_form(cx)).ok();
                                        })
                                        .child(kind.action()),
                                ),
                        ),
                )
                .into_any_element(),
        )
    }
}

/// A button that opens a form, looking like the offer buttons beside it; only while the model
/// says the form can be opened (`form_open`), so a shown form never refuses for a reason it could
/// have known.
pub fn form_button(
    id: impl Into<SharedString>,
    label: &'static str,
    kind: FormKind,
    facts: &RepoFacts,
    this: &gpui::WeakEntity<Shell>,
    cx: &App,
) -> Option<AnyElement> {
    if let Some(form) = kind.form()
        && form_open(form, facts).is_err()
    {
        return None;
    }
    let t = theme(cx);
    let this = this.clone();
    let hover = t.hover;
    Some(
        div()
            .id(id.into())
            .flex_shrink_0()
            .px_2()
            .py(px(2.))
            .rounded(px(2.))
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .text_xs()
            .text_color(t.text)
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let kind = kind.clone();
                this.update(cx, |s, cx| s.open_form(kind, cx)).ok();
            })
            .child(label)
            .into_any_element(),
    )
}

//! Offers that need the user's words: a name, a message, a URL. Each is one function that checks
//! the words against git's rules and the repository, and either makes the offer or says what's
//! wrong, in a sentence the form shows. The app and the simulation both make these offers only
//! through here.
//!
//! Whether a form can be opened at all is [`form_open`]: the app shows a form's button exactly
//! when it says yes, and every form function asks it first. So a form the screen shows never
//! refuses for a reason it could have known before it was opened (RULES.md ACT-3).

use std::fmt;
use std::path::{Component, Path, PathBuf};

use git_cli::prelude::*;

use super::Offer;
use crate::repo::{changes, operation};

/// Why a form's words can't be used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormError {
    /// Nothing was typed where something is needed.
    Empty(&'static str),
    /// Git wouldn't take it as this kind of name.
    Invalid { what: &'static str, text: String },
    /// Something of that name is already there.
    Taken { what: &'static str, name: String },
    /// The repository isn't in a state where this can be done.
    NotNow(&'static str),
}

impl fmt::Display for FormError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FormError::Empty(what) => write!(f, "Type a {what}."),
            FormError::Invalid { what, text } => {
                write!(f, "\"{text}\" isn't a {what} git accepts.")
            }
            FormError::Taken { what, name } => write!(f, "There's already a {what} called {name}."),
            FormError::NotNow(why) => f.write_str(why),
        }
    }
}

fn parse<T: std::str::FromStr>(what: &'static str, text: &str) -> Result<T, FormError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(FormError::Empty(what));
    }
    text.parse().map_err(|_| FormError::Invalid {
        what,
        text: text.to_owned(),
    })
}

fn new_branch_name(facts: &RepoFacts, text: &str) -> Result<BranchName, FormError> {
    let name: BranchName = parse("branch name", text)?;
    if facts.branches.iter().any(|b| b.name == name) {
        return Err(FormError::Taken {
            what: "branch",
            name: name.to_string(),
        });
    }
    Ok(name)
}

fn new_remote_name(facts: &RepoFacts, text: &str) -> Result<RemoteName, FormError> {
    let name: RemoteName = parse("remote name", text)?;
    if facts.remotes.iter().any(|r| r.name == name) {
        return Err(FormError::Taken {
            what: "remote",
            name: name.to_string(),
        });
    }
    Ok(name)
}

/// A URL or a folder: anything non-empty without line breaks; git says if it can't reach it.
fn location(text: &str) -> Result<String, FormError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(FormError::Empty("URL or folder"));
    }
    if text.contains(['\n', '\r']) || text.starts_with('-') {
        return Err(FormError::Invalid {
            what: "URL or folder",
            text: text.to_owned(),
        });
    }
    Ok(text.to_owned())
}

/// The forms a repository's page opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Form {
    RenameBranch,
    BranchFrom,
    CreateTag,
    AddRemote,
    SetRemoteUrl,
    RenameRemote,
    StashChanges,
    Amend,
}

impl Form {
    pub const ALL: [Form; 8] = [
        Form::RenameBranch,
        Form::BranchFrom,
        Form::CreateTag,
        Form::AddRemote,
        Form::SetRemoteUrl,
        Form::RenameRemote,
        Form::StashChanges,
        Form::Amend,
    ];
}

const FINISH_FIRST: FormError = FormError::NotNow("Finish or abort the operation under way first.");

/// Whether a form can be opened now, or why not. Its button is shown exactly when this is `Ok`.
pub fn form_open(form: Form, facts: &RepoFacts) -> Result<(), FormError> {
    let busy = operation(&facts.markers).is_some();
    let no_commit = facts.status.head.commit.is_none();
    match form {
        // Git won't rename a branch being rebased (found by the simulation).
        Form::RenameBranch | Form::BranchFrom if busy => Err(FINISH_FIRST),
        Form::BranchFrom | Form::CreateTag if no_commit => {
            Err(FormError::NotNow("There's no commit yet."))
        }
        Form::Amend if no_commit => Err(FormError::NotNow("There's no commit to amend yet.")),
        Form::Amend if busy => Err(FINISH_FIRST),
        Form::StashChanges if no_commit => {
            Err(FormError::NotNow("Make a first commit before stashing."))
        }
        Form::StashChanges => {
            let all = changes(&facts.status);
            if !all.conflicted.is_empty() || busy {
                Err(FINISH_FIRST)
            } else if all.is_empty() {
                Err(FormError::NotNow("There are no changes to stash."))
            } else {
                Ok(())
            }
        }
        _ => Ok(()),
    }
}

/// Rename a branch.
pub fn rename_branch(facts: &RepoFacts, from: &BranchName, text: &str) -> Result<Offer, FormError> {
    form_open(Form::RenameBranch, facts)?;
    Ok(Offer::RenameBranch {
        from: from.clone(),
        to: new_branch_name(facts, text)?,
    })
}

/// Make a branch at a commit and switch to it.
pub fn branch_from(facts: &RepoFacts, commit: &CommitId, text: &str) -> Result<Offer, FormError> {
    form_open(Form::BranchFrom, facts)?;
    Ok(Offer::BranchFrom {
        commit: commit.clone(),
        name: new_branch_name(facts, text)?,
    })
}

/// Tag a commit; with a message, an annotated tag.
pub fn create_tag(
    facts: &RepoFacts,
    commit: &CommitId,
    name: &str,
    message: &str,
) -> Result<Offer, FormError> {
    form_open(Form::CreateTag, facts)?;
    let name: TagName = parse("tag name", name)?;
    if facts.tags.iter().any(|t| t.name == name) {
        return Err(FormError::Taken {
            what: "tag",
            name: name.to_string(),
        });
    }
    let message = message.trim();
    Ok(Offer::CreateTag {
        name,
        commit: commit.clone(),
        message: (!message.is_empty()).then(|| message.to_owned()),
    })
}

pub fn add_remote(facts: &RepoFacts, name: &str, url: &str) -> Result<Offer, FormError> {
    form_open(Form::AddRemote, facts)?;
    Ok(Offer::AddRemote {
        name: new_remote_name(facts, name)?,
        url: location(url)?,
    })
}

pub fn set_remote_url(facts: &RepoFacts, remote: &Remote, url: &str) -> Result<Offer, FormError> {
    form_open(Form::SetRemoteUrl, facts)?;
    Ok(Offer::SetRemoteUrl {
        name: remote.name.clone(),
        url: location(url)?,
        was: remote.url.clone(),
    })
}

pub fn rename_remote(facts: &RepoFacts, from: &RemoteName, text: &str) -> Result<Offer, FormError> {
    form_open(Form::RenameRemote, facts)?;
    Ok(Offer::RenameRemote {
        from: from.clone(),
        to: new_remote_name(facts, text)?,
    })
}

/// Replace the last commit with one made of it, what's staged, and this message.
pub fn amend(facts: &RepoFacts, message: &str) -> Result<Offer, FormError> {
    form_open(Form::Amend, facts)?;
    let message = message.trim();
    if message.is_empty() {
        return Err(FormError::Empty("commit message"));
    }
    Ok(Offer::Amend {
        message: format!("{message}\n"),
    })
}

/// Put every change aside as a stash, untracked files too if `untracked`.
pub fn stash_changes(
    facts: &RepoFacts,
    message: &str,
    untracked: bool,
) -> Result<Offer, FormError> {
    form_open(Form::StashChanges, facts)?;
    let all = changes(&facts.status);
    // Only untracked files, and the switch says leave them: nothing to stash.
    let tracked = !all.staged.is_empty() || !all.unstaged.is_empty();
    if !tracked && !(untracked && !all.untracked.is_empty()) {
        return Err(FormError::NotNow("There are no changes to stash."));
    }
    let message = message.trim();
    Ok(Offer::StashChanges {
        message: (!message.is_empty()).then(|| message.to_owned()),
        untracked,
    })
}

/// A folder under the root, given as a relative path that stays inside it.
fn new_folder(text: &str, exists: impl Fn(&Path) -> bool) -> Result<PathBuf, FormError> {
    let text = text.trim().trim_end_matches('/');
    if text.is_empty() {
        return Err(FormError::Empty("folder name"));
    }
    let path = PathBuf::from(text);
    let inside = path.components().all(|c| matches!(c, Component::Normal(_)));
    if !inside || text.starts_with('-') {
        return Err(FormError::Invalid {
            what: "folder inside the root",
            text: text.to_owned(),
        });
    }
    if exists(&path) {
        return Err(FormError::Taken {
            what: "folder",
            name: text.to_owned(),
        });
    }
    Ok(path)
}

/// The folder a clone goes in by default: the repository's name, from its URL or folder.
pub fn clone_folder_for(from: &str) -> String {
    let last = from
        .trim()
        .trim_end_matches('/')
        .rsplit(['/', ':', '\\'])
        .next()
        .unwrap_or("");
    last.strip_suffix(".git").unwrap_or(last).to_owned()
}

/// Copy a repository (from a URL, or a folder on disk) into a new folder under the root. `exists`
/// says whether a path (relative to the root) is already there.
pub fn clone_repo(
    from: &str,
    folder: &str,
    exists: impl Fn(&Path) -> bool,
) -> Result<Offer, FormError> {
    Ok(Offer::CloneRepo {
        from: location(from)?,
        folder: new_folder(folder, exists)?,
    })
}

/// A new, empty repository in a new folder under the root.
pub fn init_repo(folder: &str, exists: impl Fn(&Path) -> bool) -> Result<Offer, FormError> {
    Ok(Offer::InitRepo {
        folder: new_folder(folder, exists)?,
    })
}

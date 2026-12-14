//! Words for what the model works out (RULES.md REPO-4): badges for rows, sentences for the
//! detail panel, ages. Presentation only; every fact comes from `canopy_core`.

use canopy_core::prelude::*;
use git_cli::prelude::Timestamp;

use crate::icons::Icon;
use crate::ui::Tone;

/// The tone for an attention level; no attention at all is `Ok`.
pub fn tone(level: Option<Level>) -> Tone {
    match level {
        Some(Level::Urgent) => Tone::Fail,
        Some(Level::Work) => Tone::Warn,
        Some(Level::Info) => Tone::Idle,
        None => Tone::Ok,
    }
}

fn plural(n: u32, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn operation(op: Operation) -> String {
    match op {
        Operation::Merging => "merging".into(),
        Operation::Rebasing { step, total } if total > 0 => format!("rebasing {step}/{total}"),
        Operation::Rebasing { .. } => "rebasing".into(),
        Operation::CherryPicking => "cherry-picking".into(),
        Operation::Reverting => "reverting".into(),
        Operation::Bisecting => "bisecting".into(),
    }
}

/// The icon for a repository's most important attention (or `Clean`).
pub fn level_icon(level: Option<Level>) -> Icon {
    match level {
        Some(Level::Urgent) => Icon::HalfDone,
        Some(Level::Work) => Icon::Local,
        Some(Level::Info) => Icon::Warning,
        None => Icon::Clean,
    }
}

/// The icon for one attention item.
pub fn attention_icon(a: &Attention) -> Icon {
    match a {
        Attention::Operation(Operation::Merging) => Icon::Merge,
        Attention::Operation(_) | Attention::Conflicts(_) => Icon::HalfDone,
        Attention::Uncommitted(_) => Icon::FileModified,
        Attention::Unpushed { .. } | Attention::NeverPushed { .. } => Icon::Unpushed,
        Attention::Diverged { .. } => Icon::Diverged,
        Attention::Behind { .. } => Icon::Behind,
        Attention::UpstreamGone { .. } => Icon::UpstreamGone,
        Attention::NoRemote => Icon::NoRemote,
        Attention::Stashes(_) => Icon::Stash,
        Attention::Detached => Icon::Commit,
        Attention::PrunableWorktrees(_) => Icon::Worktrees,
    }
}

/// A dashboard tile's label, icon and tone.
pub fn concern(c: Concern) -> (&'static str, Icon, Tone) {
    match c {
        Concern::HalfDone => ("Half-done", Icon::HalfDone, Tone::Fail),
        Concern::OnlyHere => ("Only on this machine", Icon::Local, Tone::Warn),
        Concern::Behind => ("Behind", Icon::Behind, Tone::Idle),
        Concern::Stashed => ("Stashed", Icon::Stash, Tone::Idle),
    }
}

/// A short badge for a fleet row.
pub fn badge(a: &Attention) -> String {
    match a {
        Attention::Operation(op) => operation(*op),
        Attention::Conflicts(n) => plural(*n, "conflict", "conflicts"),
        Attention::Uncommitted(n) => format!("{n} changed"),
        Attention::Unpushed { branch, commits } => format!("{branch} ↑{commits}"),
        Attention::Diverged {
            branch,
            ahead,
            behind,
        } => format!("{branch} ↑{ahead} ↓{behind}"),
        Attention::Behind { branch, commits } => format!("{branch} ↓{commits}"),
        Attention::NeverPushed { branch } => format!("{branch} not pushed"),
        Attention::UpstreamGone { branch } => format!("{branch} upstream gone"),
        Attention::NoRemote => "no remote".into(),
        Attention::Stashes(n) => plural(*n, "stash", "stashes"),
        Attention::Detached => "detached".into(),
        Attention::PrunableWorktrees(n) => plural(*n, "lost worktree", "lost worktrees"),
    }
}

/// A sentence for the detail panel.
pub fn sentence(a: &Attention) -> String {
    match a {
        Attention::Operation(Operation::Rebasing { step, total }) if *total > 0 => {
            format!("A rebase is stopped at step {step} of {total}.")
        }
        Attention::Operation(Operation::Rebasing { .. }) => "A rebase is under way.".into(),
        Attention::Operation(Operation::Merging) => "A merge is waiting to be finished.".into(),
        Attention::Operation(Operation::CherryPicking) => {
            "A cherry-pick is waiting to be finished.".into()
        }
        Attention::Operation(Operation::Reverting) => "A revert is waiting to be finished.".into(),
        Attention::Operation(Operation::Bisecting) => "A bisect is under way.".into(),
        Attention::Conflicts(n) => format!("{} with conflicts.", plural(*n, "file", "files")),
        Attention::Uncommitted(n) => {
            format!("{} with uncommitted changes.", plural(*n, "file", "files"))
        }
        Attention::Unpushed { branch, commits } => format!(
            "{branch} has {} to push.",
            plural(*commits, "commit", "commits")
        ),
        Attention::Diverged {
            branch,
            ahead,
            behind,
        } => format!("{branch} and its upstream have diverged: {ahead} to push, {behind} to pull."),
        Attention::Behind { branch, commits } => format!(
            "{branch} has {} to pull.",
            plural(*commits, "commit", "commits")
        ),
        Attention::NeverPushed { branch } => format!("{branch} has never been pushed."),
        Attention::UpstreamGone { branch } => format!("{branch}'s upstream was deleted."),
        Attention::NoRemote => "No remote: everything here exists only on this machine.".into(),
        Attention::Stashes(n) => format!("{} saved.", plural(*n, "stash", "stashes")),
        Attention::Detached => "HEAD isn't on a branch.".into(),
        Attention::PrunableWorktrees(n) => format!(
            "{} whose folders are gone.",
            plural(*n, "worktree", "worktrees")
        ),
    }
}

/// A branch's sync, for its row in the detail panel.
pub fn sync(sync: BranchSync) -> (String, Tone) {
    match sync {
        BranchSync::UpToDate => ("up to date".into(), Tone::Ok),
        BranchSync::Ahead(n) => (format!("↑{n}"), Tone::Warn),
        BranchSync::Behind(n) => (format!("↓{n}"), Tone::Idle),
        BranchSync::Diverged { ahead, behind } => (format!("↑{ahead} ↓{behind}"), Tone::Warn),
        BranchSync::NoUpstream => ("not pushed".into(), Tone::Idle),
        BranchSync::UpstreamGone => ("upstream gone".into(), Tone::Idle),
    }
}

/// The colour for a repository's working-tree state (its attention has its own: `tone`).
pub fn state_tone(state: RepoState) -> Tone {
    match state {
        RepoState::Clean => Tone::Ok,
        RepoState::Changed(_) => Tone::Warn,
        RepoState::Conflicted(_) | RepoState::InOperation { .. } => Tone::Fail,
    }
}

/// A repository's state, in a few words.
pub fn state(state: RepoState) -> String {
    let changes = |c: Counts| {
        let mut parts = Vec::new();
        if c.staged > 0 {
            parts.push(format!("{} staged", c.staged));
        }
        if c.unstaged > 0 {
            parts.push(format!("{} unstaged", c.unstaged));
        }
        if c.untracked > 0 {
            parts.push(format!("{} untracked", c.untracked));
        }
        if c.conflicted > 0 {
            parts.push(plural(c.conflicted, "conflict", "conflicts"));
        }
        parts.join(", ")
    };
    match state {
        RepoState::Clean => "Clean".into(),
        RepoState::Changed(c) | RepoState::Conflicted(c) => changes(c),
        RepoState::InOperation {
            operation: op,
            counts,
        } if counts.is_empty() => capitalized(&operation(op)),
        RepoState::InOperation {
            operation: op,
            counts,
        } => format!("{}, {}", capitalized(&operation(op)), changes(counts)),
    }
}

fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// How long ago, briefly: `now`, `5m`, `3h`, `2d`, `6w`, `8mo`, `2y`.
pub fn age(then: Timestamp, now: Timestamp) -> String {
    let s = then.seconds_until(now).max(0);
    match s {
        0..60 => "now".into(),
        60..3_600 => format!("{}m", s / 60),
        3_600..86_400 => format!("{}h", s / 3_600),
        86_400..1_209_600 => format!("{}d", s / 86_400),
        1_209_600..5_184_000 => format!("{}w", s / 604_800),
        5_184_000..31_536_000 => format!("{}mo", s / 2_592_000),
        _ => format!("{}y", s / 31_536_000),
    }
}

/// How long ago, as a phrase: `just now`, `5m ago`.
pub fn ago(then: Timestamp, now: Timestamp) -> String {
    match age(then, now).as_str() {
        "now" => "just now".into(),
        short => format!("{short} ago"),
    }
}

/// What an offer says when it's done.
pub fn offer_done(offer: &Offer) -> String {
    let op_name = |op: Operation| op.word();
    match offer {
        Offer::Continue(op) => format!("Finished the {}", op_name(*op)),
        Offer::Abort(op) => format!("Stopped the {}", op_name(*op)),
        Offer::Discard { paths, .. } if paths.len() == 1 => {
            format!("Discarded changes to {}", paths[0])
        }
        Offer::Discard { paths, .. } if paths.is_empty() => "Discarded every change".into(),
        Offer::Discard { paths, .. } => format!("Discarded changes to {} files", paths.len()),
        Offer::DiscardHunk { path, .. } => format!("Discarded a hunk of {path}"),
        Offer::StashChanges { .. } => "Stashed the changes".into(),
        Offer::Amend { .. } => "Amended the last commit".into(),
        Offer::TakeSide { path, ours: true } => format!("Took our {path}"),
        Offer::TakeSide { path, ours: false } => format!("Took their {path}"),
        Offer::ApplyStash { index } => format!("Applied stash@{{{index}}}"),
        Offer::PopStash { index } => format!("Applied and removed stash@{{{index}}}"),
        Offer::DropStash { message, .. } => format!("Dropped \"{message}\""),
        Offer::Switch { branch } => format!("On {branch}"),
        Offer::Merge { branch } => format!("Merged {branch}"),
        Offer::RebaseOnto { branch } => format!("Rebased onto {branch}"),
        Offer::RenameBranch { from, to } => format!("Renamed {from} to {to}"),
        Offer::DeleteBranch { branch, .. } => format!("Deleted {branch}"),
        Offer::BranchFrom { name, .. } => format!("On the new branch {name}"),
        Offer::TrackRemote { branch, .. } => format!("On {branch}, tracking the remote"),
        Offer::AddWorktree { branch, .. } => format!("Opened {branch} as a worktree"),
        Offer::Push { branch, remote, .. } => format!("Pushed {branch} to {remote}"),
        Offer::ForcePush { branch, remote, .. } => format!("Force-pushed {branch} to {remote}"),
        Offer::Fetch => "Fetched".into(),
        Offer::Pull => "Pulled".into(),
        Offer::PullRebase => "Pulled and rebased".into(),
        Offer::DeleteRemoteBranch { remote, branch, .. } => format!("Deleted {branch} on {remote}"),
        Offer::Revert { commit } => format!("Reverted {}", commit.short()),
        Offer::CherryPick { commit } => format!("Cherry-picked {}", commit.short()),
        Offer::CheckOut { commit } => format!("Checked out {}", commit.short()),
        Offer::Reset { commit, .. } => format!("Reset to {}", commit.short()),
        Offer::CreateTag { name, .. } => format!("Tagged {name}"),
        Offer::DeleteTag { name, .. } => format!("Deleted the tag {name}"),
        Offer::PushTag { name, remote } => format!("Pushed {name} to {remote}"),
        Offer::AddRemote { name, .. } => format!("Added the remote {name}"),
        Offer::SetRemoteUrl { name, .. } => format!("Changed {name}'s URL"),
        Offer::RenameRemote { from, to } => format!("Renamed {from} to {to}"),
        Offer::RemoveRemote { name, .. } => format!("Removed the remote {name}"),
        Offer::RemoveWorktree { path, .. } => format!("Removed {}", path.display()),
        Offer::PruneWorktrees => "Forgot lost worktrees".into(),
        Offer::CloneRepo { folder, .. } => format!("Cloned into {}", folder.display()),
        Offer::InitRepo { folder } => format!("Created {}", folder.display()),
        Offer::Undo(_) => "Undone".into(),
    }
}

/// The question a destructive offer asks before it runs: a title and an explanation. The second
/// time, for a protected branch, it says why it's asking again.
pub fn offer_confirmation(offer: &Offer, confirmed_once: bool) -> (String, String) {
    const UNDO: &str =
        "Undo brings it back, from the activity log, for as long as Settings keeps it.";
    match offer {
        Offer::DeleteBranch {
            branch,
            protected: true,
            ..
        }
        | Offer::DeleteRemoteBranch {
            branch,
            protected: true,
            ..
        } if !confirmed_once => (
            format!("{branch} is protected"),
            "It's on the protected branches list in Settings. Delete it anyway?".into(),
        ),
        Offer::DeleteBranch { branch, .. } => (
            format!("Delete {branch}?"),
            format!("Git refuses if it has commits no other branch has. {UNDO}"),
        ),
        Offer::DeleteRemoteBranch { remote, branch, .. } => (
            format!("Delete {branch} on {remote}?"),
            format!("Everyone who uses {remote} loses the branch. {UNDO}"),
        ),
        Offer::DropStash { message, .. } => (
            "Drop this stash?".into(),
            format!("\"{message}\" leaves the list. {UNDO}"),
        ),
        Offer::Discard { paths, .. } if paths.len() == 1 => (
            format!("Discard the changes to {}?", paths[0]),
            format!("Staged and unstaged changes go, and the file too if it's new. {UNDO}"),
        ),
        Offer::Discard { .. } => (
            "Discard every change?".to_owned(),
            format!("Staged, unstaged and untracked changes all go. {UNDO}"),
        ),
        Offer::DiscardHunk { path, .. } => (
            format!("Discard this hunk of {path}?"),
            format!("Only these lines go back to how they were. {UNDO}"),
        ),
        Offer::ForcePush { branch, remote, .. } => (
            format!("Force push {branch} to {remote}?"),
            format!(
                "The commits only {remote} has are replaced by yours. Git refuses if {remote} has \
                 moved since the last fetch. {UNDO}"
            ),
        ),
        Offer::Reset { commit, .. } => (
            format!("Reset to {} and discard?", commit.short()),
            format!(
                "The commits after it leave this branch, and every uncommitted change goes. {UNDO}"
            ),
        ),
        Offer::DeleteTag { name, .. } => (format!("Delete the tag {name}?"), UNDO.into()),
        Offer::RemoveRemote { name, url } => (
            format!("Remove the remote {name}?"),
            format!(
                "Canopy forgets {url} and its branches there (a fetch brings them back after undo). {UNDO}"
            ),
        ),
        Offer::RemoveWorktree { path, branch } => (
            "Remove this worktree?".into(),
            format!(
                "Its folder, {}, is deleted. Git refuses if it has changes.{}",
                path.display(),
                if branch.is_some() {
                    format!(" {UNDO}")
                } else {
                    String::new()
                }
            ),
        ),
        other => (format!("{}?", other.label()), String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages() {
        let t = |s| age(Timestamp(0), Timestamp(s));
        assert_eq!(t(5), "now");
        assert_eq!(t(300), "5m");
        assert_eq!(t(3 * 3_600), "3h");
        assert_eq!(t(2 * 86_400), "2d");
        assert_eq!(t(21 * 86_400), "3w");
        assert_eq!(t(240 * 86_400), "8mo");
        assert_eq!(t(800 * 86_400), "2y");
        assert_eq!(ago(Timestamp(0), Timestamp(5)), "just now");
        assert_eq!(ago(Timestamp(0), Timestamp(300)), "5m ago");
    }

    #[test]
    fn every_attention_has_words() {
        for a in [
            Attention::NoRemote,
            Attention::Detached,
            Attention::Stashes(2),
            Attention::Operation(Operation::Rebasing { step: 2, total: 5 }),
        ] {
            assert!(!badge(&a).is_empty());
            assert!(sentence(&a).ends_with('.'));
        }
        assert_eq!(state(RepoState::Clean), "Clean");
        assert_eq!(
            badge(&Attention::Operation(Operation::Rebasing {
                step: 2,
                total: 5
            })),
            "rebasing 2/5"
        );
    }
}

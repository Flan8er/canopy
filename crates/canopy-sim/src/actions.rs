//! What happens in the world: a kind of action, and numbers that pick what it acts on (RULES.md
//! SIM-2). An action is resolved against the world as it is when it runs, so any subset of a run
//! still makes sense, and shrinking can delete freely.
//!
//! New kinds of data come with new kinds of action, appended to [`ActionKind`], never as new
//! choices inside an old one, so saved runs replay as they were saved (SIM-7).

use std::path::{Path, PathBuf};

use git_cli::prelude::*;
use serde::{Deserialize, Serialize};

use crate::rng::{Rng, pick};
use crate::world::{FILES, World};

/// One step of a run: a kind, and numbers in `0..1` that pick what it acts on.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Action {
    pub kind: ActionKind,
    pub u: [f64; 6],
}

impl Action {
    pub fn random(rng: &mut Rng) -> Action {
        let weights: Vec<u32> = ActionKind::ALL.iter().map(|k| k.weight()).collect();
        let kind = ActionKind::ALL[rng.weighted(&weights)];
        Action {
            kind,
            u: std::array::from_fn(|_| rng.unit()),
        }
    }
}

/// Every kind of action. Saved by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionKind {
    Edit,
    AddFile,
    DeleteFile,
    Stage,
    Commit,
    Discard,
    NewBranch,
    Switch,
    Push,
    PushElsewhere,
    Fetch,
    DeleteRemoteBranch,
    Stash,
    StashPop,
    StashDrop,
    Merge,
    Rebase,
    CherryPick,
    Revert,
    Bisect,
    Finish,
    Detach,
    AddWorktree,
    LoseWorktree,
    TimePasses,
    RemoveRemote,
    /// Two branches change the same file, then one is merged, rebased, cherry-picked or reverted
    /// across them: reaches every operation stopped on a conflict, which random edits rarely do.
    Collide,
    /// A branch pushed, deleted on the remote by someone else, then a pruning fetch: its
    /// upstream is gone, which random actions rarely line up.
    FinishedFeature,
    /// Canopy stages one file, as its Stage button does.
    CanopyStageFile,
    /// Canopy stages one hunk of a file, as its Stage hunk button does (by applying just that hunk).
    CanopyStageHunk,
    /// Canopy unstages one file.
    CanopyUnstage,
    /// Canopy commits what's staged, with a message on stdin.
    CanopyCommit,
    /// One of the things Canopy offers right now (on stashes, branches, commits, worktrees or the
    /// operation under way), run as the app runs it, and sometimes undone.
    CanopyOffer,
}

impl ActionKind {
    pub const ALL: [ActionKind; 33] = [
        ActionKind::Edit,
        ActionKind::AddFile,
        ActionKind::DeleteFile,
        ActionKind::Stage,
        ActionKind::Commit,
        ActionKind::Discard,
        ActionKind::NewBranch,
        ActionKind::Switch,
        ActionKind::Push,
        ActionKind::PushElsewhere,
        ActionKind::Fetch,
        ActionKind::DeleteRemoteBranch,
        ActionKind::Stash,
        ActionKind::StashPop,
        ActionKind::StashDrop,
        ActionKind::Merge,
        ActionKind::Rebase,
        ActionKind::CherryPick,
        ActionKind::Revert,
        ActionKind::Bisect,
        ActionKind::Finish,
        ActionKind::Detach,
        ActionKind::AddWorktree,
        ActionKind::LoseWorktree,
        ActionKind::TimePasses,
        ActionKind::RemoveRemote,
        ActionKind::Collide,
        ActionKind::FinishedFeature,
        ActionKind::CanopyStageFile,
        ActionKind::CanopyStageHunk,
        ActionKind::CanopyUnstage,
        ActionKind::CanopyCommit,
        ActionKind::CanopyOffer,
    ];

    /// How often it's picked, relative to the others.
    pub fn weight(self) -> u32 {
        match self {
            ActionKind::Edit | ActionKind::Commit => 10,
            ActionKind::AddFile
            | ActionKind::Stage
            | ActionKind::Fetch
            | ActionKind::Push
            | ActionKind::PushElsewhere
            | ActionKind::Finish => 6,
            ActionKind::NewBranch
            | ActionKind::Switch
            | ActionKind::Stash
            | ActionKind::StashPop
            | ActionKind::Merge
            | ActionKind::Rebase => 4,
            ActionKind::DeleteFile
            | ActionKind::Discard
            | ActionKind::CherryPick
            | ActionKind::Revert
            | ActionKind::Detach
            | ActionKind::TimePasses => 3,
            ActionKind::StashDrop
            | ActionKind::DeleteRemoteBranch
            | ActionKind::Bisect
            | ActionKind::AddWorktree
            | ActionKind::LoseWorktree
            | ActionKind::FinishedFeature => 2,
            // The scenario action that reaches every operation part way: often enough to matter.
            ActionKind::Collide => 6,
            ActionKind::RemoveRemote => 1,
            ActionKind::CanopyStageFile
            | ActionKind::CanopyStageHunk
            | ActionKind::CanopyUnstage
            | ActionKind::CanopyCommit => 4,
            ActionKind::CanopyOffer => 8,
        }
    }
}

/// What an action did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It changed the repository at this index.
    Done(usize),
    /// Git refused or stopped part way, as it does (a conflict, a rejected push): still a change.
    Refused(usize),
    /// Nothing to act on (no stash to pop, no other branch to merge).
    Skipped,
    /// One of Canopy's own commands failed on a repository where it should work: a bug.
    Failed(usize, String),
}

/// The repository's situation, read plainly with git, to resolve an action against.
struct Here {
    path: PathBuf,
    branch: Option<String>,
    branches: Vec<String>,
    dirty: bool,
    busy: bool,
}

fn here(world: &World, path: &Path) -> Here {
    let branch = world
        .sh(path, &["symbolic-ref", "--quiet", "--short", "HEAD"])
        .ok()
        .map(|s| s.trim().to_owned());
    let branches = world
        .ok(path, &["branch", "--format=%(refname:short)"])
        .lines()
        .map(str::to_owned)
        .collect();
    let dirty = !world.ok(path, &["status", "--porcelain"]).is_empty();
    let git_dir = PathBuf::from(world.ok(path, &["rev-parse", "--absolute-git-dir"]).trim());
    let busy = [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "BISECT_LOG",
        "rebase-merge",
        "rebase-apply",
    ]
    .iter()
    .any(|m| git_dir.join(m).exists());
    Here {
        path: path.to_path_buf(),
        branch,
        branches,
        dirty,
        busy,
    }
}

/// Runs one action. Returns which repository it touched.
pub fn apply(world: &mut World, action: &Action) -> Outcome {
    let [u0, u1, u2, u3, _, _] = action.u;
    let index = ((u0 * world.repos.len() as f64) as usize).min(world.repos.len() - 1);
    let h = here(world, &world.repos[index].path.clone());
    let done = |result: Result<String, String>| match result {
        Ok(_) => Outcome::Done(index),
        Err(_) => Outcome::Refused(index),
    };
    let other_branch = || {
        pick(
            &h.branches
                .iter()
                .filter(|b| Some(*b) != h.branch.as_ref())
                .cloned()
                .collect::<Vec<_>>(),
            u2,
        )
        .cloned()
    };

    match action.kind {
        ActionKind::Edit => {
            let file = pick(FILES, u1).unwrap();
            let line = format!("edit {}\n", (u2 * 1000.0) as u32);
            let path = h.path.join(file);
            let mut text = std::fs::read_to_string(&path).unwrap_or_default();
            text.push_str(&line);
            world.write(&h.path, file, &text);
            Outcome::Done(index)
        }
        ActionKind::AddFile => {
            let name = world.name("new");
            world.write(&h.path, &format!("{name}.txt"), "new\n");
            Outcome::Done(index)
        }
        ActionKind::DeleteFile => {
            let file = pick(FILES, u1).unwrap();
            let _ = std::fs::remove_file(h.path.join(file));
            Outcome::Done(index)
        }
        ActionKind::Stage => done(world.sh(
            &h.path,
            &if u1 < 0.5 {
                vec!["add", "-A"]
            } else {
                vec!["add", "-u"]
            },
        )),
        ActionKind::Commit => {
            if h.busy || !h.dirty {
                return Outcome::Skipped;
            }
            world.clock += 60;
            let _ = world.sh(&h.path, &["add", "-A"]);
            done(world.sh(
                &h.path,
                &["commit", "-q", "-m", &format!("Change at {}", world.clock)],
            ))
        }
        ActionKind::Discard => {
            let _ = world.sh(&h.path, &["reset", "-q", "--hard"]);
            done(world.sh(&h.path, &["clean", "-q", "-fd"]))
        }
        ActionKind::NewBranch => {
            if h.busy {
                return Outcome::Skipped;
            }
            let name = world.name("topic");
            done(world.sh(&h.path, &["switch", "-q", "-c", &name]))
        }
        ActionKind::Switch => match other_branch() {
            Some(target) if !h.busy && !h.dirty => {
                done(world.sh(&h.path, &["switch", "-q", &target]))
            }
            _ => Outcome::Skipped,
        },
        ActionKind::Push => match (&world.repos[index].origin, &h.branch) {
            (Some(_), Some(branch)) if !h.busy => {
                done(world.sh(&h.path, &["push", "-q", "-u", "origin", branch]))
            }
            _ => Outcome::Skipped,
        },
        ActionKind::PushElsewhere => {
            let Some(elsewhere) = world.repos[index].elsewhere.clone() else {
                return Outcome::Skipped;
            };
            let _ = world.sh(&elsewhere, &["fetch", "-q", "--prune", "origin"]);
            let remote: Vec<String> = world
                .ok(&elsewhere, &["branch", "-r", "--format=%(refname:short)"])
                .lines()
                .filter(|b| *b != "origin/HEAD" && *b != "origin")
                .map(str::to_owned)
                .collect();
            let Some(target) = pick(&remote, u1).cloned() else {
                return Outcome::Skipped;
            };
            let branch = target.trim_start_matches("origin/").to_owned();
            world.ok(&elsewhere, &["checkout", "-q", "-B", "work", &target]);
            world.clock += 60;
            let file = pick(FILES, u2).unwrap();
            let text = std::fs::read_to_string(elsewhere.join(file)).unwrap_or_default()
                + "from elsewhere\n";
            world.write(&elsewhere, file, &text);
            world.ok(&elsewhere, &["add", "-A"]); // the file may be new on this branch
            world.ok(&elsewhere, &["commit", "-q", "-m", "Elsewhere"]);
            done(world.sh(
                &elsewhere,
                &["push", "-q", "origin", &format!("work:{branch}")],
            ))
        }
        ActionKind::Fetch => {
            if world.repos[index].origin.is_none() {
                return Outcome::Skipped;
            }
            // Through Canopy's own command, as the app runs it.
            let fetch = Fetch {
                prune: u1 < 0.7,
                all: u1 >= 0.7,
                remote: (u1 < 0.7).then(|| RemoteName::new("origin")),
            };
            match world.git().run(&h.path, &fetch.into()) {
                Ok(_) => Outcome::Done(index),
                Err(_) => Outcome::Refused(index),
            }
        }
        ActionKind::DeleteRemoteBranch => {
            let Some(elsewhere) = world.repos[index].elsewhere.clone() else {
                return Outcome::Skipped;
            };
            let _ = world.sh(&elsewhere, &["fetch", "-q", "--prune", "origin"]);
            let remote: Vec<String> = world
                .ok(&elsewhere, &["branch", "-r", "--format=%(refname:short)"])
                .lines()
                .filter(|b| b.starts_with("origin/") && *b != "origin/HEAD")
                .map(str::to_owned)
                .collect();
            let Some(target) = pick(&remote, u1) else {
                return Outcome::Skipped;
            };
            done(world.sh(
                &elsewhere,
                &[
                    "push",
                    "-q",
                    "origin",
                    "--delete",
                    target.trim_start_matches("origin/"),
                ],
            ))
        }
        ActionKind::Stash => {
            if !h.dirty || h.busy {
                return Outcome::Skipped;
            }
            done(world.sh(
                &h.path,
                &[
                    "stash",
                    "push",
                    "-q",
                    "-u",
                    "-m",
                    &format!("stash at {}", world.clock),
                ],
            ))
        }
        ActionKind::StashPop => {
            if h.busy {
                return Outcome::Skipped;
            }
            // With no stash to pop, it makes one from the changes there are.
            let no_stash = world
                .sh(&h.path, &["rev-parse", "--verify", "--quiet", "refs/stash"])
                .is_err();
            if no_stash && (!h.dirty || world.sh(&h.path, &["stash", "push", "-q", "-u"]).is_err())
            {
                return Outcome::Skipped;
            }
            done(world.sh(&h.path, &["stash", "pop", "-q"]))
        }
        ActionKind::StashDrop => {
            if world
                .sh(&h.path, &["rev-parse", "--verify", "--quiet", "refs/stash"])
                .is_err()
            {
                return Outcome::Skipped;
            }
            done(world.sh(&h.path, &["stash", "drop", "-q"]))
        }
        ActionKind::Merge => match other_branch() {
            Some(other) if !h.busy && !h.dirty => {
                done(world.sh(&h.path, &["merge", "-q", "--no-edit", &other]))
            }
            _ => Outcome::Skipped,
        },
        ActionKind::Rebase => match other_branch() {
            Some(other) if !h.busy && !h.dirty && h.branch.is_some() => {
                done(world.sh(&h.path, &["rebase", "-q", &other]))
            }
            _ => Outcome::Skipped,
        },
        ActionKind::CherryPick => match other_branch() {
            Some(other) if !h.busy && !h.dirty => done(world.sh(&h.path, &["cherry-pick", &other])),
            _ => Outcome::Skipped,
        },
        ActionKind::Revert => {
            if h.busy || h.dirty {
                return Outcome::Skipped;
            }
            let back = 1 + (u1 * 3.0) as u32;
            done(world.sh(&h.path, &["revert", "--no-edit", &format!("HEAD~{back}")]))
        }
        ActionKind::Bisect => {
            if h.busy {
                return Outcome::Skipped;
            }
            done(world.sh(&h.path, &["bisect", "start", "HEAD", "HEAD~1"]))
        }
        ActionKind::Finish => {
            if !h.busy {
                return Outcome::Skipped;
            }
            finish(world, &h.path, u1);
            Outcome::Done(index)
        }
        ActionKind::Detach => {
            if h.busy || h.dirty {
                return Outcome::Skipped;
            }
            done(world.sh(
                &h.path,
                &[
                    "switch",
                    "-q",
                    "--detach",
                    if u1 < 0.5 { "HEAD" } else { "HEAD~1" },
                ],
            ))
        }
        ActionKind::AddWorktree => {
            let name = world.name("wt");
            let folder = world.base.join("worktrees").join(&name);
            let result = world.sh(
                &h.path,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    &name,
                    folder.to_str().unwrap(),
                ],
            );
            if result.is_ok() {
                world.repos[index].worktrees.push(folder);
            }
            done(result)
        }
        ActionKind::LoseWorktree => {
            let Some(folder) = pick(&world.repos[index].worktrees, u1).cloned() else {
                return Outcome::Skipped;
            };
            let _ = std::fs::remove_dir_all(&folder);
            Outcome::Done(index)
        }
        ActionKind::TimePasses => {
            world.clock += (u1 * 86_400.0 * 3.0) as i64;
            Outcome::Skipped
        }
        ActionKind::Collide => {
            let (Some(base), false, false) = (h.branch.clone(), h.busy, h.dirty) else {
                return Outcome::Skipped;
            };
            let side = world.name("side");
            let file = pick(FILES, u1).unwrap();
            world.ok(&h.path, &["switch", "-q", "-c", &side]);
            commit_line(world, &h.path, file, "side");
            world.ok(&h.path, &["switch", "-q", &base]);
            commit_line(world, &h.path, file, "base");
            match (u2 * 4.0) as u32 {
                0 => done(world.sh(&h.path, &["merge", "-q", "--no-edit", &side])),
                1 => {
                    world.ok(&h.path, &["switch", "-q", &side]);
                    done(world.sh(&h.path, &["rebase", "-q", &base]))
                }
                2 => done(world.sh(&h.path, &["cherry-pick", &side])),
                _ => {
                    // Reverting the commit before the last one, whose line the last one changed.
                    commit_line(world, &h.path, file, "after");
                    done(world.sh(&h.path, &["revert", "--no-edit", "HEAD~1"]))
                }
            }
        }
        ActionKind::FinishedFeature => {
            // A scenario action makes its own starting point: pending work is committed first.
            if h.dirty && !h.busy {
                world.clock += 60;
                let _ = world.sh(&h.path, &["add", "-A"]);
                let _ = world.sh(&h.path, &["commit", "-q", "-m", "Pending work"]);
            }
            let dirty = !world.ok(&h.path, &["status", "--porcelain"]).is_empty();
            let (Some(base), false, false, Some(elsewhere)) = (
                h.branch.clone(),
                h.busy,
                dirty,
                world.repos[index].elsewhere.clone(),
            ) else {
                return Outcome::Skipped;
            };
            let feature = world.name("feature");
            world.ok(&h.path, &["switch", "-q", "-c", &feature]);
            commit_line(world, &h.path, pick(FILES, u1).unwrap(), "feature");
            world.ok(&h.path, &["push", "-q", "-u", "origin", &feature]);
            world.ok(&elsewhere, &["push", "-q", "origin", "--delete", &feature]);
            world.ok(&h.path, &["switch", "-q", &base]);
            done(world.sh(&h.path, &["fetch", "-q", "--prune"]))
        }
        ActionKind::CanopyStageFile => {
            let files = canopy_files(world, &h.path, |e| {
                matches!(e, FileEntry::Untracked { .. })
                    || matches!(e, FileEntry::Changed { unstaged, .. } if *unstaged != Change::Unmodified)
            });
            let Some(path) = pick(&files, u1).cloned() else {
                return Outcome::Skipped;
            };
            canopy(
                world,
                index,
                &h.path,
                Stage {
                    paths: vec![path],
                    ..Default::default()
                }
                .into(),
                None,
            )
        }
        ActionKind::CanopyStageHunk => {
            let files = canopy_files(world, &h.path, |e| {
                matches!(
                    e,
                    FileEntry::Changed {
                        unstaged: Change::Modified,
                        ..
                    }
                )
            });
            let Some(path) = pick(&files, u1).cloned() else {
                return Outcome::Skipped;
            };
            let diff = match world.git().read(
                &h.path,
                Diff {
                    paths: vec![path],
                    ..Default::default()
                },
            ) {
                Ok(diff) => diff,
                Err(e) => return Outcome::Failed(index, format!("diff: {e}")),
            };
            let Some(file) = diff.first().filter(|f| !f.binary && !f.hunks.is_empty()) else {
                return Outcome::Skipped;
            };
            let hunk = ((u2 * file.hunks.len() as f64) as usize).min(file.hunks.len() - 1);
            let patch = file.patch_for(hunk).unwrap();
            canopy(
                world,
                index,
                &h.path,
                ApplyPatch {
                    cached: true,
                    reverse: false,
                }
                .into(),
                Some(&patch),
            )
        }
        ActionKind::CanopyUnstage => {
            let files = canopy_files(
                world,
                &h.path,
                |e| matches!(e, FileEntry::Changed { staged, .. } if *staged != Change::Unmodified),
            );
            let Some(path) = pick(&files, u1).cloned() else {
                return Outcome::Skipped;
            };
            canopy(
                world,
                index,
                &h.path,
                Unstage { paths: vec![path] }.into(),
                None,
            )
        }
        ActionKind::CanopyCommit => {
            if h.busy {
                return Outcome::Skipped;
            }
            let staged = canopy_files(
                world,
                &h.path,
                |e| matches!(e, FileEntry::Changed { staged, .. } if *staged != Change::Unmodified),
            );
            if staged.is_empty() {
                return Outcome::Skipped;
            }
            world.clock += 60;
            canopy(
                world,
                index,
                &h.path,
                Commit::default().into(),
                Some("Committed by Canopy\n\nIn the simulation.\n"),
            )
        }
        ActionKind::CanopyOffer => canopy_offer(world, index, &h.path, u1, u2),
        ActionKind::RemoveRemote => {
            if world.repos[index].origin.is_none() || u3 > 0.5 {
                return Outcome::Skipped;
            }
            world.repos[index].origin = None;
            world.repos[index].elsewhere = None;
            done(world.sh(&h.path, &["remote", "remove", "origin"]))
        }
    }
}

/// Ends whatever operation is under way: aborts it, or resolves everything and continues.
fn finish(world: &mut World, path: &Path, u: f64) {
    let abort = u < 0.5;
    for (marker, abort_args, continue_args) in [
        (
            "rebase-merge",
            &["rebase", "--abort"][..],
            &["rebase", "--continue"][..],
        ),
        (
            "rebase-apply",
            &["rebase", "--abort"][..],
            &["rebase", "--continue"][..],
        ),
        (
            "MERGE_HEAD",
            &["merge", "--abort"][..],
            &["commit", "-q", "--no-edit"][..],
        ),
        (
            "CHERRY_PICK_HEAD",
            &["cherry-pick", "--abort"][..],
            &["cherry-pick", "--continue"][..],
        ),
        (
            "REVERT_HEAD",
            &["revert", "--abort"][..],
            &["revert", "--continue"][..],
        ),
        (
            "BISECT_LOG",
            &["bisect", "reset"][..],
            &["bisect", "reset"][..],
        ),
    ] {
        let git_dir = PathBuf::from(world.ok(path, &["rev-parse", "--absolute-git-dir"]).trim());
        if !git_dir.join(marker).exists() {
            continue;
        }
        world.clock += 60;
        if abort
            || world.sh(path, &["add", "-A"]).is_err()
            || world.sh(path, continue_args).is_err()
        {
            let _ = world.sh(path, abort_args);
        }
    }
}

/// Adds a line to a file and commits everything, at the next minute.
fn commit_line(world: &mut World, repo: &Path, file: &str, text: &str) {
    world.clock += 60;
    let old = std::fs::read_to_string(repo.join(file)).unwrap_or_default();
    world.write(repo, file, &format!("{old}{text}\n"));
    world.ok(repo, &["add", "-A"]);
    world.ok(
        repo,
        &["commit", "-q", "-m", &format!("{text} at {}", world.clock)],
    );
}

/// The paths Canopy's status lists that match `want`.
fn canopy_files(world: &World, repo: &Path, want: impl Fn(&FileEntry) -> bool) -> Vec<FilePath> {
    world
        .git()
        .read(repo, Status::default())
        .map(|s| {
            s.entries
                .iter()
                .filter(|e| want(e))
                .map(|e| e.path().clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Runs one of Canopy's own commands, as the app does: failing is a bug, not git refusing.
fn canopy(
    world: &World,
    index: usize,
    repo: &Path,
    command: Command,
    input: Option<&str>,
) -> Outcome {
    match world.git().run_with_input(repo, &command, input) {
        Ok(_) => Outcome::Done(index),
        Err(e) => Outcome::Failed(index, format!("{command}: {}", e.reason())),
    }
}

/// Picks one of Canopy's offers and runs it as the app does. An offer git may not refuse must
/// work; aborting must end the operation; an undo must put back what was removed.
fn canopy_offer(
    world: &mut World,
    index: usize,
    repo: &Path,
    pick_offer: f64,
    undo: f64,
) -> Outcome {
    use canopy_core::prelude::*;
    let git = world.git();
    let facts = match read_repo(&git, repo) {
        Ok(facts) => facts,
        Err(e) => return Outcome::Failed(index, format!("reading: {e}")),
    };
    let (settings, key) = (Settings::default(), RepoKey::new("sim"));
    let log = git
        .read(
            repo,
            Log {
                max_count: Some(10),
                ..Default::default()
            },
        )
        .unwrap_or_default();
    let mut offers = operation_offers(&facts);
    for stash in &facts.stashes {
        offers.extend(stash_offers(&facts, stash));
    }
    for branch in &facts.branches {
        offers.extend(branch_offers(&settings, &key, &facts, branch));
    }
    for commit in &log {
        offers.extend(commit_offers(&facts, commit));
    }
    for worktree in &facts.worktrees {
        offers.extend(worktree_offers(&facts, worktree));
    }
    let Some(offer) = pick(&offers, pick_offer).cloned() else {
        return Outcome::Skipped;
    };

    world.clock += 60;
    for step in offer.steps() {
        if let Err(e) = world
            .git()
            .run_with_input(repo, &step.command, step.input.as_deref())
        {
            return if offer.may_refuse(&facts) {
                Outcome::Refused(index)
            } else {
                Outcome::Failed(
                    index,
                    format!(
                        "offered {offer:?}, git refused `{}`: {}",
                        step.command,
                        e.reason()
                    ),
                )
            };
        }
    }
    if let Offer::Abort(_) = offer {
        let after = read_repo(&git, repo).map(|f| operation(&f.markers));
        if !matches!(after, Ok(None)) {
            return Outcome::Failed(index, format!("{offer:?} left {after:?} under way"));
        }
    }
    if let (Some(steps), true) = (offer.undo(), undo < 0.5) {
        for step in steps {
            if let Err(e) = world
                .git()
                .run_with_input(repo, &step.command, step.input.as_deref())
            {
                return Outcome::Failed(index, format!("undoing {offer:?}: {}", e.reason()));
            }
        }
        let after = match read_repo(&git, repo) {
            Ok(facts) => facts,
            Err(e) => return Outcome::Failed(index, format!("reading after undo: {e}")),
        };
        let restored = match &offer {
            Offer::DropStash { commit, .. } => after.stashes.iter().any(|s| &s.commit == commit),
            Offer::DeleteBranch { branch, commit, .. } => after
                .branches
                .iter()
                .any(|b| &b.name == branch && &b.commit == commit),
            _ => true,
        };
        if !restored {
            return Outcome::Failed(index, format!("undoing {offer:?} didn't put it back"));
        }
    }
    Outcome::Done(index)
}

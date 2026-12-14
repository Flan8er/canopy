//! The simulation's actions that run Canopy's own offers (RULES.md SIM-5): picked from what the
//! model offers, run exactly as the app runs them, and held to what each offer claims. An offer
//! that doesn't say git may refuse it must work; Abort must end the operation; Discard must leave
//! nothing behind; and an undo must put back exactly what its offer changed, as git's own plumbing
//! reads it (`Print`, written without Canopy's parsers).

use std::path::{Path, PathBuf};

use canopy_core::prelude::*;
use git_cli::prelude::*;

use crate::actions::Outcome;
use crate::rng::pick;
use crate::world::World;

/// Offers the simulation had before phase 3. `CanopyOffer` keeps to these so its saved runs replay
/// as they were saved (RULES.md SIM-7); `CanopyOfferMore` runs the rest.
fn first_offers(offer: &Offer) -> bool {
    matches!(
        offer,
        Offer::Continue(_)
            | Offer::Abort(_)
            | Offer::ApplyStash { .. }
            | Offer::PopStash { .. }
            | Offer::DropStash { .. }
            | Offer::Switch { .. }
            | Offer::Merge { .. }
            | Offer::DeleteBranch { .. }
            | Offer::Push { .. }
            | Offer::Pull
            | Offer::Revert { .. }
            | Offer::CherryPick { .. }
            | Offer::CheckOut { .. }
            | Offer::RemoveWorktree { .. }
            | Offer::PruneWorktrees
    )
}

/// Every offer Canopy makes for a repository right now, from every list.
fn all_offers(world: &World, repo: &Path, facts: &RepoFacts) -> Vec<Offer> {
    let (settings, key) = (Settings::default(), RepoKey::new("sim"));
    let log = world
        .git()
        .read(
            repo,
            Log {
                max_count: Some(10),
                ..Default::default()
            },
        )
        .unwrap_or_default();
    let mut offers = operation_offers(facts);
    offers.extend(change_offers(facts));
    for file in changes(&facts.status).all() {
        offers.extend(file_offers(facts, file));
    }
    for stash in &facts.stashes {
        offers.extend(stash_offers(facts, stash));
    }
    for branch in &facts.branches {
        offers.extend(branch_offers(&settings, &key, facts, branch));
    }
    for remote_branch in &facts.remote_branches {
        offers.extend(remote_branch_offers(&settings, &key, facts, remote_branch));
    }
    for commit in &log {
        offers.extend(commit_offers(facts, commit));
    }
    for tag in &facts.tags {
        offers.extend(tag_offers(facts, tag));
    }
    for remote in &facts.remotes {
        offers.extend(remote_offers(remote));
    }
    for worktree in &facts.worktrees {
        offers.extend(worktree_offers(facts, worktree));
    }
    // A hunk of the first unstaged file.
    if let Some(file) = changes(&facts.status).unstaged.first()
        && let Ok(diffs) = world.git().read(
            repo,
            Diff {
                paths: vec![file.path.clone()],
                ..Default::default()
            },
        )
        && let Some(patch) = diffs.first().and_then(|d| d.patch_for(0))
    {
        offers.extend(hunk_offer(file, patch));
    }
    offers
}

/// An offer made from words, as a form makes it: one of the forms open right now (`form_open`,
/// the check that shows its button), with words the simulation makes up that are always good
/// (new names, its own remote's URL). `None` when no open form has what it needs (a branch, a
/// remote); `Some(Err)` when an open form refused good words, which is a bug.
fn form_offer(
    world: &mut World,
    repo_index: usize,
    facts: &RepoFacts,
    u: f64,
    v: f64,
) -> Option<Result<Offer, FormError>> {
    let open: Vec<Form> = Form::ALL
        .into_iter()
        .filter(|f| form_open(*f, facts).is_ok())
        .collect();
    let form = *pick(&open, u)?;
    let head = facts.status.head.commit.clone();
    let origin = world.repos[repo_index].origin.clone();
    let name = world.name("sim");
    Some(match form {
        Form::RenameBranch => {
            let branch = pick(&facts.branches, v)?;
            rename_branch(facts, &branch.name, &format!("renamed-{name}"))
        }
        Form::BranchFrom => branch_from(facts, &head?, &format!("from-{name}")),
        Form::CreateTag => {
            let message = if v < 0.5 { "" } else { "A release" };
            create_tag(facts, &head?, &format!("v-{name}"), message)
        }
        Form::AddRemote => add_remote(
            facts,
            &format!("mirror-{name}"),
            &origin?.display().to_string(),
        ),
        Form::SetRemoteUrl => {
            let remote = facts.remotes.first()?;
            let url = origin.map_or(remote.url.clone(), |o| o.display().to_string());
            set_remote_url(facts, remote, &url)
        }
        Form::RenameRemote => {
            let remote = facts.remotes.first()?;
            rename_remote(facts, &remote.name, &format!("remote-{name}"))
        }
        Form::StashChanges => {
            // Untracked files too when there's nothing else, as anyone would choose.
            let all = changes(&facts.status);
            let only_untracked = all.staged.is_empty() && all.unstaged.is_empty();
            stash_changes(
                facts,
                if v < 0.5 { "" } else { "parked" },
                only_untracked || v < 0.7,
            )
        }
        Form::Amend => amend(facts, &format!("Amended {name}")),
    })
}

/// Runs an offer's steps as the app does (pinning what its undo needs), and holds it to what it
/// claims. Returns what was true before it, for its undo.
fn run(
    world: &mut World,
    index: usize,
    repo: &Path,
    facts: &RepoFacts,
    offer: &Offer,
) -> Result<Before, Outcome> {
    let git = world.git();
    let pin = format!("{UNDO_REFS}sim-{}", world.name(""));
    let mut before = Before {
        head: facts.status.head.commit.clone(),
        saved: None,
        pin: pin.clone(),
    };
    world.clock += 60;
    let place = if offer.runs_in_root() {
        world.root.clone()
    } else {
        repo.to_path_buf()
    };
    if offer.saves_worktree()
        && let Ok(Some(id)) = git.read(&place, StashCreate::default())
    {
        let pinned = git.run(
            &place,
            &UpdateRef {
                name: Some(pin.clone()),
                value: Some(id.clone().into()),
            }
            .into(),
        );
        if let Err(e) = pinned {
            return Err(Outcome::Failed(
                index,
                format!("pinning for {offer:?}: {}", e.reason()),
            ));
        }
        before.saved = Some(id);
    }
    for step in offer.steps(&pin) {
        if let Err(e) = git.run_with_input(&place, &step.command, step.input.as_deref()) {
            return Err(if offer.may_refuse(facts) {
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
            });
        }
    }
    // The world's scenarios push to `origin`: once Canopy renames or removes it, the world knows
    // the repository has none (as its own RemoveRemote action does).
    if let Offer::RemoveRemote { name, .. } | Offer::RenameRemote { from: name, .. } = offer
        && name.as_str() == "origin"
        && let Some(sim_repo) = world.repos.get_mut(index)
    {
        sim_repo.origin = None;
        sim_repo.elsewhere = None;
    }
    let after = read_repo(&git, repo)
        .map_err(|e| Outcome::Failed(index, format!("reading after {offer:?}: {e}")))?;
    match offer {
        Offer::Abort(_) if operation(&after.markers).is_some() => {
            return Err(Outcome::Failed(
                index,
                format!("{offer:?} left an operation under way"),
            ));
        }
        Offer::Discard { paths, .. } => {
            let left: Vec<&FilePath> = after
                .status
                .entries
                .iter()
                .map(FileEntry::path)
                .filter(|p| paths.is_empty() || paths.contains(p))
                .collect();
            if !left.is_empty() {
                return Err(Outcome::Failed(
                    index,
                    format!("discarding left changes to {left:?}"),
                ));
            }
        }
        _ => {}
    }
    Ok(before)
}

/// `CanopyOffer`: one of the offers the simulation had before phase 3, sometimes undone.
pub fn canopy_offer(world: &mut World, index: usize, repo: &Path, u: f64, undo: f64) -> Outcome {
    pick_and_run(world, index, repo, u, undo < 0.5, first_offers)
}

/// `CanopyOfferMore`: one of the offers phase 3 added (discard, rebase, force push, reset, tags,
/// remotes, worktrees…).
pub fn canopy_offer_more(world: &mut World, index: usize, repo: &Path, u: f64) -> Outcome {
    pick_and_run(world, index, repo, u, false, |o| !first_offers(o))
}

fn pick_and_run(
    world: &mut World,
    index: usize,
    repo: &Path,
    u: f64,
    then_undo: bool,
    which: impl Fn(&Offer) -> bool,
) -> Outcome {
    let facts = match read_repo(&world.git(), repo) {
        Ok(facts) => facts,
        Err(e) => return Outcome::Failed(index, format!("reading: {e}")),
    };
    let offers: Vec<Offer> = all_offers(world, repo, &facts)
        .into_iter()
        .filter(which)
        .collect();
    let Some(offer) = pick(&offers, u).cloned() else {
        return Outcome::Skipped;
    };
    if then_undo {
        return run_and_undo(world, index, repo, &facts, &offer);
    }
    match run(world, index, repo, &facts, &offer) {
        Ok(_) => Outcome::Done(index),
        Err(outcome) => outcome,
    }
}

/// `CanopyForm`: an offer made from words, as a form makes it.
pub fn canopy_form(world: &mut World, index: usize, repo: &Path, u: f64, v: f64) -> Outcome {
    let facts = match read_repo(&world.git(), repo) {
        Ok(facts) => facts,
        Err(e) => return Outcome::Failed(index, format!("reading: {e}")),
    };
    let offer = match form_offer(world, index, &facts, u, v) {
        None => return Outcome::Skipped,
        Some(Ok(offer)) => offer,
        Some(Err(e)) => {
            return Outcome::Failed(
                index,
                format!("a form the screen shows refused good words: {e}"),
            );
        }
    };
    match run(world, index, repo, &facts, &offer) {
        Ok(_) => Outcome::Done(index),
        Err(outcome) => outcome,
    }
}

/// `CanopyUndo`: anything that can be undone (an offer, or a form's), then its undo; afterwards
/// git must show exactly what was there before, in the parts the undo puts back.
pub fn canopy_undo(world: &mut World, index: usize, repo: &Path, u: f64, v: f64) -> Outcome {
    let facts = match read_repo(&world.git(), repo) {
        Ok(facts) => facts,
        Err(e) => return Outcome::Failed(index, format!("reading: {e}")),
    };
    let probe = Before {
        head: facts.status.head.commit.clone(),
        saved: Some(CommitId::new("0".repeat(40))),
        pin: "probe".into(),
    };
    let mut candidates: Vec<Offer> = all_offers(world, repo, &facts)
        .into_iter()
        .filter(|o| o.undo(&probe).is_some())
        .collect();
    candidates.extend(
        form_offer(world, index, &facts, v, u)
            .and_then(Result::ok)
            .filter(|o| o.undo(&probe).is_some()),
    );
    let Some(offer) = pick(&candidates, u).cloned() else {
        return Outcome::Skipped;
    };
    run_and_undo(world, index, repo, &facts, &offer)
}

fn run_and_undo(
    world: &mut World,
    index: usize,
    repo: &Path,
    facts: &RepoFacts,
    offer: &Offer,
) -> Outcome {
    let origin = world.repos[index].origin.clone();
    let print_before = Print::read(world, repo, origin.as_deref());
    let before = match run(world, index, repo, facts, offer) {
        Ok(before) => before,
        Err(outcome) => return outcome,
    };
    let Some(restore) = offer.undo(&before) else {
        return Outcome::Done(index);
    };
    let git = world.git();
    let after = match read_repo(&git, repo) {
        Ok(f) => f,
        Err(e) => return Outcome::Failed(index, format!("reading: {e}")),
    };
    let head_after = after.status.head.commit.clone();
    if !restore.applies(&after, head_after.as_ref()) {
        return Outcome::Failed(
            index,
            format!("the undo of {offer:?} doesn't apply right after it ran"),
        );
    }
    let undo = Offer::Undo(restore.clone());
    for step in undo.steps("") {
        if let Err(e) = git.run_with_input(repo, &step.command, step.input.as_deref()) {
            return Outcome::Failed(
                index,
                format!("undoing {offer:?}: `{}`: {}", step.command, e.reason()),
            );
        }
    }
    let print_after = Print::read(world, repo, origin.as_deref());
    match print_before.differs(&print_after, &restore) {
        Some(what) => Outcome::Failed(index, format!("undoing {offer:?} didn't put back {what}")),
        None => Outcome::Done(index),
    }
}

/// `CanopyClone`: a clone (of the remote, or of the repository's own folder) or a new repository,
/// made under the root as the dashboard's Clone… and New… make them. The result must read, and a
/// clone must point back at what it came from.
pub fn canopy_clone(world: &mut World, index: usize, repo: &Path, u: f64) -> Outcome {
    let folder = format!("made/{}", world.name("repo"));
    let root = world.root.clone();
    let exists = |p: &Path| root.join(p).exists();
    let from = match (u < 0.3, &world.repos[index].origin) {
        (true, _) => None,
        (false, Some(origin)) if u < 0.65 => Some(origin.display().to_string()),
        _ => Some(repo.display().to_string()),
    };
    let offer = match &from {
        Some(from) => clone_repo(from, &folder, exists),
        None => init_repo(&folder, exists),
    };
    let offer = match offer {
        Ok(offer) => offer,
        Err(e) => return Outcome::Failed(index, format!("the form refused {folder}: {e}")),
    };
    let git = world.git();
    for step in offer.steps("") {
        if let Err(e) = git.run_with_input(&root, &step.command, step.input.as_deref()) {
            return Outcome::Failed(index, format!("{offer:?}: {}", e.reason()));
        }
    }
    let made: PathBuf = root.join(&folder);
    let facts = match read_repo(&git, &made) {
        Ok(facts) => facts,
        Err(e) => return Outcome::Failed(index, format!("reading the new {folder}: {e}")),
    };
    if let Some(from) = from {
        let points_back = facts
            .remotes
            .iter()
            .any(|r| r.name.as_str() == "origin" && r.url == from);
        if !points_back {
            return Outcome::Failed(
                index,
                format!("the clone's origin isn't {from}: {:?}", facts.remotes),
            );
        }
    }
    Outcome::Done(index)
}

/// The parts of a repository an undo may put back, read plainly with git (not through Canopy).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Print {
    head: String,
    branches: String,
    stashes: String,
    index: String,
    worktree: String,
    untracked: Vec<(String, String)>,
    /// Every file that differs from HEAD (staged, unstaged or untracked) and what it holds now:
    /// the edits, whichever side they're on.
    edits: Vec<(String, Option<String>)>,
    remotes: String,
    tags: String,
    worktrees: String,
    origin_branches: String,
}

impl Print {
    fn read(world: &World, repo: &Path, origin: Option<&Path>) -> Print {
        let git = |args: &[&str]| world.sh(repo, args).unwrap_or_default();
        let untracked_list = git(&["ls-files", "--others", "--exclude-standard", "-z"]);
        let changed_list = git(&["diff", "HEAD", "--name-only", "--no-renames", "-z"]);
        let untracked = untracked_list
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(|p| {
                (
                    p.to_owned(),
                    std::fs::read_to_string(repo.join(p)).unwrap_or_default(),
                )
            })
            .collect();
        Print {
            head: git(&["rev-parse", "--verify", "--quiet", "HEAD"]),
            branches: git(&[
                "for-each-ref",
                "--format=%(refname) %(objectname)",
                "refs/heads",
            ]),
            stashes: git(&["log", "-g", "--format=%H", "refs/stash"]),
            index: git(&["diff", "--cached", "--binary", "--no-renames"]),
            worktree: git(&["diff", "--binary", "--no-renames"]),
            edits: {
                let mut paths: Vec<String> = changed_list
                    .split('\0')
                    .chain(untracked_list.split('\0'))
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned)
                    .collect();
                paths.sort();
                paths.dedup();
                paths
                    .into_iter()
                    .map(|p| {
                        let text = std::fs::read_to_string(repo.join(&p)).ok();
                        (p, text)
                    })
                    .collect()
            },
            untracked,
            remotes: git(&["remote", "-v"]),
            // What a tag means (name, commit, message), not its object: an annotated tag made
            // again is a new object, with a new time.
            tags: git(&[
                "for-each-ref",
                "--format=%(refname) %(if)%(*objectname)%(then)%(*objectname)%(else)%(objectname)%(end) %(contents:subject)",
                "refs/tags",
            ]),
            worktrees: git(&["worktree", "list", "--porcelain"])
                .lines()
                .filter(|l| l.starts_with("worktree ") || l.starts_with("branch "))
                .collect::<Vec<_>>()
                .join("\n"),
            origin_branches: origin
                .and_then(|o| {
                    world
                        .sh(
                            o,
                            &[
                                "for-each-ref",
                                "--format=%(refname) %(objectname)",
                                "refs/heads",
                            ],
                        )
                        .ok()
                })
                .unwrap_or_default(),
        }
    }

    /// What `restore` was meant to put back but didn't, if anything.
    fn differs(&self, after: &Print, restore: &Restore) -> Option<&'static str> {
        let checks: Vec<Option<&'static str>> = match restore {
            Restore::StoreStash { .. } => vec![same("the stash", &self.stashes, &after.stashes)],
            Restore::CreateBranch { .. } | Restore::RenameBranch { .. } => {
                vec![same("the branches", &self.branches, &after.branches)]
            }
            // Moving the branch back keeps every edit, but may unstage it (`reset --keep`).
            Restore::MoveHead { saved: None, .. } => vec![
                same("HEAD", &self.head, &after.head),
                same("the branches", &self.branches, &after.branches),
                same("the edits", &self.edits, &after.edits),
            ],
            Restore::MoveHead { saved: Some(_), .. } | Restore::UnAmend { .. } => vec![
                same("HEAD", &self.head, &after.head),
                same("the branches", &self.branches, &after.branches),
                same("the staged changes", &self.index, &after.index),
                same("the unstaged changes", &self.worktree, &after.worktree),
            ],
            Restore::ApplySaved { .. } | Restore::RestorePaths { .. } => vec![
                same("the staged changes", &self.index, &after.index),
                same("the unstaged changes", &self.worktree, &after.worktree),
                same("the untracked files", &self.untracked, &after.untracked),
            ],
            Restore::ReapplyPatch { .. } => {
                vec![same(
                    "the unstaged changes",
                    &self.worktree,
                    &after.worktree,
                )]
            }
            Restore::PushBranch { .. } => {
                vec![same(
                    "the remote's branches",
                    &self.origin_branches,
                    &after.origin_branches,
                )]
            }
            Restore::CreateTag { .. } => vec![same("the tags", &self.tags, &after.tags)],
            Restore::AddRemote { .. }
            | Restore::SetRemoteUrl { .. }
            | Restore::RenameRemote { .. } => {
                vec![same("the remotes", &self.remotes, &after.remotes)]
            }
            Restore::AddWorktree { .. } => {
                vec![same("the worktrees", &self.worktrees, &after.worktrees)]
            }
        };
        checks.into_iter().flatten().next()
    }
}

/// `name` when the two differ.
fn same<T: PartialEq>(name: &'static str, a: &T, b: &T) -> Option<&'static str> {
    (a != b).then_some(name)
}

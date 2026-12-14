//! The plain, slow re-reading of a repository that Canopy's derived states are checked against
//! (RULES.md SIM-4). Written without looking at `git-cli`'s parsers or `canopy-core`: it asks git
//! through different commands and formats (porcelain v1, the long status text, `git config`,
//! `rev-list`), so a mistake in Canopy can't be repeated here.

use std::path::Path;

use crate::world::World;

/// What git says about a repository, read the slow, obvious way.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Oracle {
    pub staged: u32,
    pub unstaged: u32,
    pub untracked: u32,
    pub conflicted: u32,
    /// "rebase", "merge", "cherry-pick", "revert" or "bisect".
    pub operation: Option<&'static str>,
    /// Each local branch and how it stands against its upstream.
    pub branches: Vec<(String, Sync)>,
    pub stashes: u32,
    pub has_remote: bool,
    /// Each remote's name and fetch URL, from `git config`.
    pub remotes: Vec<(String, String)>,
    /// `git branch -r`, without the `origin/HEAD` alias.
    pub remote_branches: Vec<String>,
    /// `git tag`.
    pub tags: Vec<String>,
    pub detached: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sync {
    NoUpstream,
    Gone,
    Counts { ahead: u32, behind: u32 },
}

const CONFLICTS: &[&str] = &["DD", "AU", "UD", "UA", "DU", "AA", "UU"];

pub fn read(world: &World, repo: &Path) -> Oracle {
    let mut o = Oracle::default();

    // Porcelain v1: "XY path", with renames' original path as an extra field.
    let status = world.ok(repo, &["status", "--porcelain", "-z"]);
    let mut fields = status.split('\0').filter(|f| !f.is_empty());
    while let Some(entry) = fields.next() {
        let (x, y) = (&entry[0..1], &entry[1..2]);
        if &entry[..2] == "??" {
            o.untracked += 1;
        } else if CONFLICTS.contains(&&entry[..2]) {
            o.conflicted += 1;
        } else {
            o.staged += u32::from(x != " ");
            o.unstaged += u32::from(y != " ");
            if x == "R" || x == "C" {
                fields.next();
            }
        }
    }

    // The long status text says which operation is under way. The order matches git's own
    // priority, which Canopy follows too.
    let long = world.ok(repo, &["status"]);
    let said = |phrase: &str| long.contains(phrase);
    o.operation = if said("rebase in progress") {
        Some("rebase")
    } else if said("You have unmerged paths.")
        || said("All conflicts fixed but you are still merging.")
    {
        Some("merge")
    } else if said("You are currently cherry-picking") {
        Some("cherry-pick")
    } else if said("You are currently reverting") {
        Some("revert")
    } else if said("You are currently bisecting") {
        Some("bisect")
    } else {
        None
    };

    // Each branch's upstream from its configuration, and the counts from rev-list.
    for branch in world
        .ok(
            repo,
            &["for-each-ref", "--format=%(refname:short)", "refs/heads"],
        )
        .lines()
    {
        let config = |key: &str| {
            world
                .sh(
                    repo,
                    &["config", "--get", &format!("branch.{branch}.{key}")],
                )
                .ok()
                .map(|s| s.trim().to_owned())
        };
        let sync = match (config("remote"), config("merge")) {
            (Some(remote), Some(merge)) => {
                let tracking = format!(
                    "refs/remotes/{remote}/{}",
                    merge.trim_start_matches("refs/heads/")
                );
                if world
                    .sh(repo, &["rev-parse", "--verify", "--quiet", &tracking])
                    .is_err()
                {
                    Sync::Gone
                } else {
                    let counts = world.ok(
                        repo,
                        &[
                            "rev-list",
                            "--left-right",
                            "--count",
                            &format!("refs/heads/{branch}...{tracking}"),
                        ],
                    );
                    let mut n = counts.split_whitespace().map(|n| n.parse::<u32>().unwrap());
                    Sync::Counts {
                        ahead: n.next().unwrap(),
                        behind: n.next().unwrap(),
                    }
                }
            }
            _ => Sync::NoUpstream,
        };
        o.branches.push((branch.to_owned(), sync));
    }

    o.stashes = world
        .sh(
            repo,
            &["rev-list", "--walk-reflogs", "--count", "refs/stash"],
        )
        .map(|n| n.trim().parse().unwrap())
        .unwrap_or(0);
    o.has_remote = !world.ok(repo, &["remote"]).trim().is_empty();
    for name in world
        .ok(repo, &["remote"])
        .lines()
        .filter(|l| !l.is_empty())
    {
        let url = world
            .sh(repo, &["config", "--get", &format!("remote.{name}.url")])
            .unwrap_or_default();
        o.remotes.push((name.to_owned(), url.trim().to_owned()));
    }
    // Full names: the short form of `refs/remotes/origin/HEAD` is just `origin`.
    o.remote_branches = world
        .ok(repo, &["branch", "-r", "--format=%(refname)"])
        .lines()
        .filter_map(|l| l.strip_prefix("refs/remotes/"))
        .filter(|l| !l.ends_with("/HEAD"))
        .map(str::to_owned)
        .collect();
    o.remote_branches.sort();
    o.tags = world
        .ok(repo, &["tag", "--list"])
        .lines()
        .map(str::to_owned)
        .collect();
    o.tags.sort();
    o.detached = world
        .sh(repo, &["symbolic-ref", "--quiet", "HEAD"])
        .is_err()
        && world
            .sh(repo, &["rev-parse", "--verify", "--quiet", "HEAD"])
            .is_ok();
    o
}

/// `git diff --numstat`: lines added and removed per file (binary files left out), read plainly.
pub fn numstat(
    world: &World,
    repo: &Path,
    cached: bool,
) -> std::collections::HashMap<String, (u32, u32)> {
    let mut args = vec!["diff", "--numstat", "--no-renames", "-z"];
    if cached {
        args.push("--cached");
    }
    let out = world.ok(repo, &args);
    out.split('\0')
        .filter(|r| !r.is_empty())
        .filter_map(|record| {
            let mut parts = record.splitn(3, '\t');
            let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
            Some((
                path.to_owned(),
                (added.parse().ok()?, removed.parse().ok()?),
            ))
        })
        .collect()
}

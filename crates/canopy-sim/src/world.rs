//! The simulated world: real repositories in a throwaway folder, with a fixed clock.
//!
//! Every repository Canopy sees lives under `root`. Their remotes (`origin`, bare) and "someone
//! else's clone" of each (`elsewhere`, which pushes so the local one falls behind) live beside it,
//! outside the root, as they would on a real machine.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use git_cli::prelude::Git;

use crate::rng::Rng;

/// Git's environment in the simulation: none of the machine's own configuration, fixed names,
/// and never an editor or a prompt.
const ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "Sim"),
    ("GIT_AUTHOR_EMAIL", "sim@example.com"),
    ("GIT_COMMITTER_NAME", "Sim"),
    ("GIT_COMMITTER_EMAIL", "sim@example.com"),
    ("GIT_EDITOR", "true"),
    ("GIT_SEQUENCE_EDITOR", "true"),
    ("GIT_MERGE_AUTOEDIT", "no"),
    ("GIT_TERMINAL_PROMPT", "0"),
    ("LC_ALL", "C"),
];

/// The files repositories are made of. Few, so edits on different branches collide and merges,
/// rebases and stash pops conflict.
pub const FILES: &[&str] = &["a.txt", "b.txt", "src/c.txt", "notes/d e.txt"];

/// One repository in the world.
#[derive(Debug, Clone)]
pub struct SimRepo {
    pub path: PathBuf,
    /// Its remote, when it has one.
    pub origin: Option<PathBuf>,
    /// Someone else's clone of `origin`.
    pub elsewhere: Option<PathBuf>,
    /// Linked worktrees made by the simulation (some since deleted).
    pub worktrees: Vec<PathBuf>,
}

pub struct World {
    /// Holds everything; removed when the world is dropped.
    pub base: PathBuf,
    /// The fleet's root folder.
    pub root: PathBuf,
    pub repos: Vec<SimRepo>,
    /// The simulated time, in seconds since 1970: every commit is made at it.
    pub clock: i64,
    names: u32,
}

impl World {
    /// A world of 2 to 4 repositories under `root` (some grouped in a folder), most with a remote.
    pub fn new(seed: u64, rng: &mut Rng) -> World {
        let base = std::env::temp_dir().join(format!(
            "canopy-sim-{seed}-{}-{}",
            std::process::id(),
            unique()
        ));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let mut world = World {
            base,
            root,
            repos: Vec::new(),
            clock: 1_767_225_600,
            names: 0,
        };
        let count = 2 + (rng.unit() * 3.0) as usize;
        for i in 0..count {
            let folder = if rng.unit() < 0.3 {
                format!("group/repo{i}")
            } else {
                format!("repo{i}")
            };
            let with_remote = rng.unit() < 0.8;
            world.add_repo(&folder, with_remote);
        }
        world
    }

    /// An empty world, for building sample repositories by hand.
    pub fn empty(root: &Path) -> World {
        let base = root.parent().unwrap_or(root).to_path_buf();
        std::fs::create_dir_all(root).unwrap();
        World {
            base,
            root: root.to_path_buf(),
            repos: Vec::new(),
            clock: 1_767_225_600,
            names: 0,
        }
    }

    /// Makes a repository with one commit (all of `FILES`), and when `with_remote`, a remote it's
    /// pushed to and a second clone of it. Returns its index.
    pub fn add_repo(&mut self, folder: &str, with_remote: bool) -> usize {
        let path = self.root.join(folder);
        std::fs::create_dir_all(&path).unwrap();
        self.ok(&path, &["init", "-q"]);
        for file in FILES {
            self.write(&path, file, &format!("{file}\n"));
        }
        self.ok(&path, &["add", "-A"]);
        self.ok(&path, &["commit", "-q", "-m", "First"]);
        let mut repo = SimRepo {
            path: path.clone(),
            origin: None,
            elsewhere: None,
            worktrees: Vec::new(),
        };
        if with_remote {
            let name = folder.replace('/', "-");
            let origin = self.base.join("remotes").join(format!("{name}.git"));
            let elsewhere = self.base.join("elsewhere").join(&name);
            std::fs::create_dir_all(&origin).unwrap();
            self.ok(&origin, &["init", "-q", "--bare"]);
            self.ok(
                &path,
                &["remote", "add", "origin", origin.to_str().unwrap()],
            );
            self.ok(&path, &["push", "-q", "-u", "origin", "main"]);
            std::fs::create_dir_all(elsewhere.parent().unwrap()).unwrap();
            self.ok(
                &self.base,
                &[
                    "clone",
                    "-q",
                    origin.to_str().unwrap(),
                    elsewhere.to_str().unwrap(),
                ],
            );
            repo.origin = Some(origin);
            repo.elsewhere = Some(elsewhere);
        }
        self.repos.push(repo);
        self.repos.len() - 1
    }

    /// The runner Canopy reads with, isolated like everything else here.
    pub fn git(&self) -> Git {
        ENV.iter().fold(Git::new(), |git, (k, v)| git.env(*k, *v))
    }

    /// Runs git in `dir` at the simulated time. `Err` holds git's stderr.
    pub fn sh(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
        let date = format!("@{} +0000", self.clock);
        let out = Process::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "init.defaultBranch=main",
                "-c",
                "advice.detachedHead=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .envs(ENV.iter().copied())
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .map_err(|e| e.to_string())?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).into_owned())
        }
    }

    /// Runs git and panics if it fails: for steps that can't fail in a healthy world.
    pub fn ok(&self, dir: &Path, args: &[&str]) -> String {
        self.sh(dir, args)
            .unwrap_or_else(|e| panic!("git {args:?} in {}: {e}", dir.display()))
    }

    pub fn write(&self, repo: &Path, file: &str, text: &str) {
        let path = repo.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// A fresh name: `prefix1`, `prefix2`, …
    pub fn name(&mut self, prefix: &str) -> String {
        self.names += 1;
        format!("{prefix}{}", self.names)
    }
}

impl Drop for World {
    fn drop(&mut self) {
        if self.base.starts_with(std::env::temp_dir()) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }
}

/// A number no other world in this process has: worlds run side by side in tests.
fn unique() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

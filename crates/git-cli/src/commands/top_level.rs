//! `git rev-parse`: where a repository's files and its `.git` folder are.

use std::path::PathBuf;

use crate::output::{OutputError, Query};

git_args! {
    /// `git rev-parse`: the top folder, the `.git` folder, and the folder shared by all worktrees.
    pub struct TopLevel: read ["rev-parse", "--path-format=absolute", "--show-toplevel", "--git-dir", "--git-common-dir"] {}
}

/// Where a repository lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoDirs {
    /// The working tree's top folder.
    pub top: PathBuf,
    /// This checkout's `.git` folder (inside `.git/worktrees/…` for a linked worktree).
    pub git_dir: PathBuf,
    /// The `.git` folder every worktree shares: branches, stashes and config live here.
    pub common_dir: PathBuf,
}

impl RepoDirs {
    /// Whether this is a linked worktree rather than the main checkout.
    pub fn is_linked_worktree(&self) -> bool {
        self.git_dir != self.common_dir
    }
}

impl Query for TopLevel {
    type Output = RepoDirs;

    fn parse(stdout: &str) -> Result<RepoDirs, OutputError> {
        let lines: Vec<&str> = stdout.lines().collect();
        let [top, git_dir, common_dir] = lines[..] else {
            return Err(OutputError::new("repository folders", stdout));
        };
        Ok(RepoDirs {
            top: top.into(),
            git_dir: git_dir.into(),
            common_dir: common_dir.into(),
        })
    }
}

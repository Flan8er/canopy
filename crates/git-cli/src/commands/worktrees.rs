//! `git worktree list`: every checkout of the repository, the main one first.

use std::path::PathBuf;

use crate::output::{OutputError, Query};
use crate::types::{BranchName, CommitId};

git_args! {
    /// `git worktree list --porcelain -z`: every checkout of the repository.
    pub struct WorktreeList: read ["worktree", "list", "--porcelain", "-z"] {}
}

/// One checkout of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    /// The commit it has checked out. `None` in a bare repository.
    pub head: Option<CommitId>,
    /// Its branch. `None` when detached (or bare).
    pub branch: Option<BranchName>,
    pub bare: bool,
    /// Locked against pruning, with the reason given, if any.
    pub locked: Option<String>,
    /// Its folder is gone, so `git worktree prune` would remove it; with git's reason.
    pub prunable: Option<String>,
}

impl Query for WorktreeList {
    type Output = Vec<Worktree>;

    /// Each attribute ends with NUL, and an empty field ends each worktree.
    fn parse(stdout: &str) -> Result<Vec<Worktree>, OutputError> {
        let mut worktrees = Vec::new();
        let mut current: Option<Worktree> = None;
        for field in stdout.split('\0') {
            if field.is_empty() {
                worktrees.extend(current.take());
                continue;
            }
            let (key, value) = field.split_once(' ').unwrap_or((field, ""));
            if key == "worktree" {
                worktrees.extend(current.take());
                current = Some(Worktree {
                    path: PathBuf::from(value),
                    ..Worktree::default()
                });
                continue;
            }
            let worktree = current
                .as_mut()
                .ok_or_else(|| OutputError::new("worktree", field))?;
            match key {
                "HEAD" => worktree.head = Some(CommitId::new(value)),
                "branch" => {
                    worktree.branch = Some(BranchName::new(
                        value.strip_prefix("refs/heads/").unwrap_or(value),
                    ))
                }
                "bare" => worktree.bare = true,
                "locked" => worktree.locked = Some(value.to_owned()),
                "prunable" => worktree.prunable = Some(value.to_owned()),
                _ => {} // "detached", and anything newer
            }
        }
        worktrees.extend(current);
        Ok(worktrees)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_worktrees() {
        let oid = "0123456789abcdef0123456789abcdef01234567";
        let out = format!(
            "worktree /r\0HEAD {oid}\0branch refs/heads/main\0\0\
             worktree /r-fix\0HEAD {oid}\0detached\0locked on a USB drive\0\0\
             worktree /gone\0HEAD {oid}\0branch refs/heads/x\0prunable gitdir file points to non-existent location\0\0"
        );
        let list = WorktreeList::parse(&out).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].branch, Some(BranchName::new("main")));
        assert_eq!(list[1].branch, None);
        assert_eq!(list[1].locked.as_deref(), Some("on a USB drive"));
        assert!(list[2].prunable.is_some());
    }
}

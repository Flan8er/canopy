//! A repository's changes, grouped as the Changes tab shows them: conflicted, staged, unstaged and
//! untracked. A file with both staged and unstaged changes is in both groups, each for its side.

use git_cli::prelude::*;

use crate::plants::{Plant, planted};

/// Which side of a file's changes a row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// In the index, not yet committed: `git diff --cached`.
    Staged,
    /// In the working tree, not yet staged: `git diff`.
    Unstaged,
    /// Not tracked by git at all.
    Untracked,
    /// Conflicted in a merge (or a stash pop): neither side until resolved.
    Conflicted,
}

/// One file on one side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: FilePath,
    pub side: Side,
    /// How it changed on this side (`Added` for untracked and conflicted files).
    pub change: Change,
}

/// The groups, each in git's order (by path).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    pub conflicted: Vec<ChangedFile>,
    pub staged: Vec<ChangedFile>,
    pub unstaged: Vec<ChangedFile>,
    pub untracked: Vec<ChangedFile>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.conflicted.is_empty()
            && self.staged.is_empty()
            && self.unstaged.is_empty()
            && self.untracked.is_empty()
    }

    /// Every row, in the order the tab lists them.
    pub fn all(&self) -> impl Iterator<Item = &ChangedFile> {
        self.conflicted
            .iter()
            .chain(&self.staged)
            .chain(&self.unstaged)
            .chain(&self.untracked)
    }
}

/// The one definition of what the Changes tab lists (RULES.md OWN-3).
pub fn changes(status: &StatusReport) -> Changes {
    let mut out = Changes::default();
    for entry in &status.entries {
        match entry {
            FileEntry::Conflicted { path, .. } => out.conflicted.push(ChangedFile {
                path: path.clone(),
                side: Side::Conflicted,
                change: Change::Modified,
            }),
            FileEntry::Untracked { path } => out.untracked.push(ChangedFile {
                path: path.clone(),
                side: Side::Untracked,
                change: Change::Added,
            }),
            FileEntry::Changed {
                path,
                staged,
                unstaged,
                ..
            } => {
                if *staged != Change::Unmodified {
                    out.staged.push(ChangedFile {
                        path: path.clone(),
                        side: Side::Staged,
                        change: *staged,
                    });
                }
                let shown_staged = *staged != Change::Unmodified;
                if *unstaged != Change::Unmodified
                    && !(shown_staged && planted(Plant::BothSidesListedOnce))
                {
                    out.unstaged.push(ChangedFile {
                        path: path.clone(),
                        side: Side::Unstaged,
                        change: *unstaged,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changed_on_both_sides_is_in_both_groups() {
        let status = StatusReport {
            head: HeadInfo::default(),
            entries: vec![
                FileEntry::Changed {
                    path: FilePath::new("a"),
                    staged: Change::Modified,
                    unstaged: Change::Modified,
                    from: None,
                    submodule: false,
                },
                FileEntry::Changed {
                    path: FilePath::new("b"),
                    staged: Change::Unmodified,
                    unstaged: Change::Deleted,
                    from: None,
                    submodule: false,
                },
                FileEntry::Untracked {
                    path: FilePath::new("c"),
                },
                FileEntry::Conflicted {
                    path: FilePath::new("d"),
                    conflict: Conflict::BothModified,
                },
            ],
        };
        let c = changes(&status);
        assert_eq!(
            c.staged.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            ["a"]
        );
        assert_eq!(
            c.unstaged
                .iter()
                .map(|f| (f.path.as_str(), f.change))
                .collect::<Vec<_>>(),
            [("a", Change::Modified), ("b", Change::Deleted)]
        );
        assert_eq!(c.untracked[0].side, Side::Untracked);
        assert_eq!(c.conflicted[0].path, FilePath::new("d"));
        assert_eq!(c.all().count(), 5);
    }
}

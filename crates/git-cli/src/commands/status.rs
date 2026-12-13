//! `git status`, machine-readable (porcelain v2): the branch, and every changed file.

use crate::output::{OutputError, Query, nul_fields};
use crate::types::{BranchName, CommitId, FilePath};

git_args! {
    /// `git status --porcelain=v2 -z --branch`: the branch header and every changed file.
    pub struct Status: read ["status", "--porcelain=v2", "-z", "--branch"] {
        /// Leave submodules' own changes out.
        pub ignore_submodules: bool = "--ignore-submodules",
        /// Only these paths.
        pub paths: Vec<FilePath> = pathspec,
    }
}

/// What `git status` reported.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatusReport {
    pub head: HeadInfo,
    pub entries: Vec<FileEntry>,
}

/// The branch header: where HEAD is and how it stands against its upstream.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeadInfo {
    /// The commit HEAD points at. `None` before the first commit.
    pub commit: Option<CommitId>,
    /// The branch HEAD is on. `None` when detached.
    pub branch: Option<BranchName>,
    /// The upstream's short name (`origin/main`), when there is one.
    pub upstream: Option<String>,
    /// Commits ahead of and behind the upstream. `None` without an upstream, or when it's gone.
    pub ahead_behind: Option<(u32, u32)>,
}

/// How one side of a file (staged, or in the working tree) differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    Unmodified,
    Modified,
    TypeChanged,
    Added,
    Deleted,
    Renamed,
    Copied,
}

impl Change {
    fn from_code(code: char) -> Option<Change> {
        Some(match code {
            '.' => Change::Unmodified,
            'M' => Change::Modified,
            'T' => Change::TypeChanged,
            'A' => Change::Added,
            'D' => Change::Deleted,
            'R' => Change::Renamed,
            'C' => Change::Copied,
            _ => return None,
        })
    }
}

value_enum! {
    /// How a file conflicts during a merge, by git's two-letter code.
    pub enum Conflict {
        BothDeleted = "DD",
        AddedByUs = "AU",
        DeletedByThem = "UD",
        AddedByThem = "UA",
        DeletedByUs = "DU",
        BothAdded = "AA",
        BothModified = "UU",
    }
}

/// One file `git status` lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileEntry {
    /// A tracked file with staged or unstaged changes (or both).
    Changed {
        path: FilePath,
        staged: Change,
        unstaged: Change,
        /// Where it was renamed or copied from.
        from: Option<FilePath>,
        submodule: bool,
    },
    /// A file with a merge conflict.
    Conflicted { path: FilePath, conflict: Conflict },
    /// A file git doesn't track yet.
    Untracked { path: FilePath },
}

impl FileEntry {
    pub fn path(&self) -> &FilePath {
        match self {
            FileEntry::Changed { path, .. }
            | FileEntry::Conflicted { path, .. }
            | FileEntry::Untracked { path } => path,
        }
    }
}

impl Query for Status {
    type Output = StatusReport;

    fn parse(stdout: &str) -> Result<StatusReport, OutputError> {
        let mut report = StatusReport::default();
        let mut fields = nul_fields(stdout).into_iter();
        while let Some(record) = fields.next() {
            if let Some(header) = record.strip_prefix("# ") {
                read_header(header, &mut report.head)?;
            } else if let Some(rest) = record.strip_prefix("1 ") {
                // 1 XY sub mH mI mW hH hI path
                let parts: Vec<&str> = rest.splitn(8, ' ').collect();
                let [xy, sub, _, _, _, _, _, path] = parts[..] else {
                    return Err(OutputError::new("status entry", record));
                };
                let (staged, unstaged) = changes(xy, record)?;
                report.entries.push(FileEntry::Changed {
                    path: FilePath::new(path),
                    staged,
                    unstaged,
                    from: None,
                    submodule: sub.starts_with('S'),
                });
            } else if let Some(rest) = record.strip_prefix("2 ") {
                // 2 XY sub mH mI mW hH hI Xscore path, then the original path as its own field
                let parts: Vec<&str> = rest.splitn(9, ' ').collect();
                let [xy, sub, _, _, _, _, _, _, path] = parts[..] else {
                    return Err(OutputError::new("status entry", record));
                };
                let from = fields.next().ok_or_else(|| {
                    OutputError::new("status entry", "a rename without its original path")
                })?;
                let (staged, unstaged) = changes(xy, record)?;
                report.entries.push(FileEntry::Changed {
                    path: FilePath::new(path),
                    staged,
                    unstaged,
                    from: Some(FilePath::new(from)),
                    submodule: sub.starts_with('S'),
                });
            } else if let Some(rest) = record.strip_prefix("u ") {
                // u XY sub m1 m2 m3 mW h1 h2 h3 path
                let parts: Vec<&str> = rest.splitn(10, ' ').collect();
                let [xy, .., path] = parts[..] else {
                    return Err(OutputError::new("status entry", record));
                };
                if parts.len() != 10 {
                    return Err(OutputError::new("status entry", record));
                }
                let conflict = xy
                    .parse()
                    .map_err(|_| OutputError::new("conflict code", record))?;
                report.entries.push(FileEntry::Conflicted {
                    path: FilePath::new(path),
                    conflict,
                });
            } else if let Some(path) = record.strip_prefix("? ") {
                report.entries.push(FileEntry::Untracked {
                    path: FilePath::new(path),
                });
            }
            // "! " (ignored files) and anything newer: not asked for, or not understood; skipped.
        }
        Ok(report)
    }
}

fn read_header(header: &str, head: &mut HeadInfo) -> Result<(), OutputError> {
    let (key, value) = header.split_once(' ').unwrap_or((header, ""));
    match key {
        "branch.oid" => head.commit = (value != "(initial)").then(|| CommitId::new(value)),
        "branch.head" => head.branch = (value != "(detached)").then(|| BranchName::new(value)),
        "branch.upstream" => head.upstream = Some(value.to_owned()),
        "branch.ab" => {
            let mut counts = value
                .split(' ')
                .map(|n| n.trim_start_matches(['+', '-']).parse::<u32>());
            match (counts.next(), counts.next()) {
                (Some(Ok(ahead)), Some(Ok(behind))) => head.ahead_behind = Some((ahead, behind)),
                _ => return Err(OutputError::new("branch header", header)),
            }
        }
        _ => {} // other headers (stash counts, newer ones) aren't needed
    }
    Ok(())
}

fn changes(xy: &str, record: &str) -> Result<(Change, Change), OutputError> {
    let mut codes = xy.chars();
    match (
        codes.next().and_then(Change::from_code),
        codes.next().and_then(Change::from_code),
    ) {
        (Some(staged), Some(unstaged)) => Ok((staged, unstaged)),
        _ => Err(OutputError::new("change code", record)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OID: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn reads_the_branch_header() {
        let out = format!(
            "# branch.oid {OID}\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -3\0"
        );
        let head = Status::parse(&out).unwrap().head;
        assert_eq!(head.commit, Some(CommitId::new(OID)));
        assert_eq!(head.branch, Some(BranchName::new("main")));
        assert_eq!(head.upstream.as_deref(), Some("origin/main"));
        assert_eq!(head.ahead_behind, Some((2, 3)));
    }

    #[test]
    fn reads_a_new_repo_and_a_detached_head() {
        let head = Status::parse("# branch.oid (initial)\0# branch.head main\0")
            .unwrap()
            .head;
        assert_eq!(head.commit, None);
        let head = Status::parse(&format!("# branch.oid {OID}\0# branch.head (detached)\0"))
            .unwrap()
            .head;
        assert_eq!(head.branch, None);
    }

    #[test]
    fn reads_every_kind_of_entry() {
        let out = format!(
            "1 M. N... 100644 100644 100644 {OID} {OID} src/a b.rs\0\
             2 R. N... 100644 100644 100644 {OID} {OID} R100 new.rs\0old.rs\0\
             u UU N... 100644 100644 100644 100644 {OID} {OID} {OID} c.rs\0\
             ? notes.txt\0"
        );
        let entries = Status::parse(&out).unwrap().entries;
        assert_eq!(
            entries,
            [
                FileEntry::Changed {
                    path: FilePath::new("src/a b.rs"),
                    staged: Change::Modified,
                    unstaged: Change::Unmodified,
                    from: None,
                    submodule: false
                },
                FileEntry::Changed {
                    path: FilePath::new("new.rs"),
                    staged: Change::Renamed,
                    unstaged: Change::Unmodified,
                    from: Some(FilePath::new("old.rs")),
                    submodule: false
                },
                FileEntry::Conflicted {
                    path: FilePath::new("c.rs"),
                    conflict: Conflict::BothModified
                },
                FileEntry::Untracked {
                    path: FilePath::new("notes.txt")
                },
            ]
        );
    }

    #[test]
    fn refuses_a_malformed_entry() {
        assert!(Status::parse("1 M.\0").is_err());
        assert!(Status::parse("# branch.ab +x -1\0").is_err());
    }
}

//! `git log`: commits.

use crate::output::nul_fields;
use crate::output::{OutputError, Query};
use crate::types::{CommitId, Revision, Timestamp};

/// Fields separated by the unit separator (0x1f).
const FORMAT: &str = "--format=%H%x1f%ct%x1f%an%x1f%s";

git_args! {
    /// `git log -1`: the commit HEAD points at. Fails before the first commit; check first.
    pub struct HeadCommit: read ["log", "-1", "--no-show-signature", FORMAT] {}
}

/// A commit, in brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitSummary {
    pub id: CommitId,
    pub committed: Timestamp,
    pub author: String,
    /// The first line of its message.
    pub subject: String,
}

impl Query for HeadCommit {
    type Output = CommitSummary;

    fn parse(stdout: &str) -> Result<CommitSummary, OutputError> {
        let line = stdout.trim_end_matches('\n');
        let fields: Vec<&str> = line.splitn(4, '\x1f').collect();
        let [id, committed, author, subject] = fields[..] else {
            return Err(OutputError::new("commit", line));
        };
        Ok(CommitSummary {
            id: CommitId::new(id),
            committed: committed
                .parse()
                .map_err(|_| OutputError::new("commit time", line))?,
            author: author.to_owned(),
            subject: subject.to_owned(),
        })
    }
}

/// Fields separated by the unit separator; `-z` ends each commit with NUL.
const LOG_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ct%x1f%D%x1f%s";

git_args! {
    /// `git log`: commits, newest first.
    pub struct Log: read ["log", "-z", "--no-show-signature", LOG_FORMAT] {
        pub max_count: Option<u32> = "--max-count",
        /// Where to start (HEAD when unset).
        pub from: Option<Revision> = positional,
    }
}

/// A commit in the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogEntry {
    pub id: CommitId,
    pub parents: Vec<CommitId>,
    pub author: String,
    pub committed: Timestamp,
    /// The refs pointing at it, as git decorates them: `HEAD -> main`, `origin/main`, `tag: v1`.
    pub refs: Vec<String>,
    pub subject: String,
}

impl LogEntry {
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }
}

impl Query for Log {
    type Output = Vec<LogEntry>;

    fn parse(stdout: &str) -> Result<Vec<LogEntry>, OutputError> {
        nul_fields(stdout)
            .into_iter()
            .map(|record| record.trim_start_matches('\n'))
            .filter(|record| !record.is_empty())
            .map(|record| {
                let fields: Vec<&str> = record.splitn(6, '\x1f').collect();
                let [id, parents, author, committed, refs, subject] = fields[..] else {
                    return Err(OutputError::new("log entry", record));
                };
                Ok(LogEntry {
                    id: CommitId::new(id),
                    parents: parents.split_whitespace().map(CommitId::new).collect(),
                    author: author.to_owned(),
                    committed: committed
                        .parse()
                        .map_err(|_| OutputError::new("commit time", record))?,
                    refs: refs
                        .split(", ")
                        .filter(|r| !r.is_empty())
                        .map(str::to_owned)
                        .collect(),
                    subject: subject.to_owned(),
                })
            })
            .collect()
    }
}

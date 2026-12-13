//! `git log`: commits.

use crate::output::{OutputError, Query};
use crate::types::{CommitId, Timestamp};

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

//! `git stash list`: every stash, newest first.

use crate::output::{OutputError, Query, nul_fields};
use crate::types::{CommitId, Timestamp};

/// Fields separated by the unit separator (0x1f); `-z` ends each stash with NUL.
const FORMAT: &str = "--format=%gd%x1f%H%x1f%ct%x1f%gs";

git_args! {
    /// `git stash list`: every stash, newest first.
    pub struct StashList: read ["stash", "list", "-z", FORMAT] {}
}

/// One stash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stash {
    /// Its place in the list: `stash@{index}`. Changes as stashes are added and dropped.
    pub index: u32,
    pub commit: CommitId,
    pub created: Timestamp,
    /// e.g. "WIP on main: 1a2b3c4 Fix the thing".
    pub message: String,
}

impl Query for StashList {
    type Output = Vec<Stash>;

    fn parse(stdout: &str) -> Result<Vec<Stash>, OutputError> {
        nul_fields(stdout)
            .into_iter()
            .map(|record| record.trim_start_matches('\n'))
            .filter(|record| !record.is_empty())
            .map(|record| {
                let fields: Vec<&str> = record.splitn(4, '\x1f').collect();
                let [name, commit, created, message] = fields[..] else {
                    return Err(OutputError::new("stash", record));
                };
                let index = name
                    .strip_prefix("stash@{")
                    .and_then(|n| n.strip_suffix('}'))
                    .and_then(|n| n.parse().ok())
                    .ok_or_else(|| OutputError::new("stash name", name))?;
                Ok(Stash {
                    index,
                    commit: CommitId::new(commit),
                    created: created
                        .parse()
                        .map_err(|_| OutputError::new("stash time", record))?,
                    message: message.to_owned(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_stashes() {
        let oid = "0123456789abcdef0123456789abcdef01234567";
        let out = format!(
            "stash@{{0}}\x1f{oid}\x1f1700000000\x1fWIP on main: abc Fix\0stash@{{1}}\x1f{oid}\x1f1690000000\x1fOn main: before lunch\0"
        );
        let stashes = StashList::parse(&out).unwrap();
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[1].index, 1);
        assert_eq!(stashes[1].message, "On main: before lunch");
        assert!(StashList::parse("").unwrap().is_empty());
    }
}

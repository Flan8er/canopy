//! `git remote`: the repository's remotes.

use crate::output::{OutputError, Query};
use crate::types::RemoteName;

git_args! {
    /// `git remote`: every remote's name.
    pub struct RemoteList: read ["remote"] {}
}

impl Query for RemoteList {
    type Output = Vec<RemoteName>;

    fn parse(stdout: &str) -> Result<Vec<RemoteName>, OutputError> {
        Ok(stdout
            .lines()
            .filter(|l| !l.is_empty())
            .map(RemoteName::new)
            .collect())
    }
}

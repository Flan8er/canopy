//! `git fetch`: bring remote-tracking branches up to date.

use crate::types::RemoteName;

git_args! {
    /// `git fetch`: update remote-tracking branches from a remote, or from all of them.
    pub struct Fetch: write ["fetch"] {
        /// Every remote.
        pub all: bool = "--all",
        /// Remove remote-tracking branches whose branch is gone from the remote.
        pub prune: bool = "--prune",
        /// One remote. Leave unset with `all`.
        pub remote: Option<RemoteName> = positional,
    }
}

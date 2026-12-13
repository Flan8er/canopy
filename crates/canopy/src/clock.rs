//! The app reads the time only here (RULES.md SM-9), as git's whole seconds.

use git_cli::prelude::Timestamp;

pub fn now() -> Timestamp {
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Timestamp(seconds as i64)
}

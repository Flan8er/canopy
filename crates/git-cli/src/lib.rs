//! Git's commands as typed data, run through the git binary, with their output parsed into types.
//!
//! Each command is a struct whose fields are its options, declared with `git_args!`. Every command
//! converts into the root [`Command`], which is what [`Runner`] runs. Commands that are read for
//! their output implement [`Query`], with their parser beside them, so the format git is asked
//! for and the code that reads it are in one place.
//!
//! ```
//! use git_cli::prelude::*;
//!
//! let fetch = Fetch { prune: true, remote: Some("origin".parse().unwrap()), ..Default::default() };
//! let command: Command = fetch.into();
//! assert_eq!(command.to_string(), "git fetch --prune origin");
//! assert_eq!(command.access(), Access::Write);
//! ```
//!
//! # Adding a command
//!
//! 1. A file in `commands/` with its `git_args!` declaration: `read` or `write`, its fixed words,
//!    and its options.
//! 2. For a query, its output type and `impl Query`, with tests on real output.
//! 3. One line in [`Command`] (`command.rs`).
//!
//! The argv, the shell preview, the schema and the read/write split follow from the declaration.

#[macro_use]
mod macros;

pub mod args;
pub mod command;
pub mod commands;
pub mod exec;
pub mod output;
pub mod repo;
mod save;
pub mod types;

/// Everything needed to build, run and read commands: `use git_cli::prelude::*;`
pub mod prelude {
    pub use crate::command::{Access, Command, CommandSchema};
    pub use crate::commands::*;
    pub use crate::exec::{Git, GitError, Output, Runner, Stop};
    pub use crate::output::{OutputError, Query};
    pub use crate::repo::{Markers, RebaseProgress, RepoFacts, read_repo};
    pub use crate::save::save_changes;
    pub use crate::types::{
        BranchName, CommitId, FilePath, ParseValueError, RefName, RemoteName, Revision, TagName,
        Timestamp,
    };
}

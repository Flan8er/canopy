//! One repository: its derived state, and the machine that keeps its reading current.

mod changes;
mod reading;
mod state;
#[cfg(test)]
pub(crate) mod tests;

pub use changes::{ChangedFile, Changes, Side, changes};
pub use reading::{Reading, ReadingEffect, ReadingEvent, Snapshot};
pub use state::{Counts, Operation, RepoState, operation, repo_state};

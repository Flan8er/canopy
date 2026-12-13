//! One repository: its derived state, and the machine that keeps its reading current.

mod reading;
mod state;
#[cfg(test)]
mod tests;

pub use reading::{Reading, ReadingEffect, ReadingEvent, Snapshot};
pub use state::{Counts, Operation, RepoState, operation, repo_state};

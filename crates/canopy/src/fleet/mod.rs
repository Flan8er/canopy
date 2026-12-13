//! The fleet: finding repositories, keeping each one's reading current, and the words for what
//! the model works out about them.

pub mod present;
mod scan;
mod store;
mod watch;

pub use store::{FetchState, Fleet, RepoEntry};

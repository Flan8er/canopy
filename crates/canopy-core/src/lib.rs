//! Canopy's model: what a repository's facts mean, what needs attention, settings and their
//! levels, and the state machines the app drives. Pure: no UI and no I/O. Facts come from
//! `git_cli::read_repo`; everything here is worked out from them (docs/model.md).

pub mod branch;
pub mod fleet;
pub mod offers;
pub mod plants;
pub mod repo;
pub mod settings;

/// Everything the app and the simulation use: `use canopy_core::prelude::*;`
pub mod prelude {
    pub use crate::branch::{BranchSync, branch_sync};
    pub use crate::fleet::{
        Attention, Concern, Level, RepoKey, ScanStep, attention, concern, concerns, fleet_order,
        last_activity, needs_attention, scan_step,
    };
    pub use crate::offers::{
        Offer, Step, branch_offers, commit_offers, operation_offers, stash_offers, worktree_offers,
    };
    pub use crate::repo::{
        ChangedFile, Changes, Counts, Operation, Reading, ReadingEffect, ReadingEvent, RepoState,
        Side, Snapshot, changes, operation, repo_state,
    };
    pub use crate::settings::{
        INHERITED, RepoSettings, Settings, auto_fetch, is_hidden, is_protected,
    };
}

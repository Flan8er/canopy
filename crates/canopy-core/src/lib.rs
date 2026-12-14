//! Canopy's model: what a repository's facts mean, what needs attention, settings and their
//! levels, and the state machines the app drives. Pure: no UI and no I/O. Facts come from
//! `git_cli::read_repo`; everything here is worked out from them (docs/model.md).

pub mod branch;
pub mod fleet;
pub mod jobs;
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
    pub use crate::jobs::{
        ActivityEntry, Exit, JobEffect, JobEvent, JobId, JobState, JournalEntry, OUTPUT_LIMIT,
        Queued, cap_output, day_expired, keep_in_journal, next_to_start, undoable,
    };
    pub use crate::offers::{
        Before, Form, FormError, Offer, ResetMode, Restore, Step, UNDO_REFS, add_remote, amend,
        branch_from, branch_offers, change_offers, clone_folder_for, clone_repo, commit_offers,
        create_tag, file_offers, form_open, hunk_offer, init_repo, operation_offers,
        remote_branch_offers, remote_offers, rename_branch, rename_remote, set_remote_url,
        stash_changes, stash_offers, tag_offers, worktree_offers, worktree_path,
    };
    pub use crate::repo::{
        ChangedFile, Changes, Counts, Operation, Reading, ReadingEffect, ReadingEvent, RepoState,
        Side, Snapshot, changes, operation, repo_state,
    };
    pub use crate::settings::{
        DEFAULT_TERMINAL, INHERITED, RepoSettings, Settings, auto_fetch, is_hidden, is_protected,
    };
}

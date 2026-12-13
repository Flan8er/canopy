//! Branches: how each stands against its upstream (docs/model.md §2, "Branch sync").

use git_cli::prelude::{BranchRef, Track};

use crate::plants::{Plant, planted};

/// How a local branch stands against its upstream, as of the last fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BranchSync {
    UpToDate,
    /// Commits to push.
    Ahead(u32),
    /// Commits to pull.
    Behind(u32),
    Diverged {
        ahead: u32,
        behind: u32,
    },
    /// It tracks nothing: never pushed.
    NoUpstream,
    /// It tracked a branch that's gone from the remote.
    UpstreamGone,
}

/// The one definition of a branch's sync (RULES.md OWN-3).
pub fn branch_sync(branch: &BranchRef) -> BranchSync {
    let track = branch.upstream.as_ref().map(|u| match u.track {
        Track::Counts { ahead, behind } if planted(Plant::AheadBehindSwapped) => Track::Counts {
            ahead: behind,
            behind: ahead,
        },
        Track::Gone if planted(Plant::GoneLooksUpToDate) => Track::Counts {
            ahead: 0,
            behind: 0,
        },
        track => track,
    });
    match track {
        None => BranchSync::NoUpstream,
        Some(Track::Gone) => BranchSync::UpstreamGone,
        Some(Track::Counts {
            ahead: 0,
            behind: 0,
        }) => BranchSync::UpToDate,
        Some(Track::Counts { ahead, behind: 0 }) => BranchSync::Ahead(ahead),
        Some(Track::Counts { ahead: 0, behind }) => BranchSync::Behind(behind),
        Some(Track::Counts { ahead, behind }) => BranchSync::Diverged { ahead, behind },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use git_cli::prelude::*;

    fn branch(track: Option<Track>) -> BranchRef {
        BranchRef {
            name: BranchName::new("main"),
            commit: CommitId::new("0123456789abcdef0123456789abcdef01234567"),
            upstream: track.map(|track| Upstream {
                name: RefName::new("refs/remotes/origin/main"),
                track,
            }),
            committed: Timestamp(0),
            subject: String::new(),
            is_head: true,
        }
    }

    #[test]
    fn every_track_maps_to_one_sync() {
        let counts = |ahead, behind| Some(Track::Counts { ahead, behind });
        assert_eq!(branch_sync(&branch(None)), BranchSync::NoUpstream);
        assert_eq!(
            branch_sync(&branch(Some(Track::Gone))),
            BranchSync::UpstreamGone
        );
        assert_eq!(branch_sync(&branch(counts(0, 0))), BranchSync::UpToDate);
        assert_eq!(branch_sync(&branch(counts(2, 0))), BranchSync::Ahead(2));
        assert_eq!(branch_sync(&branch(counts(0, 3))), BranchSync::Behind(3));
        assert_eq!(
            branch_sync(&branch(counts(2, 3))),
            BranchSync::Diverged {
                ahead: 2,
                behind: 3
            }
        );
    }
}

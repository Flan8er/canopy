use std::path::PathBuf;
use std::sync::Arc;

use git_cli::prelude::*;

use super::*;
use crate::fleet::{Attention, Level, attention, fleet_order, needs_attention};

const OID: &str = "0123456789abcdef0123456789abcdef01234567";

/// A clean repository on `main`, with an up-to-date upstream on `origin`.
pub(crate) fn clean() -> RepoFacts {
    RepoFacts {
        dirs: RepoDirs {
            top: PathBuf::from("/r"),
            git_dir: PathBuf::from("/r/.git"),
            common_dir: PathBuf::from("/r/.git"),
        },
        status: StatusReport {
            head: HeadInfo {
                commit: Some(CommitId::new(OID)),
                branch: Some(BranchName::new("main")),
                upstream: Some("origin/main".into()),
                ahead_behind: Some((0, 0)),
            },
            entries: Vec::new(),
        },
        branches: vec![BranchRef {
            name: BranchName::new("main"),
            commit: CommitId::new(OID),
            upstream: Some(Upstream {
                name: RefName::new("refs/remotes/origin/main"),
                track: Track::Counts {
                    ahead: 0,
                    behind: 0,
                },
            }),
            committed: Timestamp(100),
            subject: "First".into(),
            is_head: true,
        }],
        stashes: Vec::new(),
        worktrees: Vec::new(),
        remotes: vec![Remote {
            name: RemoteName::new("origin"),
            url: "git@example.com:me/r.git".into(),
        }],
        remote_branches: Vec::new(),
        tags: Vec::new(),
        head_commit: None,
        markers: Markers::default(),
        last_fetch: None,
    }
}

fn changed(path: &str, staged: Change, unstaged: Change) -> FileEntry {
    FileEntry::Changed {
        path: FilePath::new(path),
        staged,
        unstaged,
        from: None,
        submodule: false,
    }
}

// ---------------------------------------------------------------------------------------------
// Repo state: every row of docs/model.md's table

#[test]
fn clean_when_nothing_differs() {
    assert_eq!(repo_state(&clean()), RepoState::Clean);
}

#[test]
fn changed_counts_each_side_of_each_file() {
    let mut facts = clean();
    facts.status.entries = vec![
        changed("a", Change::Modified, Change::Modified),
        changed("b", Change::Unmodified, Change::Deleted),
        FileEntry::Untracked {
            path: FilePath::new("c"),
        },
    ];
    assert_eq!(
        repo_state(&facts),
        RepoState::Changed(Counts {
            staged: 1,
            unstaged: 2,
            untracked: 1,
            conflicted: 0
        })
    );
}

#[test]
fn conflicted_outside_an_operation() {
    let mut facts = clean();
    facts.status.entries = vec![FileEntry::Conflicted {
        path: FilePath::new("a"),
        conflict: Conflict::BothModified,
    }];
    assert!(matches!(repo_state(&facts), RepoState::Conflicted(c) if c.conflicted == 1));
}

#[test]
fn an_operation_wins_and_carries_its_counts() {
    let mut facts = clean();
    facts.markers = Markers {
        merge: true,
        bisect: true,
        ..Markers::default()
    };
    facts.status.entries = vec![FileEntry::Conflicted {
        path: FilePath::new("a"),
        conflict: Conflict::BothModified,
    }];
    assert_eq!(
        repo_state(&facts),
        RepoState::InOperation {
            operation: Operation::Merging,
            counts: Counts {
                conflicted: 1,
                ..Counts::default()
            }
        }
    );

    facts.markers.rebase = Some(RebaseProgress { step: 2, total: 5 });
    assert!(matches!(
        repo_state(&facts),
        RepoState::InOperation {
            operation: Operation::Rebasing { step: 2, total: 5 },
            ..
        }
    ));
}

// ---------------------------------------------------------------------------------------------
// Attention

#[test]
fn a_clean_synced_repo_needs_nothing() {
    assert!(attention(&clean()).is_empty());
    assert!(!needs_attention(&clean()));
}

#[test]
fn attention_is_ordered_most_important_first() {
    let mut facts = clean();
    facts.stashes = vec![Stash {
        index: 0,
        commit: CommitId::new(OID),
        created: Timestamp(0),
        message: "x".into(),
    }];
    facts.status.entries = vec![changed("a", Change::Unmodified, Change::Modified)];
    facts.markers.merge = true;
    let found = attention(&facts);
    assert_eq!(found[0], Attention::Operation(Operation::Merging));
    assert_eq!(found.last(), Some(&Attention::Stashes(1)));
    assert!(found.windows(2).all(|w| w[0].level() >= w[1].level()));
}

#[test]
fn never_pushed_only_counts_when_there_is_a_remote() {
    let mut facts = clean();
    facts.branches[0].upstream = None;
    assert!(attention(&facts).contains(&Attention::NeverPushed {
        branch: BranchName::new("main")
    }));
    facts.remotes.clear();
    let found = attention(&facts);
    assert!(found.contains(&Attention::NoRemote));
    assert!(
        !found
            .iter()
            .any(|a| matches!(a, Attention::NeverPushed { .. }))
    );
}

#[test]
fn detached_is_only_flagged_outside_an_operation() {
    let mut facts = clean();
    facts.status.head.branch = None;
    assert!(attention(&facts).contains(&Attention::Detached));
    facts.markers.rebase = Some(RebaseProgress { step: 1, total: 1 });
    assert!(!attention(&facts).contains(&Attention::Detached));
}

#[test]
fn the_fleet_puts_urgent_first_then_by_name() {
    let mut urgent = clean();
    urgent.markers.merge = true;
    let mut work = clean();
    work.status.entries = vec![changed("a", Change::Modified, Change::Unmodified)];
    let calm = clean();
    let order = fleet_order([
        ("b-calm", Some(&calm)),
        ("c-work", Some(&work)),
        ("d-unread", None),
        ("a-urgent", Some(&urgent)),
        ("a-calm", Some(&calm)),
    ]);
    assert_eq!(
        order,
        ["a-urgent", "c-work", "a-calm", "b-calm", "d-unread"]
    );
    assert_eq!(attention(&work)[0].level(), Level::Work);
}

// ---------------------------------------------------------------------------------------------
// The reading machine: one case per row of docs/model.md §3, "A repo's reading"

fn snapshot(n: i64) -> Snapshot {
    Snapshot {
        facts: clean(),
        read_at: Timestamp(n),
    }
}

fn read(n: i64, stale: bool) -> Reading {
    Reading::Read {
        snapshot: Arc::new(snapshot(n)),
        stale,
    }
}

#[test]
fn the_reading_follows_its_table() {
    use ReadingEffect as Do;
    use ReadingEvent as E;
    let reading = |again| Reading::Reading {
        previous: None,
        again,
    };
    let cases: Vec<(Reading, ReadingEvent, Reading, Option<ReadingEffect>)> = vec![
        // Unread → the scan finds it → Reading, read it.
        (Reading::Unread, E::Found, reading(false), Some(Do::Read)),
        // Reading → the reading arrives → Read.
        (
            reading(false),
            E::Arrived(Ok(Arc::new(snapshot(1)))),
            read(1, false),
            None,
        ),
        // Reading → reading fails → Unreadable.
        (
            reading(false),
            E::Arrived(Err("boom".into())),
            Reading::Unreadable {
                error: "boom".into(),
                stale: false,
            },
            None,
        ),
        // Read → a file event → stale, wait for quiet.
        (
            read(1, false),
            E::Changed,
            read(1, true),
            Some(Do::AwaitQuiet),
        ),
        // Read (stale) → quiet → Reading, keeping the old snapshot.
        (
            read(1, true),
            E::Quiet,
            Reading::Reading {
                previous: Some(Arc::new(snapshot(1))),
                again: false,
            },
            Some(Do::Read),
        ),
        // Reading → a file event → read again when this one ends.
        (reading(false), E::Changed, reading(true), None),
        (
            reading(true),
            E::Arrived(Ok(Arc::new(snapshot(2)))),
            Reading::Reading {
                previous: Some(Arc::new(snapshot(2))),
                again: false,
            },
            Some(Do::Read),
        ),
        // Any → the folder disappears → Gone.
        (read(1, false), E::Vanished, Reading::Gone, None),
        (reading(true), E::Vanished, Reading::Gone, None),
        // Decided: nothing happens.
        (read(1, false), E::Quiet, read(1, false), None),
        (
            read(1, false),
            E::Arrived(Ok(Arc::new(snapshot(9)))),
            read(1, false),
            None,
        ),
        (reading(false), E::Refresh, reading(false), None),
        (read(1, false), E::Found, read(1, false), None),
    ];
    for (from, event, to, effect) in cases {
        let label = format!("{from:?} + {event:?}");
        assert_eq!(from.on(event), (to, effect), "{label}");
    }
}

#[test]
fn a_re_read_keeps_showing_the_previous_snapshot() {
    let (reading, _) = read(1, true).on(ReadingEvent::Quiet);
    assert_eq!(reading.snapshot().map(|s| s.read_at), Some(Timestamp(1)));
    assert!(reading.is_busy());
}

#[test]
fn concerns_follow_attention() {
    use crate::fleet::{Concern, concerns};
    assert!(concerns(&clean()).is_empty());
    let mut facts = clean();
    facts.markers.merge = true;
    facts.status.entries = vec![changed("a", Change::Modified, Change::Unmodified)];
    facts.stashes = vec![Stash {
        index: 0,
        commit: CommitId::new(OID),
        created: Timestamp(0),
        message: "x".into(),
    }];
    facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts {
        ahead: 0,
        behind: 2,
    };
    assert_eq!(
        concerns(&facts),
        [
            Concern::HalfDone,
            Concern::OnlyHere,
            Concern::Behind,
            Concern::Stashed
        ]
    );
}

#[test]
fn a_diverged_branch_is_both_only_here_and_behind() {
    use crate::fleet::{Concern, concerns};
    let mut facts = clean();
    facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts {
        ahead: 1,
        behind: 1,
    };
    assert_eq!(concerns(&facts), [Concern::OnlyHere, Concern::Behind]);
}

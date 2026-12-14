use git_cli::prelude::*;

use super::*;
use crate::fleet::RepoKey;
use crate::repo::tests::clean;
use crate::settings::Settings;

const PIN: &str = "refs/canopy/undo/1";

#[test]
fn a_conflicted_operation_can_only_be_aborted() {
    let mut facts = clean();
    facts.markers.merge = true;
    facts.status.entries = vec![FileEntry::Conflicted {
        path: FilePath::new("a"),
        conflict: Conflict::BothModified,
    }];
    assert_eq!(operation_offers(&facts), [Offer::Abort(Operation::Merging)]);
    facts.status.entries.clear();
    assert_eq!(
        operation_offers(&facts),
        [
            Offer::Continue(Operation::Merging),
            Offer::Abort(Operation::Merging)
        ]
    );
}

#[test]
fn the_current_branch_pulls_when_behind_and_pushes_when_ahead() {
    let mut facts = clean();
    let settings = Settings::default();
    let key = RepoKey::new("r");
    let set = |facts: &mut RepoFacts, ahead, behind| {
        facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts { ahead, behind };
    };
    set(&mut facts, 0, 2);
    assert_eq!(
        branch_offers(&settings, &key, &facts, &facts.branches[0].clone()),
        [Offer::Pull]
    );
    set(&mut facts, 1, 0);
    let offers = branch_offers(&settings, &key, &facts, &facts.branches[0].clone());
    assert!(matches!(
        &offers[..],
        [Offer::Push {
            set_upstream: false,
            ..
        }]
    ));
}

#[test]
fn a_diverged_branch_offers_rebase_and_force_push_unless_protected() {
    let mut facts = clean();
    let key = RepoKey::new("r");
    facts.branches[0].upstream.as_mut().unwrap().track = Track::Counts {
        ahead: 1,
        behind: 1,
    };
    facts.remote_branches = vec![RemoteBranch {
        remote: RemoteName::new("origin"),
        name: BranchName::new("main"),
        commit: CommitId::new("f".repeat(40)),
    }];
    let protected = branch_offers(
        &Settings::default(),
        &key,
        &facts,
        &facts.branches[0].clone(),
    );
    assert_eq!(
        protected,
        [Offer::PullRebase],
        "main is protected: no force push"
    );
    let mut settings = Settings::default();
    settings.protected_branches.clear();
    let offers = branch_offers(&settings, &key, &facts, &facts.branches[0].clone());
    let force = offers
        .iter()
        .find(|o| matches!(o, Offer::ForcePush { .. }))
        .unwrap();
    assert!(force.destructive());
    let undo = force.undo(&Before::default()).unwrap();
    assert_eq!(
        undo.steps()[0].command.argv(),
        [
            "push",
            "--force-with-lease",
            "origin",
            &format!("{}:refs/heads/main", "f".repeat(40))
        ]
    );
}

#[test]
fn deleting_main_needs_a_second_confirmation_and_undoes() {
    let mut facts = clean();
    facts.branches[0].is_head = false;
    let offers = branch_offers(
        &Settings::default(),
        &RepoKey::new("r"),
        &facts,
        &facts.branches[0].clone(),
    );
    let delete = offers
        .iter()
        .find(|o| matches!(o, Offer::DeleteBranch { .. }))
        .unwrap();
    assert!(delete.destructive() && delete.needs_second_confirmation());
    let undo = delete.undo(&Before::default()).unwrap();
    assert_eq!(undo.steps()[0].command.argv()[0], "branch");
}

#[test]
fn a_dropped_stash_undoes_by_storing_its_commit() {
    let stash = Stash {
        index: 2,
        commit: CommitId::new("0123456789abcdef0123456789abcdef01234567"),
        created: Timestamp(0),
        message: "idea".into(),
    };
    let drop = stash_offers(&clean(), &stash)
        .into_iter()
        .find(|o| o.destructive())
        .unwrap();
    assert_eq!(
        drop.steps(PIN)[0].command.argv(),
        ["stash", "drop", "stash@{2}"]
    );
    assert_eq!(
        drop.undo(&Before::default()).unwrap().steps()[0]
            .command
            .argv(),
        [
            "stash",
            "store",
            "--message=idea",
            "0123456789abcdef0123456789abcdef01234567"
        ]
    );
}

#[test]
fn discarding_keeps_the_changes_under_the_pin() {
    let offer = Offer::Discard {
        paths: vec![FilePath::new("a.txt")],
        untracked: false,
    };
    let steps: Vec<Vec<String>> = offer.steps(PIN).iter().map(|s| s.command.argv()).collect();
    assert_eq!(steps[0][..2], ["stash", "push"]);
    assert_eq!(steps[1], ["update-ref", PIN, "stash@{0}"]);
    assert_eq!(steps[2], ["stash", "drop", "stash@{0}"]);
    let before = Before {
        pin: PIN.into(),
        ..Before::default()
    };
    let undo = offer.undo(&before).unwrap();
    assert_eq!(undo.pin(), Some(PIN));
    let argv: Vec<Vec<String>> = undo.steps().iter().map(|s| s.command.argv()).collect();
    assert_eq!(
        argv[0],
        [
            "restore",
            &format!("--source={PIN}^2"),
            "--staged",
            "--worktree",
            "--",
            "a.txt"
        ]
    );
    assert_eq!(
        argv[1],
        [
            "restore",
            &format!("--source={PIN}"),
            "--worktree",
            "--",
            "a.txt"
        ]
    );
    let all = Offer::Discard {
        paths: Vec::new(),
        untracked: false,
    };
    let undo_all = all.undo(&before).unwrap().steps();
    assert_eq!(
        undo_all[0].command.argv(),
        ["stash", "apply", "--index", PIN]
    );
}

#[test]
fn undoing_a_move_waits_for_nothing_to_have_happened_since() {
    let facts = clean();
    let head = facts.status.head.commit.clone();
    let restore = Restore::MoveHead {
        to: CommitId::new("e".repeat(40)),
        saved: None,
    };
    assert!(restore.applies(&facts, head.as_ref()));
    let elsewhere = CommitId::new("d".repeat(40));
    assert!(
        !restore.applies(&facts, Some(&elsewhere)),
        "HEAD moved since: undo would lose it"
    );
}

#[test]
fn every_restore_round_trips_through_json() {
    let restores = [
        Restore::StoreStash {
            commit: CommitId::new("a".repeat(40)),
            message: "m".into(),
        },
        Restore::MoveHead {
            to: CommitId::new("b".repeat(40)),
            saved: Some(PIN.into()),
        },
        Restore::AddRemote {
            name: RemoteName::new("origin"),
            url: "u".into(),
        },
    ];
    for r in restores {
        let text = serde_json::to_string(&r).unwrap();
        assert_eq!(serde_json::from_str::<Restore>(&text).unwrap(), r);
    }
}

#[test]
fn forms_refuse_taken_and_invalid_names() {
    let facts = clean();
    let main = BranchName::new("main");
    assert_eq!(
        rename_branch(&facts, &main, "main"),
        Err(FormError::Taken {
            what: "branch",
            name: "main".into()
        })
    );
    assert!(matches!(
        rename_branch(&facts, &main, "a b"),
        Err(FormError::Invalid { .. })
    ));
    assert!(matches!(
        add_remote(&facts, "origin", "x"),
        Err(FormError::Taken { .. })
    ));
    assert_eq!(clone_folder_for("git@github.com:me/canopy.git"), "canopy");
    assert_eq!(clone_folder_for("/Users/me/Developer/thing/"), "thing");
    assert!(matches!(
        clone_repo("x", "../out", |_| false),
        Err(FormError::Invalid { .. })
    ));
    assert!(matches!(
        init_repo("new", |_| true),
        Err(FormError::Taken { .. })
    ));
}

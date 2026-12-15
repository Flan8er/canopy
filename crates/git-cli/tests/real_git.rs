//! Every reading command against real git, in throwaway repositories. Catches format strings and
//! parsers that only agree with hand-written samples.

use std::path::{Path, PathBuf};
use std::process::Command as Process;

use git_cli::prelude::*;

/// A throwaway folder, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("git-cli-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Git, isolated from the machine's own configuration, with fixed names and dates.
const ENV: &[(&str, &str)] = &[
    ("GIT_CONFIG_GLOBAL", "/dev/null"),
    ("GIT_CONFIG_NOSYSTEM", "1"),
    ("GIT_AUTHOR_NAME", "Test"),
    ("GIT_AUTHOR_EMAIL", "test@example.com"),
    ("GIT_COMMITTER_NAME", "Test"),
    ("GIT_COMMITTER_EMAIL", "test@example.com"),
    ("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z"),
    ("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z"),
];

fn git() -> Git {
    ENV.iter().fold(Git::new(), |g, (k, v)| g.env(*k, *v))
}

/// Runs a setup command that Canopy doesn't model.
fn sh(dir: &Path, args: &[&str]) -> String {
    let out = Process::new("git")
        .arg("-C")
        .arg(dir)
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "advice.detachedHead=false",
        ])
        .args(args)
        .envs(ENV.iter().copied())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn write(dir: &Path, file: &str, text: &str) {
    std::fs::write(dir.join(file), text).unwrap();
}

/// A repo with an upstream ("origin", a bare repo beside it), one commit pushed.
fn repo_with_remote(scratch: &Scratch) -> (PathBuf, PathBuf) {
    let origin = scratch.0.join("origin.git");
    let repo = scratch.0.join("repo");
    std::fs::create_dir_all(&origin).unwrap();
    std::fs::create_dir_all(&repo).unwrap();
    sh(&origin, &["init", "-q", "--bare"]);
    sh(&repo, &["init", "-q"]);
    write(&repo, "a.txt", "one\n");
    sh(&repo, &["add", "a.txt"]);
    sh(&repo, &["commit", "-q", "-m", "First"]);
    sh(
        &repo,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    sh(&repo, &["push", "-q", "-u", "origin", "main"]);
    (repo, origin)
}

#[test]
fn top_level_finds_the_folders() {
    let scratch = Scratch::new("top");
    let (repo, _) = repo_with_remote(&scratch);
    std::fs::create_dir_all(repo.join("sub")).unwrap();
    let dirs = git().read(&repo.join("sub"), TopLevel::default()).unwrap();
    assert_eq!(
        dirs.top.canonicalize().unwrap(),
        repo.canonicalize().unwrap()
    );
    assert!(dirs.git_dir.ends_with(".git"));
    assert!(!dirs.is_linked_worktree());
}

#[test]
fn status_reads_ahead_behind_and_every_kind_of_change() {
    let scratch = Scratch::new("status");
    let (repo, origin) = repo_with_remote(&scratch);

    // Behind by one: another clone pushes, then we fetch.
    let other = scratch.0.join("other");
    sh(
        &scratch.0,
        &[
            "clone",
            "-q",
            origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    write(&other, "b.txt", "from elsewhere\n");
    sh(&other, &["add", "b.txt"]);
    sh(&other, &["commit", "-q", "-m", "Elsewhere"]);
    sh(&other, &["push", "-q"]);
    sh(&repo, &["fetch", "-q"]);

    // Ahead by two.
    for n in 0..2 {
        write(&repo, &format!("local{n}.txt"), "x\n");
        sh(&repo, &["add", "."]);
        sh(&repo, &["commit", "-q", "-m", &format!("Local {n}")]);
    }

    // A staged rename, an unstaged edit, a new file with a space in its name.
    sh(&repo, &["mv", "local0.txt", "renamed.txt"]);
    write(&repo, "a.txt", "one\ntwo\n");
    write(&repo, "new file.txt", "new\n");

    let report = git().read(&repo, Status::default()).unwrap();
    assert_eq!(report.head.branch, Some(BranchName::new("main")));
    assert_eq!(report.head.upstream.as_deref(), Some("origin/main"));
    assert_eq!(report.head.ahead_behind, Some((2, 1)));
    assert!(report.entries.contains(&FileEntry::Changed {
        path: FilePath::new("renamed.txt"),
        staged: Change::Renamed,
        unstaged: Change::Unmodified,
        from: Some(FilePath::new("local0.txt")),
        submodule: false,
    }));
    assert!(report.entries.contains(&FileEntry::Changed {
        path: FilePath::new("a.txt"),
        staged: Change::Unmodified,
        unstaged: Change::Modified,
        from: None,
        submodule: false,
    }));
    assert!(report.entries.contains(&FileEntry::Untracked {
        path: FilePath::new("new file.txt")
    }));
}

#[test]
fn status_reads_a_conflict() {
    let scratch = Scratch::new("conflict");
    let (repo, _) = repo_with_remote(&scratch);
    sh(&repo, &["switch", "-q", "-c", "side"]);
    write(&repo, "a.txt", "side\n");
    sh(&repo, &["commit", "-q", "-am", "Side"]);
    sh(&repo, &["switch", "-q", "main"]);
    write(&repo, "a.txt", "main\n");
    sh(&repo, &["commit", "-q", "-am", "Main"]);
    let merge = Process::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["merge", "side"])
        .envs(ENV.iter().copied())
        .output()
        .unwrap();
    assert!(!merge.status.success(), "the merge should conflict");

    let report = git().read(&repo, Status::default()).unwrap();
    assert_eq!(
        report.entries,
        [FileEntry::Conflicted {
            path: FilePath::new("a.txt"),
            conflict: Conflict::BothModified
        }]
    );
}

#[test]
fn status_reads_a_new_repository() {
    let scratch = Scratch::new("new");
    sh(&scratch.0, &["init", "-q"]);
    let report = git().read(&scratch.0, Status::default()).unwrap();
    assert_eq!(report.head.commit, None);
    assert_eq!(report.head.branch, Some(BranchName::new("main")));
}

#[test]
fn branch_list_reads_upstreams_and_a_gone_one() {
    let scratch = Scratch::new("branches");
    let (repo, _) = repo_with_remote(&scratch);
    sh(&repo, &["switch", "-q", "-c", "feature"]);
    sh(&repo, &["push", "-q", "-u", "origin", "feature"]);
    sh(&repo, &["push", "-q", "origin", "--delete", "feature"]);
    sh(&repo, &["fetch", "-q", "--prune"]);
    sh(&repo, &["switch", "-q", "-c", "local-only"]);

    let branches = git().read(&repo, BranchList::default()).unwrap();
    let by_name = |n: &str| branches.iter().find(|b| b.name.as_str() == n).unwrap();
    assert_eq!(
        by_name("main").upstream.as_ref().unwrap().track,
        Track::Counts {
            ahead: 0,
            behind: 0
        }
    );
    assert_eq!(
        by_name("main").upstream.as_ref().unwrap().name,
        RefName::new("refs/remotes/origin/main")
    );
    assert_eq!(
        by_name("feature").upstream.as_ref().unwrap().track,
        Track::Gone
    );
    assert_eq!(by_name("local-only").upstream, None);
    assert!(by_name("local-only").is_head);
    assert_eq!(by_name("main").subject, "First");
    assert_eq!(by_name("main").committed, Timestamp(1_767_225_600));
}

#[test]
fn stash_list_reads_stashes() {
    let scratch = Scratch::new("stash");
    let (repo, _) = repo_with_remote(&scratch);
    assert!(git().read(&repo, StashList::default()).unwrap().is_empty());
    write(&repo, "a.txt", "changed\n");
    sh(&repo, &["stash", "push", "-q", "-m", "before lunch"]);
    write(&repo, "a.txt", "changed again\n");
    sh(&repo, &["stash", "push", "-q"]);

    let stashes = git().read(&repo, StashList::default()).unwrap();
    assert_eq!(stashes.len(), 2);
    assert_eq!(stashes[0].index, 0);
    assert_eq!(stashes[1].message, "On main: before lunch");
}

#[test]
fn worktree_list_reads_linked_worktrees() {
    let scratch = Scratch::new("worktree");
    let (repo, _) = repo_with_remote(&scratch);
    let linked = scratch.0.join("linked");
    sh(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "fix",
            linked.to_str().unwrap(),
        ],
    );

    let worktrees = git().read(&repo, WorktreeList::default()).unwrap();
    assert_eq!(worktrees.len(), 2);
    assert_eq!(worktrees[0].branch, Some(BranchName::new("main")));
    assert_eq!(worktrees[1].branch, Some(BranchName::new("fix")));
    assert!(
        git()
            .read(&linked, TopLevel::default())
            .unwrap()
            .is_linked_worktree()
    );
}

#[test]
fn head_commit_reads_the_newest_commit() {
    let scratch = Scratch::new("log");
    let (repo, _) = repo_with_remote(&scratch);
    let commit = git().read(&repo, HeadCommit::default()).unwrap();
    assert_eq!(commit.subject, "First");
    assert_eq!(commit.author, "Test");
    assert_eq!(commit.committed, Timestamp(1_767_225_600));
}

#[test]
fn fetch_prunes_gone_branches() {
    let scratch = Scratch::new("fetch");
    let (repo, _) = repo_with_remote(&scratch);
    sh(&repo, &["push", "-q", "origin", "main:extra"]);
    sh(&repo, &["fetch", "-q"]);
    sh(&repo, &["push", "-q", "origin", "--delete", "extra"]);
    git()
        .run(
            &repo,
            &Fetch {
                prune: true,
                remote: Some(RemoteName::new("origin")),
                ..Default::default()
            }
            .into(),
        )
        .unwrap();
    assert!(!sh(&repo, &["branch", "-r"]).contains("origin/extra"));
}

#[test]
fn a_failure_keeps_git_s_reason() {
    let scratch = Scratch::new("fail");
    let err = git().read(&scratch.0, Status::default()).unwrap_err();
    assert!(
        matches!(
            err,
            GitError::Failed {
                code: Some(128),
                ..
            }
        ),
        "{err:?}"
    );
    assert!(
        err.reason().contains("not a git repository"),
        "{}",
        err.reason()
    );
}

#[test]
fn read_repo_reads_everything_and_the_rebase_markers() {
    let scratch = Scratch::new("read-repo");
    let (repo, _) = repo_with_remote(&scratch);
    // Three commits on a side branch, each conflicting with main: the rebase stops on the first.
    sh(&repo, &["switch", "-q", "-c", "side"]);
    for n in 0..3 {
        write(&repo, "a.txt", &format!("side {n}\n"));
        sh(&repo, &["commit", "-q", "-am", &format!("Side {n}")]);
    }
    sh(&repo, &["switch", "-q", "main"]);
    write(&repo, "a.txt", "main\n");
    sh(&repo, &["commit", "-q", "-am", "Main"]);
    sh(&repo, &["switch", "-q", "side"]);
    let rebase = Process::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["rebase", "main"])
        .envs(ENV.iter().copied())
        .output()
        .unwrap();
    assert!(
        !rebase.status.success(),
        "the rebase should stop on a conflict"
    );

    let facts = read_repo(&git(), &repo).unwrap();
    assert_eq!(
        facts.markers.rebase,
        Some(RebaseProgress { step: 1, total: 3 })
    );
    assert!(!facts.markers.merge);
    assert_eq!(facts.status.head.branch, None, "a rebase detaches HEAD");
    assert_eq!(facts.branches.len(), 2);
    assert_eq!(facts.worktrees.len(), 1);
    let names: Vec<&RemoteName> = facts.remotes.iter().map(|r| &r.name).collect();
    assert_eq!(names, [&RemoteName::new("origin")]);
}

/// A file with two changes far apart: two hunks.
fn two_hunk_change(repo: &Path) {
    let lines: Vec<String> = (1..=30).map(|n| format!("line {n}")).collect();
    write(repo, "long.txt", &(lines.join("\n") + "\n"));
    sh(repo, &["add", "long.txt"]);
    sh(repo, &["commit", "-q", "-m", "Long"]);
    let mut changed = lines.clone();
    changed[1] = "line 2 changed".into();
    changed[27] = "line 28 changed".into();
    write(repo, "long.txt", &(changed.join("\n") + "\n"));
}

#[test]
fn one_hunk_stages_and_unstages_on_its_own() {
    let scratch = Scratch::new("hunks");
    let (repo, _) = repo_with_remote(&scratch);
    two_hunk_change(&repo);

    let unstaged = git()
        .read(
            &repo,
            Diff {
                paths: vec![FilePath::new("long.txt")],
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(unstaged.len(), 1);
    assert_eq!(unstaged[0].hunks.len(), 2);
    assert_eq!(unstaged[0].counts(), (2, 2));

    // Stage the second hunk only.
    let patch = unstaged[0].patch_for(1).unwrap();
    git()
        .run_with_input(
            &repo,
            &ApplyPatch {
                cached: true,
                reverse: false,
            }
            .into(),
            Some(&patch),
        )
        .unwrap();
    let staged = git()
        .read(
            &repo,
            Diff {
                cached: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(staged[0].hunks.len(), 1);
    assert!(
        staged[0].hunks[0]
            .lines
            .iter()
            .any(|l| l.text == "line 28 changed")
    );
    let status = git().read(&repo, Status::default()).unwrap();
    assert!(matches!(
        &status.entries[0],
        FileEntry::Changed {
            staged: Change::Modified,
            unstaged: Change::Modified,
            ..
        }
    ));

    // And unstage it again.
    let patch = staged[0].patch_for(0).unwrap();
    git()
        .run_with_input(
            &repo,
            &ApplyPatch {
                cached: true,
                reverse: true,
            }
            .into(),
            Some(&patch),
        )
        .unwrap();
    assert!(
        git()
            .read(
                &repo,
                Diff {
                    cached: true,
                    ..Default::default()
                }
            )
            .unwrap()
            .is_empty()
    );
}

#[test]
fn stage_unstage_commit_and_log() {
    let scratch = Scratch::new("commit");
    let (repo, _) = repo_with_remote(&scratch);
    write(&repo, "a.txt", "one\ntwo\n");
    write(&repo, "new file.txt", "new\n");
    git()
        .run(
            &repo,
            &Stage {
                all: true,
                ..Default::default()
            }
            .into(),
        )
        .unwrap();
    git()
        .run(
            &repo,
            &Unstage {
                paths: vec![FilePath::new("new file.txt")],
            }
            .into(),
        )
        .unwrap();
    let status = git().read(&repo, Status::default()).unwrap();
    assert!(status.entries.contains(&FileEntry::Untracked {
        path: FilePath::new("new file.txt")
    }));

    git()
        .run_with_input(
            &repo,
            &Commit::default().into(),
            Some("Change a\n\nWith a body.\n"),
        )
        .unwrap();
    let log = git()
        .read(
            &repo,
            Log {
                max_count: Some(5),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].subject, "Change a");
    assert!(log[0].refs.iter().any(|r| r == "HEAD -> main"));
    assert!(log[1].refs.iter().any(|r| r == "origin/main"));
    assert_eq!(log[0].parents, [log[1].id.clone()]);
}

#[test]
fn a_new_repository_unstages_with_rm_cached() {
    let scratch = Scratch::new("unstage-new");
    sh(&scratch.0, &["init", "-q"]);
    write(&scratch.0, "first.txt", "x\n");
    git()
        .run(
            &scratch.0,
            &Stage {
                paths: vec![FilePath::new("first.txt")],
                ..Default::default()
            }
            .into(),
        )
        .unwrap();
    let new_file = git()
        .read(
            &scratch.0,
            Diff {
                cached: true,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(new_file[0].path, FilePath::new("first.txt"));
    git()
        .run(
            &scratch.0,
            &UnstageNew {
                paths: vec![FilePath::new("first.txt")],
            }
            .into(),
        )
        .unwrap();
    let status = git().read(&scratch.0, Status::default()).unwrap();
    assert_eq!(
        status.entries,
        [FileEntry::Untracked {
            path: FilePath::new("first.txt")
        }]
    );
}

/// Saving keeps a copy of every change (untracked files included) under the pin, and leaves the
/// folder, the index and the stash list exactly as they were.
#[test]
fn save_changes_keeps_a_copy_and_changes_nothing() {
    let scratch = Scratch::new("save");
    let (repo, _) = repo_with_remote(&scratch);
    write(&repo, "a.txt", "staged\n");
    sh(&repo, &["add", "a.txt"]);
    write(&repo, "a.txt", "staged and then edited\n");
    write(&repo, "new.txt", "untracked\n");
    let status = |repo: &Path| sh(repo, &["status", "--porcelain"]);
    let before = (status(&repo), sh(&repo, &["diff", "--cached"]), sh(&repo, &["stash", "list"]));

    let pin = "refs/canopy/undo/test";
    let (ran, saved) = save_changes(&git(), &repo, pin);
    assert!(ran.iter().all(|(_, r)| r.is_ok()), "{ran:?}");
    let saved = saved.expect("there were changes to save");

    let after = (status(&repo), sh(&repo, &["diff", "--cached"]), sh(&repo, &["stash", "list"]));
    assert_eq!(after, before, "saving changed the folder, the index or the stash list");
    assert_eq!(sh(&repo, &["rev-parse", pin]).trim(), saved.as_str());
    let kept = sh(&repo, &["show", &format!("{pin}^3:new.txt")]);
    assert_eq!(kept, "untracked\n", "the untracked file is kept too");

    // Nothing to save: nothing pinned.
    sh(&repo, &["stash", "push", "--include-untracked"]);
    let (_, none) = save_changes(&git(), &repo, "refs/canopy/undo/none");
    assert_eq!(none, None);
}

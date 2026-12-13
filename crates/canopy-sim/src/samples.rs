//! Sample repositories in every state Canopy shows, for developing and checking the UI in the
//! dev container (never on real repositories). Made with the simulation's own world, so a
//! sample is exactly what the simulation can produce.
//!
//! ```text
//! cargo run -p canopy-sim -- samples ~/samples
//! ```

use std::path::Path;

use crate::world::World;

/// Builds every sample under `root` (which must not exist yet). Returns their folders.
pub fn build(root: &Path) -> Vec<String> {
    let mut w = World::empty(root);
    let mut made = Vec::new();
    let mut make =
        |w: &mut World, folder: &str, remote: bool, steps: &dyn Fn(&mut World, &Path)| {
            let i = w.add_repo(folder, remote);
            let path = w.repos[i].path.clone();
            steps(w, &path);
            made.push(folder.to_owned());
        };

    make(&mut w, "clean", true, &|_, _| {});
    make(&mut w, "work/uncommitted", true, &|w, p| {
        w.write(p, "a.txt", "a.txt\nedited\n");
        w.write(p, "b.txt", "b.txt\nstaged\n");
        w.ok(p, &["add", "b.txt"]);
        w.write(p, "todo.txt", "new\n");
    });
    make(&mut w, "work/ahead", true, &|w, p| {
        for n in 0..2 {
            commit(w, p, "a.txt", &format!("local {n}"));
        }
    });
    make(&mut w, "work/behind", true, &|w, p| {
        push_elsewhere(w, p, 3);
        w.ok(p, &["fetch", "-q"]);
    });
    make(&mut w, "work/diverged", true, &|w, p| {
        push_elsewhere(w, p, 1);
        w.ok(p, &["fetch", "-q"]);
        commit(w, p, "b.txt", "mine");
    });
    make(&mut w, "work/rebasing", true, &|w, p| {
        w.ok(p, &["switch", "-q", "-c", "feature"]);
        for n in 0..3 {
            commit(w, p, "a.txt", &format!("feature {n}"));
        }
        w.ok(p, &["switch", "-q", "main"]);
        commit(w, p, "a.txt", "main");
        w.ok(p, &["switch", "-q", "feature"]);
        let _ = w.sh(p, &["rebase", "main"]);
    });
    make(&mut w, "work/merging", true, &|w, p| {
        w.ok(p, &["switch", "-q", "-c", "other"]);
        commit(w, p, "b.txt", "other");
        w.ok(p, &["switch", "-q", "main"]);
        commit(w, p, "b.txt", "main");
        let _ = w.sh(p, &["merge", "other"]);
    });
    make(&mut w, "work/cherry-picking", true, &|w, p| {
        w.ok(p, &["switch", "-q", "-c", "fix"]);
        commit(w, p, "src/c.txt", "fix");
        w.ok(p, &["switch", "-q", "main"]);
        commit(w, p, "src/c.txt", "main");
        let _ = w.sh(p, &["cherry-pick", "fix"]);
    });
    make(&mut w, "stashes", true, &|w, p| {
        for n in 0..3 {
            w.write(p, "a.txt", &format!("a.txt\nstashed {n}\n"));
            w.ok(p, &["stash", "push", "-q", "-m", &format!("idea {n}")]);
        }
    });
    make(&mut w, "local-only", false, &|w, p| {
        w.ok(p, &["switch", "-q", "-c", "experiment"]);
        commit(w, p, "a.txt", "experiment");
    });
    make(&mut w, "detached", true, &|w, p| {
        commit(w, p, "a.txt", "second");
        w.ok(p, &["switch", "-q", "--detach", "HEAD~1"]);
    });
    make(&mut w, "gone-upstream", true, &|w, p| {
        w.ok(p, &["switch", "-q", "-c", "finished-feature"]);
        commit(w, p, "a.txt", "feature");
        w.ok(p, &["push", "-q", "-u", "origin", "finished-feature"]);
        w.ok(p, &["push", "-q", "origin", "--delete", "finished-feature"]);
        w.ok(p, &["fetch", "-q", "--prune"]);
    });
    make(&mut w, "worktrees", true, &|w, p| {
        let lost = w.base.join("lost-worktree");
        w.ok(
            p,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "spike",
                lost.to_str().unwrap(),
            ],
        );
        let _ = std::fs::remove_dir_all(&lost);
    });
    make(&mut w, "archive/old-project", true, &|w, p| {
        w.clock -= 400 * 86_400;
        commit(w, p, "a.txt", "long ago");
        w.ok(p, &["push", "-q"]);
        w.clock += 400 * 86_400;
    });

    std::mem::forget(w); // the samples are meant to stay
    made
}

fn commit(w: &mut World, repo: &Path, file: &str, text: &str) {
    w.clock += 3_600;
    let old = std::fs::read_to_string(repo.join(file)).unwrap_or_default();
    w.write(repo, file, &format!("{old}{text}\n"));
    w.ok(
        repo,
        &["commit", "-q", "-am", &format!("Change {file}: {text}")],
    );
}

/// Someone else pushes `n` commits to the repository's remote.
fn push_elsewhere(w: &mut World, repo: &Path, n: u32) {
    let elsewhere = w
        .repos
        .iter()
        .find(|r| r.path == repo)
        .and_then(|r| r.elsewhere.clone())
        .expect("a remote");
    w.ok(&elsewhere, &["pull", "-q", "--ff-only"]);
    for i in 0..n {
        commit(w, &elsewhere, "src/c.txt", &format!("elsewhere {i}"));
    }
    w.ok(&elsewhere, &["push", "-q"]);
}

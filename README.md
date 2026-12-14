<p align="center"><img src="assets/icon-1024.png" width="128" alt="Canopy's icon"></p>

# Canopy

> A native desktop app for everyone with a folder full of git repositories. See at a glance which
> ones hold uncommitted, unpushed or half-finished work, then stage hunks, commit, branch, stash,
> pull and push, with undo, without opening a terminal. Built in Rust on GPUI.

## Why

If you keep many repositories under one folder (`~/Developer`, `~/src`, `~/code`), it's easy to
lose work: a branch that was never pushed, a stash from three weeks ago, a rebase you stopped
half-way and forgot. `git status` answers that for one repository at a time. Canopy answers it for
all of them at once, and then lets you fix it in place.

GitHub (or any remote) stays where your code lives. Canopy works on the local clones, running the
same `git` you already have, so nothing it does is different from what you'd type.

## What it does

**The fleet.** Every repository below the root, grouped by what needs attention: an operation
left half-done, conflicts, uncommitted changes, commits only on this machine, commits waiting
upstream, forgotten stashes, upstreams that no longer exist. Tiles at the top are filters; a
search field narrows by name. It updates live as files change, and can fetch in the background.
**Clone…** brings in a repository from a URL or a folder on disk; **New…** starts an empty one.

**One repository.** Opens as its own page, with tabs:

| Tab | What you can do |
|---|---|
| Overview | The working tree at a glance, what needs attention, the latest commit, this repository's own settings; add, rename, re-point or remove remotes |
| Changes | See every changed file's diff; stage, unstage or discard whole files or single hunks; stash; commit or amend; take ours or theirs in a conflict |
| History | Browse commits and their diffs; revert, cherry-pick, check out, reset to, branch from or tag one |
| Branches | Create, rename, switch, merge, rebase onto, push, publish, pull (or pull and rebase), force push with lease, delete, open as a worktree; check out or delete branches on the remote; push or delete tags |
| Stashes | See what each stash holds; apply, pop or drop it |
| Worktrees | Show, remove or prune worktrees |

The header opens the repository in your editor, a terminal, your file manager, or its remote's web
page.

A merge, rebase, cherry-pick or revert that's in progress shows a banner with **Continue** (once
nothing is conflicted) and **Abort**.

**Safe by default.** Anything that destroys work asks first, and protected branches (`main`,
`master`, `release/*` by default) ask twice; force push is never offered for them. Discards, drops,
deletes, resets, merges, rebases, amends and renames can be undone, even after a restart, for as
long as Settings keeps them. Canopy only offers what git will accept in the repository's current
state, and says plainly when git refuses.

**Nothing hidden.** Every git command Canopy runs is in the activity drawer at the bottom of the
window, with what it printed; a long one can be cancelled there. The log is kept on your computer
for 30 days (you choose), and Clear empties it.

**Settings** live in one file, edited from the Settings page or by hand: the root folder,
background fetching, protected branches (each of which a single repository can narrow), your
editor and terminal, and how long the log is kept.

## Install

On a Mac (macOS 15 or later):

```bash
scripts/bundle.sh                 # builds target/release/Canopy.app, with its icon, signed ad hoc
open target/release/Canopy.app
```

On Linux, the same script builds `target/release/canopy-<version>-linux-<arch>.tar.gz` with a
`.desktop` entry, icons and an install script, plus its SHA-256 checksum:

```bash
scripts/bundle.sh
tar -xzf target/release/canopy-*-linux-*.tar.gz && canopy-*/install.sh   # into ~/.local
```

Or run it straight from the source: `cargo run --release -p canopy` (add `--root <folder>` to look
somewhere other than `~/Developer` for this run only).

Windows isn't packaged yet. GPUI supports it, but it hasn't been built or tested there.

## How it's built

- **git, not a git library.** Every read and write runs the `git` binary, with its output parsed
  into types (`crates/git-cli`). Each command is declared once, as data, and its arguments are
  generated from that declaration, so what Canopy runs is always a real, inspectable git command.
- **A model with no UI.** What the facts mean (clean, changed, conflicted, in an operation; ahead,
  behind, diverged; what needs attention; what may be offered) is worked out in `canopy-core`,
  which does no I/O and is tested on its own.
- **A simulation that tries to break it.** `canopy-sim` drives real git in throwaway folders the
  way a person would: committing, branching, stashing, colliding with someone else's push, stopping
  a rebase half-way, and running Canopy's own actions. After every step it checks Canopy's reading
  against git's own plumbing. Failures are shrunk to the few steps that matter and replayed by every
  test run, and a set of deliberately planted bugs proves the checks can catch them.
- **Developed in a container.** The whole toolchain, including the app's window (over VNC), runs in
  a dev container, so the same environment works with Zed, VS Code, Docker or Apple's `container`.

## Develop

```bash
container/up.sh                                  # the dev container (Apple container, Docker or Podman)
zed ssh://vscode@localhost:2222/workspace        # or VS Code: "Reopen in Container"
open vnc://localhost:5901                        # the app's window, while it runs in the container
container/check.sh                               # (inside) proves the display works and Canopy starts
```

`container/README.md` explains the container. Try changes on sample repositories in every state,
never on real ones:

```bash
cargo run -p canopy-sim -- samples /tmp/samples/root
cargo run -p canopy -- --root /tmp/samples/root
```

## Test

```bash
cargo test --workspace                                # everything, including a short simulation
cargo test -p canopy-sim --features plants            # the simulation must catch every planted bug
SIM_SEEDS=100 SIM_STEPS=300 cargo test -p canopy-sim  # a longer simulation
```

A failure is saved in `crates/canopy-sim/regressions/`; commit it with the fix.

## Layout

| Path | What it is |
|---|---|
| `crates/git-cli/` | Git's commands as typed data, run through the git binary, with their output parsed into types; `read_repo` gathers every fact about one repository |
| `crates/canopy-core/` | The model: states, branch sync, attention, offers (what can be done, whether git may refuse it, how to undo it), settings and their levels. No UI, no I/O |
| `crates/canopy-sim/` | The simulation, its saved failures, and sample repositories for development |
| `crates/canopy/` | The app (GPUI): fleet, repository pages, settings |
| `scripts/bundle.sh` | Builds the Mac app or the Linux archive |
| `tools/icon/` | Draws the app icon (`swift tools/icon/make_icon.swift`) |
| `tools/window-check/` | A one-window GPUI app that `container/check.sh` uses |
| `container/`, `.devcontainer/` | The dev container: image, start script, checks and editor guides |
| `docs/model.md` | Owners, states, machines, levels and decisions |
| `docs/rules-log.md` | How the coding rules it was built under held up |

## Status

Early: the fleet and repository pages work; background jobs and sync with GitHub are next.

## License

MIT (`LICENSE`): use it, change it, ship it, for any purpose, keeping the notice. The bundled fonts
(IBM Plex, SIL Open Font License) and icons (Phosphor, MIT) keep their own licences, beside them in
`crates/canopy/assets/`.

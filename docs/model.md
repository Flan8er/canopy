# Canopy's model

What Canopy knows, who owns each piece, the states things move through, and where each part of the
code lives. Written before the code, as `~/Developer/RULES.md` asks ("Before writing code"), and
kept current with it.

## Scope

Daily use without the terminal (phases 1 to 3):

1. **Fleet view.** Every repo under the root folder, and what needs attention in each.
2. **Repo view.** History, diffs, staging (files and hunks), committing.
3. **Branches, stashes, worktrees and sync.** Create, switch, merge, delete; stash and apply;
   fetch, pull, push. Destructive commands can be undone.

Later: interactive rebase, bisect, the reflog as a general undo, and GitHub PR and CI status.

## 1. Owners (OWN-1)

**Git owns everything about a repo.** Canopy reads it fresh and keeps no copy: no database of
branches, commits or statuses. Canopy owns only what git has no place for:

```
Settings (Canopy)            the root folder, folders to skip, per-repo choices   → config.json
Undo journal (Canopy)        where refs pointed before each destructive command     → journal/
Activity (Canopy, memory)    the commands Canopy ran this session, with their output

Fleet                        the repos under the root folder                       (derived: a scan)
 └─ Repo                     one repository                                         (git: its .git)
     ├─ HEAD                 a branch, or a detached commit
     ├─ Branches             local branches, each with its upstream
     ├─ Remotes
     ├─ Working tree         staged, unstaged, untracked and conflicted files
     ├─ Operation            a merge, rebase, cherry-pick, revert or bisect under way, if any
     ├─ Stashes
     └─ Worktrees            other checkouts of the same repo
```

A **snapshot** is everything Canopy read from one repo at one moment (`RepoSnapshot`). It's a
reading, not a record: it's replaced whole by the next reading and never edited.

## 2. Derived, never stored (OWN-2, OWN-3)

Each question has one function, in `canopy-core`:

| Question | Function | Worked out from |
|---|---|---|
| What state is the repo in? | `repo_state` | The snapshot's operation and working tree |
| How does a branch stand against its upstream? | `branch_sync` | Ahead and behind counts, and whether the upstream exists |
| What needs my attention in this repo? | `attention` | The repo state, every branch's sync, stashes, worktrees |
| Which repos does the fleet view show first? | `fleet_order` | `attention`, then name |
| Is this repo's reading out of date? | `is_stale` | The reading's time, and file events since |

### Repo state (SM-2: derived)

| State | When |
|---|---|
| **Clean** | No changes, no operation under way |
| **Changed** | Staged, unstaged or untracked files; no conflicts |
| **Conflicted** | Unmerged files, outside an operation |
| **Merging**, **Rebasing (step *n* of *m*)**, **Cherry-picking**, **Reverting**, **Bisecting** | git's own markers in `.git` (`MERGE_HEAD`, `rebase-merge/`, …). Carries whether there are conflicts |

| From | Fact that changes | To |
|---|---|---|
| Clean | a file is edited, added or deleted | Changed |
| Changed | the last change is committed, stashed or discarded | Clean |
| Clean, Changed | a merge, rebase, cherry-pick or revert starts | that operation |
| an operation | it finishes or is aborted | Clean or Changed |
| an operation | a step stops on a conflict | the same operation, with conflicts |

### Branch sync (SM-2: derived)

| State | When |
|---|---|
| **Up to date** | 0 ahead, 0 behind |
| **Ahead (*n*)** | Commits to push |
| **Behind (*n*)** | Commits to pull |
| **Diverged (*a*, *b*)** | Both |
| **No upstream** | The branch tracks nothing (never pushed) |
| **Upstream gone** | It tracked a branch that no longer exists on the remote |

"Behind" is only as current as the last fetch. Each snapshot says when its remotes were last
fetched (`FETCH_HEAD`'s time), and the UI shows it.

## 3. Owned state machines (SM-1, SM-5)

These are records of something Canopy is doing; there are no facts to work them out from.

### A repo's reading

| From | Event | To | Does |
|---|---|---|---|
| Unread | the fleet scan finds it | Reading | read it |
| Reading | the reading arrives | Read(snapshot) | — |
| Reading | reading fails | Unreadable(error) | — |
| Read, Unreadable | a file event in the repo | Read/Unreadable, marked stale | wait for quiet (debounce), then read |
| Read (stale) | quiet for 300 ms | Reading (keeps showing the old snapshot) | read it |
| Reading | a file event | Reading, marked stale again | read again when this one ends |
| any | the repo's folder disappears | Gone | — |

Phase 1 has one interim piece: a repository's fetch is a small `FetchState` (idle, running,
failed) in the app's store. It becomes a job, below, with phase 3.

### A command Canopy runs (a job)

| From | Event | To |
|---|---|---|
| Queued | the repo has no other write under way | Running |
| Running | it exits 0 | Succeeded(output) |
| Running | it exits non-zero | Failed(error, output) |
| Running | the user cancels | Cancelled |
| Queued | the user cancels | Cancelled |

One write at a time per repo (git's own `index.lock` would refuse a second). Reads never take
git's optional locks (`--no-optional-locks`), so Canopy never gets in the way of git in a terminal.

### A destructive command, with undo

| From | Event | To | Does |
|---|---|---|---|
| — | the user asks (reset, delete branch, force push, discard, drop stash) | Confirming | show exactly what will be lost |
| Confirming | confirmed | Running | record every ref and the stash list in the undo journal first |
| Running | done | Done(undo available) | — |
| Done | the user undoes | Undoing | put the refs back |

## 4. Levels (HIER-3)

Settings on two levels, fleet and repo. The fleet's setting governs; a repo can only narrow it.

| Setting | Fleet | Repo | Combined |
|---|---|---|---|
| `auto_fetch` | on or off | can turn it off | on only if both are on |
| `protected_branches` | names (`main`, `release/*`) | more names | the union: protected if either says so. No force push, no delete without a second confirmation |
| `hidden` | folders to skip (`node_modules`, `target`, …) | a repo can be hidden | hidden if either says so |

Declared in `canopy-core`'s `INHERITED`, with one function each for the value on a repo, and a
test that fails on an undeclared one.

## 5. Crates and folders (REPO-1, REPO-3)

```
crates/
├── git-cli/        Git's commands as typed data (argv, preview), running them (Runner), and parsing
│                   their output into types. No UI. The one place git is run, and `read_repo`: every
│                   fact about one repository, gathered the same way for the app and the simulation.
├── canopy-core/    The model: snapshots, derived states, machines, settings, offers. Pure: no I/O,
│                   no UI. Depends on git-cli's types only.
├── canopy-sim/     The simulation, and the generator of sample repos for development. Real git, in
│                   temporary folders.
└── canopy/         The app (GPUI): runs effects, watches files, shows the views.
tools/window-check/ The dev container's display check.
```

Inside `canopy-core`, one folder per feature: `fleet/`, `repo/`, `branch/`, `jobs/`, `undo/`,
`settings/`.

## 6. Types (RS-1 to RS-3)

- **Newtypes:** `RepoPath`, `CommitId`, `BranchName`, `RemoteName`, `RefName`, `StashId`,
  `FilePath` (repo-relative).
- **Enums:** `RepoState`, `Operation`, `BranchSync`, `FileChange` (`Added`, `Modified`, `Deleted`,
  `Renamed`, `Copied`, `TypeChanged`, `Unmerged`), `Attention`.
- **Errors:** `GitError` (`NotFound`, `Spawn`, `Failed { argv, code, stderr }`, `TimedOut`,
  `Parse`, `Locked`), `ScanError`.

## 7. Simulation (section 8)

Git is the oracle. A run builds real repos from a seed (commits, branches, stashes, worktrees,
remotes, merges and rebases left half-done), and after every step compares Canopy's derived states
with what plain `git` says, read independently. Action kinds, invariants and planted bugs per
feature, in each feature's `sim.rs`.

## Decided

| # | Date | Question | Decision |
|---|---|---|---|
| 1 | 2026-12-13 | Scope of the first build | Phases 1 to 3: daily use without the terminal |
| 2 | 2026-12-13 | UI toolkit | GPUI |
| 3 | 2026-12-13 | Where development happens | The dev container (`container/`); the Mac app is built on the Mac |
| 4 | 2026-12-13 | How Canopy reads repos | The git binary, for reads and writes alike, parsed into types. Exact agreement with git, and git is the simulation's oracle. Reads use `--no-optional-locks` |
| 5 | 2026-12-13 | How git's commands are modelled | A small `git_args!` macro in `git-cli`: argv, preview, schema; no form layer. Not shared with containerize: code is never shared across projects through local crates (see the rules log, entry 8) |
| 6 | 2026-12-13 | Font | IBM Plex Sans and Mono, bundled (`crates/canopy/assets/fonts`, SIL Open Font License), so the app looks the same on Mac and Linux |
| 7 | 2026-12-13 | Layout | Dashboard first: summary tiles (half-done, only here, behind, stashes) are the filters over a grid of repository cards; a repository opens as its own page, with a back button and tabs |
| 8 | 2026-12-13 | Icons | Phosphor (MIT), the set mos_ctp uses; only the icons used, bundled as SVG assets |

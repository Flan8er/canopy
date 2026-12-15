# Canopy's model

What Canopy knows, who owns each piece, the states things move through, and where each part of the
code lives. Written before the code, as `~/Developer/RULES.md` asks ("Before writing code"), and
kept current with it.

## Scope

Daily use without the terminal (phases 1 to 3):

1. **Fleet view.** Every repo under the root folder, and what needs attention in each.
2. **Repo view.** History, diffs, staging (files and hunks), committing.
3. **Branches, stashes, worktrees and sync.** Create, switch, merge, delete; stash and apply;
   fetch, pull, push. Destructive commands can be undone. Also the day-to-day rest: clone, new
   repository, remotes; discard, amend, take a side in a conflict; rename, rebase, track a remote
   branch; force push with lease; reset; tags; worktrees; open in editor, terminal, folder, web.
   Every command runs as a job, in the activity log.

All three are built.

Later: interactive rebase, bisect, the reflog as a general undo, and GitHub PR and CI status.

## 1. Owners (OWN-1)

**Git owns everything about a repo.** Canopy reads it fresh and keeps no copy: no database of
branches, commits or statuses. Canopy owns only what git has no place for:

```
Settings (Canopy)            the root folder, folders to skip, per-repo choices   → config.json
Undo journal (Canopy)        how to undo each change, kept N days                  → data/journal.json
 └─ pins (git)               what an undo needs from git, kept under refs/canopy/undo/<id>
Activity log (Canopy)        every command Canopy ran, its exit and output, N days → data/activity/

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

(Phase 1's interim `FetchState` is gone: a fetch is a job like any other, `Offer::Fetch`.)

### A command Canopy runs (a job)

`canopy_core::jobs::JobState::on`; every row is tested (`jobs/tests.rs`). A job is a list of steps
(git commands).

| From | Event | To | Effect |
|---|---|---|---|
| Queued | Start (the repo has no running job: `next_to_start`) | Running(0) | run step 0 |
| Queued | Cancel | Cancelled | finished |
| Running(n) | the step exits 0, more steps | Running(n+1) | run step n+1 |
| Running(n) | the step exits 0, the last | Succeeded | finished |
| Running(n) | the step fails | Failed(n, why) | finished |
| Running(n) | Cancel | Stopping(n) | stop the git process |
| Stopping(n) | the step stops, or exits 0 | Cancelled | finished (the rest don't run) |
| Stopping(n) | the step fails | Failed(n, why) | finished |
| Succeeded, Failed, Cancelled | anything | unchanged | — |
| Queued | a step event | unchanged | (none is running) |
| Running, Stopping | Start; Stopping + Cancel | unchanged | (already started or stopping) |

"Finished" means: read the repo again, write the activity log, journal the undo if there is one,
and start the repo's next job. One job at a time per repo (git's own `index.lock` would refuse a
second). Reads never take git's optional locks, so Canopy never gets in the way of git in a
terminal. Jobs have no time limit; they can be cancelled.

### A destructive command, with undo

| From | Event | To | Does |
|---|---|---|---|
| — | the user asks (discard, drop, delete, force push, reset hard, remove) | Confirming | say exactly what goes (twice for a protected branch) |
| Confirming | confirmed | Running (a job) | a hard reset first saves every change, untracked files too, and pins it (`git_cli::save_changes`) |
| Running | succeeded | Done | journal its `Restore`, with where HEAD ended up |
| Done | the user undoes, while `Restore::applies` | Undoing (a job) | run the restore, then let go of its pin |

What each offer's undo is, and when it still applies, is `Offer::undo` and `Restore::applies`
(`offers/restore.rs`). An undo that moves the branch back (merge, pull, rebase, revert,
cherry-pick, amend) is offered only while HEAD is where the change left it, and keeps every edit
made since; staged edits come back unstaged. A reset that kept its changes is undone by the reset
that mirrors it (soft: exactly; mixed: edits kept, unstaged); a hard reset by moving back and
applying the changes it saved. Discards are kept as a stash commit under the pin, never on the
user's stash list; undoing one file's discard restores only that file from the stash's parts. Journal and log are kept `activity_days` (default 30), the journal
at most 20 entries per repo.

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

- **Newtypes:** `RepoKey`, `CommitId`, `BranchName`, `RemoteName`, `RefName`, `TagName`,
  `Revision`, `FilePath` (repo-relative), `JobId`.
- **Enums:** `RepoState`, `Operation`, `BranchSync`, `FileChange` (`Added`, `Modified`, `Deleted`,
  `Renamed`, `Copied`, `TypeChanged`, `Unmerged`), `Attention`.
- **Errors:** `GitError` (`NotFound`, `Spawn`, `Failed { argv, code, stderr }`, `TimedOut`,
  `Parse`, `Locked`), `ScanError`.

## 7. Simulation (section 8)

Git is the oracle. A run builds real repos from a seed (commits, branches, stashes, worktrees,
remotes, merges and rebases left half-done), and after every step compares Canopy's derived states
with what plain `git` says, read independently (`oracle.rs`, `invariants.rs`). Canopy's own
offers run as the app runs them (`offers.rs`): an offer must work unless it says git may refuse
it, and an undo must put back what its offer changed, as git's plumbing reads it. The job queue
is churned on its own (`jobs.rs`). Ten planted bugs, one per feature, must each be caught
(`canopy-core/src/plants.rs`).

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
| 9 | 2026-12-13 | Where the activity log lives | A drawer at the bottom of every page: the running job (with Cancel) or the last command; opened, every command with its output, and what can be undone |
| 10 | 2026-12-13 | How long the log and undo are kept | `activity_days` in Settings, default 30, plus a Clear button; output capped at 16 KB a command; background fetches kept on disk only when they fail |
| 11 | 2026-12-13 | Open in editor and terminal | Two Settings fields with per-platform defaults (`zed`/`code`; Terminal, `x-terminal-emulator`, `wt`); an editor not on PATH opens as an app on macOS |
| 12 | 2026-12-13 | Clone and new repository | From the dashboard header; a clone's source is a URL or a folder on disk |
| 13 | 2026-12-13 | What undoing a branch move promises | Every edit is kept, though staged edits come back unstaged (`reset --keep`, or a mixed reset back); the notice says so when it happens. A soft reset's and a hard reset's undo restore staging exactly |
| 14 | 2026-12-13 | Closing the window | Quits the app, on every platform (`QuitMode::LastWindowClosed`) |
| 15 | 2026-12-13 | Selecting text | Values (hashes, paths, URLs, commands) copy on click; diffs and command output have a Copy button. No free selection of static text: GPUI has none built in |

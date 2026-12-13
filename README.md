# Canopy

A desktop app (Rust, GPUI) for every git repository under one folder (`~/Developer`): see which
repos have uncommitted, unpushed or forgotten work at a glance, then open any one of them to commit,
branch, stash and sync, without the terminal. GitHub stays the remote; Canopy works on the local
repos.

Status: phase 1 of 3. The fleet view works: every repository below the root, what needs attention
in each (half-done operations, uncommitted or unpushed work, stashes, gone upstreams…), live as
files change, with a detail panel and Fetch. Next: the repo view (history, diffs, staging,
committing), then branches, stashes, worktrees and sync with undo. See `docs/model.md`.

## Develop

```bash
container/up.sh                                  # the dev container (Apple container, Docker or Podman)
zed ssh://vscode@localhost:2222/workspace        # or VS Code: "Reopen in Container"
open vnc://localhost:5901                        # the app's window, while it runs in the container
```

`container/README.md` explains the container. On the Mac, `cargo run -p canopy` builds the native
app and opens it on `~/Developer` (or `--root <folder>`).

In the container, try it on sample repositories in every state, never on real ones:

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

The simulation runs real git in throwaway folders, from a seed, and checks Canopy's reading of
every repository it touches against git's own (`crates/canopy-sim`). A failure is shrunk and saved
in `crates/canopy-sim/regressions/`, which every `cargo test` replays.

## Layout

| Path | What it is |
|---|---|
| `crates/git-cli/` | Git's commands as typed data, run through the git binary, with their output parsed into types; `read_repo` gathers every fact about one repository |
| `crates/canopy-core/` | The model: what the facts mean (states, branch sync, attention), settings and their levels, the reading machine. No UI, no I/O |
| `crates/canopy-sim/` | The simulation, and sample repositories for development |
| `crates/canopy/` | The app (GPUI): the fleet view |
| `docs/model.md` | Owners, states, machines, levels and decisions |
| `container/` | The dev container: image, start script, and `check.sh` |
| `.devcontainer/` | VS Code's entry to the same image |
| `tools/window-check/` | A one-window GPUI app that `container/check.sh` uses |
| `docs/rules-log.md` | How `~/Developer/RULES.md` held up while building this |

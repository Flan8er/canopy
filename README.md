# Canopy

A desktop app (Rust, GPUI) for every git repository under one folder (`~/Developer`): see which
repos have uncommitted, unpushed or forgotten work at a glance, then open any one of them to commit,
branch, stash and sync, without the terminal. GitHub stays the remote; Canopy works on the local
repos.

Status: setting up. The development environment works (below); the app itself comes next.

## Develop

```bash
container/up.sh                                  # the dev container (Apple container, Docker or Podman)
zed ssh://vscode@localhost:2222/workspace        # or VS Code: "Reopen in Container"
open vnc://localhost:5901                        # the app's window, while it runs in the container
```

`container/README.md` explains the container. On the Mac, `cargo run` builds the native app.

## Layout

| Path | What it is |
|---|---|
| `container/` | The dev container: image, start script, and `check.sh` |
| `.devcontainer/` | VS Code's entry to the same image |
| `tools/window-check/` | A one-window GPUI app that `container/check.sh` uses |
| `docs/rules-log.md` | How `~/Developer/RULES.md` held up while building this |

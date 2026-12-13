# Using the dev container from Zed

Zed connects to the container over SSH, with its built-in remote development. No extension is
needed. Files, Zed's terminal, `cargo` and rust-analyzer then all run in the container; Zed's
window stays on the Mac.

## Start the container

```bash
container/up.sh
```

It prints what you need:

```
canopy-dev is up (container).
  Zed:     zed ssh://vscode@localhost:2222/workspace
  Shell:   ssh -p 2222 vscode@localhost
  Window:  open vnc://localhost:5901   (password: …)
```

Run it again after a reboot, or after changing anything in `container/` (with `--build` for the
Containerfile). Each run recreates the container: see [What resets](#what-resets).

## Connect

From a terminal on the Mac:

```bash
zed ssh://vscode@localhost:2222/workspace
```

Or from Zed itself:

1. Open the command palette (`cmd-shift-p`) and run **projects: open remote**.
2. Choose **Connect New Server** and enter `ssh -p 2222 vscode@localhost`.
3. Pick the folder `/workspace`.

Zed remembers the server, so afterwards it's listed under **projects: open remote**.

**The first time:**

- SSH asks you to trust the container's host key. Accept it.
- Zed installs its remote server in the container. This takes about a minute and needs the
  container's internet access, which it has.

### A shorter name

Add this to `~/.ssh/config` on the Mac:

```
Host canopy-dev
  HostName localhost
  Port 2222
  User vscode
```

Then connect with `zed ssh://canopy-dev/workspace`. Zed uses the Mac's SSH setup, so it reads this.

## Working

| To | Do |
|---|---|
| Build, test, run | Zed's terminal: `cargo build`, `cargo test`, `cargo run -p …`. It runs in the container |
| See the app's window | `open vnc://localhost:5901` on the Mac, while the app runs in the container. Try it with `cargo run -p window-check` |
| Check the environment | `container/check.sh` in Zed's terminal: it draws, takes clicks, and scrolls |
| Commit | git in Zed's terminal or Zed's git panel. Commits use your Mac's `user.name` and `user.email`, which `up.sh` copies in |
| Push over SSH | Works through your Mac's SSH agent (forwarded). The agent needs your key loaded: see below |
| Build the Mac app | On the Mac, not in Zed's remote window: `cargo run` in the checkout |

### Pushing over SSH

`up.sh` forwards your Mac's SSH agent into the container, so `git push` to an `ssh://` or
`git@github.com:` remote works without copying any keys. The agent must have your key loaded. If
`ssh-add -l` on the Mac says "The agent has no identities", load it once:

```bash
ssh-add --apple-use-keychain ~/.ssh/id_rsa
```

To have it loaded automatically, add `AddKeysToAgent yes` and `UseKeychain yes` under `Host *` in
`~/.ssh/config`.

## What resets

`up.sh` removes the old container and starts a new one each time. These survive:

- your files (`/workspace` is the checkout on the Mac);
- the Linux build folder and SSH host key (the `canopy-cache` volume);
- the VNC password (`container/.state/`, on the Mac).

These don't: the home folder in the container, so Zed's remote server (reinstalled on the next
connect, about a minute), shell history, and anything installed by hand. Put anything you want to
keep in the Containerfile.

## When something doesn't work

| Symptom | Cause | Fix |
|---|---|---|
| Connection refused | The container isn't running | `container/up.sh` |
| VNC shows only the background (or black, before the background was added) | Nothing is running on the display: `check.sh` closes its window when it finishes | Run an app in the container, e.g. `cargo run -p window-check` |
| "Remote host identification has changed" | You switched between Apple `container` and Docker: each has its own volume, so its own host key | Remove the `[localhost]:2222` line from `~/.ssh/known_hosts`, then connect again |
| Permission denied (publickey) | The container has a different public key than the one SSH offers | `up.sh` uses the first of `id_ed25519.pub`, `id_ecdsa.pub`, `id_rsa.pub` in `~/.ssh`: make sure SSH offers that key |
| Zed hangs installing its server | The container can't reach the internet | Check `container exec canopy-dev curl -sI https://zed.dev` |

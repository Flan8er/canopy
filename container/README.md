# The dev container

Everything needed to build, test and *see* Canopy on Linux: Rust (the version in
`rust-toolchain.toml`), GPUI's Linux libraries, software rendering, a virtual display you watch
over VNC, sshd, and git. One image, used from any of these:

| Use | How it connects | Start it with | Guide |
|---|---|---|---|
| **Zed** | SSH to `vscode@localhost:2222` | `container/up.sh` | [zed.md](zed.md) |
| **VS Code** | Dev Containers extension | **Reopen in Container** | [vscode.md](vscode.md) |
| **A plain shell** | SSH, or `docker exec` | `container/up.sh` | [below](#a-plain-shell-docker-or-podman) |

What works in the container and what doesn't (the Mac app, rendering, windows, fonts…), and why:
**[what-works.md](what-works.md)**.

## Why a container

- **Same setup everywhere.** The toolchain, GPUI's system libraries and the display come from one
  file, not from whatever a machine happens to have.
- **Safe for a git tool.** Canopy runs destructive git commands (reset, force-push, branch
  delete). In the container it works on throwaway and sample repos, never on your real ones.
- **Canopy stays cross-platform.** Developing on Linux keeps macOS-only code out by default. The
  Mac build is a final step, not a second way of working.

The one thing it can't do is build the macOS app: that happens on the Mac (`cargo run` in the
checkout). See [what-works.md](what-works.md#build-the-macos-app).

## Quick start

```bash
container/up.sh                                  # start it (builds the image the first time)
zed ssh://vscode@localhost:2222/workspace        # Zed; or VS Code: "Reopen in Container"
open vnc://localhost:5901                        # see the app's window while it runs
```

Then, in the container:

```bash
container/check.sh                               # proves GPUI draws, takes clicks and scrolls here
```

## Files

| File | What it is |
|---|---|
| `Containerfile` | The image: the only definition of its packages, its toolchain install and its environment (`ENV`) |
| `entrypoint.sh` | Runs when the container starts: the virtual display, VNC, your git identity, and sshd when a key is given |
| `up.sh` | Builds the image if needed and starts the container with the right ports, volumes, key and identity |
| `check.sh` | Checks GPUI works in the container. Run it inside |
| `zed.md`, `vscode.md`, `what-works.md` | The guides |
| `.state/` | On the Mac, kept out of git: the VNC password, and `check.sh`'s screenshots |
| `../.devcontainer/devcontainer.json` | VS Code's entry: it builds this same `Containerfile` |

## `up.sh`

```bash
container/up.sh            # start it, building the image the first time
container/up.sh --build    # rebuild the image first (after changing the Containerfile)
container/up.sh --down     # stop and remove it; the build cache is kept
```

Each run removes the old container and starts a fresh one. Your files, the build cache and the VNC
password survive; the container's home folder doesn't ([details](what-works.md#other-things-to-know)).

| Setting (environment) | Default | What it does |
|---|---|---|
| `ENGINE` | `container`, else `docker`, else `podman` | Which engine runs it |
| `NAME` | `canopy-dev` | The container's name |
| `VOLUME` | `canopy-cache` | The volume for the build folder and SSH host key |
| `SSH_PORT` | `2222` | SSH on the Mac (`127.0.0.1` only) |
| `VNC_PORT` | `5901` | VNC on the Mac (`127.0.0.1` only) |

What it passes in: your SSH public key (the first of `id_ed25519.pub`, `id_ecdsa.pub`,
`id_rsa.pub`), your git `user.name` and `user.email`, and your SSH agent (Apple `container`, and
Docker Desktop on macOS).

To run a second container beside the first, give it its own name, volume and ports:

```bash
NAME=canopy-dev-2 VOLUME=canopy-cache-2 SSH_PORT=2223 VNC_PORT=5902 container/up.sh
```

## A plain shell (Docker or Podman)

With `up.sh`, every engine works the same way, and you get a shell over SSH:

```bash
ENGINE=docker container/up.sh          # or podman, or leave it out for Apple container
ssh -p 2222 vscode@localhost
```

Or with Docker's own commands and no SSH at all:

```bash
docker build -t canopy-dev:latest -f container/Containerfile .
docker volume create canopy-cache
docker run -d --name canopy-dev -p 127.0.0.1:5901:5900 \
    -v canopy-cache:/cache -v "$PWD":/workspace canopy-dev:latest
docker exec -it -u vscode -w /workspace canopy-dev bash
```

Without `SSH_PUBKEY`, sshd doesn't start, and nothing else changes. Set `git config --global
user.name` and `user.email` in the container if you commit from it this way.

## Inside the container

| | |
|---|---|
| Your checkout | `/workspace` |
| Linux builds | `/cache/target` (`CARGO_TARGET_DIR`), on the volume: fast, and separate from the Mac's `target/` |
| The display | `:1` (`DISPLAY`), 1600×1000, served over VNC on port 5900 |
| The user | `vscode`, with passwordless `sudo` |
| Rendering | Software OpenGL (Mesa llvmpipe); software Vulkan is hidden ([why](what-works.md#software-vulkan)) |

The environment is set once, by the `ENV` lines in the `Containerfile`. Docker, VS Code and
`exec` read it from there; SSH sessions read `/etc/environment`, which is written from those same
lines when the image is built.

The container's own settings, read by `entrypoint.sh`:

| Variable | Set by | What it does |
|---|---|---|
| `SSH_PUBKEY` | `up.sh` | Your public key. sshd starts only when it's set |
| `VNC_PASSWORD` | Nobody, normally | The VNC password. When unset, it's read from (or created in) `container/.state/vnc-password` |
| `GIT_USER_NAME`, `GIT_USER_EMAIL` | `up.sh` | Your git identity, for commits made in the container |
| `SSH_AUTH_SOCK` | The engine (`--ssh`) | The forwarded SSH agent, passed on to SSH sessions |
| `SCREEN` | Nobody, normally | The display's size, default `1600x1000x24` |

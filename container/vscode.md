# Using the dev container from VS Code

VS Code opens the project inside the container with the **Dev Containers** extension
(`ms-vscode-remote.remote-containers`), using `.devcontainer/devcontainer.json`. That file builds
the same image as `container/up.sh`, from `container/Containerfile`.

## What you need

- The **Dev Containers** extension.
- **Docker**, or a Docker-compatible engine: Docker Desktop, OrbStack, Colima, or Podman (set
  `dev.containers.dockerPath` to `podman`). VS Code doesn't drive Apple `container`; use
  [Zed](zed.md) or a plain SSH shell for that.

## Open it

1. Open the `canopy` folder in VS Code.
2. Run **Dev Containers: Reopen in Container** from the command palette (VS Code also offers it in
   a notification).
3. The first time, it builds the image (a few minutes) and installs rust-analyzer and Even Better
   TOML in the container.

From then on, the terminal, `cargo`, rust-analyzer and the debugger run in the container.

## What it sets up

| | Where |
|---|---|
| Your checkout | `/workspace` (the same path `up.sh` uses, so scripts and docs match) |
| The Linux build folder | `/cache/target`, on the `canopy-cache` volume. Shared with `ENGINE=docker container/up.sh`, never with the Mac's `target/` |
| The app's window | The virtual display, VNC on port 5900, forwarded by VS Code |
| Your git identity and credentials | VS Code copies your `~/.gitconfig` and forwards its credential helper and SSH agent itself |
| sshd | Not started. VS Code connects its own way |

## Working

| To | Do |
|---|---|
| Build, test, run | VS Code's terminal: `cargo build`, `cargo test`, `cargo run -p …` |
| See the app's window | Open the **Ports** panel, find "App window (VNC)", and open `vnc://localhost:<its local port>` on the Mac. VS Code uses 5900 if it's free, or another port if not (macOS's Screen Sharing may hold 5900) |
| VNC password | `container/.state/vnc-password` in the checkout (the container creates it on first start) |
| Check the environment | `container/check.sh` in the terminal: it draws, takes clicks, and scrolls |
| Rebuild after changing the Containerfile | **Dev Containers: Rebuild Container** |
| Build the Mac app | On the Mac, outside the container: `cargo run` in a local terminal |

## What resets

**Rebuild Container** makes a new container. The checkout and the `canopy-cache` volume survive.
The home folder in the container and anything installed by hand don't: put it in the Containerfile.

## When it doesn't work

| Symptom | Cause | Fix |
|---|---|---|
| "Docker is not running" | VS Code needs a Docker engine | Start Docker Desktop (or your engine) |
| The build fails on a package | A change to the Containerfile | Run `container/up.sh --build` in a terminal to see the full build log |
| VNC shows only the background | Nothing is running on the display | Run an app in the container, e.g. `cargo run -p window-check` |
| The window is black over VNC | Software Vulkan is in use | `container/check.sh` says so. The image sets `VK_ICD_FILENAMES` to prevent it; check nothing overrides it |

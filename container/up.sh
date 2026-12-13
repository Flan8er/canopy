#!/usr/bin/env bash
# Starts (or restarts) the Canopy dev container, for editors that connect over SSH (Zed) or for a
# plain shell. VS Code users can open the folder in its dev container instead (.devcontainer/).
#
#   container/up.sh           start it, building the image the first time
#   container/up.sh --build   rebuild the image first (after changing the Containerfile)
#   container/up.sh --down    stop and remove it (the build cache volume is kept)
#
# NAME, VOLUME, SSH_PORT and VNC_PORT override the defaults, to run a second one beside it (Apple
# `container` attaches a volume to one container at a time, so a second one needs its own VOLUME).
# It uses Apple `container` if installed, otherwise Docker, otherwise Podman; set ENGINE to choose.
# Then: Zed → `zed ssh://vscode@localhost:2222/workspace`, and the app's window at
# vnc://localhost:5901. Both listen on this machine only.
set -euo pipefail

REPO="$(cd "$(dirname "$0")/.." && pwd)"
IMAGE=canopy-dev:latest
NAME="${NAME:-canopy-dev}"
VOLUME="${VOLUME:-canopy-cache}"     # the Linux build folder and sshd's host key
SSH_PORT="${SSH_PORT:-2222}"
VNC_PORT="${VNC_PORT:-5901}"         # not 5900: macOS's own Screen Sharing server may use it

if [[ -z "${ENGINE:-}" ]]; then
    for candidate in container docker podman; do
        command -v "$candidate" >/dev/null && { ENGINE=$candidate; break; }
    done
fi
[[ -n "${ENGINE:-}" ]] || { echo "no container engine: install Apple container, Docker or Podman" >&2; exit 1; }

# Where the engines differ.
remove() {
    case "$ENGINE" in
        container) container stop "$NAME" >/dev/null 2>&1 || true; container delete "$NAME" >/dev/null 2>&1 || true ;;
        *) "$ENGINE" rm -f "$NAME" >/dev/null 2>&1 || true ;;
    esac
}
engine_args=()
case "$ENGINE" in
    container) engine_args+=(--memory 12G --ssh) ;;   # --ssh: your SSH agent, for git over SSH
    docker)
        # Memory: Docker Desktop's own setting caps its VM, so no limit here.
        # Docker Desktop on macOS exposes the host's SSH agent at this path.
        [[ "$(uname)" == Darwin ]] && engine_args+=(
            --volume /run/host-services/ssh-auth.sock:/run/host-services/ssh-auth.sock
            --env SSH_AUTH_SOCK=/run/host-services/ssh-auth.sock)
        ;;
    *) ;;
esac

if [[ "${1:-}" == "--down" ]]; then
    remove
    echo "stopped $NAME ($ENGINE)"
    exit 0
fi

pubkey=""
for key in ~/.ssh/id_ed25519.pub ~/.ssh/id_ecdsa.pub ~/.ssh/id_rsa.pub; do
    [[ -f "$key" ]] && { pubkey="$(cat "$key")"; break; }
done
[[ -n "$pubkey" ]] || { echo "no SSH public key in ~/.ssh: make one with ssh-keygen" >&2; exit 1; }

if [[ "${1:-}" == "--build" ]] || ! "$ENGINE" image inspect "$IMAGE" >/dev/null 2>&1; then
    "$ENGINE" build -t "$IMAGE" -f "$REPO/container/Containerfile" "$REPO"
fi

"$ENGINE" volume inspect "$VOLUME" >/dev/null 2>&1 || "$ENGINE" volume create "$VOLUME" >/dev/null

remove
"$ENGINE" run -d --name "$NAME" \
    --cpus 6 "${engine_args[@]}" \
    --publish "127.0.0.1:$SSH_PORT:22" \
    --publish "127.0.0.1:$VNC_PORT:5900" \
    --volume "$VOLUME:/cache" \
    --volume "$REPO:/workspace" \
    --env "SSH_PUBKEY=$pubkey" \
    --env "GIT_USER_NAME=$(git config --global user.name || true)" \
    --env "GIT_USER_EMAIL=$(git config --global user.email || true)" \
    "$IMAGE" >/dev/null

# The entrypoint creates the VNC password on first start; wait for it.
for _ in $(seq 50); do [[ -s "$REPO/container/.state/vnc-password" ]] && break; sleep 0.2; done

cat <<EOF
$NAME is up ($ENGINE).
  Zed:     zed ssh://vscode@localhost:$SSH_PORT/workspace
  Shell:   ssh -p $SSH_PORT vscode@localhost
  Window:  open vnc://localhost:$VNC_PORT   (password: $(cat "$REPO/container/.state/vnc-password" 2>/dev/null || echo "see container/.state/vnc-password"))
EOF

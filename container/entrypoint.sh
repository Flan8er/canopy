#!/usr/bin/env bash
# Starts the dev container's services: a virtual display, a VNC server on it, and (when a key is
# given) sshd for editors that connect over SSH. Runs as root; you work as `vscode`.
#
#   SSH_PUBKEY    your public key; sshd starts only when it is set (container/up.sh sets it)
#   VNC_PASSWORD  the VNC password; when unset, it is read from (or created in)
#                 /workspace/container/.state/vnc-password, which is kept out of git
#   SCREEN        the virtual display's size, default 1600x1000x24
#   GIT_USER_NAME, GIT_USER_EMAIL
#                 who commits made in the container are by (container/up.sh copies them from the
#                 Mac's git config; VS Code copies the whole ~/.gitconfig itself)
#   SSH_AUTH_SOCK the forwarded SSH agent, if any; passed on to SSH sessions so git can push
set -euo pipefail

SCREEN="${SCREEN:-1600x1000x24}"
STATE=/workspace/container/.state

# Folders owned by vscode: the build folder (its own volume) and GPUI's runtime directory.
install -d -o vscode -g vscode /cache/target
install -d -m 700 -o vscode -g vscode "$XDG_RUNTIME_DIR"

# Your git identity, for commits made in the container.
[[ -n "${GIT_USER_NAME:-}" ]] && runuser -u vscode -- git config --global user.name "$GIT_USER_NAME"
[[ -n "${GIT_USER_EMAIL:-}" ]] && runuser -u vscode -- git config --global user.email "$GIT_USER_EMAIL"

# SSH sessions see /etc/environment (written from the image's ENV at build time), not the
# container's runtime environment: add the forwarded agent, if there is one.
sed -i '/^SSH_AUTH_SOCK=/d' /etc/environment
[[ -n "${SSH_AUTH_SOCK:-}" ]] && echo "SSH_AUTH_SOCK=$SSH_AUTH_SOCK" >>/etc/environment

# sshd, for Zed or any SSH client. Host keys persist in /cache so the host stays the same.
if [[ -n "${SSH_PUBKEY:-}" ]]; then
    install -d -m 700 -o vscode -g vscode /home/vscode/.ssh
    echo "$SSH_PUBKEY" >/home/vscode/.ssh/authorized_keys
    chown vscode:vscode /home/vscode/.ssh/authorized_keys
    chmod 600 /home/vscode/.ssh/authorized_keys
    if [[ ! -f /cache/ssh/ssh_host_ed25519_key ]]; then
        install -d -m 700 /cache/ssh
        ssh-keygen -q -t ed25519 -N '' -f /cache/ssh/ssh_host_ed25519_key
    fi
    grep -q '^HostKey /cache/ssh/' /etc/ssh/sshd_config || echo 'HostKey /cache/ssh/ssh_host_ed25519_key' >>/etc/ssh/sshd_config
    /usr/sbin/sshd
    ssh_note="ssh on 22"
else
    ssh_note="no sshd (SSH_PUBKEY not set)"
fi

# The VNC password: given, or kept beside the checkout so a VNC client can remember it.
if [[ -z "${VNC_PASSWORD:-}" ]]; then
    if [[ -d /workspace/container ]]; then
        install -d -o vscode -g vscode "$STATE"
        [[ -s "$STATE/vnc-password" ]] || head -c 4 /dev/urandom | od -An -tx1 | tr -d ' \n' >"$STATE/vnc-password"
        chown vscode:vscode "$STATE/vnc-password"
        VNC_PASSWORD="$(cat "$STATE/vnc-password")"
    else
        VNC_PASSWORD="$(head -c 4 /dev/urandom | od -An -tx1 | tr -d ' \n')"
        echo "VNC password: $VNC_PASSWORD"
    fi
fi

# The virtual display and VNC on it.
su vscode -c "Xvfb :1 -screen 0 $SCREEN -nolisten tcp >/tmp/xvfb.log 2>&1 &"
for _ in $(seq 50); do [[ -e /tmp/.X11-unix/X1 ]] && break; sleep 0.1; done
su vscode -c "x11vnc -storepasswd '$VNC_PASSWORD' /home/vscode/.vnc-pass >/dev/null 2>&1"
su vscode -c "x11vnc -display :1 -rfbauth /home/vscode/.vnc-pass -forever -shared -rfbport 5900 -quiet >/tmp/x11vnc.log 2>&1 &"

# A background that says what to do, so an empty display doesn't look broken (plain X is black).
runuser -u vscode -- convert -size "${SCREEN%x*}" xc:'#26303a' -font DejaVu-Sans -fill '#9aa9b8' \
    -pointsize 22 -gravity center -annotate +0-20 'Canopy dev display: nothing is open yet' \
    -pointsize 16 -fill '#71808f' -annotate +0+20 'Run the app in the container (cargo run -p canopy), or container/check.sh' \
    /tmp/desktop.png
# `display` sets the background but exits 1 when it has no window of its own to show: not a failure.
runuser -u vscode -- env DISPLAY=:1 display -window root /tmp/desktop.png || true

echo "canopy dev container ready: $ssh_note, vnc on 5900 (display :1, $SCREEN)"
exec sleep infinity

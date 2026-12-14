#!/usr/bin/env bash
# Proves the dev container can run GPUI: it draws (the window isn't black), a click reaches the
# app, the mouse wheel scrolls, and Canopy itself starts without crashing. Run it inside the container, in any of these ways:
#
#   ssh -p 2222 vscode@localhost /workspace/container/check.sh     (after container/up.sh)
#   container/check.sh                                              (in a VS Code dev container terminal)
#
# Exits non-zero, naming what failed. Leaves screenshots in container/.state/check-*.png.
set -euo pipefail

cd /workspace
OUT=/workspace/container/.state
mkdir -p "$OUT"
LOG="$(mktemp)"

fail() { echo "FAIL: $*" >&2; exit 1; }

echo "building tools/window-check…"
cargo build -q -p window-check

pkill -x window-check 2>/dev/null || true
"$CARGO_TARGET_DIR/debug/window-check" >"$LOG" 2>&1 &
APP=$!
trap 'kill $APP 2>/dev/null || true; rm -f "$LOG"' EXIT

win=""
for _ in $(seq 100); do
    win="$(xdotool search --name '^window-check$' 2>/dev/null | head -1 || true)"
    [[ -n "$win" ]] && break
    sleep 0.1
done
[[ -n "$win" ]] || fail "the window never appeared (log: $(tail -3 "$LOG"))"
sleep 1

# 1. It draws: the window's background is light, so its mean brightness is high.
import -window "$win" "$OUT/check-drawn.png"
brightness="$(convert "$OUT/check-drawn.png" -colorspace Gray -format '%[fx:mean]' info:)"
awk -v b="$brightness" 'BEGIN { exit !(b > 0.5) }' \
    || fail "the window is dark (mean brightness $brightness): GPUI isn't reaching the display. Is VK_ICD_FILENAMES set?"
echo "ok: draws (mean brightness $brightness)"

# 2. A click reaches the app: the button is at (32..252, 169..211) in the window.
xdotool mousemove --window "$win" 142 190 click 1
sleep 0.5
grep -q '^clicked 1$' "$LOG" || fail "the click didn't reach the app"
echo "ok: clicks"

# 3. The wheel scrolls: the list (32..352, 228..388) looks different after scrolling it.
import -window "$win" -crop 320x160+32+228 "$OUT/check-before-scroll.png"
xdotool mousemove --window "$win" 192 308
for _ in 1 2 3 4 5 6; do xdotool click 5; sleep 0.1; done
sleep 0.5
import -window "$win" -crop 320x160+32+228 "$OUT/check-after-scroll.png"
changed="$(compare -metric AE "$OUT/check-before-scroll.png" "$OUT/check-after-scroll.png" null: 2>&1 || true)"
[[ "${changed%% *}" != "0" ]] || fail "the list didn't move when scrolled"
echo "ok: scrolls ($changed pixels changed)"

# 4. Canopy itself starts: its window appears on sample repositories and it doesn't crash.
kill $APP 2>/dev/null || true
echo "building canopy and its sample repositories…"
cargo build -q -p canopy -p canopy-sim
SAMPLES="$(mktemp -d)/root"
"$CARGO_TARGET_DIR/debug/canopy-sim" samples "$SAMPLES" >/dev/null
pkill -x canopy 2>/dev/null || true
"$CARGO_TARGET_DIR/debug/canopy" --root "$SAMPLES" >"$LOG" 2>&1 &
CANOPY=$!
trap 'kill $APP $CANOPY 2>/dev/null || true; rm -f "$LOG"' EXIT
for _ in $(seq 100); do
    xdotool search --name '^Canopy$' >/dev/null 2>&1 && break
    kill -0 $CANOPY 2>/dev/null || fail "canopy exited at launch: $(tail -3 "$LOG")"
    sleep 0.1
done
sleep 2
kill -0 $CANOPY 2>/dev/null || fail "canopy crashed after launch: $(tail -3 "$LOG")"
xdotool search --name '^Canopy$' >/dev/null 2>&1 || fail "canopy's window never appeared"
echo "ok: canopy starts"

echo "all checks passed: open vnc://localhost:5901 to see it yourself"

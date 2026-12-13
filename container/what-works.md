# What the dev container can and can't do

Canopy is a GPUI app. GPUI runs on Linux, so nearly all development happens in the container. The
app you'll actually *use* is the macOS build, made on the Mac. This page says which is which, and
why.

**Checked** means `container/check.sh` or a manual test confirmed it in this container. **Not
checked yet** means it should work but nobody has confirmed it.

## Can do

| What | Status | Notes |
|---|---|---|
| Build and test every crate | Checked | `cargo build`, `cargo test`. Linux builds go to `/cache/target` |
| Run the GPUI app and see its window | Checked | Over VNC (`vnc://localhost:5901`). Rendered in software |
| Click in the app | Checked | `check.sh` clicks a button and the app sees it |
| Scroll with the mouse wheel or trackpad | Checked | `check.sh` scrolls a list and it moves |
| Type into the app | Not checked yet | VNC sends keys to the X server; Canopy's first text field should be tried over VNC |
| Copy and paste between the Mac and the app | Not checked yet | x11vnc shares the X clipboard; whether macOS Screen Sharing passes it through is untested |
| UI logic tests without a window | Should work | GPUI's test platform (`#[gpui::test]`) needs no display |
| The simulation | By design | It creates and destroys throwaway repos in the container. It can't reach your real repos, because they aren't there |
| Commit, and push over SSH | Checked | Your Mac's git identity and SSH agent are passed in ([Zed](zed.md#pushing-over-ssh), [VS Code](vscode.md)) |
| Zed, VS Code, Docker, Podman, Apple `container` | Checked, except Podman | One image. VS Code was checked by running the image as VS Code does, not through the extension itself |
| Try Canopy on realistic repos | Planned | Seeded sample repos (dirty, mid-rebase, detached, with stashes and worktrees), and optionally `~/Developer` mounted read-only |

## Can't do, or does differently

### Build the macOS app

**Why.** Building for macOS needs Apple's SDK, which only exists on a Mac. Cross-compiling to macOS
from Linux isn't practical.

**So.** The Mac app is built on the Mac: `cargo run` in the checkout, outside the container. Keep
the code platform-neutral (git through the `git` binary, file watching through the `notify` crate,
GPUI's own dialogs) so that build just works. Before calling a feature done, run it once on the Mac.

### Use Canopy on your real repos, day to day

**Why.** That's what the Mac app is for. In the container, Canopy would see mounted copies of your
repos, without your Keychain or git credential helpers, and file-change events from the Mac may not
cross into the container's VM reliably.

**So.** Develop against sample repos in the container. Use the Mac build on `~/Developer`.

### Hardware-accelerated rendering

**Why.** The container's VM has no GPU. Mesa's llvmpipe renders on the CPU.

**So.** Layout, colours and behaviour are right. Smoothness (scrolling, animations) is not
representative: judge it on the Mac.

### Software Vulkan

**Why.** GPUI's renderer (wgpu) prefers Vulkan. Mesa's software Vulkan (lavapipe) renders, but its
frames never reach the Xvfb window: the window stays black.

**So.** The image hides lavapipe (`VK_ICD_FILENAMES=/nonexistent.json` in the Containerfile), and
wgpu falls back to software OpenGL, which works. `check.sh` fails with a clear message if this ever
regresses.

### Moving and resizing windows

**Why.** There's no window manager in the image, to keep it small. Windows have no title bar and
open where the app puts them.

**So.** The app opens at a fixed size on a 1600×1000 display. Change the display size with
`SCREEN=1920x1200x24` in the container's environment. A small window manager can be added to the
Containerfile if this gets in the way.

### Retina sharpness

**Why.** The virtual display runs at scale 1, so text is less crisp than on the Mac's screen.

**So.** Fine for building screens. GPUI reads `GPUI_X11_SCALE_FACTOR` if a sharper, larger display
is ever wanted.

### The Mac's system font

**Why.** GPUI asks for `.SystemUIFont`, which exists only on macOS. In the container it falls back
to Noto Sans.

**So.** If Canopy should look the same on both, it bundles its own font (as `IBM Plex Sans` in
other projects) instead of using the system one.

### Live reload of files edited on the Mac

**Why.** Edits made on the Mac reach the container through a shared folder. File-change
notifications (inotify) may not fire for them inside the VM.

**So.** Not checked yet. If a watcher (`cargo watch`, `bacon`) misses changes, run builds by hand,
or edit inside the container (Zed and VS Code both do, so this mostly doesn't arise).

## Other things to know

| | |
|---|---|
| An empty display | VNC shows a dark background saying nothing is open: the display only shows apps you run in the container. `cargo run -p window-check` puts a test window on it |
| `Found no xinput mouse pointers` in GPUI's log | Harmless. Xvfb's pointer has no smooth-scroll axes; clicks and the wheel still work |
| Port 5901, not 5900 | macOS's own Screen Sharing server may hold 5900 |
| SSH and VNC listen on the Mac only | Published to `127.0.0.1`, so nothing else on the network can reach them |
| The home folder resets | `up.sh` and VS Code's **Rebuild** make a new container. Your files, the build cache and the VNC password survive; anything installed by hand doesn't. Put it in the Containerfile |
| One container per volume (Apple `container`) | A volume is a disk image attached to one VM at a time. A second container needs its own: `NAME=… VOLUME=… SSH_PORT=… VNC_PORT=… container/up.sh` |
| Docker Desktop's memory | Docker Desktop caps its VM (8 GB by default). GPUI builds fit; raise it in Docker Desktop's settings if builds run out |
| Different SSH host key per engine | Each engine has its own `canopy-cache` volume. After switching, remove `[localhost]:2222` from `~/.ssh/known_hosts` |

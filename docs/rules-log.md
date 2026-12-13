# Rules log

How `~/Developer/RULES.md` held up while building Canopy. One entry each time a rule was unclear,
missing, in conflict with another, or clearly paid off. Each entry says what happened and what (if
anything) should change in RULES.md.

| # | Date | Rule | What happened | Outcome |
|---|---|---|---|---|
| 1 | 2026-12-13 | OWN-1 | The Rust version was needed by the host build and the container image. `rust-toolchain.toml` owns it; the Containerfile reads the channel from that file instead of repeating it. | Worked as written. |
| 2 | 2026-12-13 | REPO-5, REPO-6 | Nothing says where the development environment itself (image, start script) lives, or that it must be documented. Put it in `container/` with its own README. | **Gap.** REPO-5 covers fakes and tools, not the dev environment. |
| 3 | 2026-12-13 | OWN-1, OWN-2 | The image's environment was first written twice: as `ENV`-like lines in a profile script, then as a list of names in the entrypoint. Both copies were mine, minutes apart. Now `ENV` in the Containerfile is the only definition, and `/etc/environment` (for SSH sessions) is *derived* from it at build time. | Worked once applied, but it took a review to notice. The rules read as being about data and code; config, build scripts and environment variables have owners too. |
| 4 | 2026-12-13 | OWN-1, OWN-4 | Mid-way, the container also had to serve VS Code and Docker. Because the Containerfile was already the single definition, `devcontainer.json` just points at it, and `up.sh` only adapts the few flags where the engines differ. | **Paid off.** A change in requirements cost two small files instead of a second image. |
| 5 | 2026-12-13 | SIM-9, TEST-1 | The environment's key fact (GPUI only reaches the display with software GL, not software Vulkan) became `container/check.sh`. It was run with the fix removed, to make sure it fails and names the cause. | **Paid off.** "Test the tests" applies beyond the simulation: any check should be seen failing once. |
| 6 | 2026-12-13 | SIM-11 | The environment's limits (software rendering, no window manager, a harmless pointer warning) are written down in `container/what-works.md`, with what to do about each. | Worked as written, outside the simulation it was written for. |
| 7 | 2026-12-13 | REPO-6, SIM-11 | Writing the Zed guide meant checking each step it describes. Two of them were broken: commits from an SSH session had no git identity, and SSH sessions couldn't reach the forwarded agent. Both were fixed before the guide went in. The guide also marks what is checked and what is not checked yet. | **Paid off.** A guide that says *how* to do something is a test of whether it can be done. Worth saying in REPO-6: check each step a guide gives, and mark what is unverified. |

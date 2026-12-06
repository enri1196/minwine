# D733. M9 Task 45: target runs in an owned headless sway; input through wtype and sway's seat commands

- **Status:** active
- **Recorded:** 2026-12-06
- **Milestone:** M9
- **Amended by:** D734
- **Superseded by:** —

**Decision.** `cargo xtask targets run` runs each target in a sway
instance it owns, started headless (`WLR_BACKENDS=headless`, no window on
the user's desktop) with its own runtime directory and an owned
configuration, never in the user's session. Scripted keys and text go in
through `wtype`, a client of that instance's virtual-keyboard protocol;
pointer moves and clicks go through sway's own IPC (`swaymsg seat <seat>
cursor set|press|release`), scoped to that instance; image checks, where a
case needs one, capture with `grim` from that instance. The user chose this
on 2026-12-06 over the two alternatives below, and installs the host
packages `sway`, `wtype` and `grim` (official repositories) themself.

**Why not the nested cosmic-comp (D238), from slice 1's probe.** cosmic-comp
1.12 offers clients of a nested instance `zwp_virtual_keyboard_manager_v1`
(a key injected that way reached a minwine window), but no virtual pointer;
pointer input needs EIS, which it hands out only over D-Bus to a caller that
owns one of a few allowed names, so the runner would have run a private
D-Bus and claimed `com.system76.CosmicOSK`. A virtual keyboard also needs its
keymap passed as a file descriptor, which xtask's std-only code cannot do
without a new dependency (D10). sway gives keys and pointer without either,
through two small tools.

**Scope.** Only target runs move. The `nested-wayland` profile of
`cargo xtask m9-check` keeps cosmic-comp (D238). sway is also the wlroots
compositor Task 48's compositor matrix needs.

**Host requirements.** `sway`, `wtype` and `grim` on `PATH` for target runs
with input or image checks; a target case that needs none of them (the
Chocolate Doom timedemo, the SumatraPDF benchmark) still runs without input
tools. A missing tool is reported as `not-run` with its name, never as a
pass.

**Rules out:** `ydotool`, uinput, XTest or Xwayland as input; injecting into
the user's session; a target run passing because a step was skipped.

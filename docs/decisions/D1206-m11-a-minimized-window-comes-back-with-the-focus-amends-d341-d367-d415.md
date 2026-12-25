# D1206. M11: a minimized window comes back with the focus (amends D341, D367, D415)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When the compositor gives the keyboard focus to a window that Windows' state
has minimized, user32 sends the window `WM_SYSCOMMAND` with `SC_RESTORE`
before it activates it. `DefWindowProc` carries out `SC_MINIMIZE`,
`SC_MAXIMIZE` and `SC_RESTORE` as `ShowWindow` does. `SetWindowPos` gives the
window its new place and state before the activation it makes, and only a call
that hides the window or changes its state hands the activation on.

## Why

DXVK minimizes a fullscreen Direct3D 9 window when it gets `WM_ACTIVATEAPP`
with 0, as Windows' Direct3D 9 does. On Windows the user brings the game back
from the taskbar or with Alt+Tab, and the shell restores the window. A Wayland
compositor cannot be asked for either: xdg-shell has a request to minimize and
no event for it, and no event for the way back. All that arrives is the
keyboard focus, so a game that had lost the focus once stayed minimized, black
and without input.

With the command alone the fullscreen window still did not come back. DXVK
sizes its window from `WM_ACTIVATEAPP`, which the restore's own `SetWindowPos`
sends. The window was still minimized then, the nested call replaced the
change in progress, and as it left a minimized window behind it handed the
activation on, which minimized the window again.

## What is documented and what is inferred

- Documented (Learn, "WM_SYSCOMMAND message"): the three commands, the four low
  bits that are the system's own, and that `DefWindowProc` carries the commands
  out.
- Inferred: that the user's way back to a minimized window reaches it as
  `SC_RESTORE`. The program sees the same message as from its taskbar button,
  and one that handles the command itself keeps its window minimized.
- Inferred: that the window has its new place and state when the activation's
  messages arrive. The native runs show the order of the messages (D366,
  D367), which stays, and none of them asks for the state in between. That the
  order does not change with this is what `m9_focus`, `m9_window` and `m9_dpi`
  check against those runs.
- `ShowWindow(SW_MINIMIZE)` stays without a sign of its own from the
  compositor (D376).

## What it rules out

- Restoring the window in the runtime without telling the program: a program
  that watches `WM_SYSCOMMAND` would miss it.
- A rule for DXVK's or a game's window only.

`tests/guest-progs/m11_syscommand_show.c` checks the commands and the sizing
from `WM_ACTIVATEAPP` in both widths. Its `watch` mode, and a fullscreen
Direct3D 9 window in a headless compositor whose focus went to another window
and came back, showed the restore in both widths; the runner's cases cannot
move the focus.

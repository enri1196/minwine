# D734. M9 Task 45: keys through xtask's own virtual keyboard with a real keymap (rustix in xtask); SumatraPDF's second instance exits 1 (amends D733, D542)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D785
- **Superseded by:** —

**Decision.** Two changes, both the user's calls of 2026-12-07.

1. **Keys.** The target runner sends keys through its own
   `zwp_virtual_keyboard_v1` client, not `wtype` (amends D733). The client
   uploads an XKB keymap for the US layout whose keycodes are the real
   evdev codes plus 8, as a physical keyboard's are, so a key reaches the
   program with the scan code Windows expects (PgDn evdev 109, Q evdev 16).
   To pass the keymap's file descriptor, xtask depends on the workspace's
   pinned `rustix` 1.1.6 (already used by `crates/sys`), for a memfd and
   `sendmsg` with `SCM_RIGHTS`; this is xtask's first dependency beyond the
   standard library and an exception to D10's rule, limited to that crate
   at the workspace pin. Pointer input stays on sway's seat commands, and
   capture on `grim` (D733); `wtype` is no longer used.
2. **SumatraPDF's second instance exits 1** (amends D542). At 3.6.1 a second
   `SumatraPDF-3.6.1-64.exe` started with a file hands it to the first copy
   and leaves through `goto Exit` with `exitCode` still at its initial 1
   (`SumatraStartup.cpp` at the 3.6.1 tag), as the Proton runs show (Task 45
   slice 2). Its added end state is: the second process exits **1** within
   5 s. Notepad++ 8.9.9's second instance returns 0 (`winmain.cpp` at
   v8.9.9), so D542 is unchanged for it. D732's rule applies: no case checks
   a status the program's own source does not set.

**Why (1).** `wtype` gives each key it types a keycode of its own, counting
from 1, in a keymap it generates; a `WAYLAND_DEBUG=1` trace showed PgDn and
Ctrl+Q reaching SumatraPDF under Proton as keycode 1 (Esc). Windows programs
act on scan codes, which minwine derives from the keycode (D407, through
SDL3), as Wine evidently does too, so every key was wrong. Depending on
`crates/sys` for its descriptor passing was rejected: `sys` links SDL3
statically, so every xtask build would build SDL.

**Also recorded (runner, D733).** A headless sway seat has no input devices,
and a program creates its keyboard or pointer only once the seat has one, so
during a run with key or click steps the runner holds its virtual keyboard,
and a virtual pointer of its own client, from before the program starts.

**Rules out:** typing tools with generated keymaps (`wtype`, `wlrctl`) as
the runner's input; xtask dependencies beyond `rustix` without a new entry.

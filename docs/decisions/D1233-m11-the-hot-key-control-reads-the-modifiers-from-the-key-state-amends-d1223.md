# D1233. M11: the hot key control reads the modifiers from the key state (amends D1223)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

The hot key control takes the modifiers of a key from the thread's key state,
GetKeyState, and no longer remembers the WM_KEYDOWN messages of SHIFT, CTRL and
ALT.

Observed in run 51756426351 (Windows Server 2025, `m11_hotkey` and its x86 twin,
which printed the same; `docs/m11-evidence/wow64-games/`): after WM_KEYDOWN of a
modifier, sent while the key was not down, the hot key is 0 (`a modifier alone
0x0`), and the lines that sent modifiers in this way and expected them in the hot
key failed. A message of a modifier alone therefore does not count.

Inferred: that the control asks GetKeyState. The run did not hold a modifier in
the key state. `m11_hotkey` now does so with SetKeyboardState, and the next run
shows whether the modifiers are then in the hot key.

Also open. The run failed the lines on the caret's place, and three of the four
on painting (`paint the font` passed). minwine keeps D1223's behaviour. The
program painted with WM_PRINTCLIENT, which Learn does not list for this control;
that this was the cause is inferred. It now reads the window's own pixels, and
prints the caret's places and what WM_PRINTCLIENT draws.

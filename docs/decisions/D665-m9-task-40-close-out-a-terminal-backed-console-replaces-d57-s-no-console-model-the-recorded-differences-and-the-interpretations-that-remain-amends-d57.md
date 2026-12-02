# D665. M9 Task 40 close-out: a terminal-backed console replaces D57's no-console model; the recorded differences and the interpretations that remain (amends D57)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Task 40 is complete. This entry amends D57 for the modes
that native evidence proves (Task 40 instruction 5). It records what
minwine does differently from 26100 and why, and the interpretations
nothing native has measured yet, so a later task can find them.

**1. D57, amended.**
- **Which model applies.** D57's model is minwine's no-console mode: a
  process has no console when none of its fds 0–2 is a terminal, under
  `--console=none`, after `FreeConsole`, or after `DETACHED_PROCESS`. In
  that mode every console call fails as 26100 fails it, which r1's
  `nocons` family measured natively. Code pages, titles and
  `GenerateConsoleCtrlEvent` fail with 6, not D57's 12 (D651 item 6).
- **Otherwise** the process has a console (D650 to D662, D664):
  - a record shared by every attached process;
  - console handles and the device names;
  - modes, code pages, titles and sizes;
  - input records parsed from the terminal's VT input;
  - cooked and raw reads;
  - output through code pages, processed and VT output, and a shadow
    screen buffer with the screen-buffer calls;
  - control events;
  - allocation, attachment and inheritance;
  - `CreatePseudoConsole` over an owned PTY;
  - UCRT conio.
- **Still outside it.** The console-host internals D57 lists stay `wontfix`
  in `api/scope.txt`: fonts, palette, display modes, history, aliases,
  selection, IME and the rest. So do `GetConsoleInputWaitHandle` and
  `OpenConsoleW`, which 26100's kernel32 exports (D663) and which stay
  `wontfix-kept`. A terminal's VT support is not claimed as a Win32
  console beyond this list.

**2. Evidence.**
- **Probe runs.** Native probe runs r1 to r4 of `m9_console_probe` (D651,
  D658, D660, D662), the export run (D663), and the
  `RtlConsoleMultiByteToUnicodeN` run (D664).
- **`m9_console`.** This case runs the probe under minwine through its own
  pseudoconsole and compares 1,652 lines with r4 in order. It passes under
  minwine. Its native run (46870934865, from 8bba970) passes, so the case
  is `native-windows`.
- **`m9_conio` and `m9_rtlconsole`.** `m9_conio` checks r1 to r3's conio
  values without a terminal. `m9_rtlconsole` replays D664's run.
- **Host tests.** PTY-backed tests on owned PTYs cover termios ownership
  and its restore after a fault or a panic. Neither the user's terminal
  nor fds 0–2 is ever used.

**3. Recorded differences** (the case does not compare them, and
`api/status.txt` names them):
- **`GetConsoleWindow` is NULL for every console.** Windows gives a
  pseudoconsole a hidden window, and a new console a visible one. minwine
  invents no window (Task 40 instruction 3).
- **New consoles are headless** unless the user names a terminal
  (`--new-console-terminal`, `MINWINE_NEW_CONSOLE_TERMINAL`).
  `AllocConsole` and `AllocConsoleWithOptions` stay `partial` for that
  reason.
- **`GetLargestConsoleWindowSize`** is the terminal's size. 26100's value
  depends on the display and font (D607).
- **Code page 932** is not available. minwine's `IsValidCodePage` has no
  DBCS page, so the DBCS lead-byte carry never runs.
- **The original title** is minwine's image path, longer than 26100's.
- **The last error after a successful call** is not reproduced. 26100
  leaves 6 or 187 after some calls, and minwine leaves the caller's value.
  Likewise `CreateFileW("NUL", CREATE_ALWAYS)` leaves 183 under minwine
  and 0 on 26100: a small follow-up for the file-object owner.
- **`ConsoleFlags`.** Only bit 0 is written. 26100's pseudoconsole child
  shows `0x6`.
- **Handle values** freed by `FreeConsole` are reused differently.
- **UCRT state after `_cgets_s(size 1)`** is not modelled (D660).
- **`_beep`** waits without sound (D656). Mouse input makes no records
  (D652).
- **A user's terminal** is never cleared. Cells minwine did not write read
  as blank, and the cursor is assumed until a call that needs it asks the
  terminal once (D653).
- **The VT subset** of D653 item 3 is shadowed. Other sequences, such as
  `DECSTBM` and a program's own alternate screen, pass through and leave
  the shadow as it was.
- **Window offsets** are not applied to rendering: a window not at 0,0 is
  not drawn as Windows would.
- **Caps:** 8 screen buffers of 2M cells; a 4,096-record input queue; 256
  listed processes; titles of 32,767 units.
- **Waits.** A change by another process reaches this process's waiters
  within a 100 ms tick.

**4. Interpretations not measured natively** (conio, slice 7):
- `_cgets_s`'s lone line feed, which explains r1's and r3's empty lines;
- the extended-key codes other than F1 and Up;
- echo only of freshly read characters;
- narrow conio output through the CRT locale's code page;
- `_kbhit` dropping peeked records that cannot give a character;
- `EBADF` from `_cgets_s` without a console;
- the input modes set during cooked reads.

Each holds until a probe or a program shows otherwise.

**5. msvcrt's conio rows** stay POST, where the ledger puts them.

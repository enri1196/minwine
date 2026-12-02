# D657. M9 Task 40: console probe r2, the points D651 to D656 leave to check

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** D651 to D656 leave a few points "to check (probe r2,
<family>)". `m9_console_probe` gains families for them, and its own fixes,
and is run natively again as r2. r1's families keep their lines unchanged,
so r1 and r2 stay comparable; the only change is removing r1's `info=`
field (item 2). Recorded before the probe's change.

**1. New families**, after r1's, in r1's process model (D650 item 3):
- **`dosnames`** (D651 item 2). `RtlIsDosDeviceName_U`,
  `RtlDosPathNameToNtPathName_U` and a `CreateFileW` open for read of
  these names, bare, in `C:\Windows\` and with `.txt`, `:` and a trailing
  space: `NUL`, `AUX`, `PRN`, `COM1`, `COM9`, `LPT1`, `LPT9`, `COM0`, and
  `NUL` with a second extension (`NUL.a.b`). Each open prints ok or error,
  and the file type. A file it creates by accident is deleted by its
  `\\?\` path, as `handles` does.
- **`write-unprocessed`** (D653 item 2). Output mode 0 and `0x2`, writing
  each C0 control from `0x00` to `0x1F` and `0x7F` between two letters,
  through `WriteConsoleW`. Prints each one's `-screen-` cell and the
  cursor.
- **`screen`** (D653 item 4).
  - `WriteConsoleOutputCharacterW` across the buffer's end, and with a
    position outside.
  - `FillConsoleOutputCharacterW` and `FillConsoleOutputAttribute` with
    counts past the buffer's end, and their written counts.
  - `ReadConsoleOutputCharacterW` past the end.
  - `ReadConsoleOutputW` and `WriteConsoleOutputW` with a region partly
    outside: the clipped region they write back.
  - `ScrollConsoleScreenBufferW` with and without a clip rectangle, and the
    fill.
  - `SetConsoleTextAttribute` and the next write's attributes.
  - `CreateConsoleScreenBuffer` plus `SetConsoleActiveScreenBuffer`:
    `GetConsoleScreenBufferInfo` on each, and what `CONOUT$` opens while
    the second is active.
- **`alloc-null-std`** (D655 item 3). A child that sets its three std
  handles to NULL, calls `FreeConsole`, then `AllocConsole`, then
  `AttachConsole` of a holder. After each it prints its std handles (null,
  same, or a console handle and its kind).
- **`ungetch-depth`** (D656 item 3).
  - `_ungetch` of 1 to 20 characters: the first that returns `EOF`, then
    the order `_getch` returns them in.
  - `_ungetwch` the same.
  - Whether a grandchild started with flags 0 then sees a pushback, by
    `_kbhit` and `_getch` with a bounded wait.
- **`cgetws-sizes`** (D656 item 4). `_cgets_s` and `_cgetws_s` with sizes
  1 to 8 on the line "abcdefg\r". Each prints the return, the count, the
  buffer, and what the next `_cgets_s(64)` reads.

**2. Probe fixes.**
- **The `info=` field goes.** `handles-ntopen` stops printing the IOSB
  `Information` value as `info=`; on 26100 it is a kernel address (D651
  item 8).
- **The `begin-<family>` lines** that `fam` prints are kept as they are.
- **The new families keep r1's limits:** 20 s each, and no family starts
  after 230 s. Each uses the ready/sent script mechanism only when it
  needs typed input.

**3. Run.**
- The command is D650 item 5's.
- The artifacts are filed unedited under
  `docs/m9-evidence/task40-console-r2-windows/m9_console_probe/`.
- The entry that applies r2 amends the entries whose points it settles,
  before the code that follows them.

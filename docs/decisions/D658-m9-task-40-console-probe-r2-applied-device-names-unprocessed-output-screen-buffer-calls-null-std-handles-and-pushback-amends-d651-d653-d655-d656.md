# D658. M9 Task 40: console probe r2 applied: device names, unprocessed output, screen-buffer calls, NULL std handles and pushback (amends D651, D653, D655, D656)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run r2 of `m9_console_probe` is filed in
`docs/m9-evidence/task40-console-r2-windows/m9_console_probe/`: GitHub run
46835212259, windows-2025, 10.0.26100.33828, built from 68343ad, exit 0,
every family complete. It settles D657's points as below, before the code
of the slices they govern. "(r2 <key>)" names the line.

**1. r1's families repeat, apart from two lines.** r2 prints r1's lines
again, except `alloc-alloc-std-out` and `alloc-alloc-options-std-err`. In
those, a std handle slot left stale by `FreeConsole` now names one of the
handles `AllocConsole` opened (`type=2`, `hflags=0x0`), because handle
values are reused. The case does not compare the stale-std lines of
`alloc` after an `AllocConsole`, in either run.

**2. DOS device names (amends D651 item 2; r2 `dosnames-*`).**
- **Recognized bare.** `NUL`, `AUX`, `PRN`, `COM1` to `COM9` and `LPT1` to
  `LPT9` are device names when bare, with a trailing colon, or with
  trailing spaces (`RtlIsDosDeviceName_U` offset 0, length 6 or 8;
  `RtlDosPathNameToNtPathName_U` `\??\<NAME>`).
- **Not recognized.** With an extension (`NUL.txt`, `NUL.a.b`, `COM1.txt`)
  a name is an ordinary file name, relative to the current directory.
- **In a directory, only `NUL`.** `C:\Windows\NUL` is still the device
  (offset 22, `\??\NUL`). `AUX`, `PRN`, `COMn` and `LPTn` in a directory
  are ordinary paths.
- **`COM0`** is not a device name. `COM0:` as a file name fails with
  `ERROR_INVALID_NAME` (123).
- **Opens.** `NUL` opens, as a char device. `AUX`, `PRN`, `COMn` and `LPTn`
  fail with `ERROR_FILE_NOT_FOUND` (2) on the runner (no such device),
  which is what minwine's `OBJECT_NAME_NOT_FOUND` already gives.
- **minwine's rule.** `rtl::path::dos_device` follows these rules for
  every name. D651's console names (`CON`, `CONIN$`, `CONOUT$`: bare only)
  are the same rule.

**3. Unprocessed output (amends D653 item 2; r2 `write-unprocessed-*`).**
- **What the buffer holds.** With output mode 0 or `0x2`, every C0 control
  and `0x7F` is stored in the cell as its own code (`a\u0001b`) and moves
  the cursor one column (cursor 3,y). Nothing is interpreted, not even `\n`
  or `\b`.
- **What the terminal gets** is minwine's choice: the cell's CP437 glyph
  (U+263A for `0x01`, and so on, with `⌂` for `0x7F`). The pseudoconsole's
  rendering is not a contract (D650 item 2).

**4. Screen-buffer calls (amends D653 item 4; r2 `screen-*`, with the
probe's arguments in its source).**
- **`WriteConsoleOutputCharacterW`.**
  - It continues past the row's end onto the next row
    (`woc-row-end` "abc" then "def"). It stops at the buffer's end, and
    reports the count written.
  - A start outside the buffer (x ≥ width, y ≥ height, or negative) fails
    with 87 and n=0 (`woc-outside-*`).
  - It never moves the cursor (`woc-across-cursor 0,0`).
- **`FillConsoleOutputCharacterW` and `FillConsoleOutputAttribute`.** They
  clip at the buffer's end (`fill-*-past` count 20, n=5; `fill-*-all`
  count 2100, n=2000). A start outside the buffer succeeds with n=0
  (`fill-*-outside`), unlike the write.
- **`ReadConsoleOutputCharacterW`.** It clips at the end (`roc-past` n=3).
  A start outside succeeds with n=0 and nothing read (`roc-outside`).
- **`ReadConsoleOutputW` and `WriteConsoleOutputW`.** They clip the region
  to the buffer and write the clipped region back. Cells map by buffer
  coordinate into the caller's grid (`rco-far` region 78,23,79,24,
  `rco-near` 0,0,1,1, with the grids r2 prints; the same for `wco-*`).
- **`ScrollConsoleScreenBufferW`.**
  - It moves the source rectangle to the destination. The parts of the
    source the destination does not cover get the fill cell (character
    and attribute `0x1E`).
  - With a clip rectangle, only cells inside the clip change
    (`scroll-clip-4`, `-5` keep their old cells beside the clip).
  - minwine matches r2's grids line by line for the probe's arguments.
- **`SetConsoleTextAttribute`** sets the attribute of later writes
  (`text-attr` 0x1e on three cells, then 0x7 past them).
- **A second screen buffer.**
  - `CreateConsoleScreenBuffer` gives one of the console's size, with its
    cursor at 0,0 and attribute 0x7 (`csbi-new`).
  - `SetConsoleActiveScreenBuffer` makes it active: `CONOUT$` then opens
    it, and the old buffer keeps its contents (`conout-new-active` "NEW",
    `conout-back` "OLD" after switching back).

**5. NULL std handles across Alloc and Attach (amends D655 item 3; r2
`alloc-null-std-*`).**
- `AllocConsole` and `AttachConsole` give each NULL std handle the
  console's handle of its kind: an input handle for stdin, output handles
  for stdout and stderr, all distinct (`alloc`, `attach-holder`).
- A non-NULL std handle is kept (r1). D655's rule stands, now observed.

**6. Pushback (amends D656 item 3; r2 `ungetch-depth-*`).**
- `_ungetch` holds 3 characters, first in first out. The 4th returns `EOF`
  (`ungetch-push first-eof=4`, `-order` A B C).
- `_ungetwch` holds 1; the 2nd returns `WEOF` (`ungetwch-push
  first-eof=2`). It is a separate buffer from `_ungetch`'s.
- Pushback belongs to the process. A grandchild started with flags 0 does
  not see it (`grand-pushback-kbhit 0`, its `_getch` reads the injected
  key), and the parent still has it afterwards (`after-grand` 0x5a).
- D656's 16-character pushback is replaced by these depths.

**7. Line reads stay open (D656 item 4).**
- r2's `cgetws-sizes` is inconclusive. After `_cgets_s` of size 1 (which
  raised the invalid-parameter handler, `iph=1`, and left "a" pending),
  every later read in the family returned empty, so the typed lines never
  reached the calls. That is a fault in the probe's sequencing, not
  evidence about UCRT.
- D656 item 4 stands for r1's case (size 4) only. Slice 7 reruns the
  family, fixed to start each size from an input buffer known to be empty,
  as native run r3 before its code.

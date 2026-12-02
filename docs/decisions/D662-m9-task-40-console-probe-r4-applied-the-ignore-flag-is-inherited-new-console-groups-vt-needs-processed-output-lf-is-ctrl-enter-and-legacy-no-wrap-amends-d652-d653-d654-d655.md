# D662. M9 Task 40: console probe r4 applied: the ignore flag is inherited, new-console groups, VT needs processed output, LF is Ctrl+Enter, and legacy no-wrap (amends D652, D653, D654, D655)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run r4 of `m9_console_probe` is filed in
`docs/m9-evidence/task40-console-r4-windows/m9_console_probe/`: GitHub run
46862715236, windows-2025, 10.0.26100.33828, built from cc80463, exit 0,
every family complete. Earlier families repeat r3's lines, except the
stale std-handle lines of `alloc` after `FreeConsole`, whose handle values
are reused (D658 item 1). The case compares none of the `alloc` lines that
describe a stale std slot. r4 settles D661's five points, and four of
slices 3 to 6's interpretations change. A fix-up slice applies them before
the case. "(r4 <key>)" names the line.

**1. The ignore flag is inherited (amends D654 item 2; r4 `ctrl-inherit-*`).**
- **Inherited by every child.** A child gets its creator's `ConsoleFlags`
  bit 0, whatever its creation flags: flags 0, `CREATE_NEW_PROCESS_GROUP`
  and `CREATE_NEW_CONSOLE` all start with `0x1` when the creator's bit is
  set (`grand-ign-*-params consoleflags=0x1`). Such a child ignores
  `CTRL_C_EVENT` and survives it (`grand-ign-zero-exit code=0x0`).
- **Cleared in the creator, clear in the child.** The child starts with 0,
  and a `CTRL_C_EVENT` ends it with `0xC000013A` (`grand-clr-zero-*`).
- **`CREATE_NEW_PROCESS_GROUP`** sets bit 0 in addition (D654 item 2;
  r1), except with a new console (item 2).

**2. A new console's group (amends D655 item 1; r4 `newconsole-group-*`).**
- **`CREATE_NEW_CONSOLE | CREATE_NEW_PROCESS_GROUP`.**
  - The child leads its own group: `GenerateConsoleCtrlEvent(
    CTRL_BREAK_EVENT, <its id>)` succeeds, and its handler runs
    (`with-group-gen-break-self 1 0`, calls n=1).
  - Its ignore bit is not set: `consoleflags=0x0` from a creator whose bit
    was clear.
  - It is its console's only process (`process-list 1`).
- **`CREATE_NEW_CONSOLE` alone.** The child is in no group of its own:
  the same call fails with 87 (`alone-gen-break-self 0 87`).
- **Slice 6's choice** (a new group's child keeps the ignore bit with a new
  console) changes: with a new console, bit 0 is the creator's bit only.

**3. VT processing needs processed output (amends D653 item 2; r4
`vt-unprocessed-*`).**
- **Without `ENABLE_PROCESSED_OUTPUT`** (modes `0x4` and `0x6`), escape
  sequences are not interpreted. `ESC` and `LF` are stored in the cells as
  their codes, every character moves the cursor one column, and attributes
  stay `0x7` (`screen-sgr-0x4` "A\x1b[1mB\x1b[0mC" cursor 11,
  `screen-lf-0x4` "A\nB" cursor 3).
- **The rule.** Unprocessed output follows D658 item 3 whatever bit `0x4`
  says. VT applies only when `0x1` and `0x4` are both set.

**4. LF is Ctrl+Enter and does not end a line (amends D652 items 2 and 3;
r4 `lf-line-*`).**
- **The records.** A `0x0A` byte from the terminal becomes Ctrl+Enter:
  - a `VK_CONTROL` key-down (scan `0x1D`, character 0, state `0x8`);
  - `VK_RETURN` down and up (scan `0x1C`, character `0x0A`, state `0x8`);
  - `VK_CONTROL` up (state 0).

  That is four records (`lf-line-rec-4..7`).
- **In a cooked line** the `0x0A` character is dropped and does not end
  the line. "ab\ncd\r" reads as "abcd\r\n" (`read-1`), with nothing left
  over (`read-2` waits).
- **Typeahead from before minwine took the TTY.** Slice 3 ended lines at LF
  too, because typeahead the kernel's canonical line discipline had already
  handled arrives with `ICRNL` applied. That rule goes.
  - When minwine takes the TTY's input side, it reads the bytes already
    queued at that moment (`FIONREAD`). It turns their `LF` into `CR`,
    because those bytes passed through `ICRNL`.
  - Every later byte is raw, and `0x0A` is Ctrl+Enter.
  - A TTY whose saved termios had `ICRNL` clear gets no such translation.

**5. Legacy no-wrap (amends D653 item 2; r4 `nowrap-legacy-*`, r1
`wrap-0x1`).**
- **Processed output, wrap off, no VT (mode `0x1`).**
  - When a write reaches the last column, the cursor returns to the column
    where that write began, and the write continues there.
  - Eight 10-character writes from column 0 leave the cursor at 70, so the
    eighth write ended back at its own start (`digits-0x1` cursor 70,5).
    "ABCDE" then overwrites columns 70 to 74, giving cursor 75 and the row
    "…0123456789ABCDE56789".
  - r1's single 85-character write from column 0 gives cursor 5, with the
    last five characters over columns 0 to 4: the same rule.
- **With VT on (mode `0x5`).** The cursor stays on the last column, and
  each further character overwrites it (`digits-0x5` cursor 79; row ends
  "…678E").

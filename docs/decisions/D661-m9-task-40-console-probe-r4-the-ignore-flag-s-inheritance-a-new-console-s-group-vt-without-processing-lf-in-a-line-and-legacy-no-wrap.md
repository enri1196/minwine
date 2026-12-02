# D661. M9 Task 40: console probe r4: the ignore flag's inheritance, a new console's group, VT without processing, LF in a line, and legacy no-wrap

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D662
- **Superseded by:** —

**Decision.** Slices 3 to 5 met five points that r1 to r3 did not observe.
minwine's code follows an interpretation of each until it is observed.
`m9_console_probe` gains one family per point for native run r4, after
r3's. The earlier families keep printing what they printed. Recorded
before the probe's change.

**1. `ctrl-inherit`: does the ignore flag reach a child? (D654 item 2.)**
- **The setup.** The child calls `SetConsoleCtrlHandler(NULL, TRUE)`. It
  then starts grandchildren with flags 0, with `CREATE_NEW_PROCESS_GROUP`,
  and with `CREATE_NEW_CONSOLE`.
- **What each grandchild prints.** Its `ConsoleFlags` and whether a
  `CTRL_C_EVENT`, which the child generates to group 0, ends it. A
  grandchild with no handlers sleeps 3 s, so a surviving one exits 0.
- **Then.** The child clears the bit and repeats with flags 0.
- **Why.** Microsoft documents the flag as inherited. minwine starts every
  child but a new group's with it clear (slice 5).

**2. `newconsole-group`: the group of a new console's first process (D655
item 1).**
- **The setup.** A grandchild started with `CREATE_NEW_CONSOLE |
  CREATE_NEW_PROCESS_GROUP` prints its `ConsoleFlags`, then calls
  `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, <its own id>)`.
- **What it prints.** The call's result and error, and whether its own
  handler ran.
- **The same with `CREATE_NEW_CONSOLE` alone.**

**3. `vt-unprocessed`: VT processing without processed output (D653 item
2).**
- **The setup.** Output mode `0x4` and `0x6`, writing "A\x1b[1mB\x1b[0mC"
  and "A\nB".
- **What it prints.** The `-screen-` row, the attributes, and the cursor.
- **Why.** Slice 4 applies VT whenever bit `0x4` is set.

**4. `lf-line`: does LF end a cooked line? (D652 item 3.)**
- **The setup.** Line mode, the script types "ab\ncd\r". A 64-character
  `ReadConsoleW` runs behind a 2 s watchdog.
- **What it prints.** The count and text, then a second read's.
- **Why.** Slice 3 ends a line at LF too.

**5. `nowrap-legacy`: where text goes past the last column without wrap
(D653 item 2).**
- **The setup.** Output mode `0x1`. The child writes "0123456789" eight
  times and then "ABCDE" from column 0 of a cleared row.
- **What it prints.** The row's 80 cells, the next row's first 10, and the
  cursor. The same with mode `0x5`.
- **Why.** Slice 4 inferred from r1's `wrap-0x1` cursor 5,5 that the
  cursor goes back to column 0 of the same row.

**6. Run.** As D650 item 5. The artifacts are filed unedited under
`docs/m9-evidence/task40-console-r4-windows/m9_console_probe/`. The entry
that applies r4 amends D652 to D655 where it differs, before the case.

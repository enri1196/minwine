# D659. M9 Task 40: console probe r3, where a short read's remainder lives, and the cgets-sizes family rerun

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `m9_console_probe` gains two families for native run r3.
Run r1's and run r2's families keep printing what they printed. r3
settles two points before the code that depends on them. Recorded before
the probe's change.

**1. Where a short read's remainder lives (D652 item 3).**
- **The question.** D652 keeps the unread rest of a cooked line "pending on
  the console". conhost may instead keep it per input handle object, so
  that duplicates and inherited copies of a handle share it, and a separate
  `CONIN$` open has its own. Slice 3 is built per handle object until r3
  says otherwise.
- **Family `pending`** answers it. Typed input comes through the
  ready/sent script; each step is "abcdef\r".
  - Handle A is a `CONIN$` open. It does a 3-character `ReadConsoleW`.
  - Then a second `CONIN$` open B reads with a 64-character buffer, behind
    a guard: a 2 s watchdog types "#\r" if B blocks, and the line says
    `unblocked=yes|no`.
  - Then A reads.
  - Then a `DuplicateHandle` of A reads.
  - The same is done through the std input handle and a grandchild started
    with flags 0, which reads with its inherited std input after the
    parent's short read.
  - Each read prints its count and text.
- **Family `cgets-sizes`** replaces r2's `cgetws-sizes`, which was
  inconclusive (D658 item 7).
  - Each size of `_cgets_s` and `_cgetws_s`, 1 to 8, runs in a grandchild
    of its own: a fresh UCRT and a fresh `CONIN$`.
  - Before each call, `FlushConsoleInputBuffer` empties the buffer. The
    grandchild writes "abcdefg\r" with `WriteConsoleInputW`, then makes
    the call.
  - It prints the return, the count, the buffer, whether the
    invalid-parameter handler ran, and the number of input records left.
  - It then drains what is left with `_cgets_s(64)`, also bounded by a 2 s
    watchdog that types "#\r".

**2. Run.** As D650 item 5. The artifacts are filed unedited under
`docs/m9-evidence/task40-console-r3-windows/m9_console_probe/`. The entry
that applies r3 amends D652 and D656 before the code that follows them.

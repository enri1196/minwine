# D660. M9 Task 40: console probe r3 applied: a short read's remainder is per handle, and the _cgets_s and _cgetws_s sizes (amends D652, D656)

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Native run r3 of `m9_console_probe` is filed in
`docs/m9-evidence/task40-console-r3-windows/m9_console_probe/`: GitHub run
46838938188, windows-2025, 10.0.26100.33828, built from 0a6c14c, exit 0,
every family complete. It settles D659's two points, before the code of
slices 3 and 7. "(r3 <key>)" names the line.

**1. A short read's remainder belongs to the handle (amends D652 item 3).**
- **The rule.** The unread rest of a cooked line belongs to the input
  handle that read it, and later reads through that handle return it first
  (`pending-conin-rest`, `-std-rest` "def\r\n").
- **Who shares it.** A `DuplicateHandle` copy in the same process shares it
  (`conin-share-dup`, `std-share-dup` "def\r\n").
- **Who does not share it.** These get only new input:
  - another `CONIN$` open (`conin-b`, `std-b`: the read waits, and the
    watchdog's "#" arrives);
  - a child's inherited copy of the handle (`grand-reader-read` "#",
    `unblocked=yes`), because a child's console handles are new objects of
    its own.
- **minwine's rule.** The remainder lives in the console handle's object in
  the NT layer, not in the shared record. D652 put it "on the console";
  that changes.

**2. `_cgets_s` and `_cgetws_s` (amends D656 item 4; r3 `cgets-sizes-*`).**
- **The input.** Each size starts from an empty input buffer, with
  "abcdefg\r" written as records.
- **Size *k* from 2 to 8.** Both functions return 0 and read *k* − 1
  characters, NUL-terminated, as the count (`cgets-s-4` "abc" n=3,
  `cgetws-s-8` "abcdefg" n=7).
  - The rest of the line, with its `\r\n`, stays with UCRT's console
    handle. The next `_cgets_s(64)` returns the rest without the line end
    ("defg"), and the one after returns an empty line (the `\r\n` left).
  - When *k* − 1 covers the whole line, the next read returns the empty
    line at once (`cgets-s-8-left-0` empty).
- **`_cgetws_s` with size 1** returns 0 with an empty string, count 0, and
  reads nothing: all 16 records stay queued (`cgetws-s-1-call
  records=16`), and the next read returns the whole line.
- **`_cgets_s` with size 1** calls the invalid-parameter handler once and
  returns 0, with an empty string and count 0 (`cgets-s-1-call iph=1`).
  - It consumes the line: one record is left.
  - The next `_cgets_s(64)` returns "a", and later reads in r3 return empty
    lines without reaching the "#" the drain typed.
  - minwine matches the call line. The aftermath depends on UCRT's
    internal buffer, and is not modelled: a recorded difference, which the
    case does not compare (`cgets-sizes-grand-cgets-s-1-left-*`).
- **`_cgets` and `_cgetws`** (the legacy forms) keep D656's rule: the
  buffer's first element is the size.
- **r1 and r2.** r1's `conio-cgetws-s` line (n=0, empty, the line left)
  came from the remainder a previous `_cgets_s` had left on UCRT's handle,
  not from a size rule. Under the rules above, minwine reproduces r1's
  `conio-cgets-*` lines as r1 ran them.
- **r2's `cgetws-sizes` family** is superseded by r3's `cgets-sizes`. The
  case does not compare it.

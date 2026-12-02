# D656. M9 Task 40 slice 7: UCRT conio: console handles, the getch family, pushback, cgets, cputs, and the conio printf and scanf entries

- **Status:** active
- **Recorded:** 2026-12-02
- **Milestone:** M9
- **Amended by:** D658, D660
- **Superseded by:** —

**Decision.** Slice 7 implements the 72 `crt-conio` rows Task 01 gave Task
40 (`docs/m9-api-scope.tsv`, rule `conio-crt`). They are ucrtbase's conio
names, their `api-ms-win-crt-*` sets, the `_o_` names, `_kbhit` and
`_beep`. Slice 7 applies r1's `conio` family
(`docs/m9-evidence/task40-console-r1-windows/`). msvcrt's conio rows stay
POST, where the ledger puts them. Recorded before slice 7's code. "(r1
<key>)" names the evidence line.

**1. Handles.**
- **Where conio reads and writes.** conio reads `CONIN$` and writes
  `CONOUT$`, which ucrtbase opens itself on first use and keeps. It never
  reads stdin, so it reads the console even when stdin is a pipe
  (`pipe-stdin-getch` 0x63).
- **No console.** Without one the opens fail. Input then returns `EOF`
  (`_getch`, `_getwch`: `WEOF`), and output returns `EOF` (or -1 for
  `_cputs`).
- **Modes.** No conio call leaves the console's mode changed (every r1 line
  reads `mode=0x1f7`).

**2. The getch family.**
- **How `_getch` and `_getwch` read.** They read key-down records with
  `ReadConsoleInputW`, with the input mode set to 0 for the read and
  restored after it, as Microsoft's UCRT does. So Ctrl-C is the character
  3 and nothing is echoed (`screen-getch` empty).
- **The `e` forms** echo the character through `_putch`/`_putwch`
  (`screen-getche` "m").
- **What a key returns.**
  - A character is returned once per key-down record.
  - `_getch` converts it through the console's input code page: "é" is
    `0x82` under 437, and `0xC3`, then `0xA9` from the next call, under
    65001 (`getch-e-acute-*`). `_getwch` returns `0xE9`.
  - An enhanced key returns `0xE0` and then its code from the next call
    (`getch-arrow` `0xE0`, `0x48`). A function key returns `0x00` and then
    its code (`getch-f1` `0x00`, `0x3B`). The codes are the documented
    extended-key table for unshifted, Shift, Ctrl and Alt.
- **The other forms.** The `_nolock` forms are the same without the CRT
  lock (`getter-*_nolock`). The `_o_` forms are the same functions
  (`getter-_o_*`).
- **`_kbhit`** returns 1 when pushback is pending or a key-down record with
  a character or an extended code is queued. It peeks without waiting,
  and drops queued records that cannot produce a character. It returns 0
  before input and 1 after (`kbhit-before`, `-after`, `-pushback`).

**3. Pushback (r1 `conio-ungetch-*`, `-getch-after-two`, `-ungetter-*`).**
- **`_ungetch(c)` and `_ungetwch(c)`** return `c`, and the next get returns
  it before any console input.
- **Two pushbacks in a row** both succeed and come back in the order pushed
  (`ungetch-v` 118, `-w` 119, then `0x76`, `0x77`). minwine keeps a
  first-in, first-out pushback per process of up to 16 characters.
  Pushing `EOF`, or past 16, returns `EOF`.
- **The real depth, and whether another process sees a pushback,** are not
  in r1: "to check (probe r2, ungetch-depth)".
- **`_cscanf`'s terminator** is pushed back the same way (`vcscanf`
  `left=0xd`).

**4. Lines (r1 `conio-cgets-*`, `-cgetws-*`).**
- **`_cgets_s(buf, size, &n)`** is a cooked `ReadConsoleA` of `size - 1`
  characters. The rest of the line stays pending on the console for the
  next read (D652 item 3: "abcdefg\r" into size 4 gives "abc" n=3, then
  "defg", then the empty rest of the line).
- **`_cgetws_s`** with r1's short buffer returns 0, n=0, and an empty
  string, and leaves the whole line pending (`cgetws-s` n=0, then
  "uvwxyz"). minwine reproduces that case. Other sizes are "to check
  (probe r2, cgetws-sizes)", and until then follow `_cgets_s`'s rule.
- **`_cgets` and `_cgetws`** (the legacy forms) use their buffer's first
  element as the size, as documented.

**5. Output.**
- **What the output calls return.** `_putch` returns its character, and
  `_putwch` its wide character (`putter-_putch` 80, `-_putwch` 233).
  `_cputs` and `_cputws` return 0 (`putter-_cputs`, `-_cputws`).
- **The printf entries.** `__conio_common_vcprintf`, its `_p` and `_s`
  forms, and the `vcwprintf` ones are the shared formatter
  (`crates/crt/src/printf.rs`) over a conio sink that writes through
  `WriteConsoleW`. They return the count of characters written
  (`putter-__conio_common_vcprintf` 5 for "42-ab").
- **`__conio_common_vcscanf` and `vcwscanf`** are the shared scanner
  (`crates/crt/src/scanf.rs`) over `_getche`/`_getwche` and pushback
  (`vcscanf ret=2 a=12 b=34`).
- **conio input is not stdio's input.** It has no buffer shared with
  `stdin` (Task 40 instruction 4).

**6. `_beep`.**
- `_beep(frequency, duration)` calls `Beep`. `Beep` is POST in the ledger
  and minwine plays no tones. So `_beep` waits `duration` milliseconds and
  makes no sound, and no audio device is opened: a recorded limitation.

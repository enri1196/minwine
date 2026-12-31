# D1465. memcmp gives -1, 0 or 1, and the letters are those of Windows' table

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1646
- **Superseded by:** —

**Decision.** Two repairs in code that several DLLs share, which the typing of
ucrtbase (D1463) had found and left. The user approved both on 2026-12-28.

## memcmp

`memcmp` of guest-common, which ucrtbase, msvcrt and vcruntime140 export, answers -1,
0 or 1. It gave the difference of the two bytes, which D827 had kept; this replaces
that sentence of D827. Native run C26 (52264620469,
`docs/m11-evidence/typed/C26`) shows it of the three DLLs and of ntdll, in both
widths. ntdll's `memcmp` did so already (D1400).

- Every guest DLL with a comparison has this function in it, so the machine code of
  nearly all of them changes there. The calls that the compiler makes use the sign or
  whether it is 0 only; no DLL's answer changes but for the three exports.
- The function and its byte loop are aligned to 16 bytes now. Without that the loop
  crossed a 64-byte line in ucrtbase, and a last byte that differs behind 15 equal ones
  took 6.5 ns where it had taken 4.4 ns.
- Measured in ucrtbase, old and new in turns, seven rounds, medians in ns:

  | bytes | x64 equal | x64 last differs | x86 equal | x86 last differs |
  |---|---|---|---|---|
  | 4 | 1.78, 1.71 | 2.09, 1.90 | 1.85, 1.87 | 1.80, 1.81 |
  | 8 | 2.67, 2.09 | 3.24, 2.67 | 2.77, 2.78 | 2.66, 2.84 |
  | 15 | 4.20, 2.86 | 5.15, 4.00 | 4.19, 3.57 | 4.19, 4.00 |
  | 16 | 1.14, 1.14 | 1.14, 1.14 | 4.19, 3.81 | 4.19, 4.00 |
  | 64 | 1.71, 1.52 | 1.72, 1.71 | 12.86, 12.90 | 13.15, 13.14 |
  | 256 | 3.94, 3.94 | 4.19, 4.19 | 57.87, 58.04 | 58.37, 59.46 |
  | 4096 | 66.05, 65.95 | 73.12, 73.82 | 793.5, 796.7 | 794.6, 798.3 |
  | 65536 | 959.7, 960.3 | 970.0, 968.3 | 12529, 12541 | 12532, 12539 |

- A form that compares the last 4 to 15 bytes in two overlapping words was up to four
  times as fast there in a program of its own. It is not taken: it is no part of the
  repair.

## The letters

`tools/nls/ctype1.py`, which computes CTYPE1 of every UTF-16 unit (D1402), has the
exceptions that native run C22 (52259299635, `docs/m11-evidence/typed/C22`) shows. The
run named the letters of U+0300 to U+0FFF, U+2000 to U+2FFF and U+A000 to U+AFFF, by
`GetStringTypeW` and by `iswctype` of ucrtbase and msvcrt, in both widths, all alike.

- Letters now: the Thai marks U+0E31, U+0E34 to U+0E3A and U+0E47 to U+0E4E.
- No letters now, only assigned: U+0374, U+2E2F, U+A67F, U+A717 to U+A71F and U+A788.
- These are 16 more and 13 fewer: the three units that D1402 could not name. With them
  the table has as many units of each mask as native run 51923981536 counted, so no
  difference in number is left. Outside the three pages the units themselves are
  computed, as D1402 says, and not seen one by one.

The users of the table are `GetStringTypeW`, `GetStringTypeExW` and `GetStringTypeA`,
kernelbase's test for white space in its string functions (unchanged: no bit but the
letter's differs), and the wide classes of ucrtbase and msvcrt, whose own few differences (D1402, D1463) are no letters of these
pages. ntdll's `isw*` functions and user32's `IsCharAlpha` have tables of their own and
are not touched.

## Tests

- `m11_crt_repairs` and its 32-bit twin: `memcmp` of the four DLLs for each length up to
  66 with each place of the difference, and the units above with their neighbours. Six of
  these seven lines fail with the old DLLs; ntdll's held before.
- `letters_as_windows` in `crates/crt` compares the three pages with the run, and
  `ctype1_as_windows` the counts, without the exception that it had.
- The random calls of run C24: 10,850 answers of 383,232 differ from Windows' now (12,292
  in 32 bits), and 12,290 (13,732) did before.

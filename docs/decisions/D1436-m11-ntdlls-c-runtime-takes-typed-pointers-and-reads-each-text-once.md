# D1436. M11: ntdll's C runtime takes typed pointers and reads each text once

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** D1646
- **Superseded by:** —

**Decision.** The C runtime names of ntdll.dll (`crtfmt`, `crtnarrow`, `crtnum`, `crtwide`, `crtpath`, `crtsort`, `crtmem`, `crtstr`, `crtctype`) say in their types what each argument is, and read a unit of the program's text once for each pass over it. A function that checks a text against a size stores no more than it checked. Bad arguments, full buffers and pointers that cannot be read are answered as native runs E1 to E4 show (`docs/m11-evidence/typed/`). This amends D984, D987, D1271, D1272 and D1400 where they say otherwise.

**Writes past a buffer.** All of these need a second thread that changes the text during the call. `m11_ntdll_crt_bounds own` shows them; the DLL before fails its 17 checks in both widths.
- `_strlwr_s`, `_strupr_s`, `_strset_s`, `_strnset_s` and the wide ones measured the text within its size, then changed it up to wherever its end was by then.
- `sscanf_s`, `_snscanf_s`, `swscanf_s` and `_snwscanf_s` measured a field against the program's buffer, then read it again and stored it without a limit.
- `_makepath_s` and `_wmakepath_s` went over the parts twice.

**Printing.** The user approved these three repairs of `crates/crt/src/ntprintf.rs` on 2026-12-30. ntdll is the engine's only user, for `DbgPrint` too.
1. *A full buffer ends the output.* `_snprintf(b, 4, "12345%s", bad)` is -1 with "1234" on Windows. Ours read the text, raised, and left the buffer empty. The output now ends at the first unit that does not fit: no argument is taken and no text read after it. An `_s` function ends behind `count` units, or behind `size` of them when that is less. Calls without a buffer count everything as before. Each unit is in the buffer before the next text is read, so what came before a fault stays. A `%s` is measured before anything of it is written, a counted string is not (E3, E4).
2. *`%lZ`.* `w` alone makes the string of a `Z` wide; `l`, `ll`, `L` and `h` do not.
3. *A string of a wrong length.* `%wZ` with an odd `Length` ends the output with -1, and what came before it is terminated. So does a NUL in an `ANSI_STRING` that a wide function prints.

**Other answers that changed**, all of E2 and E3:
- `_s` copies go over the text once and leave what they copied before a fault or behind the emptied first unit. `strncat_s` and `wcsncat_s` with a count of 0, and `_strnset_s(NULL, 0, c, 0)`, are 0. `_strset_s` and `_strnset_s` write on the way to the end.
- `atoi`, `_wtoi`, `_atoi64`, `_wtoi64`, `atol` and `_wtol` of NULL are 0. `mbstowcs`, `wcstombs`, `sscanf`, `sscanf_s` and `swscanf_s` of NULL raise; `_snscanf_s` and `_snwscanf_s` of NULL, or of more bytes than an `int` counts, are -1.
- `_splitpath`, `_splitpath_s` and `_wsplitpath_s` empty every place they were given when they fail. `_makepath_s` leaves what fitted.
- `bsearch` and `bsearch_s` call the comparison with a NULL key.
- `_snprintf` with a buffer and a count of 0 is -1. The bounded `_s` printers write a NUL as the last unit of their room, and empty only the first unit for a letter that is no conversion.
- `_strlwr`, `_strupr`, the wide and the `_s` ones do not write a unit that stays as it is, so a text in memory that is only readable is fine when nothing changes.

**Speed.** Texts are compared, searched and copied 16 bytes at a time. A block is read only from pages that a loop over single units would read too, and the first two units are looked at alone. Nanoseconds, before and now, runs in turn:

| Call | 64-bit | 32-bit |
|---|---|---|
| `strcpy`, 0 to 24 units mixed | 12.7, 5.0 | 11.1, 6.4 |
| `strcmp`, mixed | 16.2, 6.4 | 16.9, 7.1 |
| `wcslen`, mixed | 11.8, 2.7 | 13.6, 3.8 |
| `wcscat`, mixed | 13.5, 13.4 | 14.4, 15.7 |
| `strncpy`, mixed | 17.0, 14.3 | 21.3, 23.6 |
| `qsort` of 100 | 12600, 3500 | 14200, 3700 |
| `sscanf_s` "%d" | 39, 43 | 51, 57 |
| `_snprintf` "abc" | 11.8, 9.6 | 18.6, 14.2 |
| `_snprintf` "%s: %d of %08x" | 115, 94 | 166, 138 |
| `_snprintf` "%s" of 2,000 | 5666, 4922 | 7323, 4602 |

Slower than before: `wcscat` and `strncpy` in 32 bits, `sscanf_s` (its limit), and texts that always have the same length of 1 to 8 units, by up to 1.5 ns in 64 bits and 2 to 4 ns in 32 bits.

**Kept, though Windows differs.**
- *Not imitated:* `_itoa` in base 0 (Windows divides by zero) or 1 (it runs off the buffer); 64-bit `strncpy` and `strstr` reading ahead of what they need; garbage from `%S`, `%C` and `%hs` in scanning; `_snscanf_s` reading on behind the text's NUL; `mbstowcs` with a count of -1 failing in 64 bits only; what a copy that faults has written.
- *Open, for the user:* `%IZ` (no conversion on Windows) and `%.3Z` of a NULL `Buffer`; `crates/crt/src/scanf.rs` (`%[` without `]`, `%%`, `%d` of a lone sign, the text behind an emptied unit, a text without an end); best fit of the ANSI code page; `memcmp` over a missing page behind the first difference. ucrtbase and msvcrt end where Windows' do, but what came before a fault is not in the buffer (`crates/crt/src/printf.rs`, E4).

**Evidence.** Runs E1 (ended early by the probe's own fault) to E4. The test passes on Windows, 107 of 107 in both widths (E4). Four checks came later, and their answers are lines of E3 and E4: a counted string that faults, in both kinds of function, and a format without an end behind a full buffer, in both. 40,000 random calls in each width differ between the DLL before and this one in 1,829 answers, each by a rule above. minwine has no guard pages (D36), so the tests use pages without access and pages that are gone.

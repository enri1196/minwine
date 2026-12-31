# D1646. M11: the C runtimes scan and print as Windows does where memory ends

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The four points that D1436 left open in shared code are repaired, as the user asked on 2026-12-30: ntdll's `%IZ` and `%.3Z`, what is in a buffer when a print faults, the scanner, and `memcmp`. Each DLL answers as native runs E1 to E5 show for that DLL (`docs/m11-evidence/typed/`). This amends D1436 (ntdll's own guard goes, and its list of differences gets shorter), D183 (the scanner), D106 (the printer), and D827 and D1465 (`memcmp`).

**The write past a buffer.** It was in ntdll only. `crt::scanf` checks each unit's room as it stores the unit, except in a branch for ntdll, which measured a secure field first and then stored it without a limit: `sscanf_s` could write past the size when another thread made the text longer between the two. D1436 stopped that in ntdll's DLL, one level too high. The branch is gone, all three DLLs take one pass, and the guard is gone too. ucrtbase and msvcrt never had the fault: their checks in `m11_ntdll_crt_bounds own` pass before and after. A field that does not fit now leaves its text with the first unit emptied, as Windows does.

**ntdll's printer.** `%IZ` is no conversion and takes no argument. A precision does not shorten the "(null)" that stands for the text of a `STRING`.

**A print that faults.** ucrtbase and msvcrt write what they have before they read a text, and before they read the next page of the format, so the program's buffer has it. A `FILE` that has a buffer has it too (run E5). One without a buffer, and the console, get one write as before. Each unit could have been written at once, as in ntdll's printer; that would have changed the whole engine for the same result.

**The scanner.**
- No space is skipped before `%%`, in all three.
- A sign alone at the end of the text is `EOF`; with `%1d` in ucrtbase only.
- `%[abc` without its `]`: ucrtbase ends the scan. msvcrt and ntdll read on behind the end of the format, into whatever is there. Here the set ends where the format does, which gives the same for the units in it. `%[` and `%[^c` without an end store nothing.
- A text without an end raises with nothing stored, because Windows takes its length first. It does so for the whole text, and a program that reads a long text piece by piece then needs the square of its length. minwine looks for the end in the first 256 units only. A text whose missing end is further away raises when the scan gets there.

**`memcmp` and `strlen`.** The 64-bit `memcmp` read 16 bytes at a time and could touch a page behind the first difference; Windows does not. It now takes blocks up to the end of a page in either text and single bytes around it. The 32-bit `memcmp` and `strlen` take blocks in the same way. They are assembly, so the compiler cannot make them call themselves.

**Left as it was.**
- ntdll writes a NUL at a place of size 0. minwine does not: that is a write into no room.
- `%d` of a lone sign in ntdll's wide `swscanf_s`: not asked of Windows.
- msvcrt copies a text unit by unit, so `"x%s"` of the buffer itself gives "xxxxxx"; here it gives "xxello", as in ucrtbase.
- A text of known length (`_snscanf_s`, `__stdio_common_vsscanf` with a count) that has no end before that length: not asked.

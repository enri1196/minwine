# D1464. msvcrt is typed, and its descriptors, streams and answers hold as ucrtbase's do

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** msvcrt is converted as `docs/plans/typed-guest-dlls.md` says, on the functions that D1461 and
D1463 typed. The defects that this found are repaired, in what the two DLLs share for both. Native runs C8 and C11 to C36
(`docs/m11-evidence/typed/`) say what Windows does. It amends D121, D897, D1230, D1256, D1272, D1328, D1329,
D1418 and D1463.

**Types.** As ucrtbase's: streams, descriptors, locales, tables of functions and threads' data have types of their own in
exports, imports and DLL. `IoInfo` and `Status` are a descriptor's public entry. A thread's data keeps its size.

**Races and memory, shown on the old DLL:**
1. Descriptors had no lock, as ucrtbase's had none (D1463), with the same loss: mixed writes, lost bytes, two `_close` that
   close another file. Each has the lock that Windows declares in `__pioinfo`, and it is initialized now
   (`m11_crt_io_races`).
2. `strcpy` and `strcat` of a text that another thread changes could leave no end; they write their own NUL. `wcscpy` and
   `wcscat` do not, as on Windows (C32).
3. The counted `_mbs` functions of both DLLs read behind the count, and fault at the end of a page.
4. A bad pointer that the program catches left a lock held for good, in both DLLs: of a stream (`fread`, `printf`), a
   descriptor (`_read`, `_write`), the exit table (`_cexit`). `guest_common::ptr::keeping`
   gives back what a call owns when an exception abandons it (`m11_crt_held`).
5. By reading, not shown: `fflush(NULL)` held the list of streams while it waited for one.

**What differed from Windows, and is repaired.** `m11_msvcrt_repairs` has an example of each.
- *Formats.* A format is checked before anything is written where Windows does; `_p` functions refuse one argument in two
  types; `%f`, `%e` and `%g` round to 17 digits first and then again; `%a` rounds up from 9; short buffers.
- *Scans.* A `%n` behind the end of the input stores nothing unless it directly follows the conversion, or that one's field
  was full; `%lln` clears its variable.
- *Numbers.* `atoi`, `strtol`, `strtod` and their relatives set `errno` to 0; `atof` and the 64-bit ones do not.
- *Names.* `tmpnam` and its three relatives count each for itself: `\s`, the process's number in base 32, a point and the
  count. In ucrtbase they have the letters s, u, v and x; the rest of its names stays as D897 has it, for that is not the
  process's number (C35). `_tempnam` takes what exists, a file too, and the root when neither folder does.
- *Locales.* `setlocale` leaves `errno` 0 but for the name that the thread gave last, or got; `__crtLCMapStringW` takes a
  locale, an LCID and then the arguments of `LCMapStringW`.
- *State.* `_fmode` is 0 at first; `__badioinfo` is in text mode. ucrtbase's `_get_terminate` answers `abort`
  when nothing was set.
- *Case.* The Deseret letters beyond U+FFFF have theirs in `_wcslwr` and `_wcsupr`, but in "C".

**What stays different.** What D1463 lists, and:
- `scanf_s` of Windows' msvcrt fails with `EINVAL` and reads nothing (C11, C35), while `_scanf_s_l`, `wscanf_s` and
  `fscanf_s` work. Why is not known. Ours reads, as documented.
- `_snprintf_c` and `_swprintf_c` with room for 0 characters write a NUL behind the room on Windows; ours writes nothing.
- `fflush(NULL)` and `fopen` wait on Windows while another thread reads a stream that has no input yet; ours do not.
- `__dllonexit` with an end before its begin writes there on Windows; ours refuses. `__crtLCMapStringW` whose locale is no
  locale faults.
- The 32-bit msvcrt of Windows has none of the `float` functions (`sinf`, `_hypotf`; C35); ours has them, for programs that
  import them would not start otherwise.
- `m11_b_p19a_console` ended with 97 on Windows: it waits for a console that the runner has not.

**A golden is what Wine answers.** `msvcrt_stdio`'s had been changed by hand to C11's values. What Windows answers
otherwise is not printed there any more, but checked in `m11_msvcrt_repairs`; `m11_crt_slice3a` and
`m11_crt_slice3e` lose a line each for the same reason, checked in `m11_crt_repairs`.

**Tests.** `m11_msvcrt_repairs`, `m11_crt_held` and `m11_crt_io_races` (now for both DLLs), with their 32-bit forms. Every
line of the first two holds on Windows (C36, C32). With the DLL from before 48 of the first 62 lines of
`m11_msvcrt_repairs` are wrong (49 in 32 bits), and it ends there. Of the 383,232 random calls of run C24 8,894 answers
differ from Windows' now (9,620 in 32 bits), 32,261 (37,973) with the DLLs from before the typing.

**Speed and size**, old and new in turns, x64: `printf` of floating numbers 1620 to 1090 ns, `mbstowcs` 183 to 37,
`strstr` 60 to 51, `strchr` 22 to 9; `printf("%d")` 19 to 22, `getenv` 15 to 20, `fputs` 19 to 23. `atoi` takes 7 ns for 2.4 and `strtol` 11 for 8, because they set `errno`. The 64-bit DLL's code grew from
618,806 to 671,526 bytes, the 32-bit one's from 883,099 to 913,653.

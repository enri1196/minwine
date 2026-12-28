# D1463. ucrtbase is typed, and its descriptors, streams, exit and texts hold

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1464
- **Superseded by:** —

**Decision.** ucrtbase is converted as `docs/plans/typed-guest-dlls.md` says, with the parts of
crt-text that only it used, and `guest_common::{stdexcept, typeinfo}`. The defects that this found
are repaired, in what it shares with msvcrt for both. Where nobody had asked Windows, native runs
C8 and C11 to C30 did (`docs/m11-evidence/typed/`). It amends D104, D105, D106, D177, D192, D203,
D435, D864, D865, D890, D893 to D897, D1329, D1402, D1418 and D1461.

**Types.**
- A stream is `GuestPtr<File>`, a descriptor `Fd`, a locale `LocalePtr`, a jump, a table of
  functions, a thread's data and an exception what the header calls them; no export takes a bare
  address. The two CRT states, the program's and the `_o_` functions', are one argument, `State`.
- `lowio::hold` holds one descriptor, `stdio::with` one stream, until they go out of scope. `Block`,
  `Search`, the copy of a spawned program's arguments and the pipe of `_popen` free what they own.
- A text of a program goes from the program into a block once, and is then worked on there.

**Races and memory, shown on the old DLL** by `m11_crt_io_races`, `m11_crt_unload` and
`m11_crt_repairs`. The races fail there in 5 of 5 runs a width (`_setmode` in 4 of 5 in 32 bits), but for `freopen`
beside `fclose`, which failed in 1 of 10 and was found by reading:
1. Descriptors had no lock. Two `_write` in text mode mixed their bytes, `_read` lost what it had
   read ahead, `_filelength`, `_eof`, `_chsize_s` and `_locking` moved another thread's position,
   `_setmode` lost changes, `_dup2` left a moment without a file, and two `_close` closed the handle
   twice, which may be another file's by then. Each descriptor has its lock.
2. `fclose` and `freopen` looked at a stream before they held it, so that a stream could be closed
   twice, or its block given away while another thread wrote to it. `freopen` and `fopen` took their
   locks in opposite orders and could stop for ever.
3. `exit` in a function of `atexit` forgot the functions that were left. The exit table is held as
   on Windows: `exit`, `_exit` and `atexit` of another thread wait.
4. After `FreeLibrary(ucrtbase)` a thread's end called into the DLL that was gone: its
   fiber-local slot stayed. It is given back, and the threads' data with it.
5. `localeconv` wrote over the object that another thread, or the program, still read. Each set of
   conventions has an object of its own, which stays.
6. `getenv_s`, `_dupenv_s`, `_searchenv`, `rename` and `setlocale` read the program's text while they
   held a lock, and `_popen` lost a handle. They read it first.

**What differed from Windows, and is repaired.** The files under `typed/` have it line by line;
`m11_crt_repairs` holds an example of each.
- *Errors.* The order of `errno`, `_doserrno` and the invalid parameter handler, for about 400 calls;
  NULL names; `_lseek`, `_isatty`, `gets_s`, closed descriptors under a stream; `strerror(100)` to
  `strerror(140)`.
- *Files.* Which modes `fopen` and `_fdopen` take, how `fopen_s` shares, `NUL` as a device, `freopen`, a process
  without standard handles, wide text on streams, what `ungetc`, `ftell` and Ctrl+Z do.
- *Locales.* The names `setlocale` takes, keeps and gives back (`en-US.UTF-8` too), and Windows' names of them;
  the tables of `towupper` and `iswctype`; months far out of range.
- *Conversions.* What a character that the locale has not, half a character and a short buffer do in each of
  `wcstombs`, `mbstowcs`, `printf` and `scanf` and their `_s` forms; the sizes and ends of formats; a scan for a
  number that is too large (`ERANGE`) or ends in an exponent without digits (no number); the bits of NaNs.
- *Strings.* `strcoll`'s multibyte relatives go by the locale. `strxfrm` gives the sort key. `_strlwr` in a UTF-8
  locale changes letters of more than one byte. `strncpy_s` and its relatives fill as Windows does. The 32-bit counted
  comparisons that ignore case give a difference, and only until the program first chooses a locale or a code page
  the sign alone; D1418 had the sign for good.
- *Multibyte text.* The case of a byte goes by the page of `_setmbcp`, which is the ANSI one at first, and not by the
  locale. Page 932 has its own letters' case and refuses characters that it has not; half a character is handled
  as Windows does in each function. The `_ismbb` functions answer 1, and `_ismbc` ones have the classes of
  every character of page 932, the vendors' included.

**What stays different.**
- *Ours answers where Windows faults or ends the program*: NULL in the `_itoa` family, `bsearch`, `_findclose`,
  `strtok`, `_mbsspn` and its relatives, the `_nolock` functions and `_atoldbl`; a radix below 2; `_strerror_s`
  with too little room; `%.1hs` of a cut character; `_spawn*e`, which faulted with every environment that
  was tried.
- *Order.* `strcoll` and its relatives put punctuation in another order than Windows, and Japanese text of page
  932 is ordered by value: `crt::collation` has no such tables. `qsort` leaves equal elements in another
  order.
- *Data that minwine has not*: locales other than English, best-fit characters, code pages such as 1251 for
  `_setmbcp`, the characters that NEC and IBM have twice in page 932. `ccs=` modes are refused, as D105 says.
- *Bytes behind the end of a text*, where a call failed, or where `_mbsncat` writes a second NUL.
- `_atoldbl` of `nan` and `inf` gives a NaN and an infinity; the 64-bit Windows writes what is neither.
- About 4090 descriptors can be open, 8191 on Windows, because of the handles of a process.
- Two things that Windows has too: the table that `__getmainargs` gave can be freed by a later `_putenv`, and memory
  that runs out under the environment's lock calls the program's new handler there.

**Speed and size.** Old and new in turns: `printf` and `scanf` within 11 %, most text functions as before or faster,
`mbstowcs` in a quarter of the time. In 64 bits `getenv` went from 14.7 to 19.4 ns, because the name is copied before the
lock, and `strcpy_s` from 12.7 to 19.8. The 64-bit DLL's code grew from 887,702 to 950,406 bytes.

**Tests.** `m11_crt_io_races`, `m11_crt_unload` and `m11_crt_repairs`, with their 32-bit forms; every line of the last holds on
Windows (C30). 383,232 random calls a width are compared with Windows' answers (C24): ours differ in 12,290
(13,732 in 32 bits), the old DLLs in 32,261 (37,973), and nearly all of ours are the differences above.
`m11_crt_io_races` runs for ucrtbase alone until msvcrt is converted (D1464).

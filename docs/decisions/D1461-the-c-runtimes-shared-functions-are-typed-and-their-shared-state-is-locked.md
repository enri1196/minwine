# D1461. The C runtimes' shared functions are typed, and their shared state is locked

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1463
- **Superseded by:** —

**Decision.** crt-text, the functions that ucrtbase and msvcrt share, is converted as
`docs/plans/typed-guest-dlls.md` says, and with it the exports of both DLLs that end in it.
The rest of both DLLs is converted later. The defects that the conversion found are
repaired, and the edges of the contract follow native runs C2 (52145886854) and C4
(52148117732), `docs/m11-evidence/typed/`. It amends D104, D178, D675, D883, D893, D894 and
D1329.

**Types.**
- Text is `GuestPtr<U>`, with `U` its unit, so that one body serves the narrow and the wide
  function and a wide string no longer goes where a narrow one belongs. Sizes are `usize`.
- `LocalePtr` is a `_locale_t`; the environment's tables, callbacks (`FnPtr`), search handles,
  threads and `mbstate_t` have types of their own.
- `Block` is a block of the runtime's heap, which it frees; `Search` closes a search,
  `Loaded` gives back a DLL, `hold` releases a lock.

**Races and memory, each shown on the old DLLs** (`m11_crt_races`, 5 of 5 runs a width):
1. `raise` read the handler twice. When another thread changed it in between, it called
   address 0 or 1. The handler is taken in one step now.
2. In ucrtbase, `_putenv` in two threads lost variables and freed a table twice, and `getenv`
   read a freed one. The environment has a lock in each runtime. The text that `getenv` returns is
   still the program's to guard, as Learn says.
3. `_tzset` in two threads left the zone of an older `TZ` behind (ucrtbase; msvcrt shown in 32 bits only).
4. `_strlwr_s`, `_strset_s` and their relatives checked the string against the size, then ran to its
   end, wherever that was by then. They stay within the size.
5. `_spawn` and `_exec` measured the arguments, then copied them: one that grew meanwhile was
   written past the block. They work on copies.

**A comparison that ended the process.** `strcoll` and its narrow relatives converted text in a
UTF-8 locale through Rust's global allocator, which the runtimes do not have. The process ended
with `STATUS_INTERNAL_ERROR`. The text goes into a `Block`; without memory the result is
`_NLSCMPERROR` with `ENOMEM` (inferred).

**What differed from Windows, and is repaired.**
- *`errno` and the handler.* `errno` is set before the invalid parameter handler runs, so the
  handler finds it. The conversions of whole strings, a bad base and the `printf` family set it
  after. Ours always set it after.
- *`signal`.* `SIG_GET` gives the handler and leaves it. `SIG_SGE` and `SIG_ACK` are `SIG_ERR`
  without the invalid parameter handler, as an unknown signal is. Any other number is stored as a
  function. `SIGILL`, `SIGFPE` and `SIGSEGV` have a handler for each thread, the other signals one
  for the process.
- *Threads.* ucrtbase's `_beginthread` and `_beginthreadex` keep the DLL loaded that the function
  is in, until the thread ends. msvcrt's do not.
- *The narrow environment* is the one that the process had when the runtime was loaded, in both
  runtimes and in ucrtbase's two states. The wide one is made at its first use.
- *`_putenv_s`* takes a name with `=` up to there, where D883 inferred `EINVAL`. An empty name is
  `EINVAL`, and so are `_putenv("name")` and `_putenv("=value")`, all without the handler.
- *`_cwait`* of -1 and -2 is `ECHILD` at once; ours waited for the process and the thread itself.
- *`_findclose`* of a handle that is none is `EINVAL` without `_doserrno`; `_getdiskfree` above drive 26
  calls the handler.
- *`wctomb_s`* without a buffer, but with a size, is 0 and stores 0. A character that the code
  page lacks empties the buffer. *`wcrtomb_s`* without a buffer, but with a size, is `EINVAL`; without
  either it measures.
- *`_strset_s`* of a string without an end leaves an empty string, the character after it, and the
  last position as it was. *`_atodbl`* of NULL is 1 in ucrtbase.

Four expectations of `m11_crt_slice3b`, `3c` and `3d`, which came from Learn, are the runs' answers now.

**What stays different.** Ours does not fault where Windows does for a NULL string:
`_mbsnbcmp`, `_mbsstr`, `_mbspbrk`, `_mbscspn`, `_mbsspn`, `_mbstrlen`, `_atoldbl`, `_itoa`, `fread_s`, and
msvcrt's `_atodbl`. `_getdcwd` calls the handler once, Windows twice.

**Tests.** `m11_crt_races` and `m11_crt_edges`, with their 32-bit forms. Every line holds on Windows
(runs C5 52152076992, C6 52152383606 and C7 52154637478).

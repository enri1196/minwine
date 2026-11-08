# D182. Task 21 phase 3: corpus-required CRT exports and the oracle (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D204
- **Superseded by:** —

wcsxfrm English-US keys remain open: D212 STOP (run 42259262682).

Superseded in part by D204 (run 42213276670).

Recorded 2026-11-05 before phase-3 implementation, by the Claude Code
phase-3 session. It changes no scope, milestone or status vocabulary; it
records the design of the retained exports implemented in this phase.

**Re-derived state.** At the start of the phase `cargo xtask api-status --list
'*' --target M8` gives 1843 reference rows: 429 tested, 300 implemented, 966
partial, 148 missing. The 148 missing rows are 22 deferred math exposures, 27
exposures of the 15 phase-2 retained pairs (D181), and 99 exposures of
corpus-required pairs that phase 2 did not take up (phase 1's
`corpus-required` class: 108 rows, 59 host/name pairs, all still missing).
Phase 3 starts with the corpus-required CRT pairs, because approved corpus
programs import them.

**Oracle availability.** `cargo xtask oracle` works in this session's
environment (Wine 11.21; wineserver binds its socket). Normal behaviour gets
oracle goldens through that command only; documented Windows behaviour that
Wine does not share goes in `oracle = no` cases under D49. No golden is
written by hand. The D181 `k32_resources` golden was recorded the same way.

**Bounded string copies (`strcpy_s`, `strcat_s`, `strncpy_s` and the wide
forms; `wcstok_s`).** The decisions are pure arithmetic in a new safe
`crt::secure` module with host tests; ucrtbase copies the guest units.
Microsoft Learn's error tables apply: NULL destination is `EINVAL` with the
destination unchanged; NULL source is `EINVAL` with the first unit cleared;
a destination too small is `ERANGE` with the first unit cleared; `strcat_s`
on an unterminated destination is `EINVAL`, unchanged; `strncpy_s` copies the
lesser of `count` and the source length, `_TRUNCATE` copies what fits and
returns `STRUNCATE` (80) if anything was cut. Every error invokes the
invalid-parameter handler and sets `errno`. A size of 0 cannot have its first
unit cleared: Learn's `strcpy_s`/`strcat_s` tables say `ERANGE` while its
`strncpy_s` table says `EINVAL`, unchanged; all three use `EINVAL`,
unchanged (the parameter "must be greater than zero"). That is an unverified
choice. `wcstok_s` follows the `strtok_s` table.

Superseded in part by D204 (run 42213276670).

**Restartable and bounded conversions (`mbrtowc`, `mbrlen`, `wcrtomb`,
`mbstowcs_s`, `wcstombs_s`).** Over D177's locales. `mbstate_t` is UCRT's
8-byte object; its content is ours: pending UTF-8 lead and continuation
bytes for the multibyte direction, a pending high surrogate for `wcrtomb`.
NULL state uses one internal object per function. The restartable UTF-8
decoder is pure `crt` logic with host tests. Results follow Learn: 0 for the
null character, 1..count bytes, `(size_t)-2` for an incomplete but valid
prefix, `(size_t)-1` with `EILSEQ`. A character outside the BMP cannot be one
`wchar_t`; `mbrtowc` reports it as `EILSEQ` (unverified choice, as D177's
`mbtowc`). The `_s` forms follow Learn's tables: the return count includes
the terminator, NULL destination with size 0 sizes the result, the
destination is always terminated, `_TRUNCATE` gives `STRUNCATE` when it cut,
too small is `ERANGE` with an empty destination, an unconvertible character
gives `EILSEQ`, a zero count and an empty destination, without the handler.

**Small exports.** `_byteswap_ushort`/`_byteswap_ulong`; `_getpid` is
`GetCurrentProcessId`; `clock` follows D178's msvcrt contract (elapsed time
since the CRT attached, in 1000 units, -1 when it does not fit), with the
overflow arithmetic in `crt`; `__sys_errlist`/`__sys_nerr` expose the
existing `strerror` table (43 entries); `_wassert` writes Learn's message
"Assertion failed: <expr>, file <file>, line <n>" on stderr and calls
`abort`; `_wputenv`/`_wputenv_s` share `_putenv`'s table update (D181) with
the wide table first; `wcscoll`/`wcsxfrm` are ordinal in D107's locales,
which is the "C" locale's documented behaviour and only a subset of the
English (United States) locale's linguistic order (partial); vcruntime140's
`strrchr` forwards to ucrtbase as its `strchr` and `strstr` do. `_heapmin`
releases nothing and returns 0: a success stub, which claude.md allows only
because a target program (corpus-python) imports it; recorded as `stub`.
`_seh_filter_dll` has no Microsoft documentation of its filter decision and
stays missing.

Statuses are `tested` only where a passing case covers the whole documented
contract; every unverified choice above keeps its function `partial`.

Sources read 2026-11-05 (Microsoft Learn):
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strcpy-s-wcscpy-s-mbscpy-s?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strncpy-s-strncpy-s-l-wcsncpy-s-wcsncpy-s-l-mbsncpy-s-mbsncpy-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strcat-s-wcscat-s-mbscat-s?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/strtok-s-strtok-s-l-wcstok-s-wcstok-s-l-mbstok-s-mbstok-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbrtowc?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbrlen?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wcrtomb?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/mbstowcs-s-mbstowcs-s-l?view=msvc-170
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/wcstombs-s-wcstombs-s-l?view=msvc-170

Cited by Learn title only, not re-fetched in this session (unverified here):
"_byteswap_uint64, _byteswap_ulong, _byteswap_ushort", "_getpid", "clock",
"errno, _doserrno, _sys_errlist, and _sys_nerr", "assert macro, _assert,
_wassert", "_putenv_s, _wputenv_s", "_heapmin", "strcoll functions",
"strxfrm, wcsxfrm".

D182 continuation (2026-11-05, same session, after the first checkpoint):

- **Positional and secure printf.** `crt::printf` gains a `positional`
  configuration and an `Env::seek`. Every Win64 variadic argument takes one
  8-byte slot, so position n is slot n-1. Before writing, a `_p` format is
  checked against Learn's "printf_p Positional Parameters": no mixing of
  positional and ordinary specifications, every parameter from 1 to the
  highest used is used, positions 1.._ARGMAX (100); otherwise the handler
  runs and the call is -1 with `EINVAL`. Learn's examples are host tests.
  The `_p` buffer functions keep `__stdio_common_vsprintf`'s option rules.
  `__stdio_common_vf(w)printf_s` are the stream functions without positions:
  Learn's printf_s difference (format validation) is what every UCRT printf
  here already does. `__stdio_common_vsn(w)printf_s` follow Learn's
  `_vsnprintf_s` behaviour summary; where it has two rows for count 0 with a
  buffer, the specific row (terminate, -1) is used; a `%c` encoding error
  fails the call rather than skipping the character (partial).
  Learn page read: https://learn.microsoft.com/en-us/cpp/c-runtime-library/printf-p-positional-parameters?view=msvc-170 ,
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/printf-s-printf-s-l-wprintf-s-wprintf-s-l?view=msvc-170 ,
  https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/vsnprintf-s-vsnprintf-s-vsnprintf-s-l-vsnwprintf-s-vsnwprintf-s-l?view=msvc-170 .
Superseded in part by D204 (run 42213276670).

- **Files and descriptors** (`_getdrive`, `_mkdir`, `_wmkdir`, `_wrmdir`,
  `_wchmod`, `_wgetcwd`, `_wstat64i32`, `_findfirst64i32`,
  `_findnext64i32`, `_findclose`, `_dup`, `_dup2`, `_locking`, `_fsopen`,
  `freopen_s`) over kernelbase, in a new `ucrtbase::fsops` module and
  `stdio`. `_wrmdir` reports `ENOTEMPTY` for ERROR_DIR_NOT_EMPTY and
  ERROR_DIRECTORY (the oracle agrees). `_dup2` does not change the standard
  handles for 0..2. `_locking` uses exclusive locks and ten one-second
  retries. Their Learn pages were cited by title only; argument-check
  details stay partial until read.
- **NLS.** `CompareStringOrdinal` (code-unit order; ignore-case over D178's
  casing table only; a negative count is NUL-terminated, as the oracle, where
  Learn names -1), `GetUserDefaultLCID` (0x409), `IsValidLocale` (0x409
  only).
- **`_wassert`** ends its message with a blank line: Learn gives no line
  ending, the oracle prints "\r\n\r\n". The `crt_wassert` case clears
  `_CALL_REPORTFAULT` first, because UCRT's abort otherwise fast-fails
  (minwine does; Wine does not), and Learn's exit code 3 is what the case
  checks.
- **Oracle observations used as D49 differences** (Wine 11.21 through
  `cargo xtask oracle` and a direct run of each `_windows` case): Wine's
  `strcat_s` on an unterminated destination gives ERANGE; its `strncpy_s`,
  `wcsncpy_s` and `wcscat_s` skip the handler; its UTF-8 `mbrtowc`/`mbrlen`
  do not restart (2 and U+FFFD for a split U+20AC; 0x80 accepted); its
  `mbstowcs_s` returns 0 with `*ret` (size_t)-1 on an invalid character; its
  `_sys_errlist[ERANGE]` is the host's text; it skips the handler for the
  D182 file argument checks and leaves `errno` 0 on `_locking` conflicts; its
  `_vsnprintf_s(NULL, 0, 0, ...)` returns 1 (Learn: 0) and it faults writing
  to NULL for `_vsnprintf_s(NULL, 4, 0, ...)`. Wine agrees with D182's
  size-0 `EINVAL` choice. Wine rejects a `_p` parameter used with two types
  (`%1$ls` and `%1$d`); Learn does not say, and minwine does not check
  types. None of these is a Windows observation.
- **Evidence references.** For M8 rows, the obsolete `broker::tests::m4` and
  `broker::tests::sections` references now name `nt_layer::tests::m4` and
  `nt_layer::tests::sections` (D90 renamed the crate); both modules pass.
  The remaining stale M8 references are math rows (`crt::math::private_class`,
  `conformance:math_polynomial`, `_set_controlfp`'s `tests=none`), left for
  the deferred math review. Stale references of non-M8 rows (105, mostly
  `broker::tests::m4`/`m6`) are outside this task and unchanged.

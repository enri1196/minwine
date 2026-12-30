# D1271. ntdll's C runtime names and the rest of ucrtbase's

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1272, D1329, D1400, D1402, D1418, D1436
- **Superseded by:** —

ntdll exports the 158 C runtime names it lacked (string, memory, wide
string, number conversion, character class, printf and scanf families,
sorting, path splitting, `_errno`) and ucrtbase the 87 it lacked. The logic
is in `crates/crt` (`cstring`, `ntcrt`, `ntprintf`, and the modules ucrtbase
already used); ntdll's exports are in `guest-dlls/ntdll/src/crt*.rs`.
ntdll's follow D984 and D987: no locale, no invalid parameter handler, and
no function that writes `errno`. Both DLLs have them in both widths.

This was decided by the agent that built package P01 of the base API work,
from Microsoft Learn and the SDK's prototypes, without a native run. It is
flagged for review in the pull request.

It amends D987 in two points: `wcstoul` and its relatives also read the
digits of 17 other scripts, as ucrtbase's wide forms do, and ntdll has an
`_errno`.

## ntdll's rules

- **Symbols.** `memcpy`, `memmove` and `strlen` are alias lines in
  `exports.def` for guest-common's `global_asm!` symbols, as `memcmp` and
  `memset` are (D972, D11).
- **`_errno`** returns the address of a per-thread `int` that starts at 0,
  in a TLS slot ntdll reserves for itself, index 63 (`docs/abi.md`). No ntdll
  function writes it (inferred).
- **Classes and case.** The narrow classes are ASCII; -1 and 0x80 up have
  none. The wide ones and `iswctype` are Latin-1. `towlower` maps Latin-1
  only, `towupper` is `RtlUpcaseUnicodeChar`. `_wcsicmp`, `_wcsnicmp`,
  `_wcslwr`, `_wcsupr` and `_strlwr`, `_strupr` map A to Z only. `tolower` maps A
  to Z; `toupper` goes through the ANSI code page, and under UTF-8 leaves
  0x80 up alone (all inferred: Learn describes the CRT's, with a locale).
- **Comparisons.** `strcmp` returns -1, 0 or 1; `strncmp`, `wcscmp` and
  `wcsncmp` the difference. `_stricmp`, `_strcmpi`, `_strnicmp` and
  `_memicmp` return the sign on x86 and the difference on x64. Learn promises
  only the sign. Wine's test suite expects these values of Windows'
  `_strnicmp`; the others are inferred, and none is verified here.
- **Numbers.** `atoi`, `atol`, `_atoi64` and the `_wto*` forms wrap on
  overflow; `strtol`, `strtoul`, `wcstol`, `_wcstoi64` and `_wcstoui64`
  saturate. A NULL string or a bad base is 0 with `*end` the string (D987).
  `_itoa` and its relatives check nothing (Learn: undefined); their `_s`
  forms follow Learn's table.
- **`_s` string functions** return Learn's codes, call no handler, and leave
  or empty the destination as Learn's tables say.
- **printf.** The conversions are integers, text, characters, pointers and
  the Windows Driver Kit's counted strings (`%Z`, `%wZ`). A conversion ntdll
  does not have (floating point, `%n`) prints its letter and takes no
  argument, as D187 has it. A precision turns off the `0` flag (C, Learn).
  `_snprintf` returns the length when the text just fits, without a NUL,
  and -1 when it does not; with a NULL buffer and a count of 0 it returns the
  length. The `_s` forms with a count of 0 leave an empty string and return -1
  (D984).
- **scanf** has no floating-point conversions (inferred from printf's). The
  `_s` forms take an `unsigned` size after each text argument.
- **`qsort`, `bsearch`, `_lfind`** and the `_s` forms do nothing, or find
  nothing, when an argument is invalid (inferred: there is no handler).
- **`wcstombs`** of a NULL source is `(size_t)-1`, as D987's `mbstowcs`.

## ucrtbase's rules

- **Classes.** The `_l` forms of the character classes are the existing
  tables with the given locale. `__iscsym` and its relatives return 1 or 0.
  `wctrans("tolower")` is 2 and `wctrans("toupper")` 1.
- **`c16rtomb`, `c32rtomb`** write UTF-8 whatever the locale is (Learn). A
  high surrogate is kept in the state and returns 0 (inferred). A bad
  sequence is `EILSEQ`, returns -1 and resets the state.
- **`tmpnam`, `_wtmpnam`** give `tmpnam_s`'s names, in a buffer of the
  thread's when the argument is NULL. `_tempnam` and `_wtempnam` take the
  directory from `TMP`, else the argument, else `\` (Learn's table with
  `_P_tmpdir`), and add a decimal number that counts up in the process
  (inferred).
- **`_heapwalk`** walks the process heap's blocks and skips its regions
  (inferred).
- **`_set_error_mode`** keeps and returns the mode. `assert` still writes to
  stderr in every mode: there is no message box.
- **C++ runtime.** `__current_exception`, `__processing_throw`,
  `__uncaught_exceptions`, `_is_exception_typeof`, the `type_info` and RTTI
  functions work on ucrtbase's own exception state (D913). `__RTDynamicCast`
  and `__RTtypeid` have vcruntime140's limit: a failed reference cast, or a
  NULL pointer, ends the process with `STATUS_NOT_IMPLEMENTED` where Windows
  throws `std::bad_cast` or `std::bad_typeid`. A NULL
  `EXCEPTION_POINTERS`, or a `throw;`, terminates in `_is_exception_typeof`
  (inferred).
- **`_set_se_translator`** is per thread (Learn). ucrtbase's
  `__CxxFrameHandler3` calls the function for a structured exception that
  reaches a function with `try` blocks and not compiled with `/EHs`, before
  it looks for a handler. A function that returns leaves the exception
  as it was, and the search goes on. A breakpoint is not translated
  (inferred). vcruntime140's handler has no translator: that DLL is outside
  this package.
- **`_purecall`** runs the `_set_purecall_handler` handler before it ends the
  process; only the program's copy of the state has one (inferred).
- **`__pxcptinfoptrs`** is set while a signal handler runs for a structured
  exception and NULL otherwise.
- **`setjmp`, `_local_unwind`** forward to ntdll (D80). `_local_unwind` is
  64-bit only.

## msvcp140's imports

The linker binds a name to the first import library that has it, in the
order of the `imports!` blocks of `guest-dlls/msvcp140/src/imports.rs`. With
these exports msvcp140 would have taken `_errno` from ntdll and
`__current_exception` from ucrtbase. The blocks are now in the order
vcruntime140, ucrtbase, ntdll, kernelbase. That also moves
`_CxxThrowException`, `__uncaught_exception`, `__std_exception_copy`,
`__std_exception_destroy` and `_purecall` from ucrtbase, where they had
been since D913, to vcruntime140, whose exception state a program's frames
use: `std::uncaught_exception` had been false during an unwind
(`m11_msvcp_gaps`).

## Left out

Nothing in the package is left out. Three names are `partial` in
`api/status.txt` for the reasons above: `__RTDynamicCast`, `__RTtypeid` and
`_set_error_mode`.

## Wine

Where the pinned Wine differs from Learn, minwine follows Learn and the
case checks itself (`m11_b_p01_ntdll_learn`, `m11_b_p01_ucrt_learn`):

- `_strupr` and `_strupr_s` add 'A' + 'a' to a letter; `_vscprintf` and
  `_vscwprintf` write through NULL.
- `strstr("", "")` and `wcsstr("", "")` are NULL; Learn gives the start.
- `strncat_s` and `strcat_s` clear the destination for a NULL source or an
  unterminated destination; `%n` stores; a precision keeps the `0` flag's
  zeros.
- ucrtbase's `_strnset` returns the end of the text, `_isblank_l` has no
  tab, and `_set_error_mode` takes any mode.

## What a native run should settle

The values the comparisons return, `_errno`'s independence from the other
functions, the classes above 0x7F, `scanf` with floating point, `toupper`
under a UTF-8 ANSI code page, and `c16rtomb`'s value for a high surrogate.

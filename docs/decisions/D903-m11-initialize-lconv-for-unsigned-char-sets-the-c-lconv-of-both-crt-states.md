# D903. M11: __initialize_lconv_for_unsigned_char sets the "C" lconv of both CRT states

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

ucrtbase exports `int __initialize_lconv_for_unsigned_char(void)`, reached
through `api-ms-win-crt-locale-l1-1-0.dll`. It returns 0 and, from the call
on, gives the "C" locale's eight `lconv` char fields (`int_frac_digits`,
`frac_digits`, `p_cs_precedes`, `p_sep_by_space`, `n_cs_precedes`,
`n_sep_by_space`, `p_sign_posn`, `n_sign_posn`) the value `UCHAR_MAX` (255)
instead of `CHAR_MAX` (127). It is one setting for the whole DLL: every
thread, the global and the per-thread locales, and both the application's
and the OS CRT state's (D888, D889) `lconv` built while `LC_MONETARY` is
"C". A non-"C" `LC_MONETARY` keeps its own values. The calling thread's
objects are rebuilt at once, so a pointer `localeconv` returned before the
call shows 255; other threads rebuild at their next `localeconv` (both
states' lconv generations are bumped). Calling it again changes nothing
more. There is no `_o_` twin: the reference export list has none.

## Context

The CRT startup of an MSVC program built with `/J` (plain `char` unsigned)
calls the function so that the "C" locale's "not available" marker,
`CHAR_MAX`, matches the program's `char`. Clair Obscur's
`SandFall-Win64-Shipping.exe` imports it; without the export the game ends
with `STATUS_NOT_IMPLEMENTED` at start. msvcrt's `__lconv_init` (D177) is
the same operation for msvcrt and already sets such a flag there.

## What is observed and what is inferred

- Observed (Wine 11.23, the conformance golden of
  `m11_lconv_unsigned_char`): the return value 0; 127 before and 255 after
  in the application's lconv, in a pointer taken before the call, on another
  thread and after `setlocale(LC_ALL, "C")`; ".1252" keeps 2, 2, 1, 0, 1,
  0, 3, 0. No native Windows run was made.
- Documented (Microsoft Learn, `/J` and `localeconv`): `/J` makes `char`
  unsigned, and the "C" locale's char fields are `CHAR_MAX` for "not
  available".
- Inferred: the OS CRT state's "C" lconv changes too. The UCRT keeps one
  static "C" `lconv` for the DLL, which both states' "C" locales point at,
  and the function writes that object; nothing in it selects a CRT state,
  and it has no `_o_` twin that would set the OS state separately. Wine's
  `_o_localeconv` shares the application's lconv, so its golden does not
  tell the two states apart.

## Consequences and what it rules out

`refresh_lconv_in` in `guest-dlls/ucrtbase/src/locale.rs` passes the DLL's
flag to `guest_common::locale::lconv` for both states, where it passed
`false`. Ruled out: changing only the application's state (that would make
`_o_localeconv` disagree with the one "C" lconv the UCRT has), and changing
`_create_locale` blocks, which carry no lconv in minwine.

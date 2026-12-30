# D106. printf, scanf and floating-point formatting (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D312, D1463, D1646
- **Superseded by:** —

- **Entry points.** The engines implement `__stdio_common_vfprintf`,
  `_vsprintf`, `_vsnprintf_s`, the `_s` and `_p` (positional) variants,
  the wide forms and `__stdio_common_v*scanf`. Each takes UCRT's 64-bit
  options word. Output goes to a sink (a locked stream, a counted buffer,
  a counter) with no allocation. The buffer variants follow the
  `LEGACY_VSPRINTF_NULL_TERMINATION` and `STANDARD_SNPRINTF_BEHAVIOR`
  bits. mingw's startup sets printf options `0x24`
  (`LEGACY_WIDE_SPECIFIERS | STANDARD_ROUNDING`) and scanf options `0x2`.
- **Format specifications** are Windows': the `h`, `l`, `ll`, `L`, `w`,
  `I`, `I32`, `I64`, `j`, `z` and `t` sizes; `%s` and `%c` in the wide
  functions mean wide under `LEGACY_WIDE_SPECIFIERS` and narrow without it
  (`%S` the opposite, `%hs`/`%ls` explicit); `%Z`; `%p` as 16 uppercase hex
  digits; `%n` off unless `_set_printf_count_output` turns it on, otherwise
  an invalid parameter. `long double` is `double`.
- **Floating-point digits come from `core::fmt`**, which produces the exact
  decimal value at any precision (`{:.1100}` of 5e-324 is exact) and rounds
  ties to even. That is what UCRT does with `STANDARD_ROUNDING` (Windows 10
  2004 and later, programs built with VS2019 16.2+ or mingw) under the
  default round-to-nearest mode, and it is the fast path. Without the bit
  (older MSVC builds) exact ties round away from zero, and with the bit a
  non-default MXCSR rounding mode is honoured. Both slow paths take the
  exact expansion from `core::fmt` and round it in our code.
- **Our code also does** `%g` style selection and trailing-zero removal,
  `%a` from the bits, two-digit minimum exponents (three with
  `LEGACY_THREE_DIGIT_EXPONENTS`), `inf`, `nan`, `nan(ind)` and `nan(snan)`
  (uppercase for `%E`, `%F`, `%G`, `%A`), and the msvcrt spellings
  (`1.#INF`, `1.#QNAN`, `1.#IND`, `1.#SNAN`) under
  `LEGACY_MSVCRT_COMPATIBILITY`. The decimal point is `.` in every locale
  D107 accepts.
- **Parsing.** `strtod`, `atof` and scanf's float conversions scan C's
  syntax themselves (white space, sign, decimal and hexadecimal forms,
  `inf`, `infinity`, `nan`, `nan(chars)`, and where parsing stopped). The
  decimal digits are handed to `core`'s correctly rounded parser, and
  hexadecimal floats are converted exactly by our code. Integer
  conversions are our own.
- **Tests.** Host unit tests in `crates/crt` cover the engines. Dedicated
  floating-point goldens come from a guest program under the oracle. Where
  Wine's output differs from documented Windows output (for example
  `nan(ind)` or the legacy rounding), those lines go to a self-check case
  instead (D49).

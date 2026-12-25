# D1323. msvcrt's text functions tested, and what the tests corrected

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Each of the 404 functions D1322 added to msvcrt is called by a program of its
own family, in 64-bit and 32-bit. Where Wine's msvcrt has the function and
agrees with Microsoft Learn and the C standard, the case is a golden one;
everything else is in the self-checking case `m11_b_p16_learn`. This closes what
D1322 left open, and amends D894's limit on `_atoldbl`.

It was decided by the agent that finished package P16, without a native run, and
is flagged for review in the pull request.

## Corrections

- **The multibyte page starts as the system's ANSI one** (`GetACP`, 1252). Learn
  ("_setmbcp") and D1322 say so, but the code started with none, so `_mbctype`
  and `_mbcasemap` had ASCII letters only. They now equal the page 1252 tables
  of native run r3. ucrtbase still starts with none, as run r1 showed (D890).
- **Dates are formatted as before Visual Studio 2015** (Learn, "Visual C++ change
  history 2003 - 2015", and `strftime`'s page for Visual Studio 2012): `%c` in
  the "C" locale is `MM/DD/YY HH:MM:SS`, `%z` is the zone's name as `%Z` is, and
  the 14 conversions that version added are `EINVAL`. msvcrt's `strftime`
  follows too. ucrtbase is unchanged (`calendar::Context::legacy`).
- **One table of character classes** serves ntdll, ucrtbase and msvcrt:
  `crt::classification::wide_class`, D1283's CTYPE1 classes up to U+00FF. For
  ucrtbase and msvcrt this changes U+0085 (no space), U+00AA and U+00BA (letters,
  but not lower case), the superscript digits and fractions (punctuation), and
  the euro sign, U+0301, the trade mark sign and the small tilde (no class). A
  tab does not print. Above U+00FF the classes stay Unicode's.
- **`_atoldbl` reads decimal text to all 80 bits**, in both runtimes
  (`crt::longdouble`). Hexadecimal text, which only ucrtbase reads, still has a
  double's range and precision.
- **`swprintf_s` with a NULL format** ends the buffer with a wide zero, in both
  runtimes. It wrote one byte of it.

## Choices where Learn and Wine differ, or say nothing

- `strtol` and its kin read "0x" without a digit as the number 0 and stop at the
  `x` (C99 7.20.1.4). Wine converts nothing.
- A negative number below an unsigned type's range is that type's maximum and
  `ERANGE` (C99). `atoi` and its kin saturate with `ERANGE` (Learn).
- `mblen` and `mbtowc` of a text and a count of 0 are -1, from Learn's wording.
  Wine gives 0.
- `_i64toa_s` and its siblings give `ERANGE` for a buffer that is too short, and
  empty it. Wine does for all but the unsigned 64-bit ones; Learn's table says
  `EINVAL`. Inferred.
- `_mbsnset` and `_mbsnbset` return the start of the string (Learn).

## Not observed on Windows

A native run should settle these; until then they are inferred:

- whether `_mbctolower`, `_mbslwr`, `_mbsicmp` and the `_ismbc*` classes take a
  single byte's case and class from `LC_CTYPE`, as here, or from the multibyte
  page's tables, which are 1252's in the "C" locale too;
- "0x" without a digit, a count of 0, and the short-buffer code above;
- `_atoflt_l` of a text whose `float` is denormal: 0 here, `_UNDERFLOW` in Wine;
- `towupper(0xB5)` in a 1252 locale: U+039C here, unchanged in Wine;
- `isprint('\t')`: 0 here, true in Wine for some of its forms;
- what `_swprintf_c` leaves of a text that does not fit;
- a `_locale_t` from ucrtbase given to msvcrt.

## Left out

No function of the package is left out. The functions for double-byte pages
answer for page 1252 only, because msvcrt's `_setmbcp` comes with package P19;
ucrtbase's cases run their bodies on page 932. No Wine or ReactOS file was
opened: Wine was the test oracle only.

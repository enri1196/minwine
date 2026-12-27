# D1323. msvcrt's text functions tested, and what the tests corrected

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1402, D1418
- **Superseded by:** —

Each of the 404 functions D1322 added to msvcrt is called by a program of its
own family, in 64-bit and 32-bit (`_isnanf` in 64-bit only). Where Wine's msvcrt has the function and
agrees with Microsoft Learn and the C standard, the case is a golden one;
everything else is in the self-checking case `m11_b_p16_learn`, and what this
changes in ucrtbase in `m11_b_p16_ucrt_learn`. This closes what D1322 left open,
and amends D894's limit on `_atoldbl`.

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
- **msvcrt has its own wide character classes** beside ucrtbase's
  (`crt::classification::msvcrt_wide_class` and `wide_class`, chosen by
  `crt_text::Crt::wide_class`). A tab does not print in either. ucrtbase keeps
  the classes it had: nothing observed speaks against them. In msvcrt:
  - up to U+00FF the classes are D1283's. Against ucrtbase's, U+0085 is no space,
    and the superscript digits and the fractions are punctuation. D1283's table
    is generated from Unicode's data and is no observation, so this is inferred;
  - U+00AA and U+00BA are lower case, in both runtimes: `_mbctype` of page 1252
    marks 0xAA, 0xB5 and 0xBA `_SBLOW` (native run r3, 49779783655,
    `mbcs-1252-mbctype`). ntdll keeps D1283's, without case;
  - the euro sign and U+0301 have no class, as in the CTYPE1 of kernel32 (run
    42221195630); that msvcrt follows CTYPE1 there is inferred. The trade mark
    sign and the small tilde have none by analogy, also inferred. The difference
    to U+20BF or U+2192, which are punctuation, is one of data and not of Windows:
    D177's table covers the trade mark sign and the tilde and tells symbols from
    punctuation. It does not cover the other two, so they keep ucrtbase's rule
    that a character without another class is punctuation.
- **`_atoldbl` reads decimal text to all 80 bits**, in both runtimes
  (`crt::longdouble`). Hexadecimal text, which only ucrtbase reads, still has a
  double's range and precision.
- **`swprintf_s` with a NULL format** ends the buffer with a wide zero, in both
  runtimes. It wrote one byte of it. Learn promises -1 and `EINVAL` only, so that
  the buffer is emptied at all is inferred.
- **A `float` is rounded once**, from the text (`crt::strto::float_in`): `strtof`,
  `wcstof`, `_atoflt` and `scanf`'s `%f` went by way of a `double`, so a text next
  to the middle of two floats could give the wrong one. `strtof` and `wcstof` set
  `ERANGE` for a text too small for a float too (Learn).
- **ucrtbase's `strftime` reads over the `E` and `O` modifiers** ("parsed but
  ignored" since Visual Studio 2015, Learn's change history). They were
  `EINVAL`, and still are in msvcrt.
- **`_isnanf` is in the 64-bit msvcrt.dll only** (Learn). The export list in
  `api/reference` is of the 64-bit DLL and has it; there is none of the 32-bit one.

- **D1196's 16 functions** are msvcrt's own bodies over `crt-text` now, in place
  of its forwards to ucrtbase and its own code: `_isnan`, `_itoa`, `_mbstrlen`,
  `_strdate`, `_strlwr`, `_strtime`, `_strupr`, `_ultoa`, `atol`, `isleadbyte`,
  `iswalpha`, `iswdigit`, `iswpunct`, `iswspace`, `strtod` and `wcstombs`. No
  native run had shown any of them. What changes is `strtod`'s grammar (D1322),
  the wide classes, NULL (`EINVAL` in msvcrt's own `errno`), and `_strlwr` and
  `_strupr` in a 1252 `LC_CTYPE`. `wctomb` runs on the shared body as well.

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
- the character classes above, but for the case of U+00AA, U+00B5 and U+00BA;
- "0x" without a digit in `strtol` and its kin; -1 from `mblen` and `mbtowc` for a
  count of 0; the short-buffer code above;
- that the system's msvcrt.dll reads and writes numbers and dates as before Visual
  Studio 2015: `strtod` and its kin (no hexadecimal, infinity or NaN, but a `d`
  exponent) and `strftime`. Learn describes the compiler's runtime of that time,
  not this DLL;
- that `swprintf_s` empties the buffer for a NULL format;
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

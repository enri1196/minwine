# D1402. The C runtimes corrected by the native run

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1418, D1463, D1465
- **Superseded by:** —

msvcrt and ucrtbase do what native run 51923981536 shows of them (Windows Server
2025, x64 and x86, `docs/m11-evidence/base-api-waves/r1`): the sections `strtod`,
`strtol`, `classes`, `multibyte`, `locale`, `invalid` and `exports` of
`probes/m11_waves_crt_probe` and `probes/m11_wow64_waves_crt_probe`, and the cases
`m11_b_p01_ucrt*` and `m11_b_p16_*`. Where the run contradicts D1322, D1323, D1271,
D177, D178 or D738, this entry holds. msvcrt's differences are behind one switch,
`crt_text::Crt::LEGACY_TEXT`; ucrtbase changes only where the run shows it. Files,
streams, printf and scanf, mathematics, time and processes are D1328's and D1329's.

It was decided by the agent that applied the run, and is flagged for review in the
pull request.

## Character classes

- **CTYPE1 of every UTF-16 unit is computed** (`tools/nls/ctype1.py`, which writes
  `crates/crt/src/ctype1_data.rs`) and takes the place of D177's partial table in
  `GetStringTypeW`, msvcrt and ucrtbase. The probe shows it unit by unit up to
  U+00FF and, above, how many units have each mask and which is the first; the
  table equals all of that but for three units, which are letters on Windows and
  only assigned here. Which three is not known.
- **The data** are Unicode 16.0.0's `UnicodeData.txt`, pinned already, and the CTYPE2
  and CTYPE3 sweep of native run 42221195630. Windows' table turned out to be that of
  Unicode 5.1, so the script lists the characters whose category changed since;
  they come from comparing with Unicode 5.1.0's own file. That is another version of
  a source the repository uses, under the same licence, and the build does not read
  it.
- **The wide classes are CTYPE1's in both runtimes.** This replaces Learn's
  `iswpunct` rule: the euro sign, U+20BF, U+2122, U+2192, U+02DC and U+0301 have no
  class, U+00B2 and U+00BD are punctuation. ucrtbase alone has U+00AA as lower case
  and U+0085 as a space; in msvcrt U+00AA is no letter.
- **msvcrt's narrow classes in 1252** are the bits of its own table: a tab prints;
  0xAA, 0xB5 and 0xBA are letters and punctuation, 0xB2, 0xB3 and 0xB9 digits and
  punctuation, 0xAD punctuation; 0x88 has no class.
- **Case in msvcrt.** `tolower(-1)` is 255 and `toupper(-1)` 159, in the "C" locale
  too. `towupper(0xFF)` in 1252 is 0x9F, the byte of U+0178; U+0131 and U+017F have
  no upper case.
- **`_mbctolower`, `_mbctoupper`, `_mbslwr` and `_mbsupr`** go by `_mbcasemap`,
  whatever `LC_CTYPE` is. The `_ismbc*` classes go by `LC_CTYPE`. This settles
  D1323's question.

## Comparing

- msvcrt's `_stricmp`, `_strnicmp`, `_wcsicmp`, `_wcsnicmp` and `_mbsicmp` return the
  difference of the first two characters that differ in lower case. The 32-bit
  narrow ones return its sign in the "C" locale. `_memicmp` with them is inferred.
- msvcrt's `strcoll` in the English locale is a dictionary order: "ab" is before
  "AE". This amends D178's and D764's byte order for msvcrt. It uses minwine's
  `CompareString` with `SORT_STRINGSORT`; the flag, and that the case-blind, counted
  and wide forms follow, is inferred from one pair of strings. `strxfrm` keeps
  byte order.

## Numbers from text, msvcrt

- `strtol` and its kin: "0x" without a digit is no number, so nothing is read. A
  negative number below an unsigned type's range is 1 with `ERANGE`. The wide forms
  read the digits and white space of other scripts as Windows' table has them.
- `atoi` and its kin wrap modulo 2^32, give 0 for NULL, and never set `errno`. `atof`
  and `_wtof` give the infinity or 0 without `ERANGE`.
- D1322's old grammar of `strtod` is confirmed: no hexadecimal, infinity or NaN; `d`
  begins an exponent.
- A long text is cut: "9007199254740993." with a 1 as the 28th decimal is the lower
  of the two neighbours. The code reads **25 digits**, which agrees with every line;
  the number itself is inferred. A tie goes down, not to even.
- `_atodbl`, `_atoflt_l` and `_atoldbl` go through 80 bits. A text without a number
  but with a minus is −0. A denormal `float` is `_UNDERFLOW` with the value; a
  denormal `double` with it is inferred.
- **ucrtbase:** a hexadecimal text below the smallest normal `float` that rounds up
  to it is 0 without an error ("0x0.ffffffp-126"); the same of `double` is inferred.

## Buffers and arguments, msvcrt

- `strcpy_s` that does not fit clears the first byte only, `strcat_s` with an
  unterminated destination clears it. `_i64toa_s` and `_ui64toa_s` leave the digits
  they wrote, last one first, after the cleared byte; the wide forms are inferred.
- `_strerror_s` appends no newline, and leaves out a prefix that does not fit.
- `mblen` and `mbtowc` with a count of 0 give 0.

## Locales, msvcrt

- `setlocale` takes the names of the old runtimes (`English_United States.1252`,
  `English`, `USA`, `.1252`, `.ACP`) and composite `LC_x=…;…` ones, and returns such
  names. It refuses `en-US`, `en_US`, `en-US.1252`, `.65001` and `.UTF-8`.
- Windows also takes `.437`, `.932`, `.OCP` and German. minwine's runtimes have the
  English locale on page 1252 alone, so these stay NULL (partial).
- msvcrt exports `_create_locale`, against what D1322 says. That it takes
  `setlocale`'s names and fills the `_locale_t` like ucrtbase is inferred.
- It exports `_invalid_parameter` too, which minwine leaves out: what it does was
  not seen, and a missing import is reported where a guess would not be.

## C++ in ucrtbase

- `_get_unexpected` is not NULL where no handler is set. minwine returns `terminate`,
  which is inferred.
- `_is_exception_typeof` of an exception that is not a C++ one ends the process with
  0xC0000409, where D1271 returned 0.

## What the test programs did wrong

- Lines where Wine's msvcrt answers otherwise than Windows left the golden cases and
  are in `m11_b_p16_learn` with Windows' value: U+00FF, byte 0x88, a minus without a
  number, `atof`'s `errno`, two rounding texts, `_mbslwr` above 0x7F in "C".
- `m11_b_p16_learn` gave msvcrt a `_locale_t` of ucrtbase's, which is not compatible.
  It takes msvcrt's own now.
- `m11_b_p01_ucrt_cxx` asks for the structured exception in a child process.
- Three programs ended early on Windows with their output still in the buffer. They
  write without one now.

## Not confirmed

- Everything `m11_b_p16_learn` prints after `mbs.ismbbkprint.1252`, where it ended in
  an access violation. That the foreign `_locale_t` was the reason is a guess.
- All of `m11_b_p01_ucrt_learn` (access violation, no output, the call not known) but
  `unexpected.default`, and all of `m11_b_p01_ucrt_cxx` after `typeof-structured`.
- ucrtbase's `strtol`, `atoi`, `strcoll`, `_strerror_s`, comparison results and
  narrow tab: the probe asked msvcrt only, so they are unchanged.
- Digits of scripts the probe did not try, and what is marked inferred above.

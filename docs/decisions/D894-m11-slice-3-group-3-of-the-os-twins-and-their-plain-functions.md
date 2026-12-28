# D894. M11: slice 3 group 3 of the OS twins, with their 100 plain functions

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D897, D1323, D1329, D1418, D1461, D1463
- **Superseded by:** —

**Decision.** ucrtbase gains 100 plain functions it lacked and 98 `_o_`
twins: the last of the reference list's `_o_` exports whose plain function
ucrtbase lacked. Each plain function is built on its existing
sibling core (the stream methods, `strerror`'s messages, the `_strset` and
case cores, `_itoa_s` and `_itow`, `strtod`, `crt::float`'s digit
generator, `mbtowc` and `wcrtomb`, `bsearch`, `setlocale`) with adapters
only. Each twin is classed by D887 and built as D154, D887 and D888
describe. Three names stay absent: `_o_mbrtoc16` and `_o_mbrtoc32`, whose
plain functions are new, and `__std_type_info_name` with its twin.

## The plain functions

Every one follows Learn's page for it. What is not on Learn's page is
marked inferred.

- **Streams.** The `_nolock` forms (`_fclose_nolock`, `_fflush_nolock`,
  `_fread_nolock`, `_fwrite_nolock`, `_fseek_nolock`, `_fseeki64_nolock`,
  `_ftell_nolock`, `_ftelli64_nolock`, `_getc_nolock`, `_putc_nolock`,
  `_ungetc_nolock`, `_fgetwc_nolock`, `_fputwc_nolock`, `_getwc_nolock`,
  `_putwc_nolock`, `_ungetwc_nolock`) are their locked siblings' cores run
  without the stream lock (Learn: "identical ... except that they aren't
  protected from interference by other threads"). `_fflush_nolock(NULL)`
  flushes every stream, as `fflush(NULL)` (inferred). `fread_s` and
  `_fread_nolock_s` follow Learn's table: a NULL buffer or stream is
  `EINVAL` with the handler. A request larger than the buffer is `ERANGE`
  with the handler, the buffer zeroed and nothing read (inferred). `_getw`
  and `_putw` move an `int`'s four bytes unconverted (Learn).
- **stdin and stdout.** `_fgetchar` is `getchar`, `getwchar` and
  `_fgetwchar` are `getwc(stdin)`, `putwchar` and `_fputwchar` are
  `fputwc(c, stdout)`, `_fputchar` is `putchar`. `_putws` writes the
  string and a newline as `fputwc` writes each unit; NULL is `EINVAL`,
  `WEOF`. `gets` and `_getws` read a line without its newline into an
  unbounded buffer; at the end before any character they return NULL with
  an empty string (inferred from `gets_s`). `gets_s` and `_getws_s` give
  NULL and `ERANGE` with the handler for a NULL buffer, a size of 0 and a
  line too long, as Learn's wording reads for all three. A long line's rest
  is consumed (inferred). The line is read under one stream lock.
- **Error texts.** `_strerror(prefix)` is "prefix: message\n" for the
  state's `errno`, or "message\n" for NULL (Learn). A prefix longer than 94
  characters is cut there (inferred from Learn's "at most 94"). `__wcserror`
  is the same in UTF-16. `_wcserror(errnum)` is `strerror`'s message in
  UTF-16. Each of the three writes the calling state's own per-thread
  buffer (Learn's "Global state in the CRT" lists the strerror buffers;
  D888 r1 `buffers-strerror-*`). `_strerror_s` and `_wcserror_s` write the
  same texts into the caller's buffer; NULL or size 0 is `EINVAL` with the
  handler.
- **Strings.** `_stricoll`, `_strncoll`, `_strnicoll`, `_wcsncoll` and
  `_wcsnicoll` compare by code unit with `_stricmp`'s A-to-Z fold in every
  locale, as `strcoll` and `_stricmp` do in minwine (partial: no NLS
  collation; D889). NULL is `_NLSCMPERROR` with `EINVAL` and the handler.
  `_strset_s`, `_strnset_s`, `_wcsset_s`, `_wcsnset_s`, `_strlwr_s` and
  `_strupr_s` follow Learn's `_s` table through `crt::secure::in_place`;
  `_wcsset`, `_wcsnset` and `_wcslwr` follow `_wcsupr` (D889's "C" rule).
  `_swab` swaps adjacent bytes; NULL or a negative count is `EINVAL` with
  the handler. `memcpy_s` and `wmemmove_s` follow Learn's table: too small
  is `ERANGE` with the handler, `memcpy_s` zeroing the destination.
- **Integer text.** `_ltoa_s`, `_ultoa_s`, `_i64tow_s` are the `_itoa_s`
  core; `_ltow`, `_ultow`, `_i64tow` and `_ui64tow` the `_itow` core (D892).
  `_wtoll` is `_wtoi64`.
- **Floating text.** `_ecvt` gives `count` significant digits, `_fcvt`
  `count` digits after the point, with the decimal point's position and
  the sign, in the calling state's own per-thread buffer of `_CVTBUFSIZE`
  (349) bytes. Ties round away from zero, as UCRT's `printf` (inferred);
  zero gives zeros with the point at 0 (inferred). Learn's examples hold.
  `_gcvt` gives `digits` significant digits in the fixed form when the
  exponent allows, otherwise the exponent form with three exponent digits
  (Learn's example). Trailing zeros and a bare point are dropped
  (inferred). The `_s` forms follow Learn's tables; `_gcvt_s` leaves the
  buffer alone when `digits` is not below the size (Learn's "Not
  modified"). `crt::float` gains `CVT_BUF`, `cvt_digits` and `gcvt`.
- **Numbers.** `wcstof` is `strtof` of a wide string. `_atodbl`, `_atoflt`
  and `_atoldbl` store `strtod`'s value and return `_OVERFLOW` (3) or
  `_UNDERFLOW` (4), not touching `errno` (inferred). `_atoldbl` stores the
  double's value as an 80-bit `_LDOUBLE`: partial, only the double's range
  and precision.
- **Multibyte.** `btowc`, `wctob` and `mblen` are `mbtowc` and `wctomb` in
  the state's `LC_CTYPE` code page. `mbrtoc16` and `mbrtoc32` convert
  UTF-8, as the C standard says for `char16_t` and `char32_t`; `mbrtoc16`
  returns the high surrogate of a character above U+FFFF and the low one on
  the next call with -3. A NULL `mbstate_t` uses one internal state per
  function. `mbsrtowcs_s`, `wcsrtombs_s`, `wcrtomb_s` and `wctomb_s` follow
  Learn's tables. A character the code page lacks is `EILSEQ` and -1.
  `wcrtomb_s` with a NULL `mbchar` returns 1 (inferred). `wcrtomb_s` with a
  size of 0 or too small is `EINVAL` with the handler, as `wctomb_s`
  (inferred).
- **Locale queries.** `_wsetlocale` is `setlocale` (D889) with the name and
  result in UTF-16, the result in the calling state's own per-thread
  buffer. Every name `setlocale` accepts is ASCII, so a name with any other
  unit is NULL (inferred, as D893's `_wcreate_locale`).
  `___lc_collate_cp_func` is the code page of the `LC_COLLATE` locale, 0 in
  "C" (inferred from `___lc_codepage_func`).
- **Searches.** `_lfind`, `_lsearch` and their `_s` forms search linearly;
  `_lsearch` appends the key and counts it when nothing matches (Learn).
  `bsearch_s` is `bsearch` with a context. A NULL key, count or comparison,
  a NULL base with elements, or a zero width is `EINVAL` with the handler.
- **Startup.** `__p__wcmdln` points at `GetCommandLineW`'s text.
  `_pgmptr` and `_wpgmptr` hold `GetModuleFileNameW(NULL)`, the narrow one
  in the ANSI code page, and are built on first use (inferred: Windows may
  leave one NULL for the other entry point). `_get_pgmptr` and
  `_get_wpgmptr` refuse NULL with `EINVAL` and the handler (Learn).
- **Other.** `_sleep` is `Sleep`, `_seterrormode` is `SetErrorMode`.
  `__std_exception_copy` and `__std_exception_destroy` are vcruntime140's
  (D168), moved to `guest_common::stdexcept` so that both DLLs share one
  core; each DLL passes its own allocator.

Windows' ucrtbase exports `btowc` and `wctob`, but mingw-w64's import
library, the reference list's source, leaves them out because mingw-w64
supplies its own. Their twins `_o_btowc` and `_o_wctob` are in the list,
and Wine 11.23's ucrtbase exports both, so `api/scope.txt` gains `ref`
lines for them (D120).

## The twins

| twins | class | state |
|---|---|---|
| `__p__pgmptr`, `__p__wpgmptr`, `__p__wcmdln`, `__pwctype_func`, `is_wctype`, `iswascii`, `iswblank`, `_sleep`, `_seterrormode`, `__std_exception_copy`, `__std_exception_destroy` | K1 | aliases: the startup data is shared (D888), the wide class table reads no locale (D889), the rest no CRT state |
| `_o__strerror`, `_o___wcserror`, `_o__wcserror`, `_o__ecvt`, `_o__fcvt` | K2S | the OS errno and the OS state's own per-thread buffers |
| `_o__wsetlocale`, `_o____lc_collate_cp_func`, `_o__wcslwr`, `_o_btowc`, `_o_wctob`, `_o_mblen`, `_o_mbsrtowcs_s`, `_o_wcsrtombs_s`, `_o_wcrtomb_s`, `_o_wctomb_s`, `_o__strlwr_s`, `_o__strupr_s` | K2L | the OS locale (D889) |
| the five collations, `_o_wcstof`, `_o__atodbl`, `_o__atoflt`, `_o__atoldbl` | K2L | no locale read (D889: minwine's compares and floating conversions read none); the OS errno and handler |
| the `_nolock` forms, `_o_fread_s`, `_o__fread_nolock_s`, `_o__getw`, `_o__putw`, `_o__fgetchar`, `_o__fgetwchar`, `_o_getwchar`, `_o__fputchar`, `_o__fputwchar`, `_o_putwchar`, `_o__putws`, `_o_gets`, `_o_gets_s`, `_o__getws`, `_o__getws_s` | K3 | the one stream table, stdin and stdout (D888); the wide ones convert in the OS locale's code page (D890) |
| the rest (`_o__get_pgmptr`, `_o__get_wpgmptr`, the set, `_swab`, `memcpy_s`, `wmemmove_s`, integer and `_s` float text, search and `_strerror_s`/`_wcserror_s` twins, `_o__wtoll`) | K2 | the OS errno and handler; `_o__strerror_s` reads the OS errno |

`mbsrtowcs_s` shares its internal `mbstate_t` with its twin, as D890 found
for `mbsrtowcs`; `wcsrtombs_s` and `wcrtomb_s` keep one per state, as D889
found for `wcsrtombs` and `wcrtomb`. Both are inferred from those siblings.

## Absent, and why

- `_o_mbrtoc16` and `_o_mbrtoc32`: their plain functions are new, and the
  existing rules disagree on whether a twin's internal `mbstate_t` is the
  plain function's (shared for `mbrtowc` and `mbrlen`, D890 r1; per state
  for `wcrtomb` and `wcsrtombs`, D889). Either choice would be a guess, so
  both twins stay absent (D887) until a native run answers.
- `__std_type_info_name` and its twin: the name is the undecorated type
  name, and minwine has no undecorator. A partial one would return wrong
  names, so both stay absent with their `later` lines.

## Evidence and what is inferred

No native run backs this group.

- The plain functions follow Learn and are checked against Wine 11.23
  where Wine follows Learn (`m11_crt_slice3c`, Wine golden, with
  `stdin.txt` piped in for the stdin readers).
- The handler paths and the rest of Learn's contract are checked in the
  self-checking `m11_crt_slice3c_learn` (D49).
- The twins are checked in `m11_os_twins`: each alias's result, each other
  twin's result against the plain function's, its errors in the OS state
  and, once per family, the plain function's in the application's; the
  OS-locale twins under ".1252" against the application's "C"; the stdin
  twins with fd 0 pointed at a file and put back.

**Where Wine 11.23 departs from Learn (D49).** These checks are kept out of
the golden and run only in the learn case:

- Wine stubs `_strerror_s`, `_strset_s`, `mbrtoc16`, `mbrtoc32`,
  `_lsearch_s` and `_getws_s` (the call aborts the process);
- Wine's `_gcvt` departs from Learn's example output;
- Wine's `wctomb_s(&n, NULL, 0, c)` does not return 0 with 0;
- Wine's `gets_s` at the end of input does not return NULL with an empty
  buffer;
- Wine's `_swab(NULL, ...)` faults instead of calling the handler;
- `GetTickCount` measured `_sleep(20)` as shorter than 10 ms in Wine's
  run.

**Carried over from earlier native runs, not observed for these names:**

- the OS state's own strerror buffers (D888 r1 `buffers-strerror-*`);
- the shared startup data and stream table (D888 r1);
- the twins' wide streams converting in the OS locale (D890).

**Left for a native probe:**

- whether `_o_mbrtoc16` and `_o_mbrtoc32` share the plain functions'
  internal states;
- `__std_type_info_name`'s text for a few types, and whether the twin
  uses the plain function's cache list;
- whether `_pgmptr` or `_wpgmptr` stays NULL under the other entry point;
- `_strerror` with a prefix longer than 94 characters;
- `_ecvt` and `_fcvt` of a tie (0.25 to one digit), and of zero (the
  point's position);
- `_gcvt` of 1.0 with a few digits ("1." or "1");
- `fread_s` with a request larger than the buffer (`ERANGE`, the handler,
  the buffer zeroed);
- `gets_s` with a line too long: the handler, `errno`, and whether the
  rest of the line is consumed;
- `_atoflt`/`_atodbl` overflow: whether `errno` is set;
- `wcrtomb_s` with a NULL `mbchar` and with a size of 0;
- `___lc_collate_cp_func` in "C".

## Rules out

- Fake success or a stub for `_o_mbrtoc16`, `_o_mbrtoc32` or
  `__std_type_info_name`: they are absent, so `GetProcAddress` returns NULL
  and a static import gets the logging thunk.
- A second copy of the exception-data pair in ucrtbase: one core serves
  ucrtbase and vcruntime140.
- Separate `_nolock` cores: each `_nolock` form is its locked sibling's
  core run without the lock.

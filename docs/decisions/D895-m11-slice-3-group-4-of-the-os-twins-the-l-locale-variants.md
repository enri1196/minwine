# D895. M11: slice 3 group 4 of the OS twins, the 66 `_l` locale variants and their plain functions

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1418, D1463
- **Superseded by:** —

**Decision.** ucrtbase gains the 66 `_l` locale variants it lacked and
their 66 `_o_` twins. Each `_l` function is its plain function's core with
a locale argument threaded through it. The plain function is that core
called with NULL, so there is one core and no fork. A non-NULL `_locale_t`
(the block `_create_locale` makes, D892) supplies the categories the core
reads. NULL means the calling state's current locale: the application's for
the plain name, the OS state's for the twin (D889). A core that reads no
locale today reads none in its `_l` form either. No name of this group
stays absent.

## What reads the `_locale_t`

`crate::locale::locale_of` gives the categories of a `_locale_t`, or the
calling state's for NULL. The cores take that instead of reading the state
directly.

- **`LC_CTYPE`.** These read it: `_isctype_l`, `_isleadbyte_l`, `_tolower_l`,
  `_toupper_l`, `_towlower_l`, `_towupper_l`, `_strlwr_l`, `_strupr_l`, their
  `_s` forms, `_wcslwr_l`, `_wcsupr_l` and their `_s` forms, and the
  multibyte forms (`_mblen_l`, `_mbtowc_l`, `_wctomb_l`, `_mbstowcs_l`,
  `_wcstombs_l`, `_mbstowcs_s_l`, `_wcstombs_s_l`, `_wctomb_s_l`).
  - Code page 1252's classes and letters apply above 0x7F.
  - The wide case mapping is A to Z only in "C" (D889).
  - The code page is the locale's ("C" bytes, 1252, UTF-8).
- **`LC_COLLATE`.** `_wcsxfrm_l` gives D214's English-US key in an English
  locale and the identity in "C", as `wcsxfrm` does.
- **`LC_TIME`.** `_strftime_l` and `_wcsftime_l` format in "C" or English-US.
  The time zone and its names stay the calling state's (D888): Learn's `_l`
  wording names only the locale.

`_isleadbyte_l` is `(unsigned char)c`'s `_LEADBYTE` bit in the locale's
class table (Learn "isleadbyte, _isleadbyte_l"). No `LC_CTYPE` code page
minwine has ("C", 1252, UTF-8) is a double-byte one, so it is always 0.
For UTF-8 this is inferred: `GetCPInfo(CP_UTF8)` names no lead-byte ranges.

## What reads no locale

These read no locale, so their `_l` form does not read the `_locale_t`. They
are built by `twin_l!` (`guest-dlls/ucrtbase/src/lib.rs`) over the plain
core, or by `strtoi_l!` for the integer `strto*` forms.

- **The number conversions:** the integer and floating `ato*`, `_wto*`,
  `strto*` and `wcsto*` forms, `_atodbl_l`, `_atoflt_l` and `_atoldbl_l`. This
  is D892's rule for `_strtod_l`: every locale minwine has uses '.' and the
  "C" spaces (D889).
- **The compares:** `_stricmp_l`, `_strnicmp_l`, `_memicmp_l`, `_wcsicmp_l`
  and `_wcsnicmp_l` fold A to Z only (D889).
- **The collations:** `_strcoll_l`, `_stricoll_l`, `_strncoll_l`,
  `_strnicoll_l`, `_wcscoll_l`, `_wcsicoll_l`, `_wcsncoll_l` and
  `_wcsnicoll_l` order by code unit (D889, D894). `_strxfrm_l` is
  `strxfrm`'s identity transform (D764).
- **`_iswctype_l`** keeps the Unicode classes no locale changes (D889, r1
  `locale-c-iswalpha-e4`).

These stay as partial as their plain functions. Windows folds and collates
the locale's letters: r1 `locale-app-stricmp-e4-c4` 0 under de-DE (D889).
An `_l` form honouring a 1252 `_locale_t` would differ from its plain
function in the same locale, so it waits for the plain functions' fix.

## The twins

Each twin runs the same core on the OS state (D154). With a passed
`_locale_t` the locale wins over either state's, and the OS state only
supplies `errno` and the handler (a K2 twin's behaviour). With NULL the twin
reads the OS locale. So the 64 twins other than the two below are K2L
(D887): the `LC_CTYPE`, `LC_COLLATE` and `LC_TIME` readers by their
locale, the others because their plain functions are (D889, D892, D894).
`_o__strftime_l` and `_o__wcsftime_l` are K3, as `_o_strftime` is: they
also read the OS state's own zone (D888). The rows are in
`docs/m11-os-twins.tsv`.

## Evidence and what is inferred

No native run backs this group.

- **Learn.** Each `_l` function is identical to its plain function except
  that it uses the locale passed in instead of the current one (Learn's
  wording on each `_l` page). The invalid-parameter paths follow the plain
  functions' pages.
- **Wine 11.23.** The plain functions are checked against Wine where Wine
  follows Windows: `m11_crt_slice3d`, with a Wine golden. That covers
  "C"'s ASCII-only wide case mapping and D204's English-US `%x` and `%X`.
- **Self-checking.** The invalid-parameter paths, an invalid byte in a UTF-8
  locale and `_isleadbyte_l` in UTF-8 run in `m11_crt_slice3d_learn` (D49).
  - Wine faults on `_wtoi64_l(NULL)` and `_wcsnicoll_l` with NULL.
  - Wine calls no handler for `_mbstowcs_l(NULL)`, `_wctomb_s_l(NULL, 4)`,
    `_strupr_l(NULL)`, `_strlwr_s_l(NULL)`, `_wcsupr_s_l` with a size of 0
    or `_wcsftime_l` with a NULL format.
  - Wine's `_mbtowc_l` of 0x80 in a UTF-8 locale is not -1 with `EILSEQ`.
  - Wine's `_isleadbyte_l` of 0xC3 there is not 0.
- **The twins** are checked in `m11_os_twins`. With a passed locale each
  agrees with its plain function, and the locale wins over the OS state's.
  With NULL the OS locale is used (.1252 and en-US) against the application's
  "C". Errors report in the OS state.

**Carried over, not observed for these names:**

- the OS state's own locale (D889, r1);
- the OS state's own zone (D888, r1);
- "C"'s ASCII-only wide mapping (D889, r1 `locale-c-towlower-c4`).

**Inferred, not observed:**

- that a passed `_locale_t` wins over the OS state's locale in a twin, as it
  does over the current locale in the plain function (Learn);
- that the `_l` time functions keep the calling state's zone.

**Left for a native probe:**

- `_isleadbyte_l(0xC3, ...)` and `_mbtowc_l(&w, "\x80", 1, ...)` in a
  ".UTF8" `_locale_t`;
- `_stricmp_l("\xe4", "\xc4", ...)` and `_strcoll_l` with a ".1252"
  `_locale_t` (does the `_l` form fold and collate the locale's letters, as
  r1 shows `_stricmp` does under de-DE?);
- `_strtol_l("\xa0" "5", ...)` and `_atof_l` with a ".1252" `_locale_t`
  (is 0xA0 a space there?);
- `_o__tolower_l(0xC4, c_locale)` with the OS locale ".1252": does the
  passed locale win in the twin;
- `_o__strftime_l(..., "%Z", ..., locale)`: the OS state's zone name or the
  application's.

## Rules out

- A second core for an `_l` form: each plain function is its `_l` core with
  NULL.
- Reading a `_locale_t` in a core whose plain function reads no locale, while
  the plain function stays partial in the same locale.
- Reading a `_locale_t` that `_create_locale` did not make: minwine exports
  no `_get_current_locale`, so every `_locale_t` a program holds is ours.

# D896. M11: slice 3 group 5 of the OS twins, the mbcs family and its plain functions

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D897, D1463
- **Superseded by:** —

**Decision.** ucrtbase gains the 175 multibyte-code-page functions it
lacked and their 173 `_o_` twins: every `_ismbb*`, `_ismbc*`, `_mbb*`,
`_mbc*`, `_mbs*`, `_mbstok*`, `_mbstrlen_l`, `_mbstrnlen*`, `__p__mbctype`,
`__p__mbcasemap`, `_mbcasemap` and `isleadbyte` name whose twin was
missing, and the `_l` forms of the D890 functions. A function reads one
code page. A passed `_locale_t` supplies its `LC_CTYPE` code page, which in
minwine is never a double-byte one ("C" 0, 1252, 65001). A NULL locale means
the calling state's own `_setmbcp` page (D890). Single bytes classify and map
through the `LC_CTYPE` locale of the same `_locale_t`, or of the calling
state for NULL (D889, D895). `_mbbtombc`, `_mbctombb`, their `_l` forms and
their four twins stay absent.

The user approved doing the plain functions first and then the twins on
2026-12-16.

## One core per function

The plain function, its `_l` form and both twins are one core
`core(state, args..., locale)` (`guest-dlls/ucrtbase/src/mbcs.rs`, the
`mb_l!` macro). The plain names pass a NULL locale. The D890 cores moved from
`string.rs` into that module and took the locale argument, so `_mbschr_l`
and the other `_l` forms of D890's functions are the same code as
`_mbschr`. `crt::mbstring` holds the host-tested logic: the page's byte
classes (`Page`), `_mbbtype`, the counts, `_mbsdec`, the fill, the token scan,
the JIS conversions and the kana shifts.

## The code page's bytes

- **Lead bytes** are D210's ranges.
- **Trail bytes on 932** are Learn's: 0x40 to 0x7E and 0x80 to 0xFC
  (`_mbbtype`, `_ismbclegal`).
- **Trail bytes on the other double-byte pages** are inferred from their
  encodings' published ranges:
  - 936: 0x40 to 0x7E and 0x80 to 0xFE;
  - 949: 0x41 to 0x5A, 0x61 to 0x7A and 0x81 to 0xFE;
  - 950: 0x40 to 0x7E and 0xA1 to 0xFE;
  - 1361: 0x31 to 0x7E and 0x81 to 0xFE.
- **Katakana on 932 only** (Learn `_ismbbkana`, `_ismbcalpha`'s example):
  - 0xA1 to 0xDF are kana;
  - the letters 0xA6 to 0xDF are `_MS`;
  - the punctuation 0xA1 to 0xA5 is `_MP`.

`_ismbb*` is the `LC_CTYPE` class of the byte, or the page's `_MS`/`_MP`
bit (Learn "_ismbb routines"):

- alnum and alpha take `_MS`;
- graph and print take `_MS` and `_MP`;
- punct takes `_MP`;
- kalnum, kana, kprint and kpunct take only the page's bits.

## `_ismbc*` and the 932 functions

- **Classes.** For `c` <= 255 each `_ismbc` class is the corresponding
  `_ismbb` routine's answer (Learn). For a double-byte `c` it is 0: Learn's
  932 examples say "if and only if c is a single-byte representation" for
  every class. The other double-byte pages are inferred the same.
  `_ismbcspace_l` reads no locale, as `_ismbcspace`; its twin is an alias
  (K1).
- **932 ranges.** `_ismbchira`, `_ismbckata`, `_ismbcsymbol` and
  `_ismbcl0`/`l1`/`l2` take Learn's 932 ranges for a legal character. On
  every other page they are 0.
- **932 conversions.** `_mbcjistojms`, `_mbcjmstojis`, `_mbctohira` and
  `_mbctokata` convert on 932 only. On every other page they return `c`
  (inferred: Learn describes 932 only). A character outside JIS X 0208 is 0
  with `EILSEQ`. Learn documents this for `_mbcjistojms`; it is inferred for
  `_mbcjmstojis`.
- **`_mbctolower`/`_mbctoupper`** map single bytes only (partial).

## The strings

- **No validation.** `_mbslen` and `_mbsnlen` count characters without
  validating; an incomplete last character does not count.
- **`_mbstrlen_l`, `_mbstrnlen` and `_mbstrnlen_l`** read `LC_CTYPE`, as
  `_mbstrlen` does (D892). NULL, or a count above `INT_MAX`, is -1 with
  `EINVAL` and the handler.
- **Bounded compares.** `_mbsnbcmp` and `_mbsnbicmp` count bytes;
  `_mbsncmp` and `_mbsnicmp` count characters. A count of 0 gives 0.
  NULL gives `_NLSCMPERROR`. The `coll` forms add `_strncoll`'s
  `INT_MAX` check (D894).
- **Fills.** A double-byte `c` is written in pairs. An odd last byte is a
  space (Learn `_mbsnbset`). An invalid `c` is a space with `EINVAL`.
  `_mbsset` and `_mbsnset` take the rule from `_mbsnbset` (inferred).
  `_mbsnset` fills the bytes of the first `count` characters (partial).
- **The `_s` copies** are `strcpy_s`, `strcat_s`, `strncpy_s` and
  `strncat_s` (D182, D796), counted in whole characters.
- **`_mbsnbcat`** overwrites a lone lead byte that ends `dest` (Learn).
- **`_mbstok`** keeps its position per thread and per CRT state, in two new
  `Ptd` fields (the block grows to 4792 bytes), apart from `strtok`'s. This
  is inferred, as r1 shows for `strtok`'s position (D888).
- **`_mbsdup`** is `_strdup`.

## The tables

`__p__mbctype` returns the state's 257-byte table: EOF at index 0, then
byte `b` at `b + 1`. It holds the page's `_MS`, `_MP`, `_M1` and `_M2` bits.
`_SBUP` and `_SBLOW` are set for the letters whose other case is a byte of
the page: ASCII on every page, and the letters of pages 1252 and 437.
`__p__mbcasemap` (and the `_mbcasemap` data export, the application's) is
256 bytes: each letter's other-case byte, else 0. Both tables are rebuilt
for both states at attach (page 0) and at each `_setmbcp` of their state.
The layout comes from `mbctype.h`'s `(_mbctype + 1)[c]`. The case bits and
the case map's contents are inferred.

## The twins

Each twin runs its core on the OS state (D154):

- the OS state's `_setmbcp` page (r1, D890);
- its `LC_CTYPE` locale (D889);
- its `errno` and handler.

A passed `_locale_t` wins over the OS state's page and locale, as D895
infers for the locale. The rows are in `docs/m11-os-twins.tsv`:

- **K2L** for 170 twins;
- **K2S** for `_o__mbstok` and `_o__mbstok_l`, which keep the OS state's own
  position;
- **K1** for `_o__ismbcspace_l`.

## Evidence and what is inferred

No native run backs this group beyond D890's page settings (r1
`settings-*mbcp*`, `settings-*ismbblead*`).

- **Learn** gives the 932 ranges, `_mbbtype`'s table, `_mbccpy_s`'s table,
  the `_ismbc` single-byte rule, the JIS conversions' `EILSEQ`, the
  `_mbsnbset` blank and the `_mbsnbcat` lead-byte overwrite.
- **Wine 11.23** is the oracle for `m11_crt_slice3e`. Wine leaves
  unimplemented:
  - the `_ismbb` classes other than kana, lead and trail;
  - `_ismbcblank` and `__p__mbcasemap`;
  - `_mbsncoll`, `_mbsnicoll`, `_mbsninc_l` and `_mbsstr_l`;
  - `_mbstrnlen` and the `_mbsset_s` family.
- **Where Wine departs from Learn.** Wine 11.23:
  - starts at its ANSI page, and reads `_setmbcp(0)` back as 20127;
  - calls 0xA1 to 0xDF illegal in `_mbbtype`;
  - answers 0 for `_ismbcsymbol(0x8141)`;
  - leaves `errno` alone for an invalid `_mbcjistojms`;
  - returns another pointer from `_mbsnbset`.
- **Self-checking.** The checks in the two lists above run only in
  `m11_crt_slice3e_learn` (D49), with the invalid-parameter paths.
- **The twins** are checked in `m11_os_twins`:
  - both states at 0, then 932 against 0 both ways;
  - `__p__mbctype` per state;
  - the passed locale winning;
  - `_mbstok` per state;
  - the OS-only errors, and once per family the plain function's in the
    application's.

**Inferred, not observed:**

- the trail ranges of 936, 949, 950 and 1361;
- the `_SBUP`/`_SBLOW` bits and the case map;
- `_mbstok`'s own per-state position;
- `_mbcjmstojis`'s `EILSEQ`;
- the 932 functions returning `c` on other pages;
- `_mbsnbcnt`/`_mbsnccnt` with NULL and a nonzero count being an invalid
  parameter;
- `_mbsnccnt` counting a character whose lead byte is the last counted;
- `_mbsncpy`'s padding;
- the `_mbsset`/`_mbsnset` fill rules.

**Left for a native probe:**

- the `_mbbtombc`/`_mbctombb` tables on 932 (why those names stay absent);
- `_ismbcalpha(0x8260)` and the other classes for a double-byte character
  on 932 and on 936, 949, 950;
- `_ismbbtrail` over 0x00 to 0xFF on 936, 949, 950 and 1361;
- a dump of `__p__mbctype()` and `__p__mbcasemap()` at pages 0, 932 and
  1252: the case bits, the map's contents and its size;
- `_mbsnbcnt(NULL, 0)`, `_mbsnbcnt(NULL, 1)` and `_mbsnccnt` on a string
  whose last counted byte is a lead byte;
- `_mbcjmstojis(0x8130)`'s `errno`;
- `_mbsnset` with a double-byte `c` over single-byte characters, and
  `_mbsset` on an odd-length string;
- `_ismbcsymbol` on 936, 949 and 950;
- `_mbsnlen(s, 3)` when byte 3 is within a character;
- `_o__mbstok(NULL, ...)` after `_mbstok(s, ...)`: does the OS state
  continue the application's scan;
- `_getmbcp()` after `_setmbcp(0)`.

## Rules out

- A second core for an `_l` form or a twin.
- A guessed table for `_mbbtombc` or `_mbctombb`: they stay absent.
- A double-byte `_locale_t` code page: none of minwine's locales has one.
- Classifying double-byte characters through `GetStringTypeA`: kernelbase
  has no 932 tables, and Learn's 932 examples give 0.

# D185. CompareStringW over the root DUCET collation table (M8b Task 21)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D1448
- **Superseded by:** —

CompareStringW corrected for the observed English-US pairs by D214 (run 42263530257).

Recorded 2026-11-05 by a Claude Code subagent, after the user approved the
Unicode Consortium's Default Unicode Collation Element Table (DUCET) as the
data source. It replaces D183's ASCII-only CompareStringW order; the other
D183 locale functions are unchanged. No milestone, scope rule or status
keyword changes; CompareStringW stays `partial`.

**Data (D177's pattern).** Pinned public inputs, checked by SHA-256 in the
offline generator `tools/nls/collation.py`, which writes
`crates/crt/src/collation_data.rs` (deterministic: two runs, identical
SHA-256 `603604c5f775f568e41f3b99587bdf124f08e7a3792486ad85cc29e1e3c8d91f`):

| Input | URL | SHA-256 |
|---|---|---|
| DUCET 16.0.0 | https://www.unicode.org/Public/UCA/16.0.0/allkeys.txt | `7b47769f4a95615ada83b6812dea1d2a76d74580b1e4d7af48d383eb902017f0` |
| UnicodeData 16.0.0 (D177's) | https://www.unicode.org/Public/16.0.0/ucd/UnicodeData.txt | `ff58e5823bd095166564a006e47d111130813dcf8bf234ef79fa51a870edb48f` |
| PropList 16.0.0 | https://www.unicode.org/Public/16.0.0/ucd/PropList.txt | `53d614508e2a0b2305a8aa21cd60d993de9326cdf65993660dfcce4503548583` |
| Blocks 16.0.0 | https://www.unicode.org/Public/16.0.0/ucd/Blocks.txt | `f3907b395d410f1b97342292ca6bc83dd12eb4b205f2a0c48efdef99e517d7b0` |

`allkeys.txt` is published under `Public/UCA/16.0.0/`, not `ucd/` (that path
is 404). Unicode 16.0.0 matches D177's classification data. Licence: the
Unicode License v3 (https://www.unicode.org/license.txt, fetched
2026-11-05, identical to `tools/nls/LICENSE-UNICODE.txt`, which now also
covers the collation data). No Windows, Wine or other implementation's
table is used. The table: 38443 single code points and 964 contiguous
contractions (at most three code points) pointing into 41418 packed
elements (primary << 16 | secondary << 5 | tertiary), each code point with
a "symbol" bit (UCD general category P* or S*, or a DUCET variable
element); the implicit-weight classes of UTS #10 section 10.1.3 for the
assigned code points DUCET does not list (Unified_Ideograph in the CJK
Unified/Compatibility Ideographs blocks: FB40; other Unified_Ideograph:
FB80; `@implicitweights` Tangut/Nushu/Khitan; other assigned, i.e. private
use: FBC0), 19 ranges; the `<wide>`/`<narrow>` decompositions for
NORM_IGNOREWIDTH; the digit-zero primary. Binary search at run time; no
allocation.

**Algorithm (`crt::collation`, host-tested; kernelbase stays the adapter).**
UTS #10 section 7: UTF-16 decoded to code points, collation elements by
longest contiguous match, non-zero weights compared level by level:
primary, secondary, tertiary (Learn's sort key: alphanumeric, diacritic,
case weights), then Learn's word-sort special level. Variable elements are
non-ignorable (Learn: punctuation and symbols "come before any
alphanumeric character"). Choices:
- Hangul syllables are canonically decomposed to jamo (DUCET has no
  syllable entries); no other normalization: DUCET's precomposed entries
  make precomposed and decomposed Latin equal (Learn's ü example), but
  marks in non-canonical order and discontiguous contractions (UTS #10
  S2.1.1-S2.1.3) are not handled.
- Learn ("Handling Sorting"): unassigned code points such as U+FFFF and
  U+058B "do not receive any weight"; so do noncharacters and unpaired
  surrogates (choice; UTS #10 allows U+FFFD or implicit weights instead).
  DUCET's completely ignorable characters (NUL, ZWNJ, ZWJ, the kashida
  U+0640, which CompareStringEx's remarks say is ignored) weigh nothing, so
  an embedded NUL in a counted string is ignored (D183 failed it).
- Word sort (default): U+002D and U+0027 weigh only at the special level,
  with D183's oracle-agreed rules kept (none first, then a later special
  character first, then the apostrophe). Other hyphen and apostrophe-like
  characters (U+2010, U+2019, U+FF0D...) are ordinary symbols (unverified).
- SORT_STRINGSORT: they get their DUCET weights, so HYPHEN-MINUS (020D)
  sorts before APOSTROPHE (0337). This changes D183's golden line
  "apostrophe hyphen, string sort" (Wine 11.21: apostrophe first, 1; DUCET:
  3). The line left `k32_nls_basics21` (golden re-recorded twice through
  `cargo xtask oracle`, otherwise unchanged) for `k32_collation21_windows`.
- NORM_IGNORESYMBOLS: characters with the symbol bit weigh nothing (Learn:
  "symbols and punctuation"; the EQUALS SIGN example; space included).
- NORM_IGNORECASE drops the tertiary level (Learn: "ignores any tertiary
  distinction", width included); LINGUISTIC_IGNORECASE maps the upper-case
  tertiaries 0x08..0x0C (UTS #10 section 10.2) to 0x02..0x06 (choice:
  "actual linguistic casing").
- NORM_IGNORENONSPACE drops the secondary level and the nonspacing
  elements (primary 0, secondary non-zero) at the tertiary level;
  LINGUISTIC_IGNOREDIACRITIC drops only those elements (Learn: "only actual
  diacritics, instead of ignoring the second sorting weight").
- NORM_IGNOREWIDTH maps a `<wide>`/`<narrow>` character to its counterpart;
  NORM_IGNOREKANATYPE maps katakana U+30A1..30F6, 30FD..30FE to hiragana
  (Learn's three-row example table holds).
- SORT_DIGITSASNUMBERS: a run of characters whose single element has a
  digit primary (all scripts' decimal digits share them) becomes the
  digit-zero primary, the count of significant digits, then those digits;
  leading zeros weigh nothing (D183).
- NORM_LINGUISTIC_CASING and LOCALE_USE_CP_ACP have no effect for en-US;
  undocumented flags stay ERROR_INVALID_FLAGS, NULL strings
  ERROR_INVALID_PARAMETER, other LCIDs ERROR_INVALID_PARAMETER (D183);
  negative counts are NUL-terminated (Learn); results CSTR_LESS_THAN (1),
  CSTR_EQUAL (2), CSTR_GREATER_THAN (3) (`crt::nls::cstr`). No input fails
  with ERROR_CALL_NOT_IMPLEMENTED any more.

**Oracle (Wine 11.21).** 55 comparisons of `k32_collation21` agree with
the oracle (golden recorded twice, identical). Six differ and are in
`k32_collation21_windows` (oracle = no, D49): one documented Windows rule
Wine does not follow (NORM_IGNORECASE makes FULLWIDTH B equal "b"; Wine:
greater) and five DUCET choices unverified on Windows: string-sort hyphen
before apostrophe; Thai SARA E + KO KAI equal to KO KAI + SARA E (Wine:
less); a Hangul syllable equal to its jamo (Wine: greater); hiragana
before katakana and half-width katakana after full-width (Wine: the
reverse in both).

**Unverified on Windows (for the Windows probe).** Windows' own sort
weights are not DUCET; every character-level order is unverified, in
particular the five above, punctuation order, digits vs. other scripts'
letters, the ignorable set, implicit weights for CJK/private use, the
special-level tie rules, LINGUISTIC_* approximations and
SORT_DIGITSASNUMBERS on non-ASCII digits. Named gaps (partial): locale
tailorings beyond the root order (Windows applies them per locale; D107
retains en-US only), normalization beyond Hangul and DUCET's precomposed
entries, discontiguous contractions, French secondary order, and the
CompareStringEx sort-version (NLSVERSIONINFO) contract.

Sources read 2026-11-05:
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringex
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringw
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-lcmapstringex
- https://learn.microsoft.com/en-us/windows/win32/intl/handling-sorting-in-your-applications
- https://www.unicode.org/reports/tr10/tr10-51.html (UTS #10, UCA 16.0.0)

# D752. M9 Task 46: usp10 (Uniscribe), the seven functions OpenTTD 15.3 calls, over cosmic-text's shaper (amends D735)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `usp10.dll` becomes a guest DLL (`guest-dlls/usp10`, base
`0x3FF8_2800_0000`) and leaves D735's absent list (amends D735). It
exports exactly the seven functions OpenTTD 15.3 calls
(`src/os/windows/string_uniscribe.cpp` at tag `15.3`, read for behaviour
only): `ScriptItemize`, `ScriptShape`, `ScriptPlace`, `ScriptLayout`,
`ScriptBreak`, `ScriptGetLogicalWidths` and `ScriptFreeCache`. Every other
usp10 export stays absent (D54, D735): a fail-closed thunk for a static
import, NULL from `GetProcAddress`; none is stubbed. The `ScriptString*`
family, `ScriptGetProperties`, `ScriptCacheGetHeight`,
`ScriptGetFontProperties`, `ScriptTextOut` and `ScriptIsComplex` are not
added: none falls out for free (each needs a table or a drawing path of
its own) and OpenTTD calls none of them.

The work is done on the host: itemization, bidi levels, breaking, layout
and logical widths in a new pure crate `crates/uniscribe`, shaping and
placement in a new `shape` module of `crates/text` over harfrust (the
shaper cosmic-text already uses, D385), reached through a new window-bridge
operation `UNISCRIBE` (117). The guest DLL checks arguments, keeps the
script cache and marshals buffers.

Sources. "doc" means a Microsoft Learn page (retrieved 2026-12-07: the
pages of the seven functions, `SCRIPT_ANALYSIS`, `SCRIPT_CACHE`,
`SCRIPT_CONTROL`, `SCRIPT_STATE`, `SCRIPT_ITEM`, `SCRIPT_VISATTR`,
`SCRIPT_LOGATTR`, `SCRIPT_JUSTIFY`, `GOFFSET`, "Caching" and "Displaying
Text with Uniscribe"). The constants come from llvm-mingw's `usp10.h`
(release 20261006) since Learn's constants page is gone. "inferred" means
minwine's reading where Learn is silent; each is listed so that a native
run can check it. No Wine or ReactOS code was read. HarfBuzz's own
Uniscribe backend (`src/hb-uniscribe.cc`, MIT) was read for the signs of
`GOFFSET` only, as noted in §6. No native run was made (none is
authorised for this follow-up); where a value is uncertain the guest case
prints an `observe` line.

## 1. Where the work runs (deviates from the brief's recommendation)

The brief recommended itemization and breaking in the guest DLL. They run
on the host instead, for one reason: unicode-bidi allocates through
Rust's global allocator (`Vec`), and guest DLLs install a refusing global
allocator (D682 item 3: every allocation names its heap). Rewriting bidi
over the process heap would mean carrying a second copy of UAX #9 and its
tables. On the host the Unicode crates are already linked through
cosmic-text, so the guest image carries no tables and the closure gains
no package. `ScriptLayout` and `ScriptGetLogicalWidths` run there too, so
every rule sits in one tested crate. The cost is one bridge call per
function call.

- `crates/uniscribe` (`#![no_std]` with `alloc`; runtime only): the
  structures' rules, itemization, `ScriptBreak`, `ScriptLayout`,
  `ScriptGetLogicalWidths`, the script table (§3) and the cluster and
  visual-attribute builders. Its direct dependencies are unicode-bidi
  (`default-features = false`, `hardcoded-data`), unicode-script,
  unicode-linebreak and unicode-segmentation, all at the versions
  cosmic-text 0.19.0 already pins (`docs/dependencies.md` §1c).
- `crates/text` gains harfrust 0.5.2 (`=0.5.2`, `default-features =
  false`) as a direct dependency (cosmic-text does not re-export it) and a
  `shape` module: single-font shaping of one item with harfrust over the
  realized face, `cmap` lookups, glyph bounds and a memo of recent shaping
  results that `ScriptPlace` reads (§6). No package is added.

## 2. Structures (`nt_types::abi`, layouts checked against clang's)

Each is an `abi_struct!` with size and offset assertions; bit fields are
accessor methods over the storage word, in the order MSVC and clang lay
them out (checked with clang's `-fdump-record-layouts` over llvm-mingw's
`usp10.h`; the dump is filed in `docs/m9-evidence/task46-usp10/`):

| Structure | Size | Fields (bit 0 first) |
|---|---|---|
| `SCRIPT_STATE` | 2 (WORD) | uBidiLevel 0–4, fOverrideDirection 5, fInhibitSymSwap 6, fCharShape 7, fDigitSubstitute 8, fInhibitLigate 9, fDisplayZWG 10, fArabicNumContext 11, fGcpClusters 12, fReserved 13, fEngineReserved 14–15 |
| `SCRIPT_ANALYSIS` | 4 | eScript 0–9, fRTL 10, fLayoutRTL 11, fLinkBefore 12, fLinkAfter 13, fLogicalOrder 14, fNoGlyphIndex 15; `s` (SCRIPT_STATE) at byte 2 |
| `SCRIPT_ITEM` | 8 | iCharPos (i32) at 0, a (SCRIPT_ANALYSIS) at 4 |
| `SCRIPT_CONTROL` | 4 (DWORD) | uDefaultLanguage 0–15, fContextDigits 16, fInvertPreBoundDir 17, fInvertPostBoundDir 18, fLinkStringBefore 19, fLinkStringAfter 20, fNeutralOverride 21, fNumericOverride 22, fLegacyBidiClass 23, fMergeNeutralItems 24, fUseStandardBidi 25, fReserved 26–31 |
| `SCRIPT_VISATTR` | 2 (WORD) | uJustification 0–3, fClusterStart 4, fDiacritic 5, fZeroWidth 6, fReserved 7, fShapeReserved 8–15 |
| `SCRIPT_LOGATTR` | 1 (BYTE) | fSoftBreak 0, fWhiteSpace 1, fCharStop 2, fWordStop 3, fInvalid 4, fReserved 5–7 |
| `GOFFSET` | 8 | du (i32), dv (i32) |
| `ABC` | 12 | abcA (i32), abcB (u32), abcC (i32) |

Constants (`usp10.h`): `SCRIPT_UNDEFINED` 0, `USP_E_SCRIPT_NOT_IN_FONT`
0x80040200, `SCRIPT_JUSTIFY_NONE` 0, `_ARABIC_BLANK` 1, `_BLANK` 4.
HRESULTs: `S_OK` 0, `E_INVALIDARG` 0x80070057, `E_OUTOFMEMORY`
0x8007000E, `E_PENDING` 0x8000000A, `E_FAIL` 0x80004005.

## 3. eScript: minwine's numbering (inferred)

`eScript` is opaque and may change between releases (doc:
`SCRIPT_ANALYSIS`). minwine numbers scripts by a fixed literal table of
ISO 15924 codes: 0 is `SCRIPT_UNDEFINED` (doc), and script *n* (1 to 178)
is the *n*-th code of unicode-script 0.5.9's 178 scripts in ASCII order
(`Adlm` = 1, `Latn` = 75, `Hebr` = 54, `Arab` = 4, `Zyyy` = 177 ...; the
table is `crates/uniscribe/src/script.rs`). Scripts a later unicode-script
adds are appended after 178, so numbers never move. Values are well inside
the field's 10 bits. A value past the table given to `ScriptShape` or
`ScriptPlace` is `E_INVALIDARG` (inferred). These numbers differ from
Windows' own; a program can only compare them with `SCRIPT_UNDEFINED`
without `ScriptGetProperties` (absent), and OpenTTD does only that.

## 4. ScriptItemize

`ScriptItemize(pwcInChars, cInChars, cMaxItems, psControl, psState,
pItems, pcItems)`.

- **Errors** (doc): `E_INVALIDARG` when `pwcInChars` or `pItems` is
  NULL, `cInChars` is 0 (or negative, inferred), or `cMaxItems` < 2.
  `E_OUTOFMEMORY` when the items do not fit in `cMaxItems`; then nothing
  is written (inferred: Learn leaves the output undefined). `pItems` holds
  `cMaxItems + 1` entries (doc: the terminal item). `pcItems` may be NULL
  (inferred) and receives the item count without the terminal one (doc).
- **Terminal item** (doc): after the last item, an item with `iCharPos =
  cInChars` and a zero analysis (the zero analysis inferred).
- **Levels.** With `psControl` and `psState` both NULL the string is
  broken "purely by character code" (doc): no bidi analysis; an item is
  at level 1 when its script is right-to-left (unicode-bidi class R or AL
  for its letters: Hebrew, Arabic, Syriac, Thaana, N'Ko and the other RTL
  scripts), else 0 (inferred). Otherwise (doc: full analysis) the levels
  are UAX #9's resolved levels through rule I2 (unicode-bidi's `levels`,
  rules L1 to L4 left to `ScriptLayout` and the caller, inferred), with
  the paragraph level `psState->uBidiLevel` (doc: 0 for an LTR paragraph,
  1 for RTL; a higher value is used as given, inferred) or 0 without
  `psState`; a paragraph separator inside the string starts a new
  paragraph at the same level (UAX #9 P1).
- **Scripts.** Each character's script is unicode-script's (UAX #24); a
  surrogate pair is one character. Common, Inherited and Unknown take the
  script of the nearest preceding character with another script in the
  same level run, else the nearest following one there, else the nearest
  preceding one in the string, else the nearest following one, else
  Common (inferred). C0 and C1 control characters (general category Cc:
  tab, CR, LF ...) keep Common and are never merged with a neighbour, so a
  run of them is an item of its own (inferred: Windows gives control
  characters a script of their own), and they are skipped when another
  character looks for a neighbour's script.
- **Items** are the maximal runs of equal level and script (doc: "a
  change of shaping engine or a change of direction"). Digits are not
  split from the letters around them when the level is the same
  (inferred; `observe` line in the guest case).
- **Each item's analysis.** `eScript` from §3; `fRTL` the level's parity
  (doc); `fLayoutRTL` equal to `fRTL`, except 1 for a number (an item
  with EN or AN characters and no strong ones) at an even level whose
  nearest item that is not a number (the previous one, else the next) is
  at an odd level, or, without one, in an RTL paragraph (doc: the number
  "is read as part of the right-to-left sequence"; the test inferred);
  `fLinkBefore` on the first item when
  `fLinkStringBefore` is set and `fLinkAfter` on the last when
  `fLinkStringAfter` is set, else 0 (inferred); `fLogicalOrder` 0 (doc);
  `fNoGlyphIndex` 0 (inferred); `s` a copy of `*psState` (doc), zero
  without one, with `uBidiLevel` the item's level (levels above 31 are
  stored as 30 or 31 by parity: the field has five bits, inferred).
- **SCRIPT_CONTROL** (doc for each meaning, the implementation inferred):
  `fLegacyBidiClass` gives `+` and `-` the class ON and `/` the class CS;
  `fUseStandardBidi` turns off bracket-pair matching (UAX #9 N0);
  `fNeutralOverride` gives neutrals (WS, ON, S) and `fNumericOverride`
  numbers (EN, AN, ES, ET, CS) the strong class of the paragraph's
  direction; `fInvertPreBoundDir` and `fInvertPostBoundDir` treat the
  string's start and end as the opposite direction to the paragraph's (a
  strong mark of that direction is put before or after the text and its
  level dropped). `fMergeNeutralItems` changes nothing: neutrals always
  join a neighbouring item. `uDefaultLanguage` has no effect while
  `fDigitSubstitute` is clear (doc: digit substitution table), which is
  OpenTTD's case.
- **SCRIPT_STATE.** `uBidiLevel` above; `fOverrideDirection` gives every
  character the level `uBidiLevel` (an override, inferred); `fCharShape`
  is "Not implemented" (doc) and copied; `fInhibitLigate` and
  `fDisplayZWG` act in `ScriptShape` (§5).
- **Declared limits** (logged once, D66): digit substitution
  (`fDigitSubstitute`, `fContextDigits`, `fArabicNumContext`: digits stay
  as written, `limit usp10-digit-substitution`), symmetric swapping
  (`fInhibitSymSwap`: harfrust always mirrors in RTL runs, `limit
  usp10-sym-swap`), GCP clusters (`fGcpClusters`, `limit
  usp10-gcp-clusters`).

## 5. ScriptShape

`ScriptShape(hdc, psc, pwcChars, cChars, cMaxGlyphs, psa, pwOutGlyphs,
pwLogClust, psva, pcGlyphs)`.

- **Errors.** `E_PENDING` when the cache holds no font and `hdc` is NULL
  (doc); `E_OUTOFMEMORY` when the glyphs exceed `cMaxGlyphs` (doc), with
  nothing written (inferred); `USP_E_SCRIPT_NOT_IN_FONT` (doc: "the font
  ... does not support the script required by the run") when `eScript` is
  a script a font can lack (not `SCRIPT_UNDEFINED`, nor Common, Inherited
  or Unknown, which only borrow their neighbours'), the run has characters
  of the item's script and the font's `cmap` maps none of them
  (inferred); `E_OUTOFMEMORY` also
  for more than 65,535 glyphs, which `pwLogClust`'s WORDs cannot index
  (inferred); `E_INVALIDARG` for a
  NULL `psc`, `pwcChars`, `psa`, `pwOutGlyphs`, `pwLogClust`, `psva` or
  `pcGlyphs`, or `cChars` ≤ 0 (inferred). With no font installed at all,
  `E_FAIL` with D385's `no-fonts` restriction (inferred).
- **SCRIPT_UNDEFINED** (doc: shaping disabled): one glyph per character
  from the `cmap`, glyph 0 (the default glyph, `.notdef`) where the font
  has none (inferred: Learn says only that missing glyphs are indicated),
  one cluster per character.
- **fNoGlyphIndex set on input** (doc: glyphs disabled, "shaping and
  placing directly by calls to GetTextExtentExPoint and ExtTextOut"): the
  glyph array receives the UTF-16 units themselves, one per character,
  one cluster each, in visual order unless `fLogicalOrder` (inferred).
  minwine never sets the flag itself: every face it loads has glyph
  indices.
- **Otherwise** harfrust shapes the run with the face realized for the
  cache's LOGFONTW (D385's `realize`), the script from `eScript`, the
  direction from `fRTL`, the cluster level "monotone characters", the
  buffer flags beginning- and end-of-text, and a ZWJ as pre-context for
  `fLinkBefore` and as post-context for `fLinkAfter` (inferred: joins the
  run's ends as `fLinkBefore`/`fLinkAfter` ask, doc). `fInhibitLigate`
  turns off `liga`, `clig` and `rlig` in Arabic and Hebrew items (doc:
  "bypasses ligature substitution when shaping Arabic and Hebrew").
  `fDisplayZWG` keeps default-ignorable characters' own glyphs (harfrust
  `PRESERVE_DEFAULT_IGNORABLES`); without it they are blank and zero-width
  (doc for the meaning, inferred for the mapping). A missing character
  shapes to glyph 0.
- **Order** (doc): logical order when `fLogicalOrder`, else RTL items in
  reverse (visual) order.
- **Clusters** (doc: offset from the run's first glyph to the first glyph
  of the character's cluster; decreasing when `fRTL` in visual order).
  harfrust's per-character clusters are merged up to extended grapheme
  clusters (UAX #29) and ligatures: a cluster starts at the grapheme start
  of each glyph's source character, and character *i* belongs to the
  cluster with the greatest start ≤ *i* (a character before every start
  belongs to the first cluster). `pwLogClust[i]` is the index of the
  cluster's logically first glyph: the lowest index in logical order or
  an LTR run, the highest in an RTL run's visual order (inferred from the
  doc's decreasing rule and `fClusterStart`'s "logical first glyph").
- **SCRIPT_VISATTR** (doc for meanings): `fClusterStart` on each
  cluster's logically first glyph; `fDiacritic` on a glyph whose GDEF
  class is "mark", or, in a face without GDEF classes, on a glyph after
  its cluster's first whose source character has the bidi class NSM
  (inferred); `fZeroWidth` on a glyph from U+00AD, U+200B–U+200F,
  U+202A–U+202E, U+2060–U+2064, U+2066–U+206F or U+FEFF when
  `fDisplayZWG` is clear (doc names ZWJ and ZWNJ and "some, but not all";
  the list inferred); `uJustification` `SCRIPT_JUSTIFY_ARABIC_BLANK` for
  the glyph of a space separator (Zs) in an Arabic item,
  `SCRIPT_JUSTIFY_BLANK` for one elsewhere, else `SCRIPT_JUSTIFY_NONE`
  (inferred: kashida and character classes are not modelled, `limit
  usp10-justify-classes` is declared, not logged); reserved fields 0.
- `psa` is not changed.

## 6. ScriptPlace

`ScriptPlace(hdc, psc, pwGlyphs, cGlyphs, psva, psa, piAdvance, pGoffset,
pABC)`.

- **Errors.** `E_PENDING` as for `ScriptShape` (doc); `E_INVALIDARG` for
  a NULL `psc`, `pwGlyphs`, `psva`, `psa` or `piAdvance`, or `cGlyphs` ≤ 0
  (inferred). `pGoffset` is optional (doc); `pABC` may be NULL too
  (inferred).
- **Advances and offsets.** The host keeps the last 64 shaping results,
  keyed by the realized face, its size, the glyph array and the item's
  `fRTL` and `fLogicalOrder`. When `pwGlyphs` matches one, `ScriptPlace`
  answers harfrust's positions (kerning and mark placement included);
  otherwise each glyph's horizontal metric, 0 for a glyph marked
  `fZeroWidth` or `fDiacritic`, and zero offsets (inferred both ways:
  Uniscribe keeps what shaping found in its cache; minwine's memo stands
  in for it). With `fNoGlyphIndex` the "glyphs" are characters and their
  `cmap` glyphs' metrics are used. Values are font units scaled to the
  font's pixel size and rounded to whole pixels each (D385's rounding).
- **Units.** Uniscribe measures in the DC's logical units (D438: GDI's
  mapping). The cache keeps the LOGFONTW, realized in pixels as D385
  realizes it; under `MM_TEXT` (OpenTTD's mode, and every new DC's)
  pixels are the logical units. A DC in another mapping mode when the
  cache is made is answered in pixels still (`limit usp10-mapping-mode`,
  logged once).
- **GOFFSET signs** (inferred, `observe` line): `dv` positive moves the
  glyph up; `du` positive moves it in the item's reading direction (right
  in an LTR item, left in an RTL one). Learn gives no sign; HarfBuzz's
  Uniscribe backend converts `GOFFSET` this way (`x_offset = backward ?
  -du : du`, `y_offset = dv`, y up). OpenTTD adds `dv` downwards and `du`
  rightwards; that is OpenTTD's reading and does not change minwine's.
- **ABC** (doc: the run's overhang; "abcA+abcB+abcC" is the total
  advance): with the ink box of the run's glyphs placed at their pens and
  offsets, `abcA` = the ink's left edge (floor), `abcB` = its width (to the
  ceiling of the right edge), `abcC` = total − A − B; a run without ink
  gives (0, total, 0) (inferred). Windows' 8-bit proportional storage of A
  and C (doc: "roughly +/-1 percent") is not reproduced: minwine's values
  are exact.
- Arrays are in visual order unless `fLogicalOrder` (doc), as given by
  `ScriptShape`. `psa` is not changed.

## 7. The script cache (`SCRIPT_CACHE`)

- A `SCRIPT_CACHE` is a pointer the application initialises to NULL
  (doc). minwine's is a block of the process heap: an 8-byte tag and the
  LOGFONTW of the DC's font when the cache was made.
- `ScriptShape` and `ScriptPlace` with `*psc` NULL: with `hdc` NULL,
  `E_PENDING` (doc); with a DC, the DC's current font's LOGFONTW is read
  (bridge selector `FONT`) into a new cache stored in `*psc` (doc:
  Caching). A DC that is not a DC is `E_INVALIDARG` (inferred). A cache
  that cannot be allocated is `E_OUTOFMEMORY` (inferred).
- With a cache, its font is used whatever `hdc` is (inferred from
  Caching: the cache stands for the font; the application frees it when
  the font changes, as OpenTTD does). A cache therefore never answers
  `E_PENDING` (inferred). A cache pointer without minwine's tag is
  `E_INVALIDARG` (inferred).
- `ScriptFreeCache(psc)` frees the block and always sets `*psc` to NULL
  (doc); a NULL `*psc` is `S_OK` (inferred); a NULL `psc` is
  `E_INVALIDARG` (inferred); a foreign pointer is not freed (`*psc` still
  set to NULL, `E_INVALIDARG`, inferred).
- The cache is read-only once made, so several threads may share it.

## 8. ScriptBreak

`ScriptBreak(pwcChars, cChars, psa, psla)`: no DC (doc). One
`SCRIPT_LOGATTR` per UTF-16 unit; a surrogate pair's second unit gets 0.
`E_INVALIDARG` for a NULL `pwcChars`, `psa` or `psla` or `cChars` ≤ 0
(inferred). The rules (doc for meanings, UAX choices inferred):

- `fCharStop`: the start of an extended grapheme cluster (UAX #29), so
  the caret stops there.
- `fWordStop`: the start of a UAX #29 word segment that is not white
  space.
- `fSoftBreak`: a UAX #14 line break opportunity (allowed or mandatory)
  before the character; never on the first character.
- `fWhiteSpace`: the character has Unicode's White_Space property and is
  not a no-break space (U+00A0, U+2007, U+202F) (doc: "breakable white
  space", all except NBSP; the other two inferred).
- `fInvalid`: never set (minwine knows no invalid sequences). Thai, Lao,
  Khmer and Myanmar words are not split (UAX #14's SA class has no
  dictionary here): `limit usp10-dictionary-breaks`, logged once when
  such a character is met.

`psa` is not used beyond the NULL check: the rules are the same for
every script (inferred).

## 9. ScriptLayout

`ScriptLayout(cRuns, pbLevel, piVisualToLogical, piLogicalToVisual)`:
UAX #9 rule L2 over the given levels (doc: the runs of one line in logical
order): from the highest level down to the lowest odd level, every
maximal sequence at that level or higher is reversed. `piVisualToLogical`
receives, for each visual position from the left, the logical run;
`piLogicalToVisual` its inverse; either may be NULL (doc).
`E_INVALIDARG` for `cRuns` ≤ 0 or a NULL `pbLevel` (inferred).

## 10. ScriptGetLogicalWidths

`ScriptGetLogicalWidths(psa, cChars, cGlyphs, piGlyphWidth, pwLogClust,
psva, piDx)` returns `S_OK` (doc: "in all cases"). Each cluster (the
characters sharing a `pwLogClust` value) takes the glyphs from its first
glyph to the next cluster's (towards higher indices in an LTR run or
logical order, towards lower ones in an RTL run's visual order); the sum
of their widths is divided evenly among its characters (doc: "Ligature
glyph widths are divided evenly"), the remainder of the division going
one unit each to the first characters (inferred). Glyphs before the first
cluster join it (inferred). Counts ≤ 0 or a NULL pointer (`psa`
included) write nothing (inferred). `psva` is not needed.

## 11. The bridge (`docs/abi.md`)

New window-bridge operation `UNISCRIBE` (117, the new `LAST`),
usp10's own. Like the power, network and audio operations it does not
give the thread a message queue (inferred: Uniscribe makes no win32k
call that would make the thread a GUI thread). `args[0]` is the selector;
the value is the HRESULT; the bridge's error is set only when a guest
buffer cannot be read or written (ERROR_NOACCESS 998), which the DLL
answers with `E_INVALIDARG` (inferred: Windows would fault). Arrays are
limited to 2^24 elements; more is `E_OUTOFMEMORY` (inferred).

| Selector | Arguments after the selector |
|---|---|
| 0 `FONT` | hdc, LOGFONTW out |
| 1 `ITEMIZE` | chars, count, max items, control (0 = NULL), state (0 = NULL), items out, count out (0 = NULL) |
| 2 `SHAPE` | LOGFONTW, chars, count, max glyphs, analysis, glyphs out, clusters out, visual attributes out, count out |
| 3 `PLACE` | LOGFONTW, glyphs, count, visual attributes, analysis, advances out, offsets out (0 = NULL), ABC out (0 = NULL) |
| 4 `BREAK` | chars, count, logical attributes out |
| 5 `LAYOUT` | count, levels, visual-to-logical out (0 = NULL), logical-to-visual out (0 = NULL) |
| 6 `LOGICAL_WIDTHS` | analysis, chars, glyphs, glyph widths, clusters, widths out |

The cache stays in the guest: `SHAPE` and `PLACE` take the LOGFONTW the
DLL read from it. usp10.dll's base is `0x3FF8_2800_0000` (the next free
slot after gdiplus's `0x3FF8_2600_0000` and ws2_32's `0x3FF8_2500_0000`,
leaving `0x3FF8_2700_0000` to WinHTTP's pending follow-up). It imports
ntdll alone (the process heap): the DC's font is read on the host.

## 12. Ledger

`docs/absent-dlls.txt` loses `usp10.dll`; D735's header lists this entry.
`api/scope.txt` plans the seven M9 and keeps `plan usp10.dll * later`;
`docs/m9-scope-rules.tsv`'s `absent-usp10` rule becomes `t46-usp10`
(owner T46, family `target-blockers`) for the seven, the other exports
falling to the catch-all post-M9 rule. `api/status.txt` rows are
`partial` (the declared limits above).

## 13. What this rules out

Success stubs for any usp10 export; the `ScriptString*` family;
`ScriptTextOut`, `ScriptGetCMap`, `ScriptGetProperties`,
`ScriptGetFontProperties`, `ScriptCacheGetHeight`, `ScriptIsComplex`,
`ScriptJustify`, `ScriptApplyLogicalWidth` and the OpenType variants
(`ScriptItemizeOpenType`, `ScriptShapeOpenType`, `ScriptPlaceOpenType`);
font fallback inside Uniscribe (Windows has none either: the caller picks
another font on `USP_E_SCRIPT_NOT_IN_FONT`); digit substitution; and any
code from Wine's or ReactOS's usp10.

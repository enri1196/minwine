# D1448. M11: kernelbase's texts, locales and code pages are typed, and order texts as Windows does

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The fifth area of kernelbase.dll is converted as D1444 to D1447 did the first four: the locales, dates, times, numbers and calendars, the case mappings, the code pages, and `lstr*`. They answer as native runs B34 to B37 show Windows'. `CompareString`, `lstrcmp` and `lstrcmpi` use Windows' weights under every flag but `SORT_DIGITSASNUMBERS`. That needed an addition to `crates/crt`, `Rules` and `compare_with` in `windows_collation.rs`, which the user approved on 2026-12-28. The runs are in `docs/m11-evidence/typed/`. It amends D178, D183, D185, D187, D214, D435, D838, D880, D1117, D1159 and D1279.

**Types.** One function serves the A and the W form of an export, and the form by an `LCID` and the one by a name. `Form` says where A and W differ, `Page` the page of a narrow text, `Locale` one of the two locales (D107). `Lcid`, `LcType`, `CalId`, `CalType`, `GeoId`, `GeoType`, `CodePage` and `NormForm` are types of their own. A text of the program's is read once, into a copy that is owned, and an answer is whole before any of it is written.

**The order of texts** (amends D185, D187 and D214, which kept the DUCET order for flags and for the invariant locale):
- *Windows'.* The key of every unit from U+0000 to U+FFFF alone, under 11 sets of flags, is Windows' (B37). So are the keys and orders of 62 words (B34) and 130 more (B37) under 12, but for what is named below. Both locales have one order.
- *Inferred.* The rules that say what each flag takes out of a key were found from the 62 words and then checked with the rest. Combinations of flags that no run asked, characters beyond U+FFFF, and the places of hyphens past the 65,535th unit follow from the rules only.
- *`SORT_DIGITSASNUMBERS`* keeps the old order (D185), alone and beside any other flag: the whole comparison then goes the old way. Windows' key for numbers is not known well enough. `CompareStringA` does not take the flag (B37).
- *Where Windows contradicts itself.* Under `SORT_STRINGSORT` a hyphen or an apostrophe against a lone U+0301 compares otherwise than its own keys do. Under `LINGUISTIC_IGNOREDIACRITIC` the keys of 11 words keep a trace of a mark that the comparison does not see. minwine follows the comparison in the second and the keys in the first.
- *What still differs.* U+0149 against U+02BC and "n"; an accent before a letter against one behind it; "--" against U+FF0D as strings; U+304B against U+304C under `LINGUISTIC_IGNOREDIACRITIC`, where Windows' order is not transitive; words of several kana with a prolonged sound or an iteration mark, as D214 has it. Of the 16,900 ordered pairs of the 130 words 2 to 10 differ under each set of flags.
- *`lstrcmp` and `lstrcmpi`* are `CompareString`'s order with no flag and with `NORM_IGNORECASE`. They compared units before.
- *A text that changes meanwhile.* The comparison walks the program's text once for each level. It keeps no place from one walk to the next and never goes past the length that was measured, so a change makes a wrong order at most. The old order for digits is not safe in this way, so it gets copies.

**What else changes** (a run beside each):
- *Case.* `LCMapString` leaves 211 characters alone whose lower case is newer than Windows' table or whose capital is another one, such as U+13A0 and U+2126 (B34). With `LCMAP_LINGUISTIC_CASING` it maps as Windows does (B34). Flags that Windows refuses together are `ERROR_INVALID_FLAGS`, after the other arguments (B37).
- *`lstrlen`, `lstrcpy`, `lstrcpyn` and `lstrcat`* catch a bad pointer in a 64-bit program and give 0; a 32-bit program gets the exception (B34). `lstrcmp` takes NULL, with error 87 (B34).
- *Code pages.* A conversion writes what fits when the room is too small, and what is there when a character is invalid (B34). Flags that a page does not take are an error; UTF-8 takes more of them than the others (B34, B37). `GetCPInfoEx` names page 437 rightly, and nothing is written behind a name (B34, B36).
- *Formats.* The reading marks of dates are there (B35), but the A form refuses the flags for them (B37). A number without a digit is 0 (B34). A decimal separator may be empty when no digit follows it (B37).
- *Searches.* `FindNLSString` takes a length of 0: an empty value is found, at the start or at the end, and in an empty text nothing is (B37). Learn, D1117 and D1159 have it as an error.
- *Scripts and versions.* The version 0 is the current one, and a room too small for the scripts gets their start (B37).
- *Locales.* `ResolveLocaleName` tells the size for a count of 0. `VerLanguageName(0x400)` is "Process Default Language". A short or long date without a letter of a date cannot be set (all B37).

**Defects of the DLL before.** Each part named here is one of `m11_kernelbase_text` and fails there, in both widths where nothing else is said:
- A picture that grew while a date, a time or a duration was made of it wrote past the program's room (`T-picture`).
- `GetTimeFormatA` and `GetDateFormatA` gave nothing when the time changed during the call (`T-twice`).
- UTF-8 text that changed while `CompareStringA`, `LCMapStringA` or `FoldStringA` read it was written past a heap block (`T-utf8`).
- `FoldStringW` failed when the text changed (`T-fold`).
- `lstrcmpA` and `lstrcmpiA` looked at the first 1,024 characters only (`T-long`).
- `CompareStringW` with `SORT_DIGITSASNUMBERS` never came back, in 64 bits, when another thread changed a digit at the wrong moment (`T-moving`). `crt::collation` counts the digits of a number, reads them again, and takes one from a count of zero. kernelbase gives it copies now; other callers of that function have to do so too.
- A bad pointer left a block or a key behind in 20 calls of 11 functions (`L-text`).
- `CompareStringOrdinal` and `LCMapString` failed for 41,604 characters that a table did not have.

**Speed** (nanoseconds a call, best of 5 in turns, 64-bit; old, new). The test is `NORM_IGNORECASE` of two short names that differ in case, in the first letter, and of two long paths with a common beginning:

| | in case | first letter | long, last digit | long, last digit and case | same |
|---|---|---|---|---|---|
| `lstrcmpiW` | 24, 25 | 6, 62 | 247, 308 | 276, 280 | 24, 19 |
| `CompareStringW` | 731, 23 | 41, 63 | 4,002, 310 | 8,446, 281 | 728, 20 |

`lstrcmpiW` is slower where the first letter differs: it now needs both weights and a look at what follows. In 32 bits the picture is the same. The common beginning is passed over quickly; a random comparison against the slow way and every pair of B34 agree.

**Where minwine still differs from Windows.**
- Other locales are not there (D107), and other code pages (10000, 28591, 65000, the multibyte ones).
- The best-fit characters of pages 1252, 437 and 20127 are missing: U+0131 becomes "?" and not "i". It needs data that no file of the project has. The same holds for `MB_COMPOSITE` and for `WC_COMPOSITECHECK` of marks.
- `LCMapString` for the title case, widths, kana, Chinese, sort keys and byte order is `ERROR_CALL_NOT_IMPLEMENTED`.
- The picture `ttt` of a time is the mark's first letter in lower case there. That is made in `crates/crt`, which this area does not change.
- `FoldStringW` and `NormalizeString` write the start of a text whose rest is invalid there. `IsNormalizedString` looks no further than the first character that is not normalized, so it does not see an invalid one behind it.
- `GetGeoInfo` has the data of the United States and the world only. `GetNLSVersion` tells minwine's own number (D1404).
- `GetCurrencyFormat` with a grouping of 100, `GetCalendarInfo`'s order of two errors, an empty decimal separator in `SetLocaleInfo`, `IsTextUnicode`, and a space in a domain name.

**Inferred.** `GetLocaleInfoA` refuses the items 0x70 to 0x7F: B37 asked three of them. A date can be set when any of "d", "M", "y" and "g" is in it.

**What it rules out.** Two readings of one text where the second must agree with the first. An open key or a block that is owned while the program's memory is touched, unless `ptr::keeping` holds it. A second set of rules for the order of texts in kernelbase.

**Checks**, on release sets:
- All 1,318 conformance cases ran once: 1,236 ok, 80 failed, 2 excluded. 61 of the failures are the known ones of this machine. 17 are `corpus-*`, whose programs are not here, so they were not checked. Two were expectations that B37 contradicts (`k32_corpus19_subset`, `k32_classification_ctype_windows`); they are corrected and pass.
- After the last repairs the 351 cases that touch texts, code pages or freed memory ran again, and after that the 95 of texts and locales. Only known failures are left: the window cases, which pass on a display of their own, and `GetProcAddress` waiting for a `DllMain` (D1445).
- On a set whose heap overwrites freed memory, 277 of 281 cases pass. The others are the known two of D1445, its rare third (a reference of a module that is being unloaded, 2 of 213,952), and a window case that passes on its own display. The rare one failed once in each width on the plain set too while the machine was busy; in four rounds each of the old and the new set, in both widths, it did not.
- The parts of `m11_kernelbase_text` pass in both widths.
- 7,502 random calls in each width, compared with Windows' answers to the same calls: 5,725 are the same in 64 bits and 5,729 in 32, of which 988 and 1,004 were wrong before. Of the rest, all but 297 come from other locales and other code pages; the 297 are among the differences above. Two lines in each width were right before and are not now: the test narrows its own text there, without the best fit.
- 45,018 more random calls, old against new: 7,405 lines changed, and the kinds of change were read. None is without one of the reasons above.
- 19 misused types are refused by the compiler.
- `guest-clippy` for both targets, `check-guest-unsafe`, `check-lints` and `check-guest-binaries` pass, and so do the 378 tests of `crates/crt`.

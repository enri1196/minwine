# D1450. M11: kernelbase's shell functions are typed, and answer as Windows does

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** D1452
- **Superseded by:** —

**Decision.** The last area of kernelbase.dll that programs know from shlwapi is converted as D1444 to D1448 did the others: `StrXxx`, `PathXxx`, `PathCchXxx`, `UrlXxx`, `ParseURL`, `HashData` and `QISearch`, which shlwapi.dll and the API sets forward to. The rules stay in `crates/shell`. They answer as native runs B38 and B39 show (`docs/m11-evidence/typed/`). It amends D325, D327, D962, D1324, D1418 and D1467, which had other answers for some of these calls. On 2026-12-31 the user allowed repairs in shared code that a typing job runs into; `crates/shell` and `crates/crt` changed under that.

**Types.** One function serves the A and the W form. `InPlace` is a text in the program's memory for the rules of `crates/shell`, `Units` a copy of one, and `SizedRoom` the program's room with its count, which says itself what is too small. A path or an address is measured and read once, and an answer is whole before any of it is written.

**Defects of the DLL before.** Each part named here is one of `m11_kernelbase_shell` and fails on that DLL, in both widths where nothing else is said:
- `StrDup` copied a text without its end when another thread made it longer (`T-dup`).
- `PathCombine`, `PathCanonicalize`, `PathAppend`, `UrlEscape`, `PathCchCanonicalize`, `PathCchCombine` and `PathCchAppend` gave texts with parts that were never in the program's (`T-copy`).
- `StrTrim` and `PathParseIconLocation` wrote before the start of a text of blanks that grew. The test shows it in 32 bits; in 64 bits it is too rare (`T-trim`, `strs::trim`).
- `PathCchStripPrefix` ran past the memory of a path that got shorter than its prefix (`T-strip`, `cch::strip_prefix`).
- The A forms of a UTF-8 process wrote past a heap block when the text changed: the process ends with 0xC0000005 (`T-utf8`).
- A bad pointer left a block behind in 28 functions (`L-shell`).

**What answers otherwise now.** `T-answers` has 61 of these; the runs have the rest:
- *NULL.* `StrCmp`, `StrCmpI`, `StrCmpN`, `StrCmpNI` and `StrCmpLogicalW` give -2 and error 87; `StrCmpNA` gives 0. `StrCmpC` and its kin, `StrToIntEx`, `StrCpyNW`, `StrCatChainW`, `PathCchAddBackslash`, `PathCchRemoveBackslash`, `PathCchFindExtension` and `PathCchCanonicalize` fault. `QISearch` without an object faults, and gave success before.
- *Case.* A search takes two units for one when `CompareString` does with `NORM_IGNORECASE`, of the two alone. The bytes of `StrCmpICA` and `StrCmpNICA` have a sign.
- *Paths.* A drive is any character before a colon in the W forms. `\\` alone is a server. `PathUnExpandEnvStrings` takes the first of the variables whose value begins the path, whole folder or not. `PathMatchSpecEx` does not refuse a flag that it does not know.
- *Rooms.* A count of 0 is `E_INVALIDARG` for the `Url` functions. `PathCchRenameExtension` writes what fits. `UrlFixupW` writes the scheme and its slashes whole or not at all.
- *Addresses.* A server's name stays as it is and gets a slash when nothing follows; so do dots at the end. A base without a scheme and a root gives nothing to a relative path. `&` is unsafe. `UrlCompare` orders the unescaped addresses as `CompareString` does. `UrlIs(URLIS_APPLIABLE)` is always no.
- *Against Learn.* `URL_ESCAPE_ASCII_URI_COMPONENT` leaves `/`, `?` and `#`, and what follows the last two, unless `URL_ESCAPE_SEGMENT_ONLY` is there too. The A forms refuse it, and UTF-8 but for `UrlUnescapeA` in place. D962 followed Learn.

**Where minwine still differs from Windows.** Of the 51,600 calls of `m11_kernelbase_shell_more`, 4,592 lines differed before and 1,572 do now. 614 of these are the last error of a call that succeeds, and 370 what is left behind the end of a text. The other 588:
- *Hashes* (423). `HashData` and `UrlHash` scramble with a table of 256 bytes that no file of the project has. Only the hash of no data, and faults, are Windows'. A hash is of use to the program that made it and stays the same.
- *`UrlCombine`* (84) and *`UrlCanonicalize`* (15) of addresses that are broken: two schemes, a drive written with `|`, blanks between dots.
- *`StrCmpLogicalW`* (15) of the micro sign (D185).
- `PathCchCanonicalizeEx`, `PathCchCombineEx` and `PathCchAppendEx` (18) where a slash at the end is asked for or `\\?\` stands before something odd; `PathCanonicalizeA` and `PathCombineA` (7), whose drives are letters only; 1 to 4 calls each of 18 others.
- 18 calls were right before and are not now, 6 of them these A forms; the others are addresses of the kinds above.
- *Not asked:* `StrChrNIW` with a count of -1 wraps the address in 32 bits on Windows; minwine reads on to the end. That `PathUnExpandEnvStrings` takes only a whole server name for `COMPUTERNAME` is inferred.

**Speed** (nanoseconds a call, best of 3 rounds in turns, old, new):

| | 64-bit | 32-bit |
|---|---|---|
| `PathFindFileNameW` | 23, 54 | 24, 56 |
| `PathCombineW` | 254, 305 | 257, 366 |
| `PathCchCombine` | 319, 376 | 364, 436 |
| `PathRemoveFileSpecW` | 59, 33 | 56, 32 |
| `PathMatchSpecExW` of a list | 81, 114 | 102, 103 |
| `PathFileExistsW` | 2,320, 2,359 | 2,434, 3,093 |
| `StrStrIW` of 97 Latin letters | 416, 376 | 385, 375 |
| `StrStrIW` of 97 Cyrillic letters | 1,546, 677 | 1,201, 678 |
| `StrChrIW` of a rare letter (U+046F) in them | 1,253, 14,645 | 930, 15,926 |
| `StrDupW` | 92, 97 | 72, 108 |
| `UrlEscapeW` | 316, 317 | 243, 327 |
| `UrlCombineW` | 437, 452 | 406, 625 |
| `UrlCompareW` | 87, 288 | 87, 321 |
| `PathCreateFromUrlW` | 248, 202 | 237, 260 |
| `PathUnExpandEnvStringsW` | 5,723, 3,563 | 6,524, 4,877 |

The machine is a shared one, and two rounds differ by up to a third. `UrlCompareW` decodes and orders now, where it compared units. The weights of a unit take about 140 ns, so `crt::windows_collation::same_letter` answers for the letters that most texts are of: ASCII, Latin-1, Cyrillic up to U+045F, Chinese characters and Hangul. A test compares it with the weights. A search for another letter pays the whole price.

**What it rules out.** A second reading of a text that has to agree with the first. A block that is held while the program's memory is touched, unless `ptr::keeping` holds it. A table of its own for letters of two cases in these functions.

**Checks**, on release sets:
- 131 conformance cases that touch shell functions, paths, addresses and texts, in both widths: 124 pass. `m11_b_p17_paths_learn`, `m11_b_p17_ui_learn`, `m11_shlwapi_strict` and their 32-bit twins, and `t46_comdlg32`, fail at checks of dialogs and printers that fail in the same way with the DLL before; that machine has no window manager and no printer.
- `m11_shlwapi_url_learn` expected Learn's answer for `URL_ESCAPE_ASCII_URI_COMPONENT` and expects run B39's now. The order of two cases in `m11_b_p17_urls` was Wine's; the check is in `m11_b_p17_urls_learn` now, with Windows' order, and the golden lost that one line.
- On a set whose heap overwrites freed memory, 20 of these cases pass, and the calls of `m11_kernelbase_shell_random` answer as on the plain set.
- 7 kinds of misuse are refused by the compiler, a text of bytes for one of 16 bits and a status for an `HRESULT` among them.
- The tests of `crates/shell` and `crates/crt`, `guest-clippy` for both targets, `check-guest-unsafe`, `check-lints` and `check-guest-binaries` pass.

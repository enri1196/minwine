# D1418. What the second native run changed in the C runtimes, text, shell functions and drawing

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1450, D1462, D1463, D1464, D1466, D1467
- **Superseded by:** —

minwine follows what native run 52106714478 (r2) showed of Windows in msvcrt and ucrtbase (D1271, D1322, D1323, D1328, D1329, D1402, and D178, D764, D838, D865, D889, D894 and D895 before them), in calendars and formats (D1136, D1279, D1280, D1404), in shlwapi and shcore (D1324) and in gdi32 (D1200, D1310, D1312, D1313, D1404). Where the run contradicts one of them, this entry holds; where it and Learn disagree, the run holds. Whatever this entry calls *inferred* was not shown by the run.

Decided by the agent that applied the run, and flagged for review in the pull request.

**Evidence.** [`docs/m11-evidence/base-api-waves/r2`](../m11-evidence/base-api-waves/r2): the probes `crt`, `text`, `gdi` and `open`, and the output of the cases under `cases`, in both widths. The run was made on Windows Server 2025 in a virtual machine, as an elevated administrator. Error codes, buffer rules, orders and formats are taken from it; its version numbers, fonts and settings are not. **What a program had not reached when it crashed or hung there is not confirmed** ("Not confirmed" below). No Wine source was opened for this entry.

**A rule refuted without an answer** stays, as D1241 has it, unless something else gives the answer. The test then prints an `observe` line in place of a check.

## Both C runtimes

- "0x" without a digit is no number in ucrtbase's `strtol` and its kin either (D1402 had it for msvcrt). `atof` out of range leaves `errno` alone in ucrtbase; `_wtof` is inferred.
- The wide readers of integers take the digits of the scripts in `crt::ntcrt::ZEROS`, and `iswspace`'s white space: U+0085 in ucrtbase only. That the wide floating-point readers take the white space and only ASCII's digits is inferred.
- `strcoll` and `_stricoll` have the English locale's order in ucrtbase too. It amends D764. That `wcscoll` and the counted and wide forms follow is inferred, and what `strxfrm` and `_mbscoll` do there was not observed: they keep byte order.
- The 32-bit ucrtbase's compares with a count return only the sign in the "C" locale, those without one the difference. The `_l` compares read their `_locale_t` (D895).
- A tab is blank in a 1252 locale in both. `wcstombs(NULL, …)` counts a character that has no byte (ucrtbase inferred). `c16rtomb` refuses whatever follows a pending surrogate, a NUL too, with `EILSEQ`, against Learn.
- `fgetws` with a count of 0 is NULL without an error, and with -1 NULL with `EINVAL`; the buffer is left alone. `_vswprintf_l` has no count (D1328). Both are confirmed as they were.

## msvcrt alone

- **Text.** An `h` anywhere among a conversion's prefixes makes an integer short (`%hlhlhld`). `_vswprintf_c` and `_vswprintf_c_l` leave a cut text whose last unit is the NUL. A wide character that the stream's locale lacks sets `EILSEQ` and does not make `fwprintf` fail; that the output goes on without it is inferred. `fputws(NULL)` is 65535. `__wcserror_s` writes no newline. `strftime` without a `tm` has written what stands before the conversion, without a terminator.
- **`scanf`.** The secure `%s` and `%[` store as they read: a text that does not fit leaves an empty string over its first characters, and the character without room is gone from the input. In the functions with a count a NUL within the count is a character.
- **Conversions.** `_gcvt_s` with as many digits as bytes is `ERANGE`. `wctomb_s(NULL)` is 0 with a size and the length without one, the other way round than ucrtbase. `_wgetenv_s` returns `ERANGE` without setting `errno`; the narrow form follows.
- **Files.** `_wunlink`, `_wremove`, `_wmkdir` and `_wrmdir` of NULL are `ENOENT`; `_doserrno` 3 is inferred. `_getdcwd` with a buffer of 0 is `ERANGE`. `_searchenv_s` of a variable that is not there is `ENOENT` and empties the buffer. `_getdiskfree` of a bad argument is `ERROR_INVALID_PARAMETER`. Every failure of `_futime` and its kin is `EINVAL`. `_lseek`, `_tell` and `_filelength` past 2 GB give the low half without an error, and so do the sizes of `_stat` and its kin (the value is inferred), in place of D1328's `EOVERFLOW`. `_locking` checks neither the mode nor the count.
- **Processes, time and the rest.** `_popen` without an interpreter leaves `errno` and has `_doserrno` 123. A NULL start routine of `_beginthreadex` is -1. `signal` of an unknown signal leaves `errno`. `gmtime` takes -1, and `_mktime32` a second past January 18, 2038; the limits, 12 hours and the type's end, are inferred. `_ungetwch` keeps the low byte.
- **Ends.** `_purecall` ends the program with `STATUS_NOT_IMPLEMENTED`; that it raises it is inferred. A `throw;` with nothing being handled goes on as an unhandled 0xE06D7363, not to `terminate`. The frame handlers of ucrtbase and vcruntime140 keep `terminate`.
- `__crtLCMapStringW` ends the program for the LCID that Learn names, so a value that can be a pointer is taken for a locale's name (inferred).

## Calendars and formats (amends D1136, D1279, D1280, D1404)

- en-US's second calendar is CAL_GREGORIAN_US, as D1404 inferred; it has a name of its own. The month and day formats are five; that `MMMM dd` starts the second calendar's is inferred.
- An empty thousand separator in a caller's NUMBERFMT or CURRENCYFMT is not refused (it amends D838). That the digits are then written together is inferred.
- GetDurationFormatEx refuses a SYSTEMTIME beside a duration that is not 0. ConvertSystemTimeToCalDateTime takes years before 1601.
- The NLS version number stays minwine's own: its tables are not a Windows version's throughout.

## shlwapi and shcore (amends D1324)

- **URLs.** `URL_ESCAPE_PERCENT` and `URL_ESCAPE_AS_UTF8` alone escape nothing, and `URL_ESCAPE_UNSAFE` leaves the query. `URL_UNESCAPE` decodes `%3F` and `%23` too. A scheme's own port is dropped (`http` and 80; the others are inferred from RFC 3986). `UrlGetLocation` does not answer a `?`. A path after a base with neither root nor slashes replaces all but the scheme. `vbscript` is opaque; `mk` and `res` are not opaque. `UrlGetPart` of an unknown scheme has no user. `UrlFixup` weighs a missing character more than a wrong one (`htp` is `hcp`); the weights are inferred.
- **Paths.** `+` and characters past ASCII are not for short names. PathUndecorate removes empty brackets. PathBuildRoot of a number that is no drive's is an empty string. PathCompactPath is always TRUE, and PathCompactPathEx counts the NUL. A backslash ends a common prefix only at a root. A server and its share are one root.
- **Dates.** SHFormatDateTime reports the flags of a default and of a short date as they were given, and an ANSI text has the reading marks as `?`. Two marks between date and time are inferred.
- **Registry and streams.** SHDeleteEmptyKey does not count values. SHRegSetPath makes a subkey that is missing. A clone of a memory stream starts at its end, against `IStream::Clone`'s page.

## gdi32 (amends D1200, D1310, D1312, D1404)

- **Errors.** SetRectRgn, OffsetRgn, SetMiterLimit, SetTextCharacterExtra, SetMapperFlags, GetTextFace and their like set no ERROR_INVALID_HANDLE for a handle that is none; that they leave the last error alone is inferred. A deleted colour space is ERROR_INVALID_PARAMETER. CreateScalableFontResource without the font file is ERROR_INVALID_PARAMETER, even where the resource file exists.
- **Bounds.** After DCB_RESET the first rectangle is all there is; a new DC's rectangle still has the point 0, 0 in it.
- **Text at a scale.** In GM_COMPATIBLE only the height of text is scaled, and the logical width measures it. In GM_ADVANCED the parts above and below the baseline are whole pixels each; that rule is inferred.
- **Shapes.** A rectangle that a wide PS_INSIDEFRAME pen stays within is no larger in GM_ADVANCED.
- **Metafiles.** GdiComment on a DC that records nothing is TRUE. PlayEnhMetaFile refuses a file on which nothing was drawn; that the empty frame is the reason, and the error, are inferred. PolyTextOut of no strings is TRUE on no DC as well.
- **EnumObjects** lists the 20 static colours in pens of five styles and in solid and hatched brushes, in the run's order.

**D1313 against D1404, the arcs of a played metafile:** not settled. On Windows a played EMF differs from what was drawn by 8 to 58 pixels in the test's figures, so the two are not the same there. The run does not show where a played arc starts. D1313's rule stays, by which minwine plays what it drew.

## Tests that were wrong

- `m11_msvcp_sentry` (D1349) looked at the buffer before the stack was unwound, and ended its thread at the first chance of the exception. It catches the exception itself now.
- `m11_gdiplus_edges` (D1356) held Windows to minwine's own promises: settings that two threads change at once, and objects of another kind. They are its last groups now, and named as minwine's.
- `_setsystime` needs an administrator; the heap's handle, and which mathematics msvcrt shares with ucrtbase bit for bit, are minwine's own.

## Kept different from Windows

- msvcrt keeps its blocks in the process heap. Windows' has a heap of its own; a program cannot rely on it.
- The 32-bit msvcrt exports the `float` functions and `_ungetc_nolock`, which Windows' lacks. A program cannot miss a name that is there too many.
- `ccs=` and `_O_U8TEXT`, `_O_U16TEXT` and `_O_WTEXT` are refused in msvcrt (D105, D183, D1328), and Windows opens such streams. This is a missing feature, not a rule.
- A negative count in `lpReserved2` is ignored (D1329).

## Not confirmed

These programs crashed or hung on Windows, so nothing after the place named is confirmed: `m11_b_p19_environ` (`_wpgmptr`), `_heap` (`bsearch_s` with a NULL key), `_locale` (`__crtLCMapStringW`), `_cxx` (the `throw;`), the 32-bit `_math`; `m11_b_p19a_console` (`_getwch`), `_learn` (`_snwscanf_s`), `_names_learn` (`_wremove(NULL)`); `m11_b_p17_assoc_learn`, `_async_learn`, `_lookup_learn`, `_strings_learn`, `_winsock_learn`, the end of `_streams_learn` and `_ui_learn`; the 32-bit `m11_b_p11_extents`; `m11_msvcp_sentry` and `m11_gdiplus_edges`. What D1322 to D1324, D1328, D1329, D1349 and D1356 infer about them stays inferred.

# D1324. shlwapi's functions for programs

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Package P17 of the broad API work (D1270) adds shlwapi's functions that
Microsoft documents, family by family. The string family (86 functions) is
written; paths, URLs, the registry, streams and threads, associations and the
window helpers are not yet. Decided by the agent building the package and
flagged for review in the pull request.

The sources are Microsoft Learn and the SDK's prototypes. No Wine or ReactOS
source or test was opened; Wine ran as the test oracle. *Inferred* marks a rule
no source states; a native run should settle it, and
`tests/guest-progs/m11_b_p17_strings_learn.c` prints several on `observe` lines.

## Where the functions are

- What the API sets `api-ms-win-downlevel-shlwapi-l1-1-0` and
  `api-ms-win-core-url-l1-1-0` name is in kernelbase (`shl_str.rs`), and
  shlwapi forwards. What `api-ms-win-downlevel-shlwapi-l2-1-0` names goes to
  shcore the same way. The rest is shlwapi's own.
- The rules are in `crates/shell` (`strs`, `sizes`, `printf`), tested on the
  host. `printf` is user32's `wsprintf` grammar, moved there and shared with
  `wnsprintf`. For `wsprintf` this changes three things (inferred): a zero-padded
  `%#x` has its zeros after the `0x`, a string with a precision is not read past
  it, and `(null)` is never padded with zeros.
- shlwapi imports ntdll and kernelbase alone. combase loads at the first call
  that needs it (`late.rs`), so that a program which only splits paths does not
  get it. A BSTR is made in oleaut32's layout (`com::bstr`), as combase does. shlwapi's import direction in xtask stays as it was.
- `guest_common::exports!` and `exports_aw!` declare exports whose bodies work on
  `u64` addresses, both widths of a function at once.
- Functions Learn calls by ordinal are exported by name only: the repository's
  reference data has no ordinals for shlwapi. Learn's pages give these, proposed
  and not used: `GetAcceptLanguagesA/W` 14 and 15 (already in place, D667),
  `SHCreateMemStream` 12, `IsCharSpaceW` 29, `StrCmpNCA/W` 151 and 152,
  `StrCmpNICA/W` 153 and 154, `StrCmpCA/W` 155 and 156, `StrCmpICA/W` 157 and
  158, `IUnknown_QueryService` 176, `QISearch` 219, `SHRegGetIntW` 280,
  `SHSendMessageBroadcastA/W` 432 and 433, `SHCreateThreadWithHandle` 615.

## Strings

- *Searches.* The terminator is never found, an empty or NULL search string is
  not found, and `StrRStrI`'s occurrence ends before `pszLast` (all inferred).
  Case is ignored through the upper-case table; in a UTF-8 process only ASCII is
  folded in the A forms.
- *Copies.* `StrCpyN`, `StrCatBuff` and `StrCatChain` always end with a
  terminator, a full buffer is left alone, a NULL source copies nothing or an
  empty string (inferred). `StrNCat` appends up to `cchMax` characters and a
  terminator, as Learn says; Wine appends one fewer. A program that passes the
  room left with the terminator counted would get one character too many, so
  this is the first rule to check on Windows.
- *Comparisons.* `StrCmp`, `StrCmpI`, `StrCmpN(I)` and `StrIsIntlEqual` are
  `CompareString`'s in the thread's locale; the `C` forms return the difference of
  the first units that differ (Learn), ignoring the case of ASCII letters alone.
  `StrCmpLogicalW` is `CompareString` with `SORT_DIGITSASNUMBERS` and without case
  (inferred). NULL sorts before every string (inferred).
- *White space* for `IsCharSpace` is `GetStringType`'s `C1_SPACE`; before a number
  it is the C locale's (inferred).
- *Sizes.* Learn says that Windows 10 counts in thousands, but its tables of
  the W and Ex forms (23506 is "22.9 KB") count in 1024s; the tables are followed.
  Three digits, the rest dropped or, with the Ex flag, rounded. The value is
  unsigned, 1000 to 1023 of a unit has four digits, and a buffer too small is NULL
  or `ERROR_INSUFFICIENT_BUFFER` with nothing written (inferred).
  `StrFormatKBSize` rounds up and groups its digits (inferred).
- *Times.* Each field follows a space, as in the output Learn prints. "hr",
  " 0 sec" for no time and the cut in a small buffer are inferred.
- *`wnsprintf`.* `wsprintf`'s formats without `%p`. A text that is cut ends with a
  terminator and returns -1 (inferred). Learn allows only the flag `-`; `0` and
  `#` work too (inferred).
- *`STRRET`.* The structure's string is freed (Learn) and its pointer cleared; an
  unknown type, or an offset without an item, is `E_INVALIDARG`, a NULL string
  `E_FAIL` (inferred).

## Left out

These have no page on Learn and no prototype in the SDK's `shlwapi.h`, so there
is nothing to build them from:

`AssocCopyVerbs`, `AssocMakeApplicationByKeyW`, `AssocMakeProgid`,
`CalculateAspectRatio`, `CharUpperNoDBCSW`, `DoesStringRoundTripW`,
`DupWideToAnsi`, `FixSlashesAndColonW`, `MIME_GetExtensionW`,
`PathFileExistsAndAttributesA/W`, `PathFileExistsDefExtAndAttributesW`,
`PathFileExistsDefExtW`, `PathFindOnPathExW`, `PathUnExpandEnvStringsForUserW`,
`QuerySourceCreateFromKey`, `SHCreatePropertyBagOnProfileSection`,
`SHCreatePropertyBagOnRegKey`, `SHCreateStreamWrapper`, `SHCreateWorkerWindowW`,
`SHDeleteOrphanKeyA/W`, `SHExpandEnvironmentStringsAlloc`,
`SHExpandEnvironmentStringsForUserW`, `SHFillRectClr`, `SHGetFileDescriptionW`,
`SHGetIniStringW`, `SHGetMenuFromID`, `SHGetRestriction`,
`SHIsExpandableFolder`, `SHLoadFromPropertyBag`, `SHLoadMenuPopup`,
`SHMenuIndexFromID`, `SHMessageBoxCheckExW`, `SHPackDispParamsV`,
`SHPinDllOfCLSID`, `SHPropertyBag_ReadStrAlloc`, `SHPropertyBag_WriteBSTR`,
`SHQueueUserWorkItem`, `SHRegisterClassW`, `SHRestrictionLookup`,
`SHSetIniStringW`, `SHSetWindowBits`, `SHStringFromGUIDW`, `SHUnicodeToAnsiCP`,
`SHWeakQueryInterface` and `SHWeakReleaseInterface`.

master has `PathRemoveBlanksA/W` already, so they are not written here.

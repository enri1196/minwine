# D1324. shlwapi's functions for programs

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Package P17 of the broad API work (D1270) adds shlwapi's functions that
Microsoft documents, family by family. Decided by the agent building the package and
flagged for review in the pull request.

The sources are Microsoft Learn and the SDK's prototypes. No Wine or ReactOS
source or test was opened; Wine ran as the test oracle. *Inferred* marks a rule
no source states; a native run should settle it, and
the `tests/guest-progs/m11_b_p17_*_learn.c` programs print several on `observe`
lines ("For a native run" below).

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
- A function that Learn says to call by its ordinal has that ordinal as well as
  its name. Learn states these, agreed with the lead: `SHCreateMemStream` 12,
  `GetAcceptLanguagesA/W` 14 and 15, `IsCharSpaceW` 29, `StrCmpNCA/W` 151 and
  152, `StrCmpNICA/W` 153 and 154, `StrCmpCA/W` 155 and 156, `StrCmpICA/W` 157
  and 158, `QISearch` 219, `SHRegGetIntW` 280, `SHSendMessageBroadcastA/W` 432 and
  433, `SHCreateThreadWithHandle` 615. An ordinal known only from Wine or
  ReactOS is not added: the repository's reference data has none for shlwapi.

## Strings

- *Searches.* The terminator is never found, an empty or NULL search string is
  not found, and `StrRStrI`'s occurrence ends before `pszLast` (all inferred).
  Case is ignored through the upper-case table; in a UTF-8 process only ASCII is
  folded in the A forms.
- *Copies.* `StrCpyN`, `StrCatBuff` and `StrCatChain` always end with a
  terminator, a full buffer is left alone, a NULL source copies nothing or an
  empty string (inferred). `StrNCat` appends up to `cchMax` characters and a
  terminator: Learn calls `cchMax` "the number of characters to be appended to
  psz1 from the beginning of psz2". Wine counts the terminator in `cchMax` and so
  appends one character fewer. That Learn's count leaves the terminator out is
  read from its wording and not observed. If Windows counts as Wine does, a
  program that passes the room left gets one character too many here. The
  difference is in the self-checking case, not in a golden.
- *Comparisons.* `StrCmp`, `StrCmpI`, `StrCmpN(I)` and `StrIsIntlEqual` are
  `CompareString`'s in the thread's locale; the `C` forms return the difference of
  the first units that differ (Learn), ignoring the case of ASCII letters alone.
  `StrCmpLogicalW` is `CompareString` with `SORT_DIGITSASNUMBERS` and without case
  (inferred). NULL sorts before every string (inferred).
- *White space* for `IsCharSpace` is `GetStringType`'s `C1_SPACE`; before a number
  it is the C locale's (inferred).
- *Sizes.* Learn's remarks say that Windows 10 counts in thousands, but the
  tables of the same pages (23506 is "22.9 KB") count in 1024s; the tables are
  followed, and Wine agrees with them. Which one Windows 11 does is not observed.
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

## Paths

- *Where.* Nothing in kernelbase's sets asks a window or the registry, so
  `shl_path.rs` has the text rules of `shell::paths` with the search and the
  environment; shlwapi's `paths.rs` has the rest and loads user32 and gdi32 at the
  first call that draws.
- *Relative paths.* The start of a file is its folder. A target below the start
  begins with `.\`, and the start itself is `.` (inferred). A result longer than
  `MAX_PATH` fails (inferred).
- *Prefixes and roots.* Whole components are compared, a backslash that ends the
  prefix does not count, and a bare `\\server\share` has the same root as nothing
  (both inferred).
- *Names.* A name is long when it is not of the 8.3 form: too long, with a
  character that a short name does not allow, a space or a second dot (the last
  two inferred). `PathGetCharType` classes come from Learn's file naming rules:
  `/` is invalid, and characters from 0x80 are for long names only (inferred).
- *`PathMakePretty`* keeps the first character: Learn's program prints
  `C:\test\file`, its remarks `c:\windows`.
- *Icons.* The number after the last comma, spaces before it allowed; other text
  there is a part of the path (inferred).
- *Shortening.* `PathCompactPath` cuts the folders, then writes `...\name` and
  returns FALSE when that does not fit either, as Learn's program shows. A name
  alone that does not fit is left as it is (inferred). `PathCompactPathEx` counts
  the terminator in `cchMax` (Learn); Wine shortens a path that fits exactly.
- *Searches.* `PathFindOnPath` takes a name without a folder, and looks in the
  caller's folders, the system folder, Windows and PATH (order inferred).
  `PathSearchAndQualify` searches as `SearchPath` does for a bare name and
  completes any other path (inferred).
- *Environment strings.* A variable replaces whole folders alone, and the
  longest value wins; `%COMPUTERNAME%` stands for the server of
  `\\name\share` (inferred).
- *System folders.* Learn's Desktop.ini article says that `PathMakeSystemFolder`
  sets the read-only bit; the system bit counts too when asked (inferred).
  minwine's file layer keeps neither for a folder, so the call reads the
  attributes back and fails with `ERROR_NOT_SUPPORTED` rather than claim it.
- *Content types* are compared without case (inferred).

## For a native run

1. `StrNCat`: whether `cchMax` counts the terminator.
2. `StrFormatByteSize(W/64/Ex)`: units of 1000 or of 1024.
3. `PathRelativePathTo` for the same folder; `PathIsSameRoot` for two bare
   shares; `PathCompactPathEx` with exactly the room needed.
4. `PathGetCharType` for `/`, `:`, `+`, a space and `0xE9`.
5. `PathFindOnPath`'s order, and what `PathSearchAndQualify` does with a name
   that is nowhere.
6. The other checks named "inferred" in the `_learn` programs.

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

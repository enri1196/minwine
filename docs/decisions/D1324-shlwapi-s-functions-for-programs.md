# D1324. shlwapi's functions for programs

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1418, D1447, D1449, D1450, D1451, D1466, D1467, D1613
- **Superseded by:** —

Package P17 of the broad API work (D1270) adds shlwapi's functions that
Microsoft documents, family by family. Decided by the agent building the package and
flagged for review in the pull request.

The sources are Microsoft Learn and the SDK's prototypes. No Wine or ReactOS
source or test was opened; Wine ran as the test oracle. *Native* marks a rule that
Windows Server 2025 showed in both widths, in run 51923981536
(`docs/m11-evidence/base-api-waves/r1/probes/m11_waves_text_probe-stdout.txt` and
its `m11_wow64_` twin, sections `shlwapi` and `shell`); it goes before Learn, and
minwine's output of these two sections is the same line for line. *Inferred* marks
a rule no source states; a native run should settle it, and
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
  that needs it (`late.rs`, by `guest_common::late!`, which shcore uses too), so that a program which only splits paths does not
  get it. A BSTR is made in oleaut32's layout (`com::bstr`), as combase does. shlwapi's import direction in xtask stays as it was.
- `guest_common::exports!` and `exports_aw!` declare exports whose bodies work on
  `u64` addresses, both widths of a function at once.
- A function that Learn says to call by its ordinal has that ordinal as well as
  its name. Learn states these, agreed with the lead: `SHCreateMemStream` 12,
  `GetAcceptLanguagesA/W` 14 and 15, `IsCharSpaceW` 29, `StrCmpNCA/W` 151 and
  152, `StrCmpNICA/W` 153 and 154, `StrCmpCA/W` 155 and 156, `StrCmpICA/W` 157
  and 158, `QISearch` 219, `SHRegGetIntW` 280, `GUIDFromStringA/W` 269 and 270,
  `SHSendMessageBroadcastA/W` 432 and 433, `SHCreateThreadWithHandle` 615. An ordinal known only from Wine or
  ReactOS is not added: the repository's reference data has none for shlwapi.

## Strings

- *Searches.* The terminator is never found, an empty or NULL search string is
  not found (inferred). `StrRStrI`'s occurrence starts before `pszLast` and may
  go on past it (native).
  Case is ignored through the upper-case table; in a UTF-8 process only ASCII is
  folded in the A forms.
- *Copies* (native). `StrNCat` counts the terminator in `cchMax`: it writes at most
  `cchMax - 1` characters and then the terminator, though Learn calls `cchMax` "the
  number of characters to be appended". `StrCatBuff` and `StrCpyN` write within
  `cch` units in the same way, characters first and the terminator last, and
  nothing else in the buffer changes. A count of 0 or less, or a text that fills the
  buffer already, writes nothing. The run put each buffer before a page without
  access: a fault comes exactly where one more unit is needed, and what precedes it
  is written. `StrCatChainW` at the end of the buffer ends the text in the last
  unit; further on it does nothing. A text longer than the buffer is ended there
  too, and a NULL source copies nothing or an empty string (both inferred).
- *Numbers* (native). `StrToInt` takes digits after at most a `-`: 0 for a text that
  begins with a blank or a `+`, against Learn's grammar. `StrToIntEx` and
  `StrToInt64Ex` take both. With `STIF_SUPPORT_HEX`, `0x` without a digit is no
  number. No number writes 0, and one too large keeps its low bits.
- *Comparisons.* `StrCmp`, `StrCmpI`, `StrCmpN(I)` and `StrIsIntlEqual` are
  `CompareString`'s in the thread's locale; the `C` forms return the difference of
  the first units that differ (Learn), ignoring the case of ASCII letters alone.
  `StrCmpLogicalW` is `CompareString` with `SORT_DIGITSASNUMBERS` and without case
  (inferred). NULL sorts before every string (inferred).
- *White space* for `IsCharSpace` is `GetStringType`'s `C1_SPACE`; before a number
  it is the C locale's (inferred).
- *Sizes* (native). A unit is 1024 of the one before, as in the tables of Learn's
  pages and against their remark that Windows 10 counts in thousands.
  Three digits, the rest dropped or, with the Ex flag, rounded. From 1000 of a unit
  on the next one is used ("0.99 MB", not 1023 KB); bytes go to 1023. A negative
  size is bytes with a sign, but the Ex form's value is unsigned.
  `StrFormatKBSize` adds 1023 and divides by 1024, groups the digits and puts a
  negative count in parentheses: -1048576 is "(1,023) KB", -1024 is "0 KB", and the
  largest value wraps to "(9,007,199,254,740,991) KB". A buffer too small is NULL or
  `ERROR_INSUFFICIENT_BUFFER` with nothing written (inferred).
- *Times* (native). Each field follows a space. The time is rounded to the nearest
  second, though Learn says "Fractions of seconds are ignored", in 32 bits, so that
  the last half second of a `DWORD` is " 0 sec". Hours and minutes that are zero are
  left out and take no digit: an hour is " 1 hr 0 sec". The cut in a small buffer
  is inferred.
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
- *Decorations.* `PathUndecorate` removes brackets with "one or more digits in
  between" (Learn); Wine removes empty ones too.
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

## URLs

- *Where.* `kernelbase/src/shl_url.rs` over `shell::urls`, which works on slices
  of the caller's; `UrlEscape` keeps D962's rules and gets its A form. The A forms
  work on bytes, as escape sequences do, and go through UTF-16 only for the
  UTF-8 flags.
- *Combining* is RFC 3986's resolution (section 5.2.2, tested with its examples),
  but for these. A scheme has two characters or more (Learn). A rooted path that
  begins with `/../` stays exactly as it is, in `UrlCombine` too (native; `/./` by
  Learn's page of `UrlCanonicalize`), while the path that `UrlCombine` merges from
  the base's folder and a relative one loses such dots: `http://a` and `../b` are
  `http://a/b` (native; that dots of the base itself go too is inferred). An empty
  relative text is the base's folder, not the base (native; that the base's query
  goes with it is inferred). A path after an opaque base is appended to it: `mailto:a`
  and `b` are `mailto:ab` (native).
- *Dots.* A `..` further on that goes above the root is dropped (RFC 3986, 5.2.4;
  native). `http:../a`, without slashes, is `http:a`, while `../a` and `/../a` stay
  (native; the other schemes that name a host are taken to do as `http`). A path
  without a root and scheme keeps a `..` that goes above its start (inferred). A
  scheme equal to the base's without slashes is relative (native for `http:`), and a
  rooted path stays on the base's drive (inferred).
- *A base without two slashes* (`odd:/one/two`) is resolved by the RFC too. In a
  help file's `mk:@MSITStore:D:\x.chm::/a/b.htm` the root is after the `::`, which is
  known only from Wine's behaviour.
- *Opaque* is a URL of a scheme on a list: `mailto`, `about` and `javascript`
  (native). Learn has any URL whose scheme is not followed by two slashes, but
  `http:x`, `file:a`, `news:a` and a scheme that Windows does not know are not
  (native). `vbscript` is taken with `javascript`, and the schemes that were not
  asked for, `mk` among them, are not opaque (inferred).
- *Canonical form.* Scheme and host in lower case, `/` for a host alone, blanks
  around the URL and tabs and line ends in it removed (RFC 3986, 6.2, and
  inferred). A port is kept. A DOS path becomes its file URL.
- *Escaping.* Learn's list of unsafe characters ends with an apostrophe where RFC
  1738, whose list it is, has a backquote: the backquote is escaped (inferred).
  A space and Latin-1 are unsafe too (inferred). Opaque URLs keep their spaces
  with `URL_ESCAPE_SPACES_ONLY` (Learn).
- *File URLs.* `file://D:/a`, `file:D:/a`, `D|` and `file://localhost/` are read
  as `file:///D:/a`; more than three slashes are a server's (inferred).
  `UrlCreateFromPath` refuses `\\?\` with `E_INVALIDARG` (Learn: not supported; the
  error inferred). `PathCreateFromUrl` decodes a sequence to one Latin-1 unit and
  drops the query and the fragment (inferred).
- *Parts* (native). A user, password or port that is not there is `E_INVALIDARG`, and
  `E_FAIL` where the URL names no server or is a file's; a missing scheme or query,
  and a part that is empty, is `S_FALSE` and an empty string. Part 0 is
  `E_INVALIDARG`, one after the query `E_UNEXPECTED`. `URL_PARTFLAG_KEEPSCHEME` puts
  the scheme before a host, user, password or port, also before an empty host, but
  not before a query nor for a file URL without a host.
- *Questions.* `UrlIs` answers 4, not 1, for `URLIS_NOHISTORY`. A URL with a scheme is
  not appliable, and one of a host alone is a directory (all native).
- *Locations.* `UrlGetLocation` finds the first `?` or `#` (Learn); Wine looks for `#` alone. `ParseURL`'s suffix of `file://D:\a` has no slashes, as Learn prints.
- *Hashes.* Learn does not name the function of `HashData` and `UrlHash`, so the
  values are minwine's own (FNV-1a and SplitMix64) and differ from Windows'. A
  native run could settle it only by a table of outputs, which is not proposed.
- *`UrlApplyScheme`* reads `CurrentVersion\URL\Prefixes` and `DefaultPrefix`, and
  without them knows `www.`, `ftp.` and `http://` (inferred). With S_FALSE it
  writes nothing (inferred).
- *`UrlFixupW`* takes the first scheme of `URL_SCHEME` with the same first letter
  and at most two edits, or any with one edit. The distances are inferred from
  Learn's program, whose eight results all come out.
- *No history* is `about:` and `javascript:`, and not `mailto:` (native, of `UrlIs`);
  `vbscript:`, and that `UrlIsNoHistory` answers as `UrlIs` does, is inferred.

## Registry

- *Where.* The functions of shlwapi's first API set are in kernelbase
  (`shl_reg.rs`), those of the second in shcore (`reg.rs`), and what no set names
  is shlwapi's (`reg.rs`). All go through kernelbase's registry functions.
- *`HUSKEY`* is a block of minwine's own (`shell::uskey`): a key under each of
  the user's and the machine's root, and the path. It opens when one of the two
  is there. Learn lets `SHRegQueryUSValue` take a predefined `HKEY`; every
  function of kernelbase's does.
- *Which root.* A query takes the user's value, and the machine's when there is
  none; any error gives the default data (Learn), or `ERROR_MORE_DATA` when that
  does not fit (inferred). `SHREGENUM_DEFAULT` chooses by the key and not by the
  item, and `SHREGENUM_BOTH`, "not used", is `ERROR_INVALID_PARAMETER`
  (inferred). A deletion from both succeeds when one of them had the item
  (inferred).
- *Writes.* The key is made. "If empty" leaves a value that is there and returns
  success. No root flag is `ERROR_INVALID_PARAMETER`. After `SHRegWriteUSValue`
  the handle also reads the key that the write made. `SHRegCreateUSKey` opens a
  key that is there, forced or not (all inferred).
- *Booleans* are "yes", "true", "no", "false" and numbers, as a string or in up to
  four bytes; anything else gives the default (inferred).
  `SHRegGetBoolValueFromHKCUHKLM` returns the value's truth. Learn also says
  "TRUE if the evaluation matches the fDefault value"; the parameter's name was
  followed.
- *Values.* `SHGetValue` and `SHQueryValueEx` expand `REG_EXPAND_SZ`, give `REG_SZ`
  as its type (inferred) and always end a string. `SHRegGetValue` is
  `RegGetValue` with the `SRRF_RM_*` flags: the boot is always a normal one, and
  asking for another is `ERROR_GEN_FAILURE` (inferred).
- *Paths.* `SHRegSetPath` stores what `PathUnExpandEnvStrings` makes, and fails
  without the subkey (Learn). Wine makes the subkey.
- *Keys.* `SHDeleteEmptyKey` answers `ERROR_DIR_NOT_EMPTY` for a key with values
  or subkeys (inferred). `SHDeleteKey` without a subkey empties the key
  (inferred).

## Streams, threads and shared memory

- *Where.* All of it but `IStream_ReadPidl`, `IStream_WritePidl` and the
  `SHAllocShared` group is in shcore (`stream.rs`, `thread.rs`, `text.rs`), which
  loads combase, ole32 and user32 at the first call that needs them.
- *One object* serves memory, files and registry values: a position in a store
  that clones share under a lock. Learn asks for clones and thread safety of
  `SHCreateMemStream`; that the other two have them is minwine's. A read that ends
  early is `S_FALSE` (Learn). A clone of an `SHCreateMemStream` stream sees what
  the other writes (`IStream::Clone`).
- *Files.* `STGM_*` becomes `CreateFile`'s arguments by Learn's table;
  `STGM_TRANSACTED` and `STGM_CONVERT` are `STG_E_INVALIDFLAG`, for minwine keeps
  no second copy. A stream opened for reading or writing alone refuses the other
  with `STG_E_ACCESSDENIED`. `Stat`'s name is the path given (inferred).
- *Registry values* are read whole at the start and written as `REG_BINARY` by
  `Commit` and the last `Release`, whose failure is logged. Writing makes the
  subkey, and `STGM_WRITE` starts empty (inferred). `SHOpenRegStream` gives an
  empty read-only stream where `SHOpenRegStream2` gives NULL, but for a bad key
  (Learn).
- *Forms in a stream.* `IStream_WriteStr` writes the count of characters and the
  characters, `IStream_WritePidl` the size of the list and the list, each count a
  DWORD. Learn describes neither, so data that Windows wrote may not be readable.
- *`SHCreateThread`* waits for the callback alone, and also ends when the thread
  does. Meanwhile it answers sent messages, those of COM too with
  `CTF_WAIT_ALLOWCOM`, or nothing with `CTF_WAIT_NO_REENTRANCY` (Learn). The DLL
  of the procedure is kept loaded unless `CTF_NOADDREFLIB` is set.
  `CTF_PROCESS_REF` has nothing to hold, since `SHSetInstanceExplorer` does not
  exist here, and `CTF_INHERITWOW64` is ignored. A thread whose COM cannot start
  runs without it, with a line in the log (inferred).
- *Thread references.* The slot does not count (inferred); `SHGetThreadRef` does.
  When the count reaches 0 the thread gets a `WM_NULL`, so that its loop looks
  again (inferred). `CTF_REF_COUNTED` waits for the count after the procedure.
- *Shared memory* is a section, whose handle Learn puts into the named process.
  minwine cannot duplicate a handle into another process, so `SHAllocShared` works
  for the caller's own and returns NULL with `ERROR_INVALID_HANDLE` for others.
- *Conversions* return the count written with the terminator, also when they cut
  (Learn; Wine does not), and never cut an ANSI character.

## File types and programs

This replaces D740 item 5, which had `AssocQueryStringW` for
`ASSOCSTR_COMMAND` alone; its rules for `pszAssoc` and the output stay.

- *Where.* shlwapi's `assoc.rs` over `shell::assoc`. `AssocCreate`'s object and
  the functions ask the same code. No settings program exists here, so the
  user's default programs are not read, and the strings that come from them
  (`ASSOCSTR_APPID`, `_APPPUBLISHER`, `_APPICONREFERENCE`) and
  `_SUPPORTED_URI_PROTOCOLS`, whose registry form Learn leaves open, are
  `ERROR_NOT_SUPPORTED`.
- *Which key.* The class, the extension's key, `BaseClass`, then `*` or `Folder`
  when a flag asks for them (order inferred). A CLSID stands for its ProgID
  unless `ASSOCF_INIT_NOREMAPCLSID` is set, and an extension without a class for
  `Unknown`, if that is registered.
- *Which verb.* The one asked for, else the class's default, else `open`, else
  the first (Learn, `ShellExecuteEx`). Nothing found is `ERROR_NO_ASSOCIATION`
  (inferred; Wine says `ERROR_FILE_NOT_FOUND`).
- *Programs.* What stands in quotes, or what ends with the first `.exe` or
  `.dll`. A name without a folder is searched for, and `ASSOCF_VERIFY` answers
  `ERROR_FILE_NOT_FOUND` when the program is not there (both inferred).
- *`AssocIsDangerous`* knows the examples of `SaferiIsExecutableFileType`'s page and
  nine more kinds (`.dll`, `.hta`, `.jse`, `.msi`, `.msp`, `.ps1`, `.reg`, `.scr`,
  `.wsf`, inferred), the classes of these, and `FTA_AlwaysUnsafe`. Learn says that
  its list is not complete, so FALSE is no promise that a type is harmless.
- *`AssocGetPerceivedType`* has a short list of its own, since Microsoft publishes
  none: the formats that minwine's parts read (inferred). Then
  comes the registry. No type is `ERROR_FILE_NOT_FOUND` (inferred).

## Windows, dialogs, dates and COM helpers

- *Where.* shlwapi's `ui.rs`, with user32 loaded at the first call; `QISearch` is
  kernelbase's (`shl_com.rs`), as the API set says.
- *`SHMessageBoxCheck`* is a dialog of shlwapi's own with the check box of Learn's
  text. The registry key is Learn's; the value is `no`, read as a Boolean, and is
  written whichever button closes the box (both inferred). A type that Learn does
  not list is -1 (inferred).
- *`ShellMessageBox`* formats with `FormatMessage`. Learn gives the box the owner's
  title when there is an owner and lets a resource win over it. A title given as
  text wins too (inferred), so that it is not ignored.
- *`SHFormatDateTime`* rewrites the locale's date picture. "Today" and "Yesterday"
  replace the weekday (Learn). Without `FDTF_NOAUTOREADINGORDER` the W form puts a
  mark before each field of the date and sets `FDTF_LTRDATE`: Learn says that marks
  are inserted, not where. Wine inserts none. The A form inserts none unless
  asked, because the code page has no such character (inferred).
- *`GetMenuPosFromID`* finds an item that opens a menu by its own ID, too.
- *`SHSendMessageBroadcast`* sends to each top-level window with five seconds at
  most (inferred) and gives up on one that hangs. It reaches this process's
  windows, as user32's enumeration does.
- *`DllGetVersion`* gives the system's version (inferred from Learn's table, where
  the shell's DLLs follow the system since Windows Vista).
- *`SHAutoComplete`* is `E_NOTIMPL`. minwine has no AutoComplete object, and a
  success would promise suggestions that never come.
- *`GUIDFromString`* has the ordinals Learn states, 269 for the A form and 270 for
  the W form. The A form has no name (Learn); the reference data names the W form.
  Both take the text in braces alone, and NULL is FALSE (inferred).

## For a native run

Run 51923981536 answered the first questions about strings, sizes, times and URLs.
These are left:

1. `StrCatChainW` for a text longer than its buffer.
2. `StrFormatByteSize` and `StrFromTimeInterval` with a buffer too small.
3. `PathRelativePathTo` for the same folder; `PathIsSameRoot` for two bare
   shares; `PathCompactPathEx` with exactly the room needed.
4. `PathGetCharType` for `/`, `:`, `+`, a space and `0xE9`.
5. `PathFindOnPath`'s order, and what `PathSearchAndQualify` does with a name
   that is nowhere.
6. `UrlCanonicalize` with `URL_ESCAPE_UNSAFE` for an apostrophe, a backquote and
   a space in the query; `:80`; `UrlCombine` of a base whose own path begins with
   `/../`, of an opaque base with a query, of an empty text after a base with a
   query, and of `odd:one/two`; pages of an `mk:@MSITStore:` file.
7. `UrlIsOpaque` of `vbscript:`, `mk:`, `res:` and `shell:`; `UrlIsNoHistory` itself;
   `PathUndecorate` of `a[]`.
8. `SHRegGetBoolValueFromHKCUHKLM` with a value of 0 and a default of 0, and
   `SHRegGetIntW` of a `REG_DWORD`.
9. `SHRegWriteUSValue` and `SHRegSetUSValue` for a key that is not there, and
   without a force flag for a value that is.
10. The bytes `IStream_WriteStr` and `IStream_WritePidl` write;
   `SHCreateMemStream(NULL, 8)`; `Stat`'s name of a file stream.
11. `AssocGetPerceivedType` for the extensions of `shell::assoc`'s list and for one
   that is not registered; `AssocIsDangerous` for the nine inferred extensions;
   `AssocQueryString` for an unknown extension, a missing verb and
   `ASSOCF_VERIFY` with a missing program.
12. The marks in `SHFormatDateTime`'s default text, `SHMessageBoxCheck`'s registry
   value, `ShellMessageBox` with an owner and a title, and `DllGetVersion`.
13. The other checks named "inferred" in the `_learn` programs.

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

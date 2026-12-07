# D748. M9 Task 46 follow-up: SHAddToRecentDocs writes a shell link (MS-SHLLINK) into the Recent folder (amends D224, D325)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** shell32 exports `SHAddToRecentDocs`. For an item it can
name as a local file-system path, it writes a real Shell Link (`.lnk`)
file, in the format of Microsoft's open specification [MS-SHLLINK] (Shell
Link Binary File Format), into the user's Recent folder
(`FOLDERID_Recent`); with `pv` NULL it deletes the shell links it finds
there. The taskbar Jump List that Windows also updates is not kept:
`limit jump-list`. The link is built by pure, host-tested logic in
`crates/shell` (`shell::lnk`, `no_std`, no allocator), so a later
`IShellLink` or shortcut feature can reuse it. Decided by the user on
2026-12-07: implement `SHAddToRecentDocs` for real, per MS-SHLLINK and
Learn's `SHAddToRecentDocs` page, then continue the fix-and-rerun loop on
SumatraPDF's `gui` run, which stopped at this static import
(`docs/m9-evidence/task46-sumatra-3/`, D747 §10).

This amends D325, which listed `SHAddToRecentDocs` among shell32's
imported-only names left missing ("for Task 46 to find and close (or to
move into a task by a new entry)"); D325's rule against a shell32 export
that reports success without doing the work stands, and this export does
the work. It amends D224, whose catch-all rule put the row post-M9
(`tier-default-post-m9`): the new rule `t46-recent` makes it Task 46's,
`M9-bounded`.

Sources. "doc" is Microsoft documentation, retrieved 2026-12-07: Learn's
`SHAddToRecentDocs` (updated 2025-07-01), the `SHARD` enumeration and the
`SHARDAPPIDINFO*` structures (`shlobj_core.h`), `FILETYPEATTRIBUTEFLAGS`
(`FTA_NoRecentDocs`), and [MS-SHLLINK] protocol revision 10.0 of
2025-11-21 (§2.1 ShellLinkHeader, §2.1.1 LinkFlags, §2.1.2
FileAttributesFlags, §2.2 LinkTargetIDList, §2.3 LinkInfo, §2.3.1
VolumeID, §2.4 StringData, §2.5 ExtraData, §3.1 "Shortcut to a File",
product-behaviour note <1>). "inferred" is minwine's choice where they are
silent and no native run has shown Windows' answer, kept until a run
checks it. No Wine or ReactOS code was read. No native run was made (none
is authorised); what one would settle is listed in §9.

## 1. Which forms of `pv`

`void SHAddToRecentDocs(UINT uFlags, LPCVOID pv)` returns nothing (doc).
SumatraPDF 3.6.1 calls it as `SHAddToRecentDocs(SHARD_PATH, path)`, its
Unicode build's `SHARD_PATHW`, from `AddPathToRecentDocs`
(`src/utils/WinUtil.cpp`, tag `3.6.1rel`).

| `uFlags` | `pv` | What minwine does |
|---|---|---|
| `SHARD_PATHW` (3) | a UTF-16 path | the path (§2) |
| `SHARD_PATHA` (2) | a path in the process code page | converted with `MultiByteToWideChar(CP_ACP)`, then as `SHARD_PATHW` |
| `SHARD_PIDL` (1) | an absolute ID list | its file-system path when it is one of shell32's own lists (D348: a drive path, or the desktop's folder); any other list: nothing |
| `SHARD_APPIDINFOIDLIST` (5) | `SHARDAPPIDINFOIDLIST` | its `pidl` as `SHARD_PIDL`; the AppUserModelID only names a Jump List (`limit jump-list`) |
| `SHARD_SHELLITEM` (8) | `IShellItem *` | the item's ID list as `SHARD_PIDL` when the item is one of shell32's own (`SHGetKnownFolderItem`, D348: its vtable is shell32's); a program's own `IShellItem`: nothing, `limit shard-foreign-item` |
| `SHARD_APPIDINFO` (4) | `SHARDAPPIDINFO` | its `psi` as `SHARD_SHELLITEM` |
| `SHARD_LINK` (6), `SHARD_APPIDINFOLINK` (7) | `IShellLink *` | nothing: "Items represented by an IShellLink are not added to the Recent folder, although they are reflected in an application's Jump List" (doc); the Jump List part is `limit jump-list` |
| any other value | | nothing (inferred) |
| any | NULL | clear (§6): "Set this parameter to NULL to clear all usage data on all items" (doc) |

Reading a foreign `IShellItem` would mean calling the program's
`GetDisplayName` through its vtable; minwine does not, so such an item is
the limit above.

## 2. Which items get a link

Checked in this order; an item that fails a check gets no link and the
call returns as it would otherwise (inferred: Learn's function has no
result and no error):

1. The path is made full with `GetFullPathNameW` (a relative path is
   relative to the current directory, inferred).
2. It must be a drive path, `X:\` and at least one component: a drive
   root, a UNC path and a `\\?\` or `\\.\` path get none (`limit
   lnk-local-only`: MS-SHLLINK's `CommonNetworkRelativeLink` is not
   written).
3. It must exist (`GetFileAttributesExW` succeeds): a missing target gets
   none (inferred; the header's attributes, times and size come from it).
4. A directory gets a link, with `FILE_ATTRIBUTE_DIRECTORY` in its header
   (doc: "Folders are also accepted by SHAddToRecentDocs"; that Windows
   puts their links in the Recent folder is inferred).
5. A file whose extension is `.exe` (ASCII case-insensitive) gets none:
   "Executable (.exe) files are filtered from the recently used documents
   list" and "that file will not appear in the Recent Items list" (doc);
   that the filter means no link file is inferred.
6. A file type that sets `FTA_NoRecentDocs` (0x00100000) gets none (doc:
   "a file type could set the FTA_NoRecentDocs flag to prevent that file
   type from being added to the Recent folder. This mechanism is also
   supported under Windows 7 and later"). minwine reads it from the
   `EditFlags` value (`REG_DWORD`, or `REG_BINARY` of at least 4 bytes) of
   the extension's key `HKCR\.ext` and of the ProgID that key's default
   value names (which keys are read is inferred). The `NoRecentDocs`
   registry value is not read: Learn names it for the verbs the Shell
   tracks itself ("Its presence is all that is required to prevent the
   call to SHAddToRecentDocs"), not for a program's own call (inferred).

## 3. Where and under which name

- **The folder.** `FOLDERID_Recent` resolved as `SHGetKnownFolderPath`
  resolves it with `KF_FLAG_CREATE` (D326): the User Shell Folders value
  `Recent` when there is one, else `%APPDATA%\Microsoft\Windows\Recent`
  (the known-folder table's `Microsoft\Windows\Recent` below
  RoamingAppData), created with its missing parents when it does not
  exist (inferred: every Windows profile has it).
- **The name.** The target's last path component (as the full path spells
  it) followed by `.lnk`: `C:\docs\a.pdf` gives `a.pdf.lnk`, a directory
  `C:\docs` gives `docs.lnk` (inferred; Windows' own naming is not
  observed).
- **A name already there** is replaced (`CREATE_ALWAYS`): adding the same
  file again rewrites its link with the current attributes and times
  (doc: "Duplicate calls are accounted for by the system"), and two
  targets with the same name in different folders keep one link, the one
  added last (inferred; Windows may keep both under different names).
- A link whose full name would be longer than shell32's path buffer gets
  none (inferred).

## 4. What the `.lnk` holds

`SHELL_LINK = SHELL_LINK_HEADER [LINKTARGET_IDLIST] [LINKINFO]
[STRING_DATA] *EXTRA_DATA` (MS-SHLLINK §2). minwine writes:

1. **ShellLinkHeader** (§2.1, 0x4C bytes): `HeaderSize` 0x0000004C;
   `LinkCLSID` 00021401-0000-0000-C000-000000000046; `LinkFlags` exactly
   the structures present: `HasLinkInfo` (B, 0x2), `IsUnicode` (H, 0x80,
   "This bit SHOULD be set"), and `HasWorkingDir` (E, 0x10) when a
   working directory is written, so 0x92 or 0x82; `FileAttributes` the
   target's attributes with only the bits §2.1.2 defines (0x7FB7: the
   reserved bits 0x8 and 0x40 and everything from 0x8000 up cleared), and
   `FILE_ATTRIBUTE_NORMAL` kept only alone ("If this bit is 1, all other
   bits in this structure MUST be clear"); `CreationTime`, `AccessTime`,
   `WriteTime` the target's, UTC FILETIMEs; `FileSize` the low 32 bits of
   its size (0 for a directory); `IconIndex` 0; `ShowCommand`
   `SW_SHOWNORMAL` (1); `HotKey` 0; the three reserved fields 0.
2. **No LinkTargetIDList.** Its `ItemID`s hold "shell data source-defined
   data" (§2.2.2, §1.7) that MS-SHLLINK does not specify, and minwine's
   ID lists are its own layout (D348), which no Windows reader would
   resolve; so `HasLinkTargetIDList` is clear and the link is resolved
   through its LinkInfo. Windows' own Recent links carry an ID list
   (inferred, `limit lnk-no-idlist`).
3. **LinkInfo** (§2.3) with `VolumeIDAndLocalBasePath` (A) only:
   - `LinkInfoHeaderSize` 0x1C, the five offsets after the flags;
     0x24 with `LocalBasePathOffsetUnicode` and
     `CommonPathSuffixOffsetUnicode` when the path has a character the
     process code page cannot represent (MS-SHLLINK note <1>: "In Windows,
     Unicode characters are stored in this structure if the data cannot be
     represented as ANSI characters"; minwine tests it with
     `WideCharToMultiByte`'s used-default flag);
   - **VolumeID** (§2.3.1) right after the header: `DriveType` from
     `GetDriveTypeW` on the drive root, `DriveSerialNumber` from
     `GetVolumeInformationW`, and the volume label (minwine's volumes have
     none: an empty string) at `VolumeLabelOffset` 0x10 in the code page,
     or at `VolumeLabelOffsetUnicode` 0x14 (with `VolumeLabelOffset`
     0x14) when it is not representable;
   - **LocalBasePath**: the full path in the process code page,
     NUL-terminated; **CommonPathSuffix**: the empty string;
   - with the Unicode offsets, **LocalBasePathUnicode** (the full path)
     and **CommonPathSuffixUnicode** (empty), NUL-terminated UTF-16;
   - `CommonNetworkRelativeLink` is never present (§2 rule 2), its offset
     0. `LinkInfoSize` covers all of it, with no padding.
4. **StringData** (§2.4), Unicode: `WORKING_DIR`, the target's parent
   folder (`C:\docs` for `C:\docs\a.pdf`, `C:\` for `C:\a.pdf`), when it
   has at most 260 characters ("the length of each structure MUST NOT be
   greater than 260"); otherwise none and `HasWorkingDir` clear. No
   `NAME_STRING`, `RELATIVE_PATH`, `COMMAND_LINE_ARGUMENTS` or
   `ICON_LOCATION` (inferred; a relative path from the Recent folder is
   not written, `limit lnk-no-relative-path`).
5. **ExtraData** (§2.5): the `TerminalBlock` (a zero `u32`) alone. No
   `TrackerDataBlock` (it needs the machine's NetBIOS name and
   distributed-link-tracking object ids, which minwine does not have),
   `PropertyStoreDataBlock`, `KnownFolderDataBlock` or
   `SpecialFolderDataBlock` (`limit lnk-extra-data`).

MS-SHLLINK §3.1's example (`C:\test\a.txt`, volume serial 0x307A8A81, no
label, `FILE_ATTRIBUTE_ARCHIVE`) is the writer's test vector: given that
target, minwine's LinkInfo and `WORKING_DIR` equal the example's bytes,
and its header equals the example's but for `LinkFlags` (0x92 for the
example's 0x0008009B, which adds the ID list, the relative path and
`EnableTargetMetadata`).

## 5. The file

Written with `CreateFileW(GENERIC_WRITE, no sharing, CREATE_ALWAYS,
FILE_ATTRIBUTE_NORMAL)`, one `WriteFile` of the whole link, `CloseHandle`.
A failure at any step leaves no link and is not reported (inferred; a
partly written file is deleted). The calling thread's last error is the
one it had before the call (inferred: the function has no error to
report, and callers do not expect it to change).

## 6. Clearing (`pv` NULL)

Every file directly in the Recent folder whose name ends in `.lnk` (ASCII
case-insensitive) and whose first 76 bytes are a ShellLinkHeader with
`HeaderSize` 0x4C and the `LinkCLSID` is deleted. Directories
(`AutomaticDestinations`, `CustomDestinations` on Windows), `desktop.ini`,
files that are not shell links and anything below the folder are left
(inferred: minwine clears only what it can identify as a Recent item).
Windows' Jump List data and usage statistics are not cleared: there are
none (`limit jump-list`). A Recent folder that does not exist is not
created by a clear.

## 7. Where the code is

- `nt_types::abi` (`shell.rs`): `ShellLinkHeader`, `LinkInfoHeader` and
  `VolumeIdHeader`, typed with their MS-SHLLINK offsets (D688 rules 5 and
  13), so the writer spells no byte offsets.
- `shell::lnk`: the pure writer (`write`: a target's path in both
  encodings, its attributes, times and size, its volume; into a caller's
  buffer), `is_shell_link`, the link name and the working directory, and
  the header's attribute rule. Host tests in `crates/shell/tests/lnk.rs`
  check the structures byte for byte against MS-SHLLINK, §3.1's example
  included, and read every link back with an independent reader written
  in the test.
- shell32 `recent.rs`: `SHAddToRecentDocs` over kernelbase's file, volume
  and registry functions and `shell::known` (D326).

## 8. Ledger and tests

Rule `t46-recent` (`^shell32[.]dll$`, `SHAddToRecentDocs`, T46,
`target-blockers`, `M9-bounded`); its `api/status.txt` row is `partial`,
naming `limit jump-list`, `limit shard-foreign-item`, `limit
lnk-local-only`, `limit lnk-no-idlist`, `limit lnk-no-relative-path` and
`limit lnk-extra-data`. The conformance case `t46_recent_docs`
(self-checking, D49: Wine's shell32 is not Windows' oracle here) adds
files with `SHARD_PATHW`, `SHARD_PATHA`, `SHARD_PIDL`,
`SHARD_SHELLITEM`, `SHARD_APPIDINFO` and `SHARD_APPIDINFOIDLIST`, checks
each link's header, LinkInfo path and working directory in the Recent
folder, the replacement, the refused forms (missing target, `.exe`,
`SHARD_LINK`, a drive root, an unknown flag), a directory's link, and
that `pv` NULL deletes the links and leaves other files.

## 9. What a native run would settle

None was made. A run on Windows would settle: a Windows-written Recent
link compared byte for byte with minwine's for the same file (its
`LinkFlags`, ID list, ExtraData blocks, `LinkInfoHeaderSize`); the link's
name and the collision rule for two files of the same name; whether a
directory, an `.exe` and a missing target get a link; whether
`FTA_NoRecentDocs` is read from the extension or the ProgID; what a NULL
`pv` deletes; whether the last error changes.

## 10. What this rules out

A success stub; an `IShellLink` object or `CLSID_ShellLink` class (not
exported; a later decision can build one on `shell::lnk`); Jump Lists and
`AutomaticDestinations`; any code or data from Wine's or ReactOS's
shell32.

## 11. The loop

The rounds are recorded in `docs/m9-evidence/task46-sumatra-4/README.md`.
With this export SumatraPDF 3.6.1's `gui` run reaches its end state in
the first round: the second instance hands fixture B over and ends 1,
Ctrl+Q ends the first with 0, and the settings file lists both fixtures
with `PageNo = 3` for A; `bench` still passes. It passed three times from
fresh staging, the Recent folder holding `fixture-a.pdf.lnk` and
`fixture-b.pdf.lnk`. Notepad++'s and Chocolate Doom's runs still pass, and
no lookup failed that did not fail before.

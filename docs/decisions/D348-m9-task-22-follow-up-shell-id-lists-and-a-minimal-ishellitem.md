# D348. M9 Task 22 follow-up: shell ID lists and a minimal IShellItem (amends D325)

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D753, D1145, D1204
- **Superseded by:** —

**Decision.** At the user's request of 2026-11-17 to implement every ledger
row a done task left `missing`, shell32 exports the four ID-list rows D325
left missing, `SHGetFolderLocation`, `SHGetSpecialFolderLocation`,
`SHGetKnownFolderIDList` and `SHGetKnownFolderItem`, with the companions a
program needs to use their answers: `ILFree`, `ILGetSize`, `ILClone`,
`ILIsEqual` and `SHGetPathFromIDListW`, `SHGetPathFromIDListA`,
`SHGetPathFromIDListEx`. `SHGetKnownFolderItem` returns a minimal
`IShellItem`. The namespace behind them is only what these functions name:
file-system folders, This PC and the desktop. D325's reason for leaving the
rows missing (an ID list is only useful through a namespace minwine does not
have) is answered by the companions; `IShellFolder`, `SHBrowseForFolder`,
`SHParseDisplayName`, `SHCreateItemFromIDList` and the rest of the namespace
stay missing exports. `docs/m9-scope-rules.tsv` gives the companions to
Task 22 with one exact-name rule (`known-folders-idlist`), so the ledger
owns them; their `api/scope.txt` target stays `later` (promotion is Task
47's).

**Evidence.** `m9_shell_idlist_probe`, workflow `m9-inherit-windows`,
Windows Server 2025 24H2 build 10.0.26100.33674: r1 44077468717, r2
44079918869 and r3 44080807126 (the fixture's expectations, built from
71c8f32), `docs/m9-evidence/task22-shell-idlist-probe-r{1,2,3}-windows`.
Task 22's own probe (`task22-shell-probe-r2-windows`) printed every
FOLDERID's and CSIDL's ID-list shape.

**ID lists.** minwine's own layout, which programs treat as opaque: a root
item for This PC (20 bytes, type `0x1F`, `CLSID_MyComputer`; Windows' size,
type and GUID, run r3 windows-root-is-computer), a drive item (25 bytes,
type `0x2F`, `"C:\"`; Windows' size, type and text) and one item per path
component (type `0x31`, then the component's UTF-16 name and its NUL), then
the 2-byte terminator. A component is spelled as the file system spells it
when it exists (`FindFirstFileW`), as Windows' items are (run r3: the
system folder's list gives `...\System32`, "other" than its known-folder
path `...\system32`). Windows' folder items also hold the short name and
times, so their sizes differ (Windows' `C:\Windows` is 133 bytes, minwine's
67); a program that reads inside items is not supported. The desktop is the
empty list; `FOLDERID_ComputerFolder` and `CSIDL_DRIVES` are the root item
alone. Lists are COM task memory, so `ILFree`, `CoTaskMemFree` and
`IMalloc::DidAlloc` agree (run r3 ilclone-didalloc).

**The functions.**
- `ILGetSize(NULL)` is 0, `ILClone(NULL)` NULL, `ILFree(NULL)` returns;
  `ILIsEqual` of two NULLs is TRUE, of one NULL FALSE; minwine's lists
  compare as bytes (run r3 il family).
- `SHGetKnownFolderIDList` takes the flags and the token as
  `SHGetKnownFolderPath` does (D326): an unknown folder `0x80070002`, a
  token other than NULL and -1 `0x80070006`,
  `KF_FLAG_NOT_PARENT_RELATIVE` without `KF_FLAG_DEFAULT_PATH`
  `E_INVALIDARG`, the output NULL on failure. A folder that must exist and
  does not fails as its path does. It needs no COM (run r3
  kfidl-without-com).
- `SHGetFolderLocation` takes the CSIDL and its flags as `SHGetFolderPathW`
  does; `dwReserved` is not checked (run r3 location-windows-reserved1:
  S_OK) and neither is the window. An unknown CSIDL is `E_INVALIDARG`, a
  NULL output `E_INVALIDARG`. `SHGetSpecialFolderLocation` is
  `SHGetFolderLocation` without a token.
- `SHGetPathFromIDListEx` sets the last error to 0 and answers FALSE with an
  empty buffer for NULL, This PC and lists that are not minwine's; the empty
  list is the desktop's path; a buffer too short is FALSE with the path cut
  and terminated at its last unit; a zero-sized buffer is FALSE with the
  buffer and the last error untouched; every `GPFIDL_*` flag is accepted
  (run r3 path family). `SHGetPathFromIDListW` is it with `MAX_PATH`, and
  `SHGetPathFromIDListA` converts in the process code page. A NULL buffer
  faults, as on Windows.
- `SHGetKnownFolderItem` is `CO_E_NOTINITIALIZED` in a thread without COM
  (`CoGetApartmentType`; run r3 item-without-com), then looks the folder up
  (a bogus folder is `0x80070002` whatever the interface), then gives the
  item for `IID_IShellItem` or `IID_IUnknown`, `E_NOINTERFACE` for anything
  else; the output is NULL on failure and a NULL output faults.

**The IShellItem.** A COM task-memory block with its vtable, a reference
count and its ID list.
- `QueryInterface` answers `IUnknown` and `IShellItem` with the same
  pointer, anything else `E_NOINTERFACE`.
- `GetDisplayName`: `SIGDN_FILESYSPATH` and the desktop-absolute forms give
  the path; the parent-relative forms, `SIGDN_NORMALDISPLAY` and an unknown
  form give the last component; `SIGDN_URL` gives `file:///` and the path
  with forward slashes. This PC's parsing forms give
  `::{20D04FE0-3AEA-1069-A2D8-08002B30309D}`, its other forms "This PC",
  and its file-system path and URL `E_INVALIDARG`. The string is COM task
  memory; a NULL output faults.
- `GetAttributes` knows `SFGAO_FILESYSTEM`, `SFGAO_FOLDER` and
  `SFGAO_FILESYSANCESTOR` (This PC: the last two); it writes the asked ones
  the item has and answers `S_OK` when that is all of them, else `S_FALSE`.
- `GetParent`: a folder's parent folder, a drive's This PC, This PC's the
  desktop; the desktop has none (`MK_E_NOOBJECT`, output NULL).
- `Compare` compares the parsing names case-insensitively (`S_OK` and 0, or
  `S_FALSE` and the sign; the hint is not used); a NULL item faults.
- `BindToHandler` answers `MK_E_NOOBJECT` with a NULL output for every
  handler.

**Differences from Windows** (the fixture's SKIP rules, each a native line
minwine does not reproduce):
- The virtual folders other than the desktop and This PC (the recycle bin,
  the control panel, the network, ...) have no ID list or item here:
  `E_FAIL`, as their paths are (D326). Windows gives a root item with the
  folder's own GUID.
- `FOLDERID_Documents` (and `CSIDL_PERSONAL`) is a library delegate item on
  Windows (58 bytes, parsing name the library's GUID); here it is its path.
- The fonts folder's item carries Windows' flag bits (type `0xB1`); here it
  is a plain folder item.
- `IShellItem2`, `IPersistIDList` and a separate `IUnknown` identity are not
  answered, and no handler is bound (`BHID_SFObject` and `BHID_Stream`
  succeed on Windows).

**Amends** D325 ("What shell32 exports": the four ID-list and shell-item
functions are now exported, with the companions above). Its body is
unchanged.

**Rules out.** `SHGetPathFromIDList` (the unsuffixed export, no evidence),
export ordinals (Windows' are `ILFree` 155, `ILGetSize` 152,
`SHGetPathFromIDListW` 530 and so on; none of minwine's shell32 exports
has an ordinal, D325), the rest of the shell namespace, and reading inside
items.

# D1403. ole32 corrected by the native run

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1419, D1484, D1485
- **Superseded by:** —

ole32 and combase answer what native run r1 (51923981536) shows of storage,
property sets, monikers, call contexts, the clipboard, menus, caches,
embedding and links, where D1318 and D1319 had inferred or taken something
else. Where the run disagrees with Learn, the run wins; both win over Wine.
The evidence is `docs/m11-evidence/base-api-waves/r1` (`probes/m11_waves_ole_probe-*`,
`probes/m11_wow64_waves_ole_probe-*`, `cases/m11_b_p14_*`), which came from a
server run by an administrator: nothing here is of that kind. Decided by the
agent correcting the package, and flagged for review.

## Where the programs ended

Ten of the fourteen programs did not reach their end. What comes after these
calls has **not** been seen on Windows, in either width, unless the probe shows
it. The programs now go on after a crash (`part` in `m11_b_p14.h`), so that a
second run shows the rest.

| program | the last call | wrong was |
|---|---|---|
| call | `CoGetObjectContext(&IID_IUnknown, NULL)` | the program: a NULL out pointer |
| clipboard | `OleGetClipboard(NULL)` | the program |
| moniker | `CreateFileMoniker(L"a", NULL)` | the program |
| menu | `OleTranslateAccelerator(&frame, &info, NULL)` | the program |
| link | `IOleLink::SetSourceMoniker(NULL, NULL)` | the program: the second is a reference |
| stamps | `WriteStringStream` with an `IStream` | the reading: the function is not on Learn |
| embed | `OleCreate` of a class key without a server fails, and the program used the object | the reading and the program |
| storage | `CreateStream` with `STGM_CREATE` in a simple-mode file fails, and the program wrote to the stream | the reading and the program |
| running | `CoGetInstanceFromIStorage` refuses a result that is not NULL at first, and the program released the old pointer again | the program; minwine took such a result |
| saving | `Commit` during a `STGM_PRIORITY` opening waits for its end | the reading and the program |

## Storage

- **Who may open a file beside whom.** Every pair of the probe's 14 modes is
  explained by two rules, which minwine follows: `CreateFile` shares reading
  always, and writing for deny-read, deny-none and priority openings; and each
  opening holds one byte, alone when it denies reading and shared otherwise. A
  clash of the first kind is `STG_E_SHAREVIOLATION`, of the second
  `STG_E_LOCKVIOLATION`, but for an exclusive opening to read, which says
  `STG_E_SHAREVIOLATION` for both. So another program may read an exclusively
  opened file with `CreateFile`. The byte is minwine's own choice, past the end
  of any file.
- **`STGM_PRIORITY`**: a commit waits for the end of every priority opening. On
  the thread that would end it, it waits for ever, as on Windows.
- **`STGM_DIRECT_SWMR`** opens the single writer (`STGM_READWRITE`, deny write)
  and its readers (`STGM_READ`, deny none). There is still no
  `IDirectWriterLock`: `QueryInterface` says so. A reader has the file as it was
  when it opened it.
- **An element's mode.** A combination that is wrong for a file too is
  `STG_E_INVALIDFLAG`; a share that is not exclusive, or a flag that only files
  have, is `STG_E_INVALIDFUNCTION`; `STGM_SIMPLE` is taken. To open for writing
  in a storage that is only read is `STG_E_INVALIDFLAG`, to create there
  `STG_E_ACCESSDENIED`.
- `RenameElement` to a name that is taken is `STG_E_ACCESSDENIED`.
- A byte array with no more than the header's first 8 bytes is no storage
  (`StgIsStorageILockBytes`), a file with them is. That the whole header of
  512 bytes is needed is inferred.
- In a simple-mode file `CreateStream` takes no `STGM_CREATE`; that it works
  without it is inferred.

## Property sets

- The bytes are Windows': the behavior, the code page and the locale first, then
  the properties in the order they were made, the dictionary in the place where
  the first name came; the user-defined properties begin with their dictionary,
  also with an empty one; strings in vectors are padded in every code page; the
  version is the system's, whatever the program's manifest says. What another
  program wrote keeps its order.
- A set may have more than Learn's 1 MB: 4 KB more are taken, 4 MB are not.
  minwine's limit is 4 MB. A name may have more than 255 units.
- `propidNameFirst` from 0x80000000 on is `ERROR_NOT_SUPPORTED`, but `PID_ILLEGAL`
  is taken (as any number, inferred).
- `PropStgNameToFmtId` answers `S_OK` for what is no set's name (with the zero
  identifier, inferred) and `STG_E_INVALIDNAME` for NULL. NULL lists are
  `E_INVALIDARG`, `VT_DISPATCH` is `ERROR_INVALID_DATA`, an unknown flag comes
  after `STG_E_FILEALREADYEXISTS`, `StgOpenPropStg` does not look at its
  reserved argument, opening to write only is `STG_E_ACCESSDENIED`, and a simple
  set may be asked for as a transacted one (it is direct, inferred).

## Monikers, contexts and names

- Names of elements, files and items are compared by the case folding the run
  shows: that of `RtlUpcaseUnicodeChar` but for ς, which is Σ, and two late
  letters, which it leaves (`ole_core::names::upper`).
- The hash values and the comparison data are Windows'. Two anti-monikers are
  equal when they undo as many monikers.
- `CreateFileMoniker(NULL)` is `MK_E_SYNTAX`; the codes of the running object
  table, of bind contexts and of `MkParseDisplayName` are the run's. File type
  patterns are read from the machine's classes only.
- `CoLockObjectExternal`, `CoGetPSClsid`, `CoRegisterMessageFilter` and the
  cancellation functions have the run's codes for no apartment, a
  single-threaded and a multithreaded one.

## Clipboard, menus, caches, embedding

- `DataObject` on the clipboard is a pointer's size. The enumerator says the
  media the source gave. `OleFlushClipboard` before `OleInitialize` is `E_FAIL`.
  That the wrapper's `SetData` goes to the source object is inferred.
- The menu functions want real windows (`OLE_E_INVALIDHWND`);
  `OleTranslateAccelerator` without a match is `S_FALSE`.
- A cache takes `Save` after `HandsOffStorage`, answers `S_OK` for an update in
  which some have no data, `S_FALSE` for `QueryGetData` and `OLE_E_BLANK` for
  `GetData` of what it has not, and `CACHE_S_FORMATETC_NOTSUPPORTED` for a format
  that is no picture. `SetData` for no entry is `OLE_E_BLANK` before it looks at
  the medium.
- A class key without a server or handler is `REGDB_E_CLASSNOTREG` to
  `OleCreate`. The default handler's `Update` has the error of `Run`. A link
  passes on the moniker's own errors; one without a source is `E_FAIL`.
- `SaveCompleted` without a `Save`, and with NULL after `HandsOffStorage`, is
  `S_OK`.

## Where minwine stays different

- When a write fails in the middle of a commit, or a conversion is not
  committed, Windows leaves a byte array in between two states. minwine keeps the
  old or the new state whole (D1318), and refuses a cut property set. The
  programs mark these lines as minwine's own.
- `SetSize` that makes a stream longer gives zeros; Windows shows what the
  sectors had, and Learn says that it is undefined.
- `OleInitialize` makes no window; Windows' has a hidden one of class
  `OleMainThreadWndClass`.
- `Ole Private Data` on the clipboard has 168 bytes (32-bit: 120) of an unknown
  layout on Windows. minwine's own is shorter: nobody else reads it (D368).
- `StgCreateDocfileOnILockBytes` converting a byte array made with
  `GlobalAlloc(GMEM_MOVEABLE, 0)` finds one byte in minwine, whose kernelbase
  gives such a block a size of 1, and nothing on Windows. That is inferred, and
  not ole32's to change.

## Open for a second run

Whether a user's own `FileType` patterns count; whether `CoGetObject` and
`MkParseDisplayName` differ for a missing file or only full and relative names
do; the source's locks and connections while a link is bound; how often a
cache's views are told; whether a cache is clean after a save elsewhere; the menu
messages with real windows; `DoDragDrop`, which refused the old program's source;
the limit of a set between 1 MB and 4 MB; what `PID_ILLEGAL` as `propidNameFirst`
and a name that is no set's give; `CreateStream` without `STGM_CREATE` in
simple mode; the size a byte array must have to be a storage;
`WriteStringStream`'s first argument.

# D766. M10: what vkd3d-proton 3.2 imports: ReplaceFileA and ReplaceFileW

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** vkd3d-proton 3.2's two x64 DLLs (D765) import 90
(`d3d12.dll`) and 221 (`d3d12core.dll`) functions, as
`cargo xtask api-status --corpus` counts them. After D764 every one has
an export in minwine but
`kernel32!ReplaceFileA` (and `dxgi!CreateDXGIFactory1`, which DXVK's
`dxgi.dll` provides, D762). A missing export binds to a thunk that ends
the process when called, and vkd3d-proton's pipeline cache calls it. So
`ReplaceFileA` is now kernel32's own and `ReplaceFileW` kernelbase's,
both following Learn's contract except the creation time, which
minwine's files cannot set (partial). Where Learn says nothing, the behaviour
is marked inferred and `m10_vkd3d_imports` prints it as an "observe" line
for the native run (`.github/workflows/m10-vkd3d-windows.yml`).

## Why vkd3d-proton calls it (observed: its source at the tag)

`vkd3d_file_rename_overwrite` (`libs/vkd3d-common/file_utils.c`) renames
with `MoveFileA`. When that fails with `ERROR_ALREADY_EXISTS`, it calls
`ReplaceFileA(target, source, NULL, 0, NULL, NULL)`. The disk pipeline
cache (`libs/vkd3d/cache.c`) uses it when it merges a write cache into an
existing `vkd3d-proton.cache`: the cache sits in the current directory, or
in `VKD3D_SHADER_CACHE_PATH`, and the merge happens on a run that compiles
pipelines the cache does not yet hold. A first run never reaches it,
which is why the bring-up runs of D765 passed without it; a game's second
session does.

## Where they live

On Windows, `api-ms-win-core-file-l2` (`ReplaceFileW`) is hosted by
kernelbase and `api-ms-win-core-file-ansi-l2` (`ReplaceFileA`) by kernel32
itself (`api/apiset.txt`). So `ReplaceFileW` is kernelbase's, with a
kernel32 forwarder, and `ReplaceFileA` is kernel32's own, converting
through the ANSI code page as kernel32's other own `*A` functions do,
then calling kernelbase's `ReplaceFileW`.

## The contract (Learn, "ReplaceFileW")

- Both files must exist. The replaced file is opened for `GENERIC_READ`,
  `DELETE` and `SYNCHRONIZE`, sharing read, write and delete. The
  replacement is opened for `GENERIC_READ`, `GENERIC_WRITE`, `DELETE`,
  `WRITE_DAC` and `SYNCHRONIZE`, and when that fails, the same without
  `GENERIC_WRITE`. A failed open fails the call with that open's error.
  Learn gives the replacement no sharing; minwine's opens share all, as
  `MoveFileW`'s do.
- The result has the replaced file's name and the replacement's data and
  file id ("the same file ID as the replacement file"). Learn lists what
  it keeps of the replaced file: the creation time, the short name, the
  object id, DACLs, security attributes, encryption, compression and
  named streams. minwine's files have none of those but the creation
  time.
- **The creation time is the gap (partial).** A minwine file's creation
  time is the host's birth time (D389), which no Linux call sets:
  `SetFileTime` and `FileBasicInformation` leave it alone. A rename keeps
  the replacement's inode, so the result keeps the replacement's birth
  time. Copying the data into the replaced file instead would keep the
  creation time and lose the file id, which Learn names just as clearly;
  vkd3d-proton reads neither. minwine keeps the rename, the one step that
  cannot leave half a file.
- The replaced file's attributes carry over (inferred from Learn's
  `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`: "inherited the file streams and
  attributes"). minwine's attributes are the host's: read-only from the
  mode (D302), so read-only is what carries. A failure to set them stops
  the call before anything moves, unless
  `REPLACEFILE_IGNORE_MERGE_ERRORS`.
- With a backup name, the replaced file is renamed to it and then the
  replacement takes the replaced name. A failure of the first step is
  `ERROR_UNABLE_TO_REMOVE_REPLACED` ("retain their original file
  names"); a failure of the second is `ERROR_UNABLE_TO_MOVE_REPLACEMENT_2`,
  with the replaced file under the backup name, as Learn describes. A
  backup name that exists already is replaced (inferred).
- Without a backup name, the replacement is renamed over the replaced
  file in one step (`FileRenameInformation` with `ReplaceIfExists`). A
  failure is `ERROR_UNABLE_TO_MOVE_REPLACEMENT`. Learn allows that error
  to leave the replaced file gone; minwine's one step never does, which
  is the better of the outcomes Learn names.
- `REPLACEFILE_WRITE_THROUGH` "is not supported" (Learn) and is ignored,
  as is `REPLACEFILE_IGNORE_ACL_ERRORS` (minwine has no ACLs to merge).
- `lpExclude` and `lpReserved` are "reserved for future use". A non-NULL
  value, and a NULL replaced or replacement name, are
  `ERROR_INVALID_PARAMETER` (inferred; Learn names that error as one that
  leaves both files under their names).

## What the program checks and observes

`m10_vkd3d_imports` follows vkd3d-proton's sequence first: `MoveFileA`
onto an existing file fails with `ERROR_ALREADY_EXISTS` and moves
nothing, then `ReplaceFileA` replaces it. It checks the data, the
vanished replacement name, the backup and `ReplaceFileW`. It prints as
"observe" lines whether the creation time was kept (no under minwine,
yes on Windows by Learn), the errors for a missing replaced or
replacement file, a non-NULL `lpExclude` and an existing backup name, and
whether `FILE_ATTRIBUTE_HIDDEN` carries over (minwine has no hidden
attribute, so not).

Under minwine (2026-12-10): every check passes; a missing file is
`ERROR_FILE_NOT_FOUND` with both files kept, a non-NULL `lpExclude`
`ERROR_INVALID_PARAMETER`, and an existing backup is replaced.

## Rules out

- Leaving `ReplaceFileA` to its thunk: the second run of any D3D12 game
  would end there.
- Emulating it with a copy and a delete: the result would get the
  replaced file's id, not the replacement's, which Learn says it keeps,
  and a failure could leave half a file.

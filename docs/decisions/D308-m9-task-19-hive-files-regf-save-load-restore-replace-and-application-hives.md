# D308. M9 Task 19: hive files (regf): save, load, restore, replace and application hives

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine reads and writes Windows' registry hive file format
(regf), so that `RegSaveKey`, `RegLoadKey`, `RegLoadAppKey`,
`RegRestoreKey`, `RegReplaceKey` and their NT calls exchange files with
Windows. The prefix's own hives stay in D304's format. The user chose the
whole family on 2026-11-15.

The reader and writer, `crates/registry/src/regf.rs`, are written from the
format's public description and from the hive files Windows wrote in
native run r4 of M9 Task 19. Those files are dumped byte for byte in
`docs/m9-evidence/task19-hive-a-r1-windows/`. They are the reader's test
fixtures, and they set what the writer emits:
- a 4 KiB base block (`regf`, equal sequence numbers, timestamp, version
  1.3 for `REG_STANDARD_FORMAT`, 1.5 for `REG_LATEST_FORMAT`, root cell
  offset, hive bins size, file name, XOR checksum at 0x1FC);
- 4 KiB-aligned `hbin` blocks of 8-aligned cells: `nk`, `vk`, `sk`, value
  lists, class names, subkey indexes and big data.

The reader accepts versions 1.3 to 1.6 and refuses anything malformed with
`STATUS_REGISTRY_CORRUPT`. A file that is not a hive at all is
`STATUS_REGISTRY_IO_FAILED` (r4: `RegLoadAppKey` of `win.ini`, 1016). Wine's
code and files are not read.

## Save (r4)

- `NtSaveKey(Ex)` writes the key and its subtree into an open file:
  - format 1 (standard) writes version 1.3, and 2 (latest) writes 1.5.
    Other flags, `REG_NO_COMPRESSION` alone included, are
    `STATUS_INVALID_PARAMETER`;
  - volatile keys are left out, and saving a volatile key succeeds with its
    persistent content, which is none;
  - a handle opened for reading may save.
- `RegSaveKey(Ex)` creates the file and refuses an existing one
  (`ERROR_ALREADY_EXISTS`). The backup privilege counts as held (D307).

## Loaded hives (r5: runs `43707396597`, `43707413878`)

- `NtLoadKey(Ex)` mounts a hive file as a key directly below
  `\REGISTRY\MACHINE` or `\REGISTRY\USER`. Anywhere else (below the user's
  hive, or nested deeper) is `STATUS_ACCESS_DENIED`.
- The hive lives in this process. Its changes are written back to the file
  in the version it was read in, at flush, unload and process exit.
  - Windows shares a loaded hive among all processes. minwine does not, a
    recorded difference: no target needs it, and the prefix's own hives are
    shared (D304).
  - The file is held open with read-only sharing while loaded.
- `NtUnloadKey`:
  - of a hive with a handle still open is `STATUS_ACCESS_DENIED`; it
    succeeds once the handles are closed;
  - of a name no longer loaded is `STATUS_INVALID_PARAMETER`;
  - of a key that is not a hive root (`SOFTWARE`) is
    `STATUS_ACCESS_DENIED`.
- `NtUnloadKeyEx` with an event waits for the last handle, then unloads and
  sets the event.
- Deleting a loaded hive's root is `STATUS_ACCESS_DENIED`.
- `NtQueryOpenSubKeys(Ex)` of a hive root counts the open handles in the
  hive, plus one for the hive's own root reference (r5: one handle open,
  count 2). A key that is not a hive root is `STATUS_INVALID_PARAMETER`.

## Application hives (r4)

- `NtLoadKeyEx` with `REG_APP_HIVE` (`RegLoadAppKey`) mounts the file at
  `\REGISTRY\A\{GUID}` (a new random GUID) and returns a handle to its
  root. A missing file is created as an empty hive of version 1.3, with the
  file's name in the base block, as r4's 8 KiB file shows.
- Loading the same file again shares the mounted hive. With
  `REG_PROCESS_APPKEY`, a second load is `STATUS_SHARING_VIOLATION` (32).
- The hive is written back and unloaded when its last handle closes.

## Restore and replace

- `NtRestoreKey` replaces the key's values and subkeys with the file root's
  (r4). The key keeps its own name and its place. Its rules:
  - `REG_FORCE_RESTORE` allows it with handles open below the key;
  - `REG_WHOLE_HIVE_VOLATILE` on a key that is not a hive root is
    `STATUS_INVALID_PARAMETER`;
  - a handle without write access is `STATUS_ACCESS_DENIED`;
  - a missing file is `STATUS_OBJECT_NAME_NOT_FOUND`.

  On the prefix's hives the restore is one commit (D304).
- **`NtReplaceKey` was not measured.** `RegReplaceKey` on a loaded hive
  wedged Windows Server 2025's whole registry in three native runs
  (`43700954994`, `43703196297`, `43707407872`): no step timeout, kill or
  cancel ended them. minwine follows its documentation:
  - the target must be a hive root, else `STATUS_INVALID_PARAMETER`;
  - the new file must be a hive, else `STATUS_REGISTRY_IO_FAILED`;
  - the current file is renamed to the old name, and the new file takes
    its place at the hive's next load (for a loaded hive, at its unload).
  - On the prefix's own hives it is `STATUS_ACCESS_DENIED`, a recorded
    difference: those are not regf files.
- `NtCompressKey` of a hive root succeeds; of any other key it is
  `STATUS_INVALID_PARAMETER` (r5). `NtCompactKeys` succeeds (r5). Both
  change nothing a program can see.

**Rules out:** a format of our own for files programs exchange; Wine's
hive code; sharing loaded hives across processes through a server.

Rests on D304, D305, D307.

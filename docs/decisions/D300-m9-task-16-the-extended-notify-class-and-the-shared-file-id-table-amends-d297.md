# D300. M9 Task 16: the extended notify class and the shared file-id table (amends D297)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D301
- **Superseded by:** —

**Decision.** `NtNotifyChangeDirectoryFileEx` accepts class 2,
`DirectoryNotifyExtendedInformation`, and `ReadDirectoryChangesExW` with
`ReadDirectoryNotifyExtendedInformation` succeeds: its records are
`FILE_NOTIFY_EXTENDED_INFORMATION`. `FileId` and `ParentFileId` come from
the same synthetic file-id table that `FileInternalInformation` answers
from, which becomes an `Arc<Mutex<FileIds>>` shared by the NT layer and
every watch. The times, sizes and attributes come from a stat of the file
when minwine reads the event. The user decided on 2026-11-14 to implement
the class (it was refused by D297 and recorded as a difference by D299),
to share the table behind a plain `Mutex` (not an `RwLock`: `FileIds::id`
inserts on first sight, so readers would mostly need the exclusive lock),
and to give removed and renamed-away names their id from a cache filled
when the watch first sees each name. This amends D297's refusal of class 2
(by header only); it closes the difference D299 recorded for the extended
class.

## The layout (documented)

From Microsoft Learn (FILE_NOTIFY_EXTENDED_INFORMATION and
READ_DIRECTORY_NOTIFY_INFORMATION_CLASS, read 2026-11-14):
`ReadDirectoryNotifyInformation = 1`, `ReadDirectoryNotifyExtendedInformation`
next (2 by C numbering; only 1 is spelled out), then
`ReadDirectoryNotifyFullInformation` and `ReadDirectoryNotifyMaximumInformation`
(no description). The structure, with the offsets its types give:

| offset | member | type | documented meaning | minwine's source |
|---|---|---|---|---|
| 0 | `NextEntryOffset` | DWORD | bytes to the next record, 0 for the last | as for class 1 |
| 4 | `Action` | DWORD | `FILE_ACTION_*` | as for class 1 |
| 8 | `CreationTime` | LARGE_INTEGER | "created and added to the file system" | the stat's birth time, else its last write (as `FileBasicInformation`) |
| 16 | `LastModificationTime` | LARGE_INTEGER | "the content ... was last modified" | the stat's `mtime` |
| 24 | `LastChangeTime` | LARGE_INTEGER | "the metadata or content ... was last changed" | the stat's `ctime` |
| 32 | `LastAccessTime` | LARGE_INTEGER | "last accessed" | the stat's `atime` |
| 40 | `AllocatedLength` | LARGE_INTEGER | "the allocated size of the file, in bytes" | the size in whole clusters, 0 for a directory (as `FileStandardInformation`) |
| 48 | `FileSize` | LARGE_INTEGER | "the new size ..., or the old size if the size is unchanged" | the stat's size, 0 for a directory |
| 56 | `FileAttributes` | DWORD | "the attributes" | `files::attributes` (directory, archive, read-only) |
| 60 | `ReparsePointTag` / `EaSize` | DWORD (union) | (no description) | 0 (no reparse points, no EAs, D58) |
| 64 | `FileId` | LARGE_INTEGER | "the identifier of the directory or file" | the file-id table, for the stat's (or the cache's) device and inode |
| 72 | `ParentFileId` | LARGE_INTEGER | "the identifier of the parent directory" | the file-id table, for a stat of the parent directory |
| 80 | `FileNameLength` | DWORD | bytes, no terminating null | as for class 1 |
| 84 | `FileName` | WCHAR[] | relative to the directory handle | as for class 1 |

Defaults (not observed on Windows yet): each record starts at a multiple of
8 bytes (the structure holds `LARGE_INTEGER`s); the buffer's 4-byte
alignment check stays the decoder's (D297); a record is 84 bytes plus its
name, so a buffer (or a first call's length) under 84 bytes overflows at the
first change; class 3 (`DirectoryNotifyFullInformation`) and higher stay
`STATUS_INVALID_INFO_CLASS`.

The class is the watch's first call's, as its filter and subtree are
(D297): a later call on the same file object with the other class fails
`STATUS_INVALID_PARAMETER` (default) and changes nothing.

## The shared file-id table

`NtLayer::ids` becomes `Arc<Mutex<files::FileIds>>`. `query_information`
and `query_directory` lock it for each id they ask for, as before under
the NT-layer lock; a watch of class 2 gets a clone of the `Arc` when its
first call makes it and locks the table from the reactor thread or the
calling thread, without the NT-layer lock (D95, D298). Lock order: the
NT-layer mutex (when held), then the watch's mutex, then the table's mutex;
the table's mutex is never held while another lock is taken. `FileIds`
gains `id_of((dev, ino))`, which `id(&Metadata)` now calls. Ids stay per
process, assigned in first-asked order, up to the table's bound (2^20; past
it an unknown file's id is 0, as before).

`codegraph_impact` before the change: `FileIds` reaches `FileIds::id`,
`files::query_information`, `files::query_directory` and, through them,
`NtLayer::dispatch` (codegraph also lists `files::prepare_data`,
`files::prepare_listen` and `cli/tests/run.rs`'s
`the_guest_runs_in_this_process_and_host_signals_keep_their_identity` by
the name `id`; those call other `id`s). `NtLayer::ids` is a struct field
codegraph does not index; its uses, found with `grep`, are its declaration
and initialisation in `lib.rs` and the three calls in `files.rs` (one in
`query_information`, two in `query_directory`).

## Ids of names that are gone

A removed name cannot be stat'ed. The watch of class 2 keeps a cache of
host path (below the watched directory) to device and inode:

- filled when the watch sees a name created, moved in, renamed to, or found
  by a new subdirectory's scan (a stat then), and, at the first call, for
  every name already there: the first call lists the watched directory and,
  with `WatchTree`, every directory of the subtree it walks, and stats each
  entry (one `lstat` per entry, once per file object, under the NT-layer
  lock with the walk D297 already makes there; a class-1 watch does not
  pay it);
- emptied for a name removed, renamed away or moved out, after its record
  is made, and rewritten for a directory moved within the tree;
- bounded at 2^20 names (past it a new name is not cached and, once gone,
  gets `FileId` 0).

A record's fields then come from:

- `FILE_ACTION_ADDED`, `FILE_ACTION_RENAMED_NEW_NAME`, `FILE_ACTION_MODIFIED`:
  a stat of the name;
- `FILE_ACTION_RENAMED_OLD_NAME`, and the `REMOVED` of a move between two
  directories of the tree (D299): a stat of the new name (the same file);
- `FILE_ACTION_REMOVED` of a deleted name or one moved out of the tree:
  `FileId` from the cache; the times, sizes and attributes are 0 (default;
  what Windows reports for a removed file is not documented, and the fixture
  prints it); `ParentFileId` from a stat of the parent, which still exists.

## The race

The stat is made when minwine reads the event, not when the change
happened (the background read, D298, makes that soon after). A file
changed again in between is described as it is then; a file removed in
between gets the cache's `FileId` and zeros, even for an `ADDED` record.
The class-1 path has the same race for names (D298); class 1 makes no stat.

## Not changed

Class 1's records, buffer, overflow, filter and every other rule of D297,
D298 and D299. The fixture `m9_dirnotify` gains an `extended` family that
prints the extended records as observe lines (fields, and whether `FileId`
and `ParentFileId` equal the file's and the directory's
`GetFileInformationByHandle` index), so a later native run can compare
them; none was run for this entry.

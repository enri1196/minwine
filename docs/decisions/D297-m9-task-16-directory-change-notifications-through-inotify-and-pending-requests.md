# D297. M9 Task 16: directory change notifications through inotify and pending requests

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** D298, D299, D300, D361
- **Superseded by:** —

**Decision.** `NtNotifyChangeDirectoryFile` and `NtNotifyChangeDirectoryFileEx`
are new Broker calls (106, 9 arguments; 107, 10 arguments). Each is a request
of the Task 09 registry (D255) with a new operation, `Notify`, whose data is
`FILE_NOTIFY_INFORMATION` records, published like a read's data. The first
call on a directory file object gives that object a *watch*: one inotify
instance of its own, with one inotify watch on the directory and, when the
call asks for the subtree, one on every subdirectory below it. Changes are
read from the inotify descriptor without blocking, turned into Windows
records and kept in the watch's buffer, whose size is the first call's
length. A request takes what the buffer holds when it fits, an overflow
outcome when it does not, and otherwise waits: on the reactor for an
asynchronous file object (a readiness request, as D284's pipe reads), on the
calling thread for a synchronous one. kernelbase gets `ReadDirectoryChangesW`,
`ReadDirectoryChangesExW`, `FindFirstChangeNotificationW/A`,
`FindNextChangeNotification` and `FindCloseChangeNotification` over these
calls, with kernel32 forwarders. fanotify is not used.

The rules below are marked **documented** (Microsoft Learn: ReadDirectoryChangesW,
ReadDirectoryChangesExW, FILE_NOTIFY_INFORMATION, FILE_NOTIFY_EXTENDED_INFORMATION,
FindFirstChangeNotificationW, FindNextChangeNotification,
FindCloseChangeNotification; read 2026-11-14. The pages for
ZwNotifyChangeDirectoryFile and NtNotifyChangeDirectoryFileEx answered 404 and
were not read) or **default** (minwine's choice, not yet observed on Windows).
No native probe ran before this entry: native runs need the user's approval,
which Task 16 does not have yet. The fixture `m9_dirnotify` checks the
documented rules and prints an `observe` line for each default, so its first
native run settles the defaults; a difference it finds is a new entry.

## The calls

`NtNotifyChangeDirectoryFile(FileHandle, Event, ApcRoutine, ApcContext,
IoStatusBlock, Buffer, Length, CompletionFilter, WatchTree)` and
`NtNotifyChangeDirectoryFileEx(..., WatchTree, DirectoryNotifyInformationClass)`.
ntdll exports both and `ZwNotifyChangeDirectoryFile(Ex)` as aliases.

Checks, in this order (default order, the I/O manager's for a read, D255):

1. Decode: a NULL `IoStatusBlock` or one not 8-byte aligned is
   `STATUS_ACCESS_VIOLATION` / `STATUS_DATATYPE_MISALIGNMENT` (as every
   call, D255); a NULL `Buffer` with a nonzero `Length` is
   `STATUS_ACCESS_VIOLATION`; a `Buffer` not 4-byte aligned is
   `STATUS_DATATYPE_MISALIGNMENT` (documented: ReadDirectoryChangesW "fails
   with ERROR_NOACCESS when the buffer is not aligned on a DWORD boundary";
   998 is both statuses' error); a `Buffer + Length` that wraps is
   `STATUS_ACCESS_VIOLATION`.
2. The class (Ex only): 1, `DirectoryNotifyInformation`, is supported;
   2, `DirectoryNotifyExtendedInformation`, is `STATUS_NOT_SUPPORTED`
   (documented: ReadDirectoryChangesExW "is currently supported only for the
   NTFS file system"; minwine's drives are not NTFS and the extended record's
   file ids would not match `FileInternalInformation`, so it is refused rather
   than filled with made-up values); any other value is
   `STATUS_INVALID_INFO_CLASS` (default).
3. The handle: a pseudo-handle or a non-file object is
   `STATUS_OBJECT_TYPE_MISMATCH`; a bad handle `STATUS_INVALID_HANDLE`;
   a std stream, the null device or the pipe root is
   `STATUS_INVALID_DEVICE_REQUEST`; a file object that is not a directory
   (a file, a pipe end) is `STATUS_INVALID_PARAMETER` (default; NTFS's
   answer as far as is known).
4. Access: the handle needs `FILE_LIST_DIRECTORY`, else
   `STATUS_ACCESS_DENIED` (default).
5. `CompletionFilter`: 0, or a bit outside `FILE_NOTIFY_VALID_MASK`
   (`0x00000FFF`), is `STATUS_INVALID_PARAMETER` (default).
6. The event handle, the APC routine on a file object with a completion
   port, and the port association follow D255 and D267 as a read's do.

The filter and `WatchTree` of the first call on a file object are the
watch's for its lifetime; later calls' values are not used (default). The
documented sentence is that the buffer "is associated with the directory
handle until it is closed and its size does not change during its lifetime".

## Records

`FILE_NOTIFY_INFORMATION` (documented): `NextEntryOffset`, `Action`,
`FileNameLength` (bytes, no terminating null), then the UTF-16 name
"relative to the directory handle". `NextEntryOffset` is 0 in the last
record. Each record starts at a multiple of 4 bytes from the buffer's start
(default; the buffer itself is DWORD-aligned, documented). A name in a
subdirectory is its path below the watched directory, components joined by
`\`. A host name that is not UTF-8 is converted lossily (U+FFFD), as
directory listings are.

The actions (documented values 1 to 5) come from inotify events as follows
(default mapping). "File" and "directory" are inotify's `IN_ISDIR`.

| inotify event | record | needs in the filter |
|---|---|---|
| `IN_CREATE` | `FILE_ACTION_ADDED` | `FILE_NAME` (a file) or `DIR_NAME` (a directory) |
| `IN_DELETE` | `FILE_ACTION_REMOVED` | the same |
| `IN_MOVED_FROM` then `IN_MOVED_TO` with its cookie | `RENAMED_OLD_NAME`, then `RENAMED_NEW_NAME` | the same |
| `IN_MOVED_FROM` alone | `FILE_ACTION_REMOVED` | the same |
| `IN_MOVED_TO` alone | `FILE_ACTION_ADDED` | the same |
| `IN_MODIFY` | `FILE_ACTION_MODIFIED` | `SIZE` or `LAST_WRITE` |
| `IN_ATTRIB` | `FILE_ACTION_MODIFIED` | `ATTRIBUTES`, `LAST_WRITE`, `LAST_ACCESS`, `CREATION`, `SECURITY` or `EA` |

Only the events the filter needs are asked of inotify (no `IN_MODIFY` or
`IN_ATTRIB` without the bits above), so a filter of names alone cannot
overflow on writes. Read accesses are never watched (`LAST_ACCESS` reports
attribute changes only). Changes to the watched directory itself are not
reported (documented). A `FILE_ACTION_MODIFIED` record equal to the record
just before it in the buffer is dropped: Linux reports one `IN_MODIFY` per
`write`, Windows does not promise one record per write (default).

A rename pairs `IN_MOVED_FROM` with the `IN_MOVED_TO` of the same cookie.
Linux queues both before `rename` returns when both directories are watched
by the instance, but a read can end between them: an unmatched
`IN_MOVED_FROM` at the end of a read is held while the descriptor is read
once more; still unmatched, it is a `REMOVED` record (moved out of the
watched tree). A rename whose both sides are not in one watch's tree is
`REMOVED` in one and `ADDED` in the other, never a pair.

## The subtree

With `WatchTree`, the first call walks the directory and adds a watch for
every subdirectory (`IN_ONLYDIR | IN_DONT_FOLLOW`: a symbolic link to a
directory is a file entry and is not descended). The root is watched through
`/proc/self/fd/<n>` of the file object's own descriptor, so the watch follows
the directory the handle names even if it was renamed. Afterwards:

- a subdirectory created inside the tree (`IN_CREATE | IN_ISDIR`) gets a
  watch at once, and the entries already inside it are reported as `ADDED`
  (recursively), because they were created after it and its watch could
  have missed them (the subtree-creation race);
- a subdirectory moved into the tree gets watches for itself and everything
  below, and only its own `ADDED` (or `RENAMED_NEW_NAME`) record: its
  contents were not created;
- a subdirectory moved within the tree keeps its watches; their paths are
  rewritten;
- a subdirectory moved out of the tree or deleted loses its watches
  (`IN_IGNORED` removes a watch descriptor from the map; Linux allocates
  watch descriptors cyclically, so one is reused only after 2^31 others, and
  the map is updated in queue order, so a stale event never names a new
  watch).

Recursive coverage comes only from these per-directory watches; no claim is
made from one non-recursive inotify watch. A watch that cannot be added
(`ENOSPC` at `fs.inotify.max_user_watches`, `EACCES`) makes the next
completion an overflow (below) and is not retried until the next
subdirectory event.

## Buffering, overflow and completion

The watch's buffer size is the first call's `Length`, at most 1 MiB
(documented: "When you first call ReadDirectoryChangesW, the system
allocates a buffer to store change information... Directory changes that
occur between calls to this function are added to the buffer and then
returned with the next call"; the 1 MiB bound is the default). The watch is
created at the first call, so changes before it are not reported.

Records are made when the inotify descriptor is read: at each call (a
non-blocking read under the watch's own mutex, D95) and, while a request
waits, when the descriptor is readable. Between calls the kernel queue holds
the events (`fs.inotify.max_queued_events`).

- A record that does not fit what is left of the buffer is an **overflow**:
  the buffer is emptied and the next completion is
  `STATUS_NOTIFY_ENUM_DIR` (`0x0000010C`, a success status) with
  `Information` 0 (documented: "the entire contents of the buffer are
  discarded and the lpBytesReturned parameter will be zero"; the status is
  the one behind the documented `ERROR_NOTIFY_ENUM_DIR`, 1022). A zero
  `Length` makes every change an overflow (default; it is how
  `FindFirstChangeNotification` watches, below). The kernel queue's own
  overflow (`IN_Q_OVERFLOW`) and a watch that could not be added are
  overflows too. An overflow never invents names.
- A request whose `Length` is smaller than what the buffer holds completes
  with the overflow outcome too, and the buffer is emptied (default).
- A request that finds records (or an overflow) completes before its call
  returns, on the calling thread, with `STATUS_SUCCESS` and the bytes (or
  the overflow outcome). Otherwise an asynchronous file object's call
  returns `STATUS_PENDING` and the reactor polls the inotify descriptor;
  each time it is readable the watch is read and the request completes if
  there is an outcome, else it waits again. A synchronous file object's
  call waits on the calling thread, without the NT-layer lock, polling the
  descriptor.
- Two requests waiting on one watch both poll; the first to read an outcome
  takes it (default; Windows completes them in order).

Completion is the request registry's (D255): the `IO_STATUS_BLOCK` (the
records first, then `Information`, then `Status`, D263), the event, the
file object's own event (D260), then the APC or the completion port's
packet (D267), exactly once. Other endings:

- `NtCancelIoFile(Ex)`: `STATUS_CANCELLED` (documented as "completed or
  canceled" for the completion routine; the status is the I/O manager's).
- The last handle of the file object closes: a waiting request completes
  with `STATUS_NOTIFY_CLEANUP` (`0x0000010B`, whose documented meaning is a
  notify request completed because its handle was closed; Win32 error 745).
  A synchronous request waiting on another thread sees the close within
  50 ms (default bound). The inotify descriptor closes with the file object.
- The watched directory itself is removed on the host (`IN_DELETE_SELF` or
  `IN_IGNORED` of the root): a waiting request, and every later one,
  completes with `STATUS_DELETE_PENDING` (default). A guest that deletes a
  directory it has open with `FILE_SHARE_DELETE` only marks it pending
  (D293), so this outcome comes from other processes or the host.

## kernelbase

- `ReadDirectoryChangesW(hDirectory, lpBuffer, nBufferLength,
  bWatchSubtree, dwNotifyFilter, lpBytesReturned, lpOverlapped,
  lpCompletionRoutine)`. Without an `OVERLAPPED`: the call, a wait on the
  handle if it pends, then `TRUE` with `*lpBytesReturned` set to
  `Information` for any success status (so an overflow is `TRUE` with 0,
  documented), else `FALSE` with the status's error. With an `OVERLAPPED`
  its `Internal` is the request's `IO_STATUS_BLOCK` and `hEvent` its event
  (D260, a set low bit meaning no port packet); a completion routine is
  queued as `ReadFileEx`'s is. The return is `TRUE` when the request was
  queued or completed (documented: "for asynchronous calls, this indicates
  that the operation was successfully queued"), `FALSE` for a failure; the
  bytes come from `GetOverlappedResult`, a port or the routine.
- `ReadDirectoryChangesExW`: the same through `NtNotifyChangeDirectoryFileEx`
  with its class.
- `FindFirstChangeNotificationW(lpPathName, bWatchSubtree, dwNotifyFilter)`:
  opens the directory (`FILE_LIST_DIRECTORY | SYNCHRONIZE`, every share
  mode, `FILE_DIRECTORY_FILE`, asynchronous), then issues a zero-length
  request with no event, APC or buffer; the returned handle is the
  directory's, and a wait on it is a wait on the file object's own event
  (D260), which the request's completion sets (documented: "A wait is
  satisfied when one of the filter conditions occurs"). A failure closes
  the handle and returns `INVALID_HANDLE_VALUE` (documented). The request's
  `IO_STATUS_BLOCK` is a block kernelbase keeps for every such request; no
  one reads it. `FindFirstChangeNotificationA` converts the path.
- `FindNextChangeNotification(hChangeHandle)`: another zero-length request
  on the handle (a change recorded since the last one completes it at once,
  documented: "the recorded change immediately satisfies a wait"); the
  filter it passes is not used (the first call's is).
- `FindCloseChangeNotification`: `NtClose`.

## fanotify

Not used. Unprivileged fanotify (Linux 5.13 and later) allows only inode
marks with `FAN_REPORT_FID`, which give no more than inotify for a
directory and its entries and still need one mark per subdirectory; mount
and filesystem marks, the only marks that would cover a subtree at once,
need `CAP_SYS_ADMIN`. minwine does not require root (D89's user privileges),
so fanotify gives no demonstrated benefit and stays out of the default
backend. Task 44 may measure it.

## Ordering limits (not observable from minwine)

Records within one watch come in inotify's queue order, which is the order
the kernel made the changes for that instance. The relative order of
changes made concurrently by different processes, and of records Windows
makes for one operation (for example whether a write's `MODIFIED` precedes
or follows a size change), is not promised by either system. Tests compare
relations Windows permits (a pair's old name immediately before its new
name, an `ADDED` for every created name, no name for an overflow), not one
complete sequence.

## Not done here (recorded differences until observed otherwise)

- An inherited or transferred directory handle gets a new file object in the
  child (D271), so its watch and buffer are not shared with the parent's;
  the child's first call establishes its own.
- The first call with `WatchTree` walks the subtree under the NT-layer lock
  (one walk per file object; later subdirectory scans run under the watch's
  mutex where the descriptor is read, which is on the reactor thread for an
  asynchronous file object). A very large tree delays other calls of the
  process for that walk. This is directory listing, as `NtQueryDirectoryFile`
  already does under the lock, not a wait; D95's rule for blocking I/O is
  kept: no request waits for a change under the lock.
- Changes that reach the host directory without going through its inodes'
  directories (another mount namespace's view of the same files is the
  same inodes and is seen; a network filesystem's remote changes are not)
  are not reported.
- `MODIFIED` for a subdirectory whose contents change (`LAST_WRITE` of a
  directory) is not reported: Linux reports no `IN_MODIFY` for a
  directory.
- The extended class (`ReadDirectoryChangesExW` with
  `ReadDirectoryNotifyExtendedInformation`) is refused (above).

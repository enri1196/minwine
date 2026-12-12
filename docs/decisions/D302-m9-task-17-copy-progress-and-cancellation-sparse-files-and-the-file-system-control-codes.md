# D302. M9 Task 17: copy progress and cancellation, sparse files and the file system control codes

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D303, D312, D833
- **Superseded by:** —

**Decision.** `CopyFileExW` copies in 1 MiB chunks and calls its progress
routine as Windows does: once with `CALLBACK_STREAM_SWITCH` before any data,
then `CALLBACK_CHUNK_FINISHED` after every chunk. Its actions, its cancel
flag and its cleanup follow the native runs below. `CopyFile2` sends the
messages of the same chunks, and `MoveFileWithProgressW` hands its routine
to the copy it makes across volumes. Each chunk is copied on the host by a
minwine-private control code on `NtFsControlFile` (`copy_file_range`, with
a bounded read/write fallback), so the loop, the callbacks and the cancel
points stay in kernelbase. A file's sparse flag is a minwine-named user
xattr on the host file. `FSCTL_SET_SPARSE`, `FSCTL_SET_ZERO_DATA` and
`FSCTL_QUERY_ALLOCATED_RANGES` act on 64 KiB allocation units, as NTFS
does, through `fallocate` and `SEEK_DATA`/`SEEK_HOLE`. `DeviceIoControl`
sends file system codes to `NtFsControlFile`. `SetFileValidData` fails with
`ERROR_PRIVILEGE_NOT_HELD`. The user chose the xattr, the private control
code and a native probe before this entry, on 2026-11-14.

This amends D58 (allocation size and attributes of a sparse file), D179
(`DeviceIoControl` no longer fails every code) and D190 (the progress
routine of `CopyFileExW` is called), each by header only.

## Evidence

Two native runs of `m9-inherit-windows` (`programs=m9_copy_probe`) on
`windows-2025` (Windows Server 2025 Datacenter, build 10.0.26100.33674,
UBR 0x838a, NTFS with 4 KiB clusters, `FILE_SUPPORTS_SPARSE_FILES`, no
block refcounting), both exit 0:

- r1, run `43651144200`, built from 868f47b
  (`docs/m9-evidence/task17-probe-r1-windows/`): copy, CopyFile2, move,
  access and error values. Its sparse family re-created the file with
  `CREATE_ALWAYS` at each step, which cleared the attribute, so its
  allocation values are not used.
- r2, run `43652072571`, built from 6eca5ad
  (`docs/m9-evidence/task17-probe-r2-windows/`): the sparse family through
  one file object, which opens keep the attribute, copies of a file with
  holes, more sharing holders.

Values below marked *default* were not observed; each is minwine's choice.

## CopyFileExW

1. **Calls.** One call with reason 1 (`CALLBACK_STREAM_SWITCH`), stream 1,
   0 bytes done, before any data; then one with reason 0
   (`CALLBACK_CHUNK_FINISHED`) after each 1 MiB chunk and after the last,
   shorter one. An empty file gets the first call only. Every call has
   `TotalFileSize` = `StreamSize` = the source's size, the bytes done so
   far in both totals, the copy's own source and destination handles, the
   caller's `lpData`, and runs on the calling thread.
2. **The destination.** It already has the source's size at the first
   call: the copy sets its end of file before copying. The copy does not
   move either handle's file pointer.
3. **Actions.** `PROGRESS_CONTINUE` and any unknown value continue.
   `PROGRESS_QUIET` continues with no further call. `PROGRESS_CANCEL`
   fails with `ERROR_REQUEST_ABORTED` (1235) and deletes the destination,
   also one that existed before the copy. `PROGRESS_STOP` does the same,
   except at the first call, where the destination is left at its full size
   (its data not copied). `COPY_FILE_RESTARTABLE` changes nothing visible:
   a stopped copy leaves no destination, and the next one copies again from
   the start.
4. **The cancel flag.** `*pbCancel` is read after each call of the routine
   (and after each chunk when there is none, *default*): TRUE fails with 1235
   and deletes the destination. A flag already TRUE still gets the first
   call.
5. **Attributes and times.** The destination gets the source's attributes
   with `ARCHIVE` added (and `NOT_CONTENT_INDEXED` and the sparse flag
   dropped); in minwine's model (D58) that means `READONLY` is copied. Only
   the last-write time is copied; creation and last-access times are the
   copy's own. A copy of a sparse file is not sparse and is fully
   allocated (r2: attributes `0x20`, one range over the whole file).
6. **Opens.** The source: read access, sharing read, write and delete
   (r1, r2: holders with write or delete access and those sharing modes do
   not stop the copy). The destination: write access without delete,
   sharing read and write (r1, r2: a holder with delete access, or one that
   does not share write, gives `ERROR_SHARING_VIOLATION`; readers and
   writers that share do not). Overwriting a read-only destination is
   `ERROR_ACCESS_DENIED` and leaves it.
7. **Self-copy.** Copying a file onto itself fails with
   `ERROR_SHARING_VIOLATION` (32) and leaves it, through the same name,
   another case, a `.` segment and a hard link. The open modes above do not
   cause it, so the copy compares the source with an existing destination
   (opened for attributes only) by volume and file id before opening it for
   writing.
8. **Errors.** `COPY_FILE_FAIL_IF_EXISTS` on an existing name: 80. A flag
   outside the documented set: 87. A missing source: 2; a directory as
   either name: 5; a missing parent: 3; an empty destination name: 3.
9. **A failed read or write** deletes the destination (*default*).

`COPY_FILE_NO_BUFFERING` copies the same way (see the differences).

## CopyFile2

1. **Messages.** `COPYFILE2_CALLBACK_STREAM_STARTED`, then for each 1 MiB
   chunk `CHUNK_STARTED` and `CHUNK_FINISHED` (chunk number, chunk size,
   stream and total bytes), then `STREAM_FINISHED`. A started chunk reports
   1 MiB even when it is the short last one; its finished message has the
   real size.
2. **Actions.** `COPYFILE2_PROGRESS_QUIET` continues silently.
   `COPYFILE2_PROGRESS_CANCEL` and `COPYFILE2_PROGRESS_STOP` both fail with
   `HRESULT_FROM_WIN32(ERROR_REQUEST_ABORTED)` (0x800704D3), last error
   1235, the destination deleted; a `STREAM_FINISHED` message with 0 bytes
   done still follows. `pfCancel` is read after each message, with the same
   outcome; a flag already TRUE still gets `STREAM_STARTED` and
   `STREAM_FINISHED`.
3. **Parameters.** A `dwSize` other than the structure's size is
   `E_INVALIDARG` with no message; NULL parameters copy with no routine;
   errors are `HRESULT_FROM_WIN32` of the Win32 error (0x80070050 for an
   existing name with `COPY_FILE_FAIL_IF_EXISTS`, 0x80070002 for a missing
   source).

## MoveFileWithProgressW

A rename (same volume) never calls the routine, with or without
`MOVEFILE_REPLACE_EXISTING`; an existing name without it is 183. Across
volumes, without `MOVEFILE_COPY_ALLOWED`: 17; with it, the copy calls the
routine as `CopyFileExW` does and the source is deleted after it; a cancel
or a stop leaves the source and no destination.

## Sparse files

1. **The flag** is the xattr `user.minwine.sparse` (value `1`) on the host
   file. It is reported as `FILE_ATTRIBUTE_SPARSE_FILE` (0x200) by every
   attribute query, listings and the extended notify records included. It
   follows the inode (renames and hard links keep it, r2). `FILE_SUPERSEDE`
   and `FILE_OVERWRITE_IF` remove it (r2: `CREATE_ALWAYS` clears it);
   `FILE_OPEN`, `FILE_OPEN_IF` and `FILE_OVERWRITE` keep it (r2:
   `OPEN_EXISTING`, `OPEN_ALWAYS`, `TRUNCATE_EXISTING`). The attributes of
   `FileBasicInformation` do not set or clear it (r2:
   `SetFileAttributesW` leaves it).
2. **The unit** is 64 KiB (16 clusters of the virtual volume's 4 KiB,
   D58), NTFS's sparse allocation unit.
3. **`FSCTL_SET_SPARSE`** needs `FILE_WRITE_DATA` or
   `FILE_WRITE_ATTRIBUTES` (else `STATUS_ACCESS_DENIED`); a directory is
   `STATUS_INVALID_PARAMETER`. No input, or an input whose first byte is
   not 0, sets the flag; a first byte of 0 clears it and allocates the
   holes (r1, r2: the ranges cover the file again, the data reads the
   same). Output is ignored; `Information` is 0. On a host filesystem
   without user xattrs it fails with `STATUS_INVALID_DEVICE_REQUEST`, as a
   file system without sparse support (*default*).
4. **`FSCTL_SET_ZERO_DATA`** (`FILE_ZERO_DATA_INFORMATION`, 16 bytes; more
   is accepted, less is `STATUS_INVALID_PARAMETER`) needs `FILE_WRITE_DATA`;
   a negative offset or `BeyondFinalZero` below `FileOffset` is
   `STATUS_INVALID_PARAMETER`; an empty range succeeds. The range is cut at
   the end of file, which never changes. On an ordinary file the range is
   written with zeros and stays allocated. On a sparse file every whole
   64 KiB unit inside the range is deallocated (`FALLOC_FL_PUNCH_HOLE`) and
   the rest is written with zeros, which allocates it if it was a hole (r2:
   zeroing 4 KiB or 5 KB or across two units frees nothing; zeroing
   [300000, 900000) frees [327680, 851968)).
5. **`FSCTL_QUERY_ALLOCATED_RANGES`** (`FILE_ALLOCATED_RANGE_BUFFER`
   input, 16 bytes or more) needs `FILE_READ_DATA`; a directory, a short
   input, a negative offset or length, or an offset plus length past 2^63
   is `STATUS_INVALID_PARAMETER`. An output shorter than one range is
   `STATUS_BUFFER_TOO_SMALL`; more ranges than fit is
   `STATUS_BUFFER_OVERFLOW` with the ranges that fit. An ordinary file is
   one range. A sparse file's ranges are the host's data extents
   (`SEEK_DATA`/`SEEK_HOLE`) widened to whole 64 KiB units and merged. Both
   are cut to the queried range and to the end of file (r1, r2: a query
   from 1000 for 3000 bytes returns [1000, 4000); a 3-byte write at 16 MiB
   returns [16 MiB, 16 MiB + 3)).
6. **Growth.** Extending a sparse file allocates nothing and reads zeros; a
   write into a hole allocates its unit (r2).
7. **Allocation size** of a sparse file (`FileStandardInformation`,
   network-open, listings, so `GetCompressedFileSizeW`) is the host's
   allocated bytes (`st_blocks` × 512) rounded up to 64 KiB. An ordinary
   file keeps D58's whole clusters.

## Other control codes and DeviceIoControl

- `NtFsControlFile` on a file (not a pipe end): `FSCTL_GET_REPARSE_POINT`
  is `STATUS_NOT_A_REPARSE_POINT` (4390); `FSCTL_GET_COMPRESSION` returns
  the 2-byte `COMPRESSION_FORMAT_NONE`; every other code is
  `STATUS_INVALID_DEVICE_REQUEST` (r1, r2: `ERROR_INVALID_FUNCTION` for
  `FSCTL_DUPLICATE_EXTENTS_TO_FILE` on NTFS and for an unused function).
  The volume and object-id codes Windows answers on a file stay
  unimplemented. The requests complete at once, also on an asynchronous
  file object (r1, r2: overlapped `FSCTL_SET_SPARSE` and
  `FSCTL_QUERY_ALLOCATED_RANGES` return TRUE): the event is set and a
  completion port gets its packet.
- `DeviceIoControl` sends a code of device type `FILE_DEVICE_FILE_SYSTEM`
  (9) to `NtFsControlFile`, with the `OVERLAPPED` handling of the other
  file calls (D260). Other device types need `NtDeviceIoControlFile`,
  which stays `later`: they fail with `ERROR_INVALID_PARAMETER`, as
  Windows answers them on a disk file (r1, r2: code 0, the disk geometry
  and storage device number codes).

## SetFileValidData

It is `NtSetInformationFile(FileValidDataLengthInformation)`: an invalid
handle is 6, a handle without `FILE_WRITE_DATA` is 5, anything else is
`STATUS_PRIVILEGE_NOT_HELD` (1314). Windows checks
`SeManageVolumePrivilege` when the handle is opened (r1: enabling it later
still gave 1314; r2: a handle opened after enabling it succeeded, a sparse
file included). minwine has no `AdjustTokenPrivileges` (POST), so no handle
can hold it.

## The copy control code

`FSCTL_MINWINE_COPY_RANGE`, `CTL_CODE(FILE_DEVICE_FILE_SYSTEM, 0xD00,
METHOD_BUFFERED, FILE_ANY_ACCESS)` = 0x93400, on the destination handle,
input `{ source handle, source offset, destination offset, length }` (four
`u64`, length at most 1 MiB), copies up to `length` bytes and returns the
count in `Information` (short at the source's end of file). The
destination needs `FILE_WRITE_DATA`, the source `FILE_READ_DATA`; both
must be regular files (else `STATUS_INVALID_DEVICE_REQUEST`, and
kernelbase falls back to its own read/write loop). It runs outside the
NT-layer lock like other file data operations (D95), with
`copy_file_range` (which clones extents on filesystems that share them)
and, on `EXDEV`, `EINVAL`, `EOPNOTSUPP` or `ENOSYS`, a host read/write loop
through one 1 MiB buffer. No whole-file `FICLONE`: it would skip the
callbacks and the cancel points. On Windows the code is an unused function
(`ERROR_INVALID_FUNCTION`, r1). It is recorded in `docs/abi.md`.

## Recorded differences

- **CopyFile2's message order.** Windows starts up to three chunks before
  finishing the first; minwine starts and finishes each chunk in turn. The
  messages and their values are the same.
- **`COPY_FILE_NO_BUFFERING`.** Windows' destination is larger during the
  copy (its size rounded to 512 bytes, then to 1 MiB, r1); minwine's has
  the final size from the start.
- **Attributes of the copy.** minwine stores no hidden, system or
  temporary attribute (D58), so none is copied, and overwriting a hidden
  destination from a source that is not hidden is not refused.
- **Allocation of a sparse file.** Windows' `GetCompressedFileSizeW`
  lagged the ranges on the same open file (r2: 0 while ranges covered
  512 KiB); minwine reports the host's current allocation.
- **Host granularity.** The host allocates in its own blocks: a range is
  widened to 64 KiB units when reported, so a small write into a hole shows
  as Windows' unit does. A host filesystem without punch-hole support gets
  zeros written instead (the data reads the same, nothing is freed).

## Not done here

`NtDeviceIoControlFile`; the volume, object-id, retrieval-pointer and
reparse-point setting codes; alternate streams (`CALLBACK_STREAM_SWITCH`
for a second stream); `COPY_FILE_COPY_SYMLINK`; `CopyFile2`'s
`COPYFILE2_CALLBACK_ERROR` for a failed chunk (*default*: the call fails
with the error, no message); hidden, system and temporary attributes.

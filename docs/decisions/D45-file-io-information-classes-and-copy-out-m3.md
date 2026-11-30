# D45. File I/O, information classes and copy-out (M3)

- **Status:** active
- **Recorded:** —
- **Milestone:** M3
- **Amended by:** D597
- **Superseded by:** —

- **Positions.** Every file is synchronous, so each handle has a file pointer kept in the broker. Reads and writes are positional on the host fd.
  - An explicit offset also moves the pointer.
  - `FILE_WRITE_TO_END_OF_FILE` and `FILE_USE_FILE_POINTER_POSITION` are honoured, and a handle with only `FILE_APPEND_DATA` always writes at the end.
  - A read at the end returns `STATUS_END_OF_FILE` and writes the `IO_STATUS_BLOCK` (status, 0), as the oracle does.
  - stdin at EOF is `STATUS_END_OF_FILE`.
- **Bounds.** A write larger than `max_io_len` (64 MiB) is refused. A larger read is shortened, since reads may return less. `NtSetInformationFile` copies in at most 64 KiB.
- **Output pointers** are checked at decode for NULL (`STATUS_ACCESS_VIOLATION`) and alignment (`STATUS_DATATYPE_MISALIGNMENT`), as Windows probes them: 8 bytes for `IO_STATUS_BLOCK`, handles, and in/out `PVOID`/`SIZE_T`; 4 for `ULONG` return lengths; per class for information buffers.
- **Copy-out.** Whether an output is writable is only known at copy-out, so a read into an unwritable buffer has consumed its data before the guest gets `STATUS_ACCESS_VIOLATION`; Windows would fail before reading. A handle that cannot be delivered is closed again (`Completion::orphan`), so nothing leaks.
- **`NtClose`** of a pseudo-handle succeeds, as under the oracle. NULL and unknown values are `STATUS_INVALID_HANDLE`.
- **Information classes.**
  - Files: `FileStandardInformation` (5) and `FilePositionInformation` (14), and for set, position only. Other classes 1 to 75 are `STATUS_NOT_IMPLEMENTED`, others `STATUS_INVALID_INFO_CLASS`. Std streams and devices answer no class yet (`STATUS_NOT_IMPLEMENTED`).
  - `ProcessBasicInformation`: `ExitStatus` `STATUS_PENDING`, the PEB, an affinity mask of the processor count, priority 8, and parent id 0, since no parent is visible.
  - `SystemBasicInformation`: 4 KiB pages, 64 KiB granularity, the guest range as user addresses, timer resolution 156250, and 8 GiB of physical memory (`SystemInfo::DEFAULT_PHYSICAL_PAGES`). M9 ties that to the sandbox's memory limit instead of exposing the host's.
  - For both query calls, classes below 0x100 are `STATUS_NOT_IMPLEMENTED`; the exact length is required (`STATUS_INFO_LENGTH_MISMATCH`).

M4 added the classes kernelbase needs, std streams and devices included (D58).

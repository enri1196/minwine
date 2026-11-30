# D575. M9 Task 35: \Device\CNG and NtDeviceIoControlFile from runs r1 and r2 (amends D571)

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's `\Device\CNG` object and its new
`NtDeviceIoControlFile` call answer as native runs r1 and r2 of
`m9_bcrypt_probe` show (the runs, their builds and the line-naming
convention are D574's). Where the runs say nothing, minwine fails visibly
with `STATUS_NOT_IMPLEMENTED` rather than guess; each such point is named
below. This amends D571 items 1 to 5. Recorded in slice 2, before the
code.

**1. Names** (D571 item 2; `cng-open-*`, r1/r2). `\Device\CNG` opens in
any case, with or without `OBJ_CASE_INSENSITIVE` (`cng-open-lower-cs`:
Windows' object manager compares names case-insensitively), with a
trailing `\` and with any sub-path (`\Device\CNG\x`), which the device
ignores. minwine: a new `NtPath::CngDevice` for `\device\cng` and
`\device\cng\...`, compared ASCII-case-insensitively. `\Device\CNG `
(trailing space), `\??\CNG` and `\GLOBAL??\CNG` are
`STATUS_OBJECT_NAME_NOT_FOUND` on Windows and Win32 `\\.\CNG` fails with
`ERROR_FILE_NOT_FOUND` (`cng-win32-dos-name`): there is no DOS name.
minwine leaves those names to its namespace's existing answer
(`STATUS_OBJECT_PATH_NOT_FOUND` for an unknown DOS device or `\Device`
name): both say "not found", the status differs, and the namespace's
owner, not Task 35, changes it. `\Device\KsecDD` also opens on Windows
and serves `IOCTL_KSEC_RNG` as `\Device\CNG` does (`cng-other-ksecdd`);
nothing in M9 opens it, so it is not added.

**2. Opening** (D571 item 2; `cng-open-*`, `cng-create-disposition-*`).
`NtOpenFile` and `NtCreateFile` with every disposition (0 to 5) open the
device; the `IO_STATUS_BLOCK` gets status 0 and Information 0, not
`FILE_OPENED`. Share access 0, `FILE_DIRECTORY_FILE`,
`FILE_NON_DIRECTORY_FILE`, either synchronous option or neither (an
asynchronous handle) are all accepted. The granted access is the mapped
request (0x100001, 0x1, 0x120089 for `GENERIC_READ`, 0x100002); access 0
is `STATUS_ACCESS_DENIED`; `GENERIC_READ | GENERIC_WRITE` and
`MAXIMUM_ALLOWED` are `STATUS_INVALID_PARAMETER`. minwine runs its usual
option and access checks first, then accepts a mapped mask inside
0x0012008B (the union of the accepted ones: `FILE_READ_DATA`,
`FILE_WRITE_DATA`, `FILE_READ_EA`, `FILE_READ_ATTRIBUTES`,
`READ_CONTROL`, `SYNCHRONIZE`), refuses any other bit with
`STATUS_INVALID_PARAMETER` (this covers both observed refusals; which of
`GENERIC_WRITE`'s other bits the device refuses is open) and access 0
with `STATUS_ACCESS_DENIED`. The object holds no host descriptor
(invariant 3); it keeps the open's synchronous options. Handles to it are
duplicated and closed as any handle, and inherited as a new D271 record
kind (13, carrying the options).

**3. What else the object answers** (`cng-object-*`, `cng-fs-*`,
`cng-file-*`, `cng-read`, `cng-write`, `cng-fsctl-rng`).
- `NtQueryObject`: type `File`, name `\Device\CNG`.
- `FileFsDeviceInformation`: device type 0x3F
  (`FILE_DEVICE_CRYPT_PROVIDER` in `devioctl.h`, not D571's expected 0x39)
  and characteristics 0x100 (`FILE_DEVICE_SECURE_OPEN`).
  `FileFsVolumeInformation` is `STATUS_INVALID_INFO_CLASS`; minwine gives
  every other volume class that answer on this object too.
- `NtQueryInformationFile`: `FileModeInformation` the open's synchronous
  options (0x20 observed), `FileAccessInformation` the granted mask,
  `FileStandardInformation` and `FilePositionInformation` succeed (their
  values were not printed; minwine answers as for `\Device\Null`);
  `FileBasicInformation` without `FILE_READ_ATTRIBUTES` is
  `STATUS_ACCESS_DENIED` (with it: not observed, minwine answers
  `STATUS_INVALID_DEVICE_REQUEST` as for `\Device\Null`). `GetFileType`
  is `FILE_TYPE_UNKNOWN` (kernelbase already maps an unknown device type
  to 0).
- `NtReadFile` (with `FILE_READ_DATA`) is `STATUS_END_OF_FILE` with the
  `IO_STATUS_BLOCK` untouched; minwine returns it as an immediate failure
  (a zero-length read: not observed, minwine succeeds with 0 bytes as for
  `\Device\Null`). `NtWriteFile` without `FILE_WRITE_DATA` is
  `STATUS_ACCESS_DENIED` (minwine's existing check); with it: not
  observed, `STATUS_NOT_IMPLEMENTED`.
- `NtFsControlFile` with `IOCTL_KSEC_RNG`: `STATUS_INVALID_DEVICE_REQUEST`,
  `IO_STATUS_BLOCK` untouched; minwine gives every file system control
  code on this object that answer.
- Waits: the handle is always signalled, as `\Device\Null` is; a handle
  without `SYNCHRONIZE` cannot be waited on (`cng-async-ioctl-no-event`:
  `WAIT_FAILED`), which minwine's waits already check.

**4. `NtDeviceIoControlFile`** (D571 item 1). Syscall 153, `Broker`, ten
arguments, appended after 152; ntdll exports it and
`ZwDeviceIoControlFile`. Decode:
- The `IO_STATUS_BLOCK` as every I/O call's: NULL is
  `STATUS_ACCESS_VIOLATION` before the handle is looked at
  (`cng-ioctl-null-iosb`), misaligned `STATUS_DATATYPE_MISALIGNMENT`.
- The input: a NULL pointer is no input whatever the length
  (`cng-ioctl-input-len-no-buf` succeeds); otherwise it is copied in, at
  most `Limits::max_info_len` (64 KiB; more is
  `STATUS_INVALID_PARAMETER`, minwine's bound, as `NtFsControlFile`'s),
  and a fault is `STATUS_ACCESS_VIOLATION`. The length is kept for item
  5's zero-length rule.
- The output: address and length as given, NULL included (the device
  answers it, item 5); a range that wraps is `STATUS_ACCESS_VIOLATION`.

Dispatch by handle (`cng-other-*`):
- NULL, invalid or stale: `STATUS_INVALID_HANDLE`; a pseudo-handle (the
  current process) and a non-file object (an event):
  `STATUS_OBJECT_TYPE_MISMATCH`.
- `\Device\Null`: `STATUS_INVALID_DEVICE_REQUEST` for every code.
- A disk file (not a directory, not a pipe end): `STATUS_INVALID_PARAMETER`
  for every code (observed for `IOCTL_KSEC_RNG` and 0x90000, also on a
  redirected standard output that is a disk file).
- Directories, pipe ends, the pipe root and minwine's std streams: not
  observed, `STATUS_NOT_IMPLEMENTED`; a later task records Windows'
  answers. kernelbase's `DeviceIoControl` still sends no code here (D568
  item 4): routing non-file-system device types to this call is not Task
  35's, since nothing in M9 needs it and `\\.\CNG` does not open on
  Windows.
- `\Device\CNG`: item 5.

**5. The codes on `\Device\CNG`** (D571 item 3; `cng-ioctl*`,
`cng-sweep-*`, r1/r2, identical in both runs).
- First, the access bits of the code against the handle: `FILE_READ_ACCESS`
  needs `FILE_READ_DATA` and `FILE_WRITE_ACCESS` needs `FILE_WRITE_DATA`,
  else `STATUS_ACCESS_DENIED` (`cng-ioctl-variant 0x398004` and
  `0x39c004` on a read-only handle; `0x394004` passes and is refused as an
  unknown code).
- `IOCTL_KSEC_RNG` (0x390004) and `IOCTL_KSEC_RNG_REKEY` (0x390008),
  which answer identically: a NULL output with a nonzero length is
  `STATUS_INVALID_PARAMETER` (`cng-ioctl-null-out16`); an output length 0
  with an input length 0 is `STATUS_INVALID_PARAMETER`, with any input
  length success and Information 0 (`cng-ioctl-input-only`); otherwise
  the output is filled with random bytes and Information is its length
  (1 byte to 1 MiB observed, nothing written beyond, two requests
  differ). The input's contents are ignored (`cng-ioctl-input16`). An
  unwritable output is `STATUS_ACCESS_VIOLATION` with the
  `IO_STATUS_BLOCK` untouched (`cng-ioctl-readonly-out`). An output above
  64 MiB is `STATUS_INSUFFICIENT_RESOURCES` (minwine's bound, the largest
  read it serves; Windows' bound is its pool quota, not probed). The
  order of the NULL-output and unwritable-output checks against a NULL
  `IO_STATUS_BLOCK` (decode, first) is the only one the runs fix.
- Functions 3 to 8 and 30 with `METHOD_OUT_DIRECT` (0x39000E, 0x390012,
  0x390016, 0x39001A, 0x39001E, 0x390022, 0x39007A) succeed on Windows
  with Information 64 for a 64-byte output; the material read does not
  document them and the probe did not look at their bytes. minwine:
  `STATUS_NOT_IMPLEMENTED`, a recorded difference (no success without the
  work, D571 item 3).
- `STATUS_ACCESS_DENIED`: 0x390024, 0x390040, 0x390044, 0x390048,
  0x390064, 0x39007E. `STATUS_INVALID_PARAMETER`: 0x390073, 0x390074,
  0x390084. Every other code (238 of the 256 swept
  `FILE_DEVICE_KSEC` function and method pairs, the other methods of
  function 1): `STATUS_NOT_SUPPORTED`. These answers were observed with no
  input and a 64-byte output; minwine gives them for any buffers. Codes
  of other device types were not swept; minwine gives them
  `STATUS_NOT_SUPPORTED` too.

**6. Completion** (D571 items 1 and 3). The two RNG codes become a Task 09
request (D255) run on the blocking executor, exactly as `NtFsControlFile`'s
codes (D302): the output is published as a read's data, then the
`IO_STATUS_BLOCK`, the event, the APC. It completes before the call
returns, on an asynchronous handle too (`cng-async-ioctl`: status 0, the
event set, the block 0 and 16). Every failure is returned only: the block
untouched, the event not set (every failing line of the runs). The device
cannot be associated with a completion port (that is a disk file
object's), so no packet is posted. D571 item 3's "chunks without a host
buffer of the guest's length" becomes: the output is staged as a read's
data is (at most 64 MiB, above), filled in 64 KiB chunks, and the staging
is zeroed when the request retires.

**7. Entropy** (D571 items 4 and 5). nt-layer reads random bytes through
an `EntropySource` trait object the NT layer holds; production uses
`sys::random::fill` (getrandom, flags 0, at most 33554431 bytes per call,
partial returns looped, `EINTR` retried, any other error returned, no
fallback); tests install sources that fail. A failure ends the request
with `STATUS_UNSUCCESSFUL` as an immediate failure, so no byte reaches the
guest (D571 item 4's zero overwrite has nothing to overwrite), and the
first failure in a process writes one line through the NT layer's
diagnostics.

**Still open.** Which access bits besides those of item 2's union the
device refuses; the answers of item 3 and 4 marked "not observed"; the
seven `METHOD_OUT_DIRECT` codes; codes of other device types.

**What this rules out.** A DOS name for the device, a success for a code
minwine does not compute, reading the input of the RNG codes, a partial
fill reported as success, and a fallback entropy source.

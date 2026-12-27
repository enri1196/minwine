# D571. M9 Task 35: entropy through \Device\CNG, NtDeviceIoControlFile and a getrandom wrapper in sys

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M9
- **Amended by:** D574, D575, D576, D1422
- **Superseded by:** —

**Decision.** Random bytes follow Windows' own path. `bcrypt.dll`'s
`BCryptGenRandom` calls ntdll's `NtDeviceIoControlFile` with
`IOCTL_KSEC_RNG` on a handle to `\Device\CNG`; nt-layer's `\Device\CNG`
device object answers it from a getrandom wrapper in `crates/sys`. No
output is ever seeded from QueryPerformanceCounter, a time, a process or
thread id, or a deterministic generator. The user decided the path on
2026-11-30. Points Windows does not document are **to check (probe,
family)** (D573).

**Context.**
- "NtDeviceIoControlFile function (winternl.h)"
  (https://learn.microsoft.com/en-us/windows/win32/api/winternl/nf-winternl-ntdeviceiocontrolfile):
  ten parameters (FileHandle, Event, ApcRoutine, ApcContext,
  IoStatusBlock, IoControlCode, InputBuffer, InputBufferLength,
  OutputBuffer, OutputBufferLength); the event, or else the file object,
  is signalled on completion, and the APC routine gets ApcContext and the
  IoStatusBlock.
- "BCryptGenRandom function (bcrypt.h)"
  (https://learn.microsoft.com/en-us/windows/win32/api/bcrypt/nf-bcrypt-bcryptgenrandom):
  `BCRYPT_USE_SYSTEM_PREFERRED_RNG` (2) needs a NULL `hAlgorithm`;
  `BCRYPT_RNG_USE_ENTROPY_IN_BUFFER` (1) "is ignored in Windows 8 and
  later"; documented statuses STATUS_SUCCESS, STATUS_INVALID_HANDLE,
  STATUS_INVALID_PARAMETER.
- getrandom(2) (https://man7.org/linux/man-pages/man2/getrandom.2.html):
  without flags it reads the urandom source and blocks until it is
  initialized; once initialized, reads of up to 256 bytes return in full
  and are not interrupted by signals; larger reads may return fewer bytes
  or fail with EINTR; at most 33554431 bytes per call; errors EAGAIN,
  EFAULT, EINTR, EINVAL, ENOSYS; Linux 3.17.
- The control codes: `CTL_CODE(FILE_DEVICE_KSEC (0x39), function,
  METHOD_BUFFERED, FILE_ANY_ACCESS)`; `IOCTL_KSEC_RNG` = 0x390004
  (function 1), `IOCTL_KSEC_RNG_REKEY` = 0x390008 (function 2), the
  values the Windows Driver Kit's `ntddksec.h` gives; whether the native
  device answers them is what the probe's `cng` family shows.
- nt-layer already has named device objects (`\Device\Null`,
  `\Device\NamedPipe\`, `NtPath` in `vfs.rs`) and the IoNotify completion
  path that `NtFsControlFile` (syscall 105) uses.

**1. The call.** `NtDeviceIoControlFile`, class `Broker` (it changes no
address space and no thread, like `NtFsControlFile`), ten arguments,
appended after the last syscall number in `crates/nt-types` (152 at slice
1; never renumbered), decoded in `crates/nt-abi` with `NtFsControlFile`'s
shape, handled in `crates/nt-layer`, exported by ntdll with a
`ZwDeviceIoControlFile = NtDeviceIoControlFile` alias; `docs/abi.md`
gains its row. Answers:
- on `\Device\CNG`: item 3;
- on `\Device\Null`, a disk file, a pipe or a console handle, and on an
  invalid or non-file handle: Windows' statuses (**to check (probe,
  cng-other)**; expected `STATUS_INVALID_DEVICE_REQUEST` for a device
  without the code, `STATUS_OBJECT_TYPE_MISMATCH` for a non-file object,
  `STATUS_INVALID_HANDLE`);
- completion: synchronous for every code minwine serves; the event,
  APC and completion port are handled as the IoNotify path handles them
  for `NtFsControlFile`; the IoStatusBlock gets the status and the byte
  count; a bad IoStatusBlock pointer and a bad output pointer get
  Windows' answer (**to check (probe, cng)**).

**2. `\Device\CNG`.** A named device object in nt-layer's namespace (a
new `NtPath` variant), opened by `NtOpenFile` and `NtCreateFile` with
`FILE_OPEN`. It holds no host descriptor (invariant 3). The name's case
rules, a trailing separator, a sub-path, other dispositions, the
access/share/option combinations Windows accepts, whether it has a DOS
name (`\\.\CNG`), and what `NtReadFile`, `NtWriteFile`, `NtFsControlFile`,
`NtQueryObject` (name and type) and `NtQueryVolumeInformationFile`
(`FileFsDeviceInformation`: device type, expected 0x39, and
characteristics) answer are **to check (probe, cng)**. Handles to it are
duplicated, inherited and closed as file handles are.

**3. The codes.**
- `IOCTL_KSEC_RNG`: fills `OutputBufferLength` bytes of the output buffer
  with random bytes and sets the IoStatusBlock's Information to that
  count (**to check (probe, cng)**, with lengths 0, 1, 16, 48, 4096, 65536
  and 1 MiB, and with an input buffer).
- `IOCTL_KSEC_RNG_REKEY`: answered as Windows answers it (**to check
  (probe, cng)**). minwine has no kernel generator to rekey; if Windows
  returns random bytes for it too, so does minwine, from the same source.
- Other `FILE_DEVICE_KSEC` codes: Windows' status for each (**to check
  (probe, cng-sweep)**). A code a later task needs is added with its own
  entry; none returns success without doing its work.
- The handler copies out in chunks of at most 64 KiB through
  `GuestMemory` (a bad guest pointer is an error status or an exception,
  invariant 2), zeroes its scratch chunk after each copy, and never
  allocates a host buffer of the guest's length.

**4. The getrandom wrapper** (`crates/sys`, the only host unsafe):
`fill(buf: &mut [u8]) -> io::Result<()>` calls getrandom with flags 0
(never `GRND_RANDOM`, `GRND_NONBLOCK` or `GRND_INSECURE`), at most
33554431 bytes per call, loops over partial returns and retries EINTR,
and returns any other error. There is no fallback to `/dev/urandom` and
no fallback generator: getrandom (Linux 3.17) is far older than the
io_uring kernels M9 already requires (`docs/plan.md`, D218), and a host
that refuses getrandom (seccomp) makes the IOCTL fail. On failure the IOCTL returns `STATUS_UNSUCCESSFUL` with
Information 0, the bytes already written are overwritten with zeros, and
the runtime logs one line through `Runtime::log`; `BCryptGenRandom`
returns that status.

**5. Failure injection.** nt-layer reaches the wrapper through a small
entropy-source trait. Production uses `sys`; nt-layer's tests inject
sources that return errors, partial fills and EINTR, and check the
statuses, that no partial success is claimed, and the loop. The wrapper's
own loop is tested by injecting the raw call. No test claims that a
statistical test proves cryptographic quality; guest tests check only
that output is not all zero and that two calls differ.

**6. `bcrypt.dll`'s side.** It opens `\Device\CNG` once per process, at
the first `BCryptGenRandom`, with the access, share and options the probe
shows Windows accepts (whether Windows' own bcrypt keeps such a handle
open after the call is **to check (probe, handles)**), stores it with a
compare-and-swap (a racing thread closes its own handle), and keeps it
for the process's life. Each call is one `NtDeviceIoControlFile` (a
buffer above 4 GiB cannot occur: the length is a ULONG). There is no
guest-side DRBG and no buffering of random bytes; a measured workload
that needs one gets its own decision.

**7. `BCryptGenRandom`'s arguments.**
- NULL handle with `BCRYPT_USE_SYSTEM_PREFERRED_RNG`: the device.
- An RNG-class algorithm handle or `BCRYPT_RNG_ALG_HANDLE`, without the
  flag: the device (D570 item 4).
- NULL handle without the flag, a handle with the flag, a non-RNG
  algorithm handle, a hash or key handle: Windows' statuses (**to check
  (probe, rng)**; expected `STATUS_INVALID_HANDLE` or
  `STATUS_INVALID_PARAMETER`).
- `BCRYPT_RNG_USE_ENTROPY_IN_BUFFER`: ignored, as Windows 8 and later
  document; the buffer's previous content is not mixed in. Unknown flag
  bits: Windows' status (**to check (probe, rng)**).
- `cbBuffer` 0 (NULL or not), a NULL buffer with a nonzero length, and a
  length larger than the memory behind the buffer: Windows' answers,
  including whether it checks before writing or faults (**to check
  (probe, rng)**).

**8. Later reuse.** `ProcessPrng` (bcryptprimitives, M11) and
`RtlGenRandom` (advapi32 `SystemFunction036`, post-M9) may use the same
device later. This task does not move them (D195, D568).

**What this rules out.** A private bridge or a runtime shortcut instead of
the device, seeding from time, counters or ids, a guest or host fallback
generator, `/dev/urandom` reads, buffered random bytes in `bcrypt.dll`,
and claiming randomness quality from a statistical test.

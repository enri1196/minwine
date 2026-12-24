# D990. The process instrumentation callback runs at every system call return: ntdll's stubs and raw syscalls

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1192
- **Superseded by:** —

minwine's ntdll exports `NtSetInformationProcess` and
`ZwSetInformationProcess`. The call is syscall 193, a `Broker` call. The NT
layer serves one class, `ProcessInstrumentationCallback` (40), for the
current process only:

- **Setting it.** The information is the callback's address (8 bytes) or
  `{Version, Reserved, Callback}` (16 bytes, `Version` 0). When the NT
  layer accepts it, ntdll keeps the address (`guest-dlls/ntdll/src/icb.rs`).
  Address 0 removes the callback.
- **Where it runs.** From then on, each return from a system call to the
  code that made it goes through the callback, as on Windows:
  - RAX is the status;
  - RCX is the callback's address;
  - R10 is the address the thread would have returned to.

  The callback ends with `jmp r10`.

minwine has two kinds of system call return, and both run the callback:

- **An ntdll stub's return.** This covers every `Nt*` gate call; loader
  and private calls are not system calls on Windows, so they are skipped.
  `stubs::call` hands the status to `icb::after_call`. With a callback set,
  that function returns through a small asm leaf,
  `minwine_instrumentation_return`. R10 points into ntdll, just before the
  stub's own `ret`, as a Windows stub's `ret` after `syscall`.
- **A raw `syscall`'s return** (D953). The exit path in `rawsys.rs` sets
  RCX to the callback and R10 to the address after the `syscall`, on both
  the plain and the trap-flag (`iretq`) exits.
  - The stub call that serves a raw `syscall` does not run the callback a
    second time: `TebBlock.raw_syscall_resume` is non-zero from the raw
    entry to its exit.
  - The exit now clears it, including on the win32k callback path. Before
    this decision it stayed set.

## Other classes and queries

- Another class of `NtSetInformationProcess` is `STATUS_NOT_IMPLEMENTED`.
  A class past the last known one is `STATUS_INVALID_INFO_CLASS`.
- A child process's handle is `STATUS_NOT_SUPPORTED`.
- `NtQueryInformationProcess` of class 40 is `STATUS_INVALID_INFO_CLASS`.

## Why

The PS PC SDK packer calls
`NtSetInformationProcess(-1, ProcessInstrumentationCallback, &cb, 8)`
through a raw `syscall` (runs am95 to am97 under minwine, D986).

## Observed on Windows 26100

Native run 50495258775 of `m11_pspc_ntcalls_probe`
(`docs/m11-evidence/pspc-ntcalls/run-50495258775/`) showed these results:

- the 8-byte and 16-byte forms succeed, and the callback ran on each of
  ten `NtClose` calls;
- clearing it with an 8-byte NULL succeeds, and it then ran on none;
- a 4-byte buffer is `STATUS_DATATYPE_MISALIGNMENT` (0x80000002);
- 8-byte and 16-byte queries are both `STATUS_INVALID_INFO_CLASS`;
- a thread handle is `STATUS_OBJECT_TYPE_MISMATCH`;
- a NULL buffer is `STATUS_ACCESS_VIOLATION`.

## Inferred, not observed

- **The register contract** (R10, RCX, RAX, `jmp r10`) is the one the
  public write-ups of `KiSetupForInstrumentationReturn` describe. The probe
  observed only that the callback runs.
- **The 4-byte case.** The probe's 4-byte buffer was 4-aligned, not
  8-aligned. minwine checks alignment to 8 before the length. Any other
  length is `STATUS_INFO_LENGTH_MISMATCH`.
- **The 16-byte form.** A `Version` other than 0 is
  `STATUS_INVALID_PARAMETER`.
- **What Windows requires to set it.** Windows requires
  `SeDebugPrivilege` to set it for another process, which is not
  supported here.

## Limits

- **Returns not covered.** These do not go through the callback:
  - exception dispatch;
  - `NtContinue` and unwind context restores;
  - user APC delivery (here, an alertable wait's APCs run after the
    callback);
  - a new thread's start;
  - the gate calls other guest DLLs make directly.
- **A nested raw syscall.** A raw `syscall` made from within a raw
  `syscall`'s win32k callback clears the outer one's
  `raw_syscall_resume` at its exit. The outer stub call then runs the
  callback once more.

## Cost

The stub path costs one relaxed atomic load when no callback is set. An
interleaved before/after run of 200,000 raw `ZwClose(NULL)` and
`NtClose(NULL)` calls, three rounds each, showed no change:

| path | before | after |
|---|---|---|
| raw `ZwClose(NULL)` | 603–611 ns | 601–606 ns |
| `NtClose(NULL)` export | 56–58 ns | 55–58 ns |

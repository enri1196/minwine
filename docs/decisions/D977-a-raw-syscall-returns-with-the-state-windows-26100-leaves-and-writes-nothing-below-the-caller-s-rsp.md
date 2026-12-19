# D977. A raw syscall returns with the state Windows 26100 leaves, and writes nothing below the caller's RSP (amends D953, D975)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D978, D982
- **Superseded by:** —

ntdll's `minwine_raw_syscall` (D953) now returns from a guest's raw
`syscall` with the rest of the state that native run 50306002506 of
`m11_rawsys_probe` shows on Windows 26100. D975's RCX, R11 and RFLAGS rules
are unchanged.
- The export runs on a raw-syscall stack of the thread's own, so no byte
  below the caller's RSP is written.
- RDX, R9 and R10 are zero, and R8 holds the caller's RSP.
- XMM0 to XMM5 are zero.
- RAX is the status zero-extended, except for `STATUS_ACCESS_VIOLATION`,
  which is sign-extended.
- A win32k number (bit 12 set) that names no export, issued while
  `user32.dll` is not loaded, is an access violation outside the caller's
  code. If nothing handles it, the process ends with
  `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (0xC000041D).

Any other number that names no export still answers
`STATUS_INVALID_SYSTEM_SERVICE` (D953).

## Evidence: observed and inferred

**Observed.** Native run 50306002506 (Windows Server 2025, build 26100,
`docs/m11-evidence/rawsys/run-50306002506/`) prints one child process per
call. Each row is filled in by a stub of the probe's own:
- 0 bytes changed below RSP for every call;
- RDX "unchanged" (it went in as 0);
- R8 "other";
- R9 zero (it went in as a sentinel);
- R10 zero after the waits, "unchanged" after `ZwClose(NULL)` and number
  0xFFFFFFFF (it went in as 0);
- XMM0 to XMM5 zero (they went in as sentinels);
- RAX's upper half set only for 0xC0000005 (`ZwWaitForSingleObject` with
  a timeout pointer of -10000). It is zero for 0x102, 0xC0000008 and
  0xC000001C.

Number 0xFFFFFFFF without `user32.dll` raised 0xC0000005 "in other code"
(the probe's vectored handler saw it and exited 0xE0000001). With
`user32.dll` loaded, the same number returned 0xC000001C. The earlier run
50302101307 (`docs/m11-evidence/rawsys/run-50302101307/`), whose probe had
no vectored handler, exited 0xC000041D.

**Inferred, not observed:**
- *R8 is the caller's RSP.* The probe classified R8 only as "other".
  Public disassembly of Windows' system call exit loads R8 with the user
  RSP.
- *RDX and R10 are zeroed rather than kept.* Their inputs were 0 in every
  call, so "unchanged" and "zero" cannot be told apart. minwine zeroes
  them.
- *Only `STATUS_ACCESS_VIOLATION` is sign-extended.* It is the only status
  the run shows sign-extended. The kernel returns an exception code from
  its probe handler as a 64-bit value. minwine narrows the rule to that one
  code until another is observed.
- *Why number 0xFFFFFFFF faults.* The inference is that Windows converts
  the thread to a GUI thread on its first win32k call, and the conversion
  calls back to user mode. `KiUserCallbackDispatcher` then reads
  `PEB.KernelCallbackTable`, which is NULL without `user32.dll`. The fault
  address and frame were not observed. minwine faults at address 0 in an
  ntdll frame, `minwine_raw_syscall_callback`, whose handler ends the
  process with 0xC000041D, as run 50302101307 ended.

## Mechanism

- *The raw-syscall stack.* Every thread gets a 64 KiB reservation
  (`TebBlock::RAW_SYSCALL_STACK_SIZE`), committed read-write except for
  its lowest page. Its top is in the TEB block at 0x1918
  (`raw_syscall_stack`), and 0x1920 is the entry's scratch word for the
  resume address (`raw_syscall_resume`). `crates/runtime/src/process.rs`
  makes it with the main thread (`build`) and with every created thread
  (`build_thread`), and frees it with the thread (`free_thread`).
- *The entry's frame.* The entry switches to the raw-syscall stack unless
  RSP is already on it (a nested raw call) or the thread has none. It then
  pushes a machine frame (SS, the caller's RSP, R11, CS, the resume RIP)
  described by `.seh_pushframe`, so the unwinder reaches the caller from
  it.
- *Stack arguments and return.* Stack arguments 5 to 16 are copied from
  the caller's stack, which is only read. The exit sets the registers
  above, restores the flags from R11 with RF clear (D975), moves back to
  the caller's RSP and jumps to RCX.

**Edge cases.** An exception raised inside an export while it runs on the
raw-syscall stack meets frames outside the TEB's stack limits. The
vectored handlers still run first, but frame-based dispatch stops there,
with the record marked `EXCEPTION_STACK_INVALID`, and the exception is
unhandled. A user APC delivered by an alertable raw wait runs on
the 64 KiB raw-syscall stack. Neither is known to matter to a program
today.

## Cost

A raw `ZwClose(NULL)` through the packer's stub shape, in a scratch
program, 200,000 iterations, 3 rounds, 2 runs each, interleaved:
- before: 586 to 591 ns per call;
- after: 574 to 587 ns per call.

That is no measurable change. The whole path is dominated by the SIGSYS
round trip; a direct call of the `NtClose` export costs about 55 ns.

## The PS PC SDK packer

`PsPcSdkAppMgr.exe` still reports 0xE111000D ("Conflicting software
detected!") with this entry in. The cause found so far is not the return
state:
- The packer's fourth raw call names `ZwWaitForKeyedEvent`, found by
  bisecting export names under gdb. minwine's ntdll has no keyed-event
  calls, so the packer's lookup fails and it issues number 0xFFFFFFFF.
- With the name routed to an export that returns
  `STATUS_INVALID_HANDLE`, the packer goes on to three more keyed-event
  calls, and the verdict depends on their statuses.

Those are a next task (new NT calls), not part of this entry. The register
and stack rules here are needed in any case: before them, minwine wrote
about 4 KiB below the caller's RSP and left the export's RDX, R8 to R10
and XMM values in place.

## Tests

`tests/guest-progs/m11_raw_syscall.c` (`state.*`, case `m11_raw_syscall`,
`oracle = no`): a stub fills 0x200 bytes below RSP, gives R9 and XMM0 to
XMM5 sentinels, issues the `syscall` and stores what it returns with. It
covers the four calls of run 50306002506 that return:
`ZwWaitForSingleObject` of the process, of handle -10000, with timeout
pointer -10000, and `ZwClose(NULL)`. The fault of number 0xFFFFFFFF without
`user32.dll` ends the process, so the case does not test it.
`m11_rawsys_probe` under minwine now prints what the native run printed,
except for the lines on ntdll's own stub bytes, which are not minwine's.

## Rules out

- Running the export on the caller's stack below its RSP.
- Leaving an export's scratch registers in RDX, R8 to R10 or XMM0 to XMM5.
- Answering a win32k number without `user32.dll` with
  `STATUS_INVALID_SYSTEM_SERVICE`.

# D975. A raw syscall returns with RCX, R11 and RFLAGS as sysret leaves them (amends D953)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** D977
- **Superseded by:** —

ntdll's `minwine_raw_syscall` (D953) now returns to the instruction after a
guest's `syscall` with RCX holding that instruction's address, and with R11
and RFLAGS holding the flags the `syscall` was issued with, RF clear. This
is the state the CPU's `SYSRET` leaves: it loads RIP from RCX and RFLAGS
from R11. Windows' system call exit returns through `SYSRET` with the
caller's RIP and RFLAGS in those registers. The entry keeps the flags the
SIGSYS handler put in R11, and restores RCX, R11 and RFLAGS (`popfq`)
before its `ret`. Before this entry, RCX and R11 held whatever ntdll's
export left in them (-312 and a stack address, run am34).

## Context

`runtime.dll`, the PS PC SDK packer's runtime (D953, D974), makes four
raw `syscall`s once `preloader.dll` has mapped it. They are
`ZwWaitForSingleObject` of the current process with a zero timeout, of
handle -10000, and with a timeout pointer of -10000, then number
0xFFFFFFFF. minwine answers TIMEOUT, INVALID_HANDLE, ACCESS_VIOLATION and
INVALID_SYSTEM_SERVICE. After each `syscall` the packer's code saves R11,
RAX, RCX and the flags (`pushf`) before anything else
(`docs/m11-evidence/pspc-appmgr/appmgr-trace.txt`, runs am33, am34 and
am36).

## Observed and inferred

What `SYSCALL` and `SYSRET` do with RCX, R11 and RFLAGS is documented
architecture (Intel SDM and AMD APM). That Windows returns from system calls
through `SYSRET` with the caller's RCX and RFLAGS is publicly known from the
kernel's code, not observed in a native run here. That the packer checks
these registers is inferred from its saving them. It still reports
0xE111000D after the probes ("Conflicting software detected!", preloader's
message table) with this change in, so this is necessary for this program
but not enough. See "Not settled".

## Not settled

Two experiments did not change the packer's verdict, and are not part of
this entry:
- leaving 32 KiB of the guest stack below the caller's RSP untouched;
- zeroing RDX and XMM0 to XMM5, and setting R8 to the caller's RSP and R9
  to its RBP on return, a register state recalled from public disassembly
  of Windows' system call exit, not observed.

No NT call is made between the probes and the verdict. The clocks in
`KUSER_SHARED_DATA` are not read, and none of `runtime.dll`'s `rdtsc` sites
run. What the packer compares is not known. A native probe that prints the
registers and statuses of these four calls on Windows would settle it.

## Tests

`tests/guest-progs/m11_raw_syscall.c` (`sysret.*`): a stub sets CF, keeps
the flags, issues the `syscall` and stores RCX, R11 and the flags it
returns with, for `ZwClose(NULL)` and for an unknown number. RCX is the
address after the `syscall`; R11 and the flags match the flags it was
issued with.

# D1219. M11: host code never runs with the program's AC and NT flags (amends D982, D1125, D1190)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1250
- **Superseded by:** —

A gate call takes AC (alignment checks, 0x40000) and NT (0x4000) out of the CPU's
flags if the program has set one of them, and gives them back as it returns. So
does every way from guest code into host Rust code: the return of a callback or of
a thread, and a signal, for AC. On Windows the system call does this
(the CPU's flag mask); minwine's gate is a plain call.

## Why

A program can set both with `popf`. Then:

- **AC:** the first unaligned access of host code raises SIGBUS. Linux does not
  clear AC for the handler, which makes such an access itself, and so on until the signal stack is
  used up and for ever after that. A program that set AC and was suspended hung.
- **NT:** `iretq` faults with it. The 32-bit way out of a gate call with changed
  registers (D1190) is an `iretq` in host code: minwine ended with an access violation of its own.

Both came from an independent review and were confirmed on the release build.

## How

- `gate_entry` keeps the flags in its frame, and tests them. Only if one of the
  two is set does it load clean ones, and set the program's again with `popfq` as the
  last instruction but one, as the stepped twin does for TF (D982). The 32-bit gate
  does the same; with AC on, a far return would read the 32-bit stack unaligned, so it
  leaves by a far jump through an aligned pointer.
- A thread read in a call reports the two (D1106's fixed 0x202 otherwise).
- The epilogue of every entry into guest code tests and cleans.
- The prologue of the signal handlers clears AC. `sigreturn` loads the program's again. It would
  not load NT, which does a handler no harm, so NT stays.
- ntdll's own `iretq` and `iretd` (`NtContinue`, a context set by a thread on itself, a stepped raw
  `syscall`) clear NT first. Those are system calls on Windows. `RtlRestoreContext` shares the code and
  would fault on Windows with NT set (inferred); here it does not.

The direct Vulkan calls (D827, D1169) are not covered: the driver runs with the program's flags, as a
Windows driver's user-mode half does, and a fault there is reported and ends the process.

A context change drops NT: `sigreturn` and `Context32::user_eflags` do not take it. What Windows
reports of the two is asked by `m11_wow64_context_probe`, section `flags`.

## Cost

Medians of 21 interleaved runs, release builds, load average 5 to 6:

| workload | before | after |
|---|---|---|
| nt-query | 128.9 ns | 131.6 ns |
| `NtQueryInformationProcess`, 64-bit | 95.8 ns | 95.6 ns |
| `NtQueryInformationProcess`, 32-bit | 473.9 ns | 462.8 ns |
| event-ping-pong | 159.2 ns | 157.6 ns |
| the same in a 32-bit program | 123.4 ns | 122.3 ns |

**Rejected:** loading clean flags on every call. `popfq` costs tens of cycles, `pushfq` with a test a
few, and almost no program sets either flag.

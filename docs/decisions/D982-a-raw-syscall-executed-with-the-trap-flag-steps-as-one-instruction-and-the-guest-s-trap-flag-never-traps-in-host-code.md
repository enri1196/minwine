# D982. A raw syscall executed with the trap flag steps as one instruction, and the guest's trap flag never traps in host code (amends D953, D977, D981)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1219
- **Superseded by:** —

A raw `syscall` that guest code executes with the trap flag (TF) set
single-steps as one instruction: minwine's raw-syscall path (D953, D977)
runs without TF, the service runs, and the guest gets exactly one
`STATUS_SINGLE_STEP`, at the instruction after the `syscall`
(ExceptionAddress = RIP = syscall + 2), with RAX the service's status and
the flags the `syscall` was issued with. The guest's TF never traps in host
code: a `call` into the gate with TF set runs the call as one step too, the
step reported at the return address with the status in RAX, and a single
step that reaches host code any other way is dropped, reported once, never
a host fault (Invariant 6). An exception that nothing handles in the user
callback of a win32k number without user32.dll (D977) goes to the
unhandled-exception filter before it ends the process.

## What the native run shows (observed)

Native run 50469788426 of `m11_tfsyscall_probe` (Windows Server 2025,
build 26100, `docs/m11-evidence/tfsyscall/run-50469788426/`). A vectored
handler records each single step while the probe's stub runs and sets TF
again while execution is inside the stub:
- `raw.close.null` (ZwClose(NULL) by its number) and `raw.fff` (number
  0xFFF): `mov_eax syscall after ret other`. The step after the `syscall` is
  at the next instruction (`after`) with RAX already the status
  (0xC0000008, 0xC000001C, upper half zero). No step is reported anywhere
  else: none inside the system call.
- `raw.ffffffff` (number 0xFFFFFFFF, no user32.dll): the access violation
  of D977 reached the program's top-level filter (`SetUnhandledExceptionFilter`),
  which printed `unhandled: 0xC0000005` and exited 0xE0000001.
- `stub.close.null` (ntdll's own `ZwClose` called with TF): steps at the
  stub's instructions (+0, +3, +8, +16, +18 the `syscall`), at +20 after
  the `syscall` with the status, then back in the caller.

## What is inferred

- *How Windows does it.* That the kernel's system call exit reports the
  step at the return address is inferred from the step's place; the kernel
  path was not observed.
- *The callback's filter.* With the earlier runs (50302101307: no filter,
  exit 0xC000041D; 50306002506: a vectored handler took it), minwine infers
  that the user callback's frame calls the unhandled-exception filter
  (kernelbase's `UnhandledExceptionFilter`, which calls the program's) and
  ends the process with `STATUS_FATAL_USER_CALLBACK_EXCEPTION` when the
  filter says to execute the handler. Which frame does it on Windows was not
  observed.

## minwine's choices (not Windows behaviour)

- *minwine's own ntdll under a guest single step.* minwine's `Nt*`
  exports are Rust functions, not Windows' stubs (D953), so a caller that
  steps into one steps through minwine's code: the run of
  `stub.close.null` under minwine takes 20 steps in ntdll instead of
  Windows' six. The call into the gate (`gate_entry`, host code) is the
  `syscall` of that path: it steps as one instruction, the step reported at
  the instruction after the `call` with the status in RAX. The call
  completes with its status and the caller gets its step once back in its
  own code, as on Windows. The steps inside ntdll are not Windows' and no
  program is known to depend on them.
- *Any other way into host code* with TF set (a guest function that
  returns into its host caller, a Vulkan direct call, D827) ends the
  guest's single stepping there: the step is dropped and one line is
  logged (`a guest single step reached host code outside the gate`). No
  program is known to step there; a step re-armed after such a call is left
  for one that does.

## How minwine does it

- *Raw `syscall` (`crates/sys` `on_sigsys`).* The SIGSYS handler clears TF
  in the flags the thread resumes with, as the CPU's flag mask does on a
  real `syscall`; R11 keeps the flags the `syscall` was issued with (D975).
  `minwine_raw_syscall` (ntdll) therefore runs without TF.
- *Its return (`guest-dlls/ntdll/src/rawsys.rs`).* Without TF in R11 the
  exit is as before (D977). With TF, it writes the flags (RF clear) into
  its machine frame, `popfq`s them and returns with `iretq` through that
  frame: `popfq` sets TF, and the trap comes after the next instruction,
  `iretq`, at the resume address, before that instruction runs. The single
  step is a real debug trap: the fault handler delivers it as
  `STATUS_SINGLE_STEP` as for any guest step, with the exit's registers. On
  the raw-syscall stack nothing below the caller's RSP is written (D977).
- *The gate (`crates/sys` `gate.rs`, `on_fault`).* A debug trap with
  `si_code` `TRAP_TRACE` at a host address is the guest's TF (host code
  never sets it). The fault handler clears TF there. At `gate_entry` it
  resumes the thread in `gate_entry_stepped`, the same gate entry whose
  return ends in `pushfq; or [rsp], 0x100; popfq; ret`, so the step lands at
  the return address. That writes one word below the return address, which
  the guest's `call` left free (Win64 has no red zone). Both entries come
  from one macro; `gate_entry` is unchanged and nothing is added to its
  path.
- *The win32k callback (`raw_syscall_callback_handler`).* It calls the
  unhandled-exception filter (`except::unhandled_filter`, the filter
  `RtlUserThreadStart`'s frame uses, D79). `EXCEPTION_CONTINUE_EXECUTION`
  continues; anything else logs and ends the process with
  `STATUS_FATAL_USER_CALLBACK_EXCEPTION` (0xC000041D), as before.

## Tests

- `crates/sys` `signals::tests::raw_syscalls`: a raw `syscall` with TF
  enters the dispatch entry without TF and with TF in R11; a `call` into
  the gate with TF set gets one step, at the instruction after the call,
  with the gate's status in RAX; a `ret` into host code with TF set is
  dropped and the call returns. Before the change the first ended in the
  dispatcher with an entry address and the other two killed the test
  process with a SIGTRAP in host code.
- `tests/guest-progs/m11_tfsyscall.c`, case `m11_tfsyscall` (`oracle = no`):
  runs `m11_tfsyscall_probe` and compares it with run 50469788426 line by
  line. The ZwClose number in `raw.close.null`'s sequence is computed over
  the ntdll it runs on (D953; Windows' was 0xF); the `stub.close.null`
  steps are checked only for being in ntdll and ending in the caller with
  the status.

## Cost

A raw `ZwClose(NULL)` through a packer-shaped stub, 200,000 iterations, 3
rounds, 2 runs each, interleaved before/after, on 2026-12-19:
- before: 590 to 608 ns per raw call, 55 to 56 ns per call of the
  `NtClose` export (the gate);
- after: 596 to 601 ns per raw call, 55 to 60 ns per export call.

That is no measurable change: the path without TF gains a bit test and a
branch in ntdll and one register store in the SIGSYS handler, and
`gate_entry` is unchanged.

## Rules out

- Leaving TF set while minwine's raw-syscall path or the gate runs: the
  steps land in minwine's private code on its private stack (the GoWR
  packer's helpers died there with `STATUS_SINGLE_STEP` unhandled) or in
  host code (a host SIGTRAP, exit 0x80000003).
- Reporting the step after `popfq; jmp rcx`-style returns, which put one
  more instruction of minwine's between the service and the step, or after
  the first instruction at the resume address (`iretq` alone), which skips
  the step Windows reports.
- Raising the step in software from ntdll: the hardware trap gives the same
  exception through the one fault path every guest step takes.
- Re-arming the step after every direct host call with a return-address
  trampoline: it needs a per-thread stack of saved return addresses for
  nested calls and calls that never return (`NtContinue`), for no program
  known to need it.

# D1656. M11: the debug registers of a thread work (amends D78, D1106, D1190, D1250, D1326)

- **Status:** active
- **Recorded:** 2027-01-02
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Every guest thread has `Dr0` to `Dr3`, `Dr6` and `Dr7` of its own. A program sets and
reads them with `SetThreadContext` and `GetThreadContext`, for its own thread and any
other of the process, in both widths, and an enabled slot raises
`STATUS_SINGLE_STEP` as the processor's does. Until now a value other than 0 was
`STATUS_NOT_SUPPORTED`. Crimson Desert needs this: it sets an execute breakpoint in
slot 3 of its own thread and goes on from its vectored handler, on many threads.

## The host's side

Each enabled slot is a Linux perf event of type `PERF_TYPE_BREAKPOINT` with `sigtrap`,
on that one thread and for user-mode accesses only (`crates/sys`, `debug_registers`).
The thread gets a `SIGTRAP` with `si_code` `TRAP_PERF`, and the slot's number in
`si_perf_data`. No other thread and no gate call pays for it. Measured on Linux 7.4 with
`perf_event_paranoid` 2, unprivileged:

- an event can be opened for another thread of the process, also while that one runs, and
  nothing arrives after its descriptor is closed;
- an execute breakpoint stops before the instruction, and the kernel sets `RF` in the
  flags. Without `RF` it hits again for ever;
- a write or access breakpoint stops after the instruction, without `RF`;
- an access by the kernel (a system call that fills the watched buffer) raises nothing;
- a data address must be aligned to its length, and an address past user space is
  refused. A thread has four slots, and a fifth is `ENOSPC`;
- two slots that one instruction hits raise one signal;
- with the trap flag set, an instruction that writes to a watched address raises the
  trap flag's signal alone.

**Rules.**

- `Dr7`: the `L` and the `G` bit each enable a slot. Type 00 is execute, 01 write, 11
  access; 10 (I/O) is kept and never fires. Lengths are 1, 2, 8 and 4 for 00, 01, 10 and
  11. The low bits of a data address below its length do not count (Intel SDM volume 3,
  "Debug Registers").
- An address the host cannot watch, a kernel address above all, is kept, reads back and
  never fires.
- A set is whole or nothing. If the host refuses a breakpoint, the registers stay as they
  were, the call is `STATUS_NOT_SUPPORTED`, and the log says why.
- A set of the debug registers alone does not stop the thread it is for. A thread that has
  not started gets its breakpoints when it does, so they can already hit in a DLL's
  `DLL_THREAD_ATTACH`.
- A new thread starts with all six 0.
- A hit in host code, in the gate, while an exception is being delivered or under a lock
  of ntdll's is ignored, never fatal: on Windows that is the kernel's own access or
  ntdll's.

## The guest's side

- The exception has the address of the instruction (execute) or of the one after it
  (data), no parameters, and the six registers in its `CONTEXT`. `Dr6` has the bit of the
  slot, and of each other slot that the same access certainly met.
- ntdll keeps `RF` when it loads a context, in both widths.
- `NtContinue`, `NtContinueEx` and the end of a vectored or frame handler apply the debug
  registers of a context whose flags include them. `RtlRestoreContext` and `longjmp` do
  not.
- An exception that has nothing to do with them makes no gate call for them. The host
  keeps a word in the thread's TEB (`TebBlock.debug_registers`, `docs/abi.md`) that is 1
  while one of the six is not 0. ntdll asks the host only if that word is set or the
  context it goes on with has an address or a `Dr7`.
- There is no new system call: `NtGetContextThread` and `NtSetContextThread` go to the
  host for these registers also when the thread is the calling one.
- A debugger (D1326) sees and sets the registers of a debuggee's threads, and breakpoints
  stop it.

## What is not Windows' observed behaviour

Observed in run 51756426351, for a suspended 32-bit thread: `Dr7` 0x10001 reads back as
it was set, `Dr6` reads 0, and a kernel address is accepted. Documented: the processor's
rules above, and that `SetThreadContext` sets these registers.

Inferred, and asked by `tests/guest-progs/m11_debug_register_probe.c` and its 32-bit twin,
which have not run on Windows yet:

- every value reads back as it was set: reserved bits, `GD`, `LE`, `GE`, upper halves and
  addresses that are not canonical;
- `NtContinue` and the end of a handler apply the registers, and `RtlRestoreContext` does
  not;
- what `Dr6` holds: after a hit the slot's bit alone, in place of older ones; after a step
  with the trap flag `BS` (0x4000), which a later read gives only for a thread that uses
  the registers;
- the trap flag is clear in the context of a hit;
- a breakpoint enabled with `G` alone hits.

## Different from Windows, and left so

- **A host with `kernel.perf_event_paranoid` 3 or more** (Debian's and Ubuntu's kernels
  have such levels), without `perf_event_open` (a container's seccomp filter) or older
  than Linux 5.13 has no breakpoints: `STATUS_NOT_SUPPORTED`, and a log line that names
  the cause. There is no other way to set them yet. A tracer process with `ptrace` would
  be one; it is missing.
- A host debugger that uses the same thread's slots leaves fewer: `STATUS_NOT_SUPPORTED`.
- Two slots of overlapping addresses hit by one access may show one bit in `Dr6`.
- A step with the trap flag over an access that hits shows `BS` alone.
- ntdll and the gate do in user mode what Windows' kernel does for some calls. A watched
  buffer that such a call fills outside ntdll's locks is reported.

Rejected: `ptrace` for all of it (D1106's reasons, and two context switches for a hit);
and single-stepping the program or protecting pages, which costs every thread.

Cases: `m11_debug_registers` and `m11_wow64_debug_registers`, and `m7_selfcheck`, which
asserted the refusal.

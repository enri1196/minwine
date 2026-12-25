# D792. M11: get and set the context of a thread that has not started, syscalls 163 and 164, and the start through RtlRestoreContext (amends D78)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D799, D1106, D1191
- **Superseded by:** —

**Decision.** `GetThreadContext` and `SetThreadContext` now work on a
thread that has not started yet. That means a thread created suspended
and not resumed, or one created but not yet at its start gate. A get
returns the context the thread will start with. A set changes that
context, and the thread starts with it. A thread that already runs guest
code is still `STATUS_NOT_IMPLEMENTED`: stopping a running thread and
reading its registers is out of scope.

Both games hit this. God of War Ragnarok's job threads are created
suspended (start routine 0x141739070). Before resuming them it calls
`GetThreadContext` (flags 0x100003) and `SetThreadContext`:

- it moves RSP down to `(obj[0x40] - size) & ~15`;
- it sets RDI to 0 or to a size;
- it copies data into the gap between the new RSP and the old one.

With the call refused, the game used a zeroed context, and its `memcpy`
wrote to 0xFFFFFFFFFFFF0000 (D790 "Where the game stops"). God of War
(2018) faults the same way, in the same `rep movsb` of vcruntime140's
`memcpy`, with RDI 0xFFFFFFFFFFFF0000 (slice 5 run d1, before this
entry). Under this entry, `m11_start_context` repeats Ragnarok's
sequence and passes.

## The shape: Windows' own calls, with minwine's numbers

The coordinator proposed two new minwine syscalls, 163 and 164. They are
Windows' own `NtGetContextThread` and `NtSetContextThread` instead, as
Broker calls numbered 163 and 164 (`nt_types::syscall`, `docs/abi.md`):

- One call per Windows function, like `NtSuspendThread` (64) and
  `NtResumeThread` (63) before them. A `Minwine*` name would describe the
  same contract under a second name.
- ntdll keeps answering for the calling thread itself (D78). Only another
  thread's handle goes to the broker, which resolves it and checks its
  access rights in one place, as for suspend and resume.
- The decoder reads the whole 1,232-byte `CONTEXT` (`nt_types::abi`'s
  `Context`, a typed `abi_struct!`). The reply writes it back, so no
  layout is coded twice.

`Context::copy_parts` moved from ntdll into `nt_types`. ntdll and the
broker now merge `ContextFlags` parts with the same code.

**A fix on the way.** ntdll's `NtSetContextThread` masked out the debug
part with `flags & !CONTEXT_DEBUG_REGISTERS`. That also cleared
`CONTEXT_AMD64` (0x100000), so `copy_parts` matched no part. A set on the
calling thread therefore changed nothing, and it still reported success.
`Context::without_debug_registers` keeps `CONTEXT_AMD64`; a unit test in
`nt_types` covers it.

## The context a thread starts with

The NT layer keeps it in the thread's state (`start_context`), from the
moment the runtime has built the thread's stack until the thread passes
its start gate:

- **Initial values.** `initial_context` in `crates/runtime/src/spawn.rs`
  sets them before the new handle reaches the guest:
  - RIP is ntdll's `RtlUserThreadStart`;
  - RCX is the start routine, RDX its argument;
  - RSP is 40 bytes below the stack's top: where `enter_guest` enters
    `RtlUserThreadStart` today (its 32-byte home area, then the return
    address);
  - `ContextFlags` is `CONTEXT_FULL | CONTEXT_SEGMENTS`;
  - segments: CS 0x33, SS/DS/ES/GS 0x2B, FS 0x53;
  - EFLAGS 0x202, MXCSR 0x1F80, x87 control word 0x27F, as
    `RtlInitializeContext` gives;
  - every other register zero.
- **A get** (`THREAD_GET_CONTEXT`) copies the parts the caller's
  `ContextFlags` name into the caller's `CONTEXT`. The rest of that
  `CONTEXT` stays as it was, `ContextFlags` included.
- **A set** (`THREAD_SET_CONTEXT`) replaces those parts. A nonzero debug
  register is `STATUS_NOT_SUPPORTED`, as for the calling thread (D78).
  Then the thread is marked to start through the context.
- **Refusals:**
  - a thread that has ended: `STATUS_THREAD_IS_TERMINATING`;
  - a thread that has run, or one without a start context (the main
    thread): `STATUS_NOT_IMPLEMENTED`;
  - a NULL `CONTEXT`: `STATUS_ACCESS_VIOLATION`;
  - one not 16-byte aligned: `STATUS_DATATYPE_MISALIGNMENT`.
- **Races.** "Not started" means not past the start gate (`has_run` is
  false). A thread waiting at a closed gate is not started. Once a resume
  opens the gate, further sets are refused. The thread takes its context
  only after the gate, so no set can be lost.

## The start through RtlRestoreContext

When the start gate opens, `run_thread` asks the NT layer whether the
context was set (`take_start_context`). If it was not, nothing changes.
If it was:

1. The runtime writes the context on the guest stack, 64-byte aligned,
   below the RSP that was given.
2. The thread's `DLL_THREAD_ATTACH` calls and queued APCs run below it:
   `SysCaller`'s stack top can now be moved (`set_stack_top`).
3. The thread enters `ntdll!RtlRestoreContext` with the context's
   address, and that loads every register.

If the context cannot be written there (a bad RSP), the runtime logs it
and the thread ends.

`RtlUserThreadStart` now takes the stack as it finds it. A program may
give any RSP, and Ragnarok gives a 16-byte-aligned one, while the
runtime's own call enters 8 below a boundary. So it saves the entry RSP
in RBP (`.seh_setframe`), aligns RSP down, and calls the start routine
with the usual Win64 alignment. The unwind information still describes
the frame, whatever the `and` drops.

## What is Windows behaviour and what is inferred

- **Documented** (Learn, `GetThreadContext`/`SetThreadContext`):
  - the calls need `THREAD_GET_CONTEXT` and `THREAD_SET_CONTEXT`;
  - `ContextFlags` selects the parts;
  - the thread should be suspended;
  - `CONTEXT` is 16-byte aligned (`winnt.h` declares it
    `DECLSPEC_ALIGN(16)`).
- **Described widely, not observed by minwine.** For a thread created
  suspended, RIP is `RtlUserThreadStart`, RCX the start routine and RDX
  its parameter. Process-hollowing write-ups rely on this for the main
  thread, whose RCX is the entry point and RDX the PEB.
- **Inferred, not observed:**
  - the initial RSP: 40 bytes below StackBase here, so 8 below a 16-byte
    boundary;
  - the flags a get leaves (the caller's, here);
  - `STATUS_DATATYPE_MISALIGNMENT` for a misaligned `CONTEXT`;
  - `STATUS_THREAD_IS_TERMINATING` for a thread that ended;
  - that the thread's loader work (`LdrInitializeThunk`, which receives
    the initial `CONTEXT` and ends in `NtContinue`) runs below the RSP
    that was set.

  These are named from Windows internals descriptions (phnt), not
  measured.
- **What a native run would settle.** `m11_start_context` prints
  "observe" lines for exactly these: the initial RSP modulo 16, its
  distance below the TEB's StackBase, the flags after a get, and what
  `GetThreadContext` returns for a thread that has exited. A run on
  Windows would turn them into checks.

## Tests

- `tests/conformance/m11_start_context` (`m11_start_context.c`,
  self-checking, no display) follows Ragnarok's sequence: create
  suspended, get, move RSP down 0x200, place 64 bytes there, set RDI to
  their address, set, read back, resume. The start routine (an assembly
  stub) sees RDI and the bytes, and runs within a page below the new
  RSP. It also checks that a handle without `THREAD_GET_CONTEXT` is
  refused with `ERROR_ACCESS_DENIED`.
- `nt_types`: `copying_parts_takes_only_the_flagged_registers`.
- `k32_context`, `k32_threads`, `k32_threadfault` and `k32_tlsthreads`
  still pass.

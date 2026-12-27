# D690. Typed guest memory for C++ EH: the vcruntime thread block, consolidation parameters and catch records (amends D168)

- **Status:** active
- **Recorded:** 2026-12-04
- **Milestone:** M9
- **Amended by:** D1460
- **Superseded by:** —

**Decision.** The three layouts D168 describes in prose and that vcruntime
shares across a boundary become `#[repr(C)]` structs in `crt::abi`, one
definition each, which every side uses (D688 rules 5 and 8). The layouts
themselves do not change: every size, offset and store order stays as
D168 and `docs/abi.md` give them. This is the step 7 audit's §D unit 9.

**Where they live.** `crt::abi` is the one crate every side already
depends on: vcruntime-eh (the glue both DLLs link), vcruntime140,
vcruntime140_1 and ntdll. `nt-types` would also reach them, but these are
vcruntime's own structures, and D688 rule 5 puts CRT structures in
`crt::abi`. `crt::cxxeh::chain` takes the catch record's offsets from its
struct.

**The structs, their readers and their writers.**
- **`ThreadExceptionBlock`, 24 bytes:** `current` (0, the current
  exception record), `context` (8, its context) and `chain` (16, the head
  of the catch-record chain).
  - vcruntime140 allocates it per thread in its FLS slot, as a 24-byte heap
    block that a program can see in a heap walk (size asserted, D688 rule 3),
    and frees it in the FLS callback.
  - The glue in both DLLs reads and writes the three fields. vcruntime140_1
    reaches the block through vcruntime140's `__current_exception()`.
  - Programs read `current` and `context` through `__current_exception()`
    and `__current_exception_context()`, which return the addresses of the
    first two fields.
  - The fields stay separate stores in today's order, never a whole-struct
    write (D688 rules 1 and 10).
- **`ConsolidationParams`, 14 u64s (112 bytes):** `ExceptionInformation[0]`
  to `[13]` of the `STATUS_UNWIND_CONSOLIDATE` record, in D168's order:
  callback, tag, record, target, root, funclet, slot, catchable,
  adjectives, state, continuation, image, context, format.
  - Writer: the frame handler's catch step (vcruntime-eh, compiled into
    each DLL). It builds the record on its stack and passes it to
    `RtlUnwindEx`.
  - Readers:
    - **ntdll** (`RtlUnwindEx` hands the record to `RtlRestoreContext`)
      reads only `ExceptionInformation[0]`, the callback. That is Windows'
      rule for any consolidation record, so ntdll uses `ExceptionRecord`
      and not this struct.
    - **The consolidation callback's assembly** reads `root`, at an offset
      computed from the two structs.
    - **The catch steps and the frame handlers of both DLLs** read the
      rest. They first check the tag, so a record from another runtime is
      never read this way.
    - **Program handlers** see the record pass by during the unwind. To
      them it is opaque.
- **`CatchRecord`, 64 bytes:** `next`, `target`, `state`, `record`,
  `previous`, `previous_context`, `status`, `object`, at 0 to 56.
  - It lives in the consolidation callback's frame, at `RSP + 0x20`. The
    callback's frame is now a struct too, so the assembly's offsets come
    from it.
  - The catch step writes the record field by field.
    `crt::cxxeh::chain` links and unlinks records through the block's
    `chain` field.
  - The frame handlers of both DLLs read the chain. A record pushed by one
    DLL's callback is read by the other's handler.

The SDK's `__std_exception_data` (`vcruntime_exception.h`: `_What`,
`_DoFree`, 16 bytes) joins them in `crt::abi` as `StdExceptionData`. It
needs no entry of its own. Its writes keep their two field stores and leave
the seven padding bytes untouched, as today.

**Context.** D688 rule 8 lists D168 as already recording these layouts,
with each naming its struct when that lands. D168's body stays as decided.
This entry adds the struct names and their home. D168's
`__current_exception() + 16` contract is now `ThreadExceptionBlock.chain`.

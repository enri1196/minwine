# D168. Building D165: the consolidation frame, catch records and funclet frames (M8b Task 14)

- **Status:** active
- **Recorded:** 2026-11-04
- **Milestone:** M8b
- **Amended by:** D690, D1460
- **Superseded by:** —

Recorded for the user's review on 2026-11-04 and accepted for the Task 14
checkpoint on 2026-11-04. Its Windows-only items remain open. It makes the implementation
choices D165 left to Task 14, before the code. Sources, as in D165:
Microsoft Learn "x64 exception handling" (the unwind codes
`UWOP_SAVE_NONVOL`, `UWOP_SAVE_XMM128`, `UWOP_ALLOC_LARGE` and
`UWOP_PUSH_MACHFRAME`, `DISPATCHER_CONTEXT`, the language handler,
`RtlUnwindEx`), "x64 ABI conventions" (the callee-saved registers),
"/EH", "Unhandled C++ exceptions", "terminate", "_purecall" and the
declarations of `vcruntime_exception.h` as D165 cites them. No Wine code and
no other runtime's code is a source.

- **The consolidation frame (ntdll).** `RtlRestoreContext` no longer calls a
  `STATUS_UNWIND_CONSOLIDATE` callback directly (D86). It calls an assembly
  stub that copies the target `CONTEXT` into its own frame, writes a machine
  frame (RIP and RSP of the target) above it, and calls the callback with
  RCX = the record. The stub's unwind codes are, in unwind order,
  `UWOP_SAVE_NONVOL` for RBX, RBP, RSI, RDI and R12 to R15 and
  `UWOP_SAVE_XMM128` for XMM6 to XMM15, each pointing at that register's
  field in the copy, then `UWOP_ALLOC_LARGE` and `UWOP_PUSH_MACHFRAME`. A
  walk from inside the callback therefore unwinds this frame straight to the
  target frame with the target's callee-saved registers: the frames between
  the throw and the target, `RtlUnwindEx`'s and the handler's are skipped.
  The frame never returns through its unwind information: the stub keeps its
  real return path in RBX, which the callback preserves (Win64). An rtl unit
  test interprets the same codes over a copy, and the C++ fixtures exercise
  it (every nested exception in a catch block walks through it).
- **Catch records.** The consolidation callback (vcruntime assembly with an
  unwind handler) keeps a 64-byte record in its frame: the next record, the
  target `EstablisherFrame`, the state T, the exception record it handles,
  the previous current exception and context, and a status (active or
  unwound). Records are keyed by the **target frame**, the frame where the
  match was found. That is the parent function, or a catch funclet whose own
  try block matched (a try inside a catch): the continuation then lies in
  the funclet, so the unwind must stop at the funclet's frame. For search and
  unwind, a frame's state is T of the newest record for its
  `EstablisherFrame`, otherwise its IP state.
  - When the funclet returns, the callback unlinks its record and every
    record pushed after it.
  - When an exception leaves the funclet, the callback's unwind handler marks
    the record unwound and restores the previous current exception. It
    destroys the exception object unless the leaving exception is the same
    object (a rethrow).
  - The frame handler, when it unwinds a frame, removes the unwound records
    for that frame after reading T.
  - Before pushing a record, the callback drops every record whose target
    frame is below or equal to the new target: those frames have been
    unwound. This also clears records left by a `__except` or `longjmp`
    that unwound a catch.
- **Catch funclet frames (FH3).** A frame whose function entry starts at a
  handler's `addressOfHandler` is that handler's catch funclet, for try
  block R. Its search considers only the try blocks nested in R's catch
  states (`tryLow > R.tryHigh` and `catchHigh <= R.catchHigh`); the
  enclosing try blocks are searched when the parent frame is reached, with
  T. Unwinding it as a frame passed through stops at R's `tryLow`'s
  `toState`, not at -1: the states below belong to the parent, which is
  unwound when it is reached. A frame whose function entry starts at an
  unwind action is a cleanup funclet: its handler does nothing (an exception
  leaving an action is the guarded caller's, below). The root frame that
  funclets receive in RDX, and that catch objects and actions are relative
  to, is the u64 at the funclet's `EstablisherFrame + dispFrame`. FH4 catch
  funclets with their own FuncInfo4 (`isCatch`) have their own tables, so
  they are frames of their own, with the root frame read through
  `dispFrame` in the same way.
- **The target state of an unwind.** With `EXCEPTION_TARGET_UNWIND` and the
  vcruntime consolidation record, the frame unwinds to the T that record
  carries. With any other record (a `longjmp` or an `__except` into this
  frame), it unwinds to the state of `TargetIp`.
- **The consolidation record.** Code `STATUS_UNWIND_CONSOLIDATE`, 14
  parameters: the callback, a tag (`0x4D57_4548_0000_0003` for FH3, `…04`
  for FH4), the exception record caught (the current exception's, for a
  rethrow), the target frame, the root frame, the funclet, the catch object
  slot (0: none), the CatchableType (0: none), the handler's adjectives, T,
  the FH4 continuation (0: none), the base of the target's image, the
  exception's context, and the format. Only vcruntime reads the private
  parameters. `TargetIp` is the target frame's `ControlPc`.
- **Guarded calls.** Copy constructors, `pmfnUnwind` destructors and unwind
  actions are called through an assembly helper whose frame has a
  vcruntime handler: a C++ exception reaching it in the search phase calls
  terminate (D165); any other exception passes.
- **Continuations.** An FH3 catch funclet's RAX must lie in an executable
  section of the target frame's image; an FH4 funclet must return 0 with
  one continuation listed. Anything else is a fast fail
  (`FAST_FAIL_FATAL_APP_EXIT`, D165).
- **Thread state.** The block of D165 is three u64s: the current exception
  record, its context and the head of the catch-record chain, in that
  order. `__current_exception()` returns the block's address and
  `__current_exception_context()` the second field's. vcruntime140_1
  reaches the chain at `__current_exception() + 16`. This is a layout
  contract between our two DLLs, recorded in `docs/abi.md`, not a private
  export (D166).
- **Not implemented here.** A collided unwind that starts inside an unwind
  action resumes at the frame's previous state, so the actions after the
  one that collided run, but the colliding action's own state is not
  recorded first (D165's "recorded before each action"). Only an SEH
  exception can leave an action (a C++ one terminates), and no fixture or
  program reaches that path. `__std_exception_copy` stores `{NULL, false}`
  when `malloc` fails, and `_purecall` calls ucrtbase's `abort`: both stay
  open until Windows is observed (D165).
- **Imports.** vcruntime140 imports ntdll (`RtlRaiseException`,
  `RtlUnwindEx`, `RtlPcToFileHeader`, the FLS and heap functions) and
  ucrtbase (`terminate`, `abort`, `malloc`, `free`), within D103 and D166.
  vcruntime140_1 imports ntdll's `RtlUnwindEx` and `RtlPcToFileHeader` and
  vcruntime140's `__current_exception` and `__std_terminate`.
- **One glue source.** The DLL side (checked guest reads, the frame
  handler's two phases, the callback's steps, the guarded caller) is
  `guest-dlls/vcruntime140/src/eh.rs` and `ptr.rs`; vcruntime140_1 compiles
  the same files with `#[path]` and its own `state` module (the block
  through `__current_exception`, terminate through `__std_terminate`). Each
  DLL has its own copy of the assembly; nothing private is exported.
- **How the tests observe the end of a process.** The fixtures have no
  MSVC startup code, so an unhandled C++ exception reaches the thread's
  unhandled-exception filter, which the program sets with
  `SetUnhandledExceptionFilter` and which checks the record before any
  destructor ran. `terminate()` calls ucrtbase's `abort()`, which raises
  `SIGABRT` (Learn "terminate", "abort"), so a `SIGABRT` handler installed
  with ucrtbase's `signal` checks the point reached and exits with the
  verdict (D49). A fast fail (bad metadata, an invalid continuation) runs
  no handler and no detach, so it cannot be self-checked; the continuation
  rule is a host test of `crt::cxxeh::frame::continuation`, and a guest
  case would need an exit-code golden, which has no oracle (Wine does not
  fast-fail there).
- **Two compiler facts the fixtures depend on.** An unnamed by-value catch
  parameter has no catch object (dispCatchObj 0), so nothing is copied; a
  direct call of a `noexcept` function cannot throw, so clang drops a try
  block around it, and clang's noexcept is a cleanup that calls
  `__std_terminate`, which runs only when something unwinds. MSVC marks the
  function instead (EHFlags 4, FuncInfo4 0x40), which terminates in the
  search.

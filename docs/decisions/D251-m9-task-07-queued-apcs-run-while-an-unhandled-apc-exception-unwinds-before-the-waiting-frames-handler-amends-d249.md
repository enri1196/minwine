# D251. M9 Task 07: queued APCs run while an unhandled APC exception unwinds, before the waiting frame's handler (amends D249)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D252
- **Superseded by:** —

When an exception an APC does not handle is caught by an `__except` around
the alertable wait, the APCs still queued for that thread run while the
exception unwinds past the APC's dispatch frame: after the raising APC's own
`__finally` blocks and before the waiting frame's `__except` handler, oldest
first, each once. The wait does not return, and a later alertable
`SleepEx(0)` finds nothing and returns 0. This replaces D249's rule that the
APCs still queued stay queued for the next alertable call. The user decided
on 2026-11-10 to follow the native run (D244).

**Windows.** The fifth native run (r5, 2026-11-10, Windows 10.0.26300.9457,
`docs/m9-evidence/task07-r5-caught-windows/`) of `m9_apc --caught` numbered
each step: the outer filter 1, the raising APC's `__finally` 2, the APC
queued after it 3 (it ran once), the `__except` handler 4; `SleepEx(0, TRUE)`
afterwards returned 0. The r4 run had already shown that the remaining APC
ran before the handler and was gone. The run shows the order, not how
Windows produces it.

**The mechanism.** ntdll's delivery loop (D249) calls each routine through a
new assembly frame, `minwine_call_user_apc(routine, argument1, argument2,
argument3)`, whose unwind information names an unwind handler only
(`.seh_handler …, @unwind`), so the search phase passes it by. When an unwind
passes that frame, its handler takes the calling thread's APCs with `Local`
call 87 `MinwineNextUserApc` and calls each through the same frame until the
call returns `STATUS_NO_MORE_ENTRIES`, then returns
`ExceptionContinueSearch`. The M7 unwinder (D77, D86) calls it as it calls
any unwind handler, so the order is the observed one: the routine's frames
are unwound first, then the dispatch frame, then the frames up to the target.
Everything stays in guest code: no new `unsafe` outside `ptr.rs`, no host
frame, no Rust unwinding and no `longjmp`-style host jump (invariant 6, D81).
Taking an APC clears the engine alert and the "APCs queued" mark with the
last one (D245, D247), so nothing is left pending.

**Choices not observed on Windows.**

- Any unwind that passes the dispatch frame delivers the remaining APCs: a
  C++ exception caught outside the wait, `longjmp`, an exit unwind.
- The thread alert of `NtAlertThread` (D246) is neither consulted nor taken
  by this delivery.
- A remaining APC that raises in turn is dispatched from where it runs; if it
  is caught outside the wait, its own dispatch frame delivers the rest as it
  unwinds, and the first unwind goes on as a collided unwind (D77).
- With no handler in any frame, `RtlUserThreadStart`'s handler ends the
  process from the search phase (D79, D84): nothing is unwound, so the
  remaining APCs do not run. Whether Windows runs them before the process ends
  is recorded by the diagnostic `m9_apc --unhandled-remaining` case
  (`m9_apc_unhandled_remaining`, which asserts only the exit code
  0xE0424200); this entry decides nothing about it.

**Not changed.** Delivery without an exception: the stub's loop runs the
APCs as before (D249). The runtime and call 87's ABI. Thread-start delivery
through the callback bridge (D245; no guest frame exists there). The bridge
contract (D230, D232) is not amended.

**Rules out.** Leaving the remaining APCs queued after a caught APC exception
(D249's rule); running them before the raising APC's `__finally` blocks or
after the waiting frame's handler; running them from the runtime when the
exception is raised.

Evidence and the execution record are in the Task 07 record in
`docs/m9-implementation-tasks.md`.

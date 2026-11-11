# D252. M9 Task 07: queued APCs run before an unhandled exception ends the process, while their dispatch frame is on the stack (amends D251)

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

When an exception an APC does not handle reaches the thread's start with no
filter continuing it, and an APC dispatch frame of that thread is still on
the stack, the APCs queued for the thread run before the process ends: oldest
first, each once, each in its own dispatch frame. This replaces D251's
statement that, with no handler in any frame, the remaining APCs do not run.
D84 stands: nothing is unwound, so no `__finally` block runs.

**Windows.** The sixth native run (r6, 2026-11-10, Windows 10.0.26300.9457,
`docs/m9-evidence/task07-r6-unhandled-remaining-windows/`) of
`m9_apc --unhandled-remaining` printed `remaining ran`, the APC queued after
the raising one, before the process ended with 0xE0424200. Before this
decision minwine printed only the raising line, because the process ended
from the search phase with the remaining APC still queued (D84, D251).

**The mechanism.** ntdll counts the APC dispatch frames on each guest
thread's stack with the private `Local` call 88 `MinwineUserApcFrame(Action)`
(argc 1; 1 enters, 0 leaves, 2 asks): the delivery loop enters when it starts
and leaves when it ends, or in the frame's unwind handler when an unwind ends
it (D251). The count is kept per host thread by the runtime. The thread-start
handler (`RtlUserThreadStart`'s, D79, D84) first lets the process's filter
decide, as before. If the filter does not continue execution and the count is
non-zero, the handler runs the queued APCs through the same delivery loop,
then logs the exception and ends the process. The APCs run on top of the
faulting stack, as the handler already calls the filter there; no frame is
unwound.

**Scope.** Only a thread with a dispatch frame on its stack runs the queued
APCs at this point. A fault on a plain thread (no APC in progress) with APCs
queued for it changes nothing: they are not run. Thread-start delivery through
the callback bridge (D245) has no guest frame, so it keeps the bridge and its
unhandled case ends the process as before.

**Choices not observed on Windows.**

- The APCs run after the process's unhandled exception filter declines and
  before the exception is logged. Windows' order between the filter and the
  APCs is unknown.
- Nothing is unwound, so the raising APC's own `__finally` blocks do not run
  before the APCs, as D84 requires. Windows might unwind first; the
  diagnostic case shows only that the APC runs before the process ends.
- A remaining APC that raises unhandled in turn ends its own search in the
  same handler: the rest run from the nested call, and the process ends.

**Rules out.** Running queued APCs for an unhandled exception on a thread
outside a delivery loop; unwinding (and so running `__finally` blocks) before
the process ends; running the APCs from the runtime when the exception is
raised (invariant 6 and D249 still hold).

**Checks.** The host tests cover the counter (`runtime`,
`user_apc_frames_count_the_dispatch_frames_on_the_stack`), the decoder
(`nt-abi`) and the call's number and class (`nt-types`). The guest run of
`m9_apc --unhandled-remaining` under minwine prints `remaining ran` and exits
with 0xE0424200, as the native run did; `m9_apc`, `m9_apc_caught` and
`m9_apc_unhandled` are unchanged (their conformance cases and
`m9-check --profile no-display` pass).

Evidence and the execution record are in the Task 07 record in
`docs/m9-implementation-tasks.md`.

# D249. M9 Task 07: an exception an APC does not handle reaches the frame that made the alertable wait

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D251
- **Superseded by:** —

Recorded 2026-11-10 before implementation; the user decided the fix on
2026-11-10. A user APC delivered by an alertable wait, an alertable
`NtDelayExecution` or `NtTestAlert` is called by ntdll, in guest code, after
the gate call that ended the wait has returned, not by the runtime through the
callback bridge. Only guest frames then lie between the APC and the code that
made the wait, so the M7 dispatcher (D77, D86) walks from the APC into the
waiting caller's frames: an exception the APC does not handle reaches an
`__except` around `SleepEx`, `WaitFor*Ex` or `SignalObjectAndWait`, the wait
does not return, and the thread goes on in that handler. This replaces D245's
"Exceptions" paragraph and the part of its "Delivery" paragraph that runs the
routine through the bridge at those three delivery points.

**Windows.** The kernel ends the system call with `STATUS_USER_APC` and
returns to user mode in `KiUserApcDispatcher` with the interrupted context
saved on the thread's stack; the dispatcher calls the routine there, and its
unwind data leads into the interrupted frame, so the exception dispatcher
searches the waiting caller's frames after the APC's own. This entry keeps that
structure: the gate call ends (the "kernel" part), and ntdll calls the
routines on the same stack before its stub returns.

**The mechanism.**

- An alertable wait or delay that the engine alert ends, with no
  `NtAlertThread` alert set and APCs queued, returns `STATUS_USER_APC` from the
  gate with the APCs still queued; with none queued it returns
  `STATUS_ALERTED` (D245, D246). `NtTestAlert` with no alert set returns
  `STATUS_SUCCESS` from the gate, its APCs still queued (D248).
- ntdll's stubs for `NtWaitForSingleObject`, `NtWaitForMultipleObjects`,
  `NtSignalAndWaitForSingleObject` and `NtDelayExecution` (on
  `STATUS_USER_APC`), and for `NtTestAlert` (on `STATUS_SUCCESS`), then take
  the calling thread's APCs one at a time, oldest first, with a new private
  `Local` call **87 `MinwineNextUserApc(Apc)`** (argc 1), and call
  `ApcRoutine(ApcArgument1, ApcArgument2, ApcArgument3)` for each, until the
  call reports none left; then the stub returns its status. `Apc` points to
  32 bytes: routine, then the three arguments. The call returns
  `STATUS_SUCCESS` with the record written, or `STATUS_NO_MORE_ENTRIES` with
  nothing taken; an unwritable `Apc` gives `STATUS_ACCESS_VIOLATION` and takes
  nothing. It takes the APC under the same locks as before (D245, D247), so
  the engine alert and the "APCs queued" mark stay pending while more are
  queued.
- The frames between an APC and its waiting caller are the routine, kernelbase's
  `QueueUserAPC` dispatcher, ntdll's delivery loop and stub, and kernelbase's
  wait function: all guest code with unwind tables (D81, D86). The loop holds
  nothing across the call (the D81 rule). The dispatch runs the search phase
  first (the outer filter sees the APC's exception record and context), then
  `RtlUnwindEx` runs the `__finally` blocks inside the APC, then the
  `__except` block runs. No host frame is on the guest stack, so nothing is
  unwound through Rust or host frames, and no `longjmp`-style host jump is
  made (invariant 6, D81).
- The APCs still queued when an exception leaves the loop stay queued: the
  wait that ran the raising APC does not run them. The engine alert stays
  pending, so the next alertable call, or `NtTestAlert`, delivers them at once
  (Windows: a raising APC abandons `KiUserApcDispatcher`'s `NtContinue`, which
  would have delivered the next one).
- With no handler in any frame, the walk reaches `RtlUserThreadStart`'s
  handler (D79, D84): the unhandled-exception filters run and the process ends
  with the exception code, as for any unhandled exception in that thread. The
  `m9_apc_unhandled` case keeps its exit code.
- Nesting: an alertable wait inside an APC runs the remaining APCs inside it,
  as before, now bounded by the guest stack as on Windows instead of the
  bridge's 16 levels (D52). `ExitThread` or `ExitProcess` in a routine is an
  ordinary gate exit from guest code.

**Not changed.** Thread-start delivery (D245, the third delivery point) still
runs through the bridge, before the start routine: no guest frame of the thread
exists there, so an exception the APC does not handle still ends the process at
the bridge's host boundary with its code (D79). The callback bridge's contract
(D230, D232) is unchanged, so neither entry is amended. The queue, the wake,
the order (D247), the thread alert (D246, D248), teardown and the routine's
image rule (D245, kept by D250) are unchanged. Delivery stays on the target
thread only: `MinwineNextUserApc` takes only the calling thread's APCs.

**Rules out.** Running an APC at an alertable wait from host code inside the
gate call; catching the exception at a guest trampoline and re-raising it from
the waiting frame (the outer filter would see another context, and the APC's
`__finally` blocks would run before the outer filter); unwinding a guest
exception through host or Rust frames.

Evidence is in the Task 07 execution record in
`docs/m9-implementation-tasks.md`.

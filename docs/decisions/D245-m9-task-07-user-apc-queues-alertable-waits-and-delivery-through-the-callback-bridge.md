# D245. M9 Task 07: user APC queues, alertable waits and delivery through the callback bridge

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** D246, D247, D249, D250, D349, D828
- **Superseded by:** —

Recorded 2026-11-10 before implementation. A user APC is a typed entry in a
FIFO queue on its target Windows thread's NT-layer `ThreadObject`. It runs
only on that thread, only at three delivery points (an alertable NT wait that
the APC ends, an alertable `NtDelayExecution`, and the thread's start), one at
a time in queue order, through the Task 03 callback bridge (D230, D232). A
wait that ran APCs returns `STATUS_USER_APC`, which kernelbase reports as
`WAIT_IO_COMPLETION`. The wake is the Task 06 engine alert channel (D243); the
`NtAlertThreadByThreadId` futex word is not touched.

**Queue and wake.**

- An entry is `UserApc { routine, context, argument1, argument2 }`: four
  guest values, never a host callable. It is checked only when it runs: the
  bridge binds it to the calling thread and runs it on that thread's guest
  stack.
- Queueing and dequeueing hold the thread's state lock and update the engine's
  alert bit for that thread in the same step (lock order: NT layer, thread
  state, engine). So the bit is pending exactly while the queue is non-empty
  and no alertable wait has yet been ended by it: an APC queued during a
  delivery is never lost, and a delivery never leaves a stale alert behind.
- Producers: `NtQueueApcThread` and a typed NT-layer call that queues by thread
  id, for the timer (Task 08) and completion-routine (Tasks 11, 12) producers.
  A producer only queues; a reactor, SDL or other host thread never runs the
  routine.

**`NtQueueApcThread(ThreadHandle, ApcRoutine, ApcArgument1, ApcArgument2,
ApcArgument3)`** is appended as `Local` call 84 (argc 5): the runtime owns the
module table the routine is checked against, the NT layer owns the thread.
The handle needs `THREAD_SET_CONTEXT` (`-2` is the caller); a bad handle,
another object type or missing access give `STATUS_INVALID_HANDLE`,
`STATUS_OBJECT_TYPE_MISMATCH` and `STATUS_ACCESS_DENIED`. A thread that has
exited or is exiting gives `STATUS_UNSUCCESSFUL`, which Win32 reports as
`ERROR_GEN_FAILURE`, as the
[QueueUserAPC](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-queueuserapc)
documentation says. The routine must lie in a loaded, non-synthetic PE image;
that image is pinned for the process's lifetime when the APC is queued (the
D232 registration contract, which also keeps the code mapped until the APC
runs). A routine outside every image (JIT code, a heap) gives
`STATUS_NOT_SUPPORTED`: D232 leaves such code to a later owned-code lease, and
failing at the call is visible where a later failure would not be. Windows
accepts any address there.

**`QueueUserAPC(pfnAPC, hThread, dwData)`** queues kernelbase's own dispatcher
as the routine, with `pfnAPC` and `dwData` as its arguments and a third
argument reserved for the activation context (zero until Task 20). The
dispatcher calls `pfnAPC(dwData)`. This is the structure Windows uses
(kernelbase passes ntdll's `RtlDispatchAPC`), so `pfnAPC` is data: it may be
any guest address, and its module is not pinned, as on Windows, where an APC
into a DLL unloaded meanwhile faults.

**Delivery points**, all on the target thread and nowhere else:

1. `NtWaitForSingleObject`, `NtWaitForMultipleObjects` and
   `NtSignalAndWaitForSingleObject` with `Alertable` set, when the engine ends
   the wait with `Alerted`. The flag is now decoded and passed to the engine.
2. `NtDelayExecution` with `Alertable` set: an engine wait with no objects,
   alertable, with the delay as its timeout (`SleepEx(0, TRUE)` runs pending
   APCs and otherwise yields). The non-alertable delay keeps its sleep.
3. The thread's start, after `DLL_THREAD_ATTACH` and before the start routine:
   "If an application queues an APC before the thread begins running, the
   thread begins by calling the APC function" (QueueUserAPC documentation).

A non-alertable wait never runs an APC and never ends because of one.

**Delivery.** The thread dequeues one APC, runs it, then the next, including
APCs queued while the previous one ran, until the queue is empty, then the
call returns `STATUS_USER_APC` (FIFO, "the thread handles all pending APCs in
first in, first out (FIFO) order", QueueUserAPC documentation). A routine that
itself waits alertably runs the remaining APCs there, nested ("If you perform
an alertable wait inside an APC, it will recursively dispatch the APCs"). The
routine runs through the bridge: a `CallbackContext` bound to the calling
thread's `Current`, on its guest stack below the waiting caller's frame, with
the gate's preservation of RSI, RDI and XMM6 to XMM15 (D230). Binding needs no
loader lock when the image is already pinned, which every queued routine's is;
otherwise it takes the D232 path. `ExitThread` or `ExitProcess` inside a
routine ends the thread or the process as from any callback. Nesting is
bounded by the bridge's 16 levels (D52); a delivery past it is logged and that
APC is lost, where Windows is bounded only by the stack.

**Precedence.** An object that satisfies the wait when it starts wins over a
pending APC, and a wait the engine satisfies first leaves the APC queued for
the next alertable wait (D243; the order of the NT kernel's
`TestForAlertPending`). Microsoft's documentation does not state this order:
it says only that a wait "satisfied before the APC is queued" leaves the APC
for the next alertable wait
([Asynchronous procedure calls](https://learn.microsoft.com/en-us/windows/win32/sync/asynchronous-procedure-calls)).
The order is therefore unverified on native Windows until the deferred native
run of the Task 07 fixture (D244).

**Exceptions.** An exception raised in a routine is dispatched on the guest
stack. A handler in the routine's own frames handles it and the routine goes
on. An unhandled one reaches the bridge's host boundary and ends the process
with its code (D79, D230). On Windows the APC dispatcher's unwind data leads
into the interrupted frames, so an `__except` around the alertable wait could
catch it; here it cannot. Programs that rely on that are not supported by this
entry.

**Teardown.** When a thread exits (`NtTerminateThread` of itself, the other
threads at `NtTerminateProcess(NULL)`, a thread killed before it ran), its
queue is emptied and its pending alert taken under the same locks: those APCs
are never called ("the APCs in its APC queue are lost"), and later queueing
gives `STATUS_UNSUCCESSFUL`.

**Not in this entry.** `NtQueueApcThreadEx` (reserve objects), special user
APCs (`QueueUserAPC2`), `NtAlertThread`, `NtAlertResumeThread` and
`NtTestAlert` stay unexported. Without `NtAlertThread`, an alerted wait whose
queue is empty cannot happen; it would return `STATUS_ALERTED`. The ledger's
`wontfix` targets for the APC rows stay as they are until the user confirms
the reopening (`docs/m9-validation-matrix.md` §5, Task 47).

**Rules out.** Running a user APC on any thread but its target, at a
non-alertable wait, or after its thread exited; storing a routine as a host
function pointer; waking an APC wait through the alert-by-thread-id futex.

Evidence is in the Task 07 execution record in
`docs/m9-implementation-tasks.md`.

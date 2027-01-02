# D1106. M11: suspend, terminate, and get and set the context of a running thread (amends D72, D75, D78, D270, D792, D830)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1154, D1190, D1192, D1194, D1218, D1656
- **Superseded by:** —

**Decision.** `NtSuspendThread`, `NtTerminateThread`, `NtGetContextThread` and
`NtSetContextThread` work on every thread of the process, running or not. The signal that
parks threads at the process's exit (`SIGRTMIN`, D72) also stops, ends and captures one
thread. A thread is never stopped while it runs host code: it finishes its call and stops
before its next guest instruction.

The user approved the work on 2026-12-24, against plan §1's earlier non-goal, and agreed
three points of its design the same day:

1. the signal, with a thread never frozen in host code;
2. the Vulkan commands that wait for the GPU go back through the gate, so that
   `GetThreadContext` never waits for the GPU;
3. the loader lock is released when its owner is terminated.

The no-stop depth and the rule "an exit always ends", below, were proposed by the
implementation and reviewed by the coordinator.

## Why a signal, and why not in host code

Host code may hold a lock (the allocator, the object table, the wait engine, the driver)
that the suspending thread needs next. Every kernel mechanism, ptrace included, stops a
thread wherever it is. Only code that runs in the thread itself can decline, so the
handler decides:

- **in guest code:** it stops there, in a futex wait on the signal stack;
- **in host code:** it answers at once and gives the guest registers of the call, which
  the gate saved. The thread stops at the gate's exit;
- **in the gate's or the entry's assembly:** it answers "again", and the caller repeats
  the signal.

ptrace was rejected: a thread cannot trace its own thread group, so it needs a second
process, it would shut out debuggers, and it depends on Yama.

Every call into the gate stores six more registers (RBX, RBP, R12 to R15) for this.

## What programs see

- **Suspend** returns when the thread has stopped, or cannot run another guest
  instruction. Windows only queues the request, and `GetThreadContext` is what makes
  sure of it (Raymond Chen, 2015-02-05).
- **Documented:** the count and its maximum of 127; no DLL detach for a terminated
  thread; its stack freed; its critical sections stay held.
- **Observed** (D270): a suspended thread gives up its completion port's active slot.
  Its waits leave their queues too, so it takes no signal; that is documented for
  `PulseEvent` and inferred otherwise.
- **Get** on a thread in a call gives the call's registers. Volatile ones are 0.
- **Set** on one takes effect as the call returns and does not end its wait [inferred].
  All registers given are honoured, volatile ones too [inferred].
- **Terminate** ends a thread at once in guest code, in a wait, a sleep or a socket call.
  Its mutexes are abandoned, its windows go without messages, and the last thread's end
  is the process's. A second terminate before it left succeeds and changes nothing
  [inferred].
- **An ended thread:** suspend and terminate answer `STATUS_THREAD_IS_TERMINATING`, as
  before; get and set `STATUS_UNSUCCESSFUL` (D799).
- RIP outside the guest range is `STATUS_INVALID_PARAMETER` [inferred].

## Locks a stopped or ended thread may hold

- **The program's** stay held, as on Windows.
- **The loader lock** is given back at every depth. Windows leaves it orphaned
  [inferred], and every later load hangs.
- **minwine's own spin locks in guest DLLs:** the no-stop depth. A thread counts itself in
  its TEB before it takes one. The handler then only notes the stop, and the unlock
  carries it out. A waiter has a node of the wait table on its stack, so it counts itself
  as not to be ended until the node is unlinked; a wake-up it was given and will not use
  goes to the next waiter.
- A critical section's waiter that is ended stays counted in `LockCount`.
  `RtlTryEnterCriticalSection` therefore takes a wake-up token nobody took.

## An exit always ends

`RtlExitUserProcess` takes the loader lock, the PEB lock and the process heap's before it
ends the other threads (D72), so an orphan would hang it. It now tries each instead of
waiting. A free lock is taken at the first try, as before. Otherwise it looks at the owner:

- it runs: the exit goes on trying, for as long as it takes, as before;
- it has ended: the exit ends the other threads and the process with the requested code,
  without the DLLs' detach calls, whose data the lock may have left half-changed;
- it stays suspended for 100 tries a millisecond apart, or no thread is named: the same.
  Skipping the detach here is minwine's choice.

Once the other threads have ended, waiting for a critical section or a heap lock ends the
process with the exit's code, as Windows does since Vista (Raymond Chen, 2010-01-22; not a
contract).

## Vulkan

This changes D830 for `vkWaitForFences`, `vkWaitSemaphores` and its KHR alias,
`vkQueueWaitIdle`, `vkDeviceWaitIdle`, `vkGetQueryPoolResults` and `vkAntiLagUpdateAMD`:
they take the gate. The other direct commands stay direct, and a stop waits until the
driver returns.

## Cost

Medians of 25 interleaved runs of the benchmark programs, release builds, load average 1.5
to 1.9, run by a script and not by `cargo xtask bench`, on the tree before the other areas of
the kernel32 work were merged:

| workload | before | after |
|---|---|---|
| nt-query | 129.2 ns | 130.7 ns |
| file-read-4k | 234.3 ns | 237.6 ns |
| event-ping-pong | 165.6 ns | 163.6 ns |
| wait-signalled | 4.1 ns | 4.0 ns |
| critical-section-contention | 31.5 ns | 31.4 ns |
| srw-contention | 29.0 ns | 28.3 ns |
| heap-contention | 46.0 ns | 45.0 ns |
| vk-set-viewport | 8.1 ns | 8.2 ns |
| `vkWaitForFences`, signalled fence | 233.8 ns | 325.6 ns |

A gate call costs 1.5 to 3 ns more. A suspend, get and resume of a thread that allocates
takes 7.4 µs (10^6 rounds). No game's frame time was measured.

**Rejected:** the exit's check written out inside the critical section's wait loop. It made
critical-section-contention 24 to 34% slower in three runs (39.6 ns against 31.0 in the
last). With the call that
ends the process out of line the difference is gone.

## Not supported

- Threads of other processes (`STATUS_NOT_SUPPORTED`, D278), nonzero debug registers, AVX
  state.
- An end takes effect only when the call returns in a driver call, `CreateProcess`, a wait
  for the loader lock, `getaddrinfo` and `getnameinfo`.
- A thread inside a raw `syscall` (D977) shows the RSP of its raw-syscall stack.
- A waiter ended between its wake-up and its next try at an SRW lock can lose that wake-up.

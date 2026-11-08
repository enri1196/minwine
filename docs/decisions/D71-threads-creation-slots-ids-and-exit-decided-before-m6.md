# D71. Threads: creation, slots, ids and exit (decided before M6)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Answered by the user. Thread creation is split as plan §2 principle 2 says: the address space and host threads belong to the runtime, while ids, handles and slots belong to the broker (D65).

- **Creating a thread.**
  - `NtCreateThreadEx` is a `Local` call. The runtime validates it, then makes a new private `Broker` call, `MinwineCreateThread`, appended to the syscall table.
  - The broker allocates the next thread id (16, 20, ...), the lowest free slot with both counters reset to `FRESH_SEQ`, a waitable thread object and a handle with the requested access. It starts the slot's worker and returns the id, the slot and the handle. Past the slot ceiling (D64), or a lower limit M9 sets, the call fails with `STATUS_INSUFFICIENT_RESOURCES`.
  - The runtime then builds the TEB (`ClientId`), a guest stack sized from the call or the PE header with a guard page, a host gate stack, an alternate signal stack and a `RingGateway` on the slot. It spawns the host thread, which sets GS and runs ntdll's thread start: static TLS, `DLL_THREAD_ATTACH` and TLS callbacks under the loader lock (D73), then the start routine.
- **`CREATE_SUSPENDED`** is a start gate: the new thread waits on an engine event before entering guest code, and `NtResumeThread` of a thread that has never run opens it. Suspending or resuming a running thread stays `STATUS_NOT_IMPLEMENTED` (plan §1).
- **Thread exit** (`RtlExitUserThread`, or the start routine returning):
  1. `DLL_THREAD_DETACH` and the TLS callbacks run, under the loader lock.
  2. The thread's TLS blocks are freed.
  3. `NtTerminateThread(current, code)`: the broker records the code, signals the thread object, abandons the thread's mutexes and retires the slot.
  4. The host thread frees the guest stack from its host stack.

  `NtTerminateThread` of any other thread is `STATUS_NOT_IMPLEMENTED`. The last thread to exit ends the process with its code, as on Windows.
- **Slot reuse.** Slots are reused lowest first, with their counters reset when the slot is reassigned. A stale thread writing to a reused slot is a protocol violation, so it fails closed (D66).

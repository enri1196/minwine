# D1427. M11: ntdll's pool, timers, waits and threads hold under threads and bad pointers

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1428, D1430
- **Superseded by:** —

**Decision.** The thread pool, timer queues, registered waits, user threads, stacks and processes, event tracing and debug texts of ntdll.dll take and give typed pointers, handles, callbacks and statuses. It is the third of eight groups of ntdll (D1425 to D1432). It amends D75, D1277, D1400 and D1416.

**A rule for the whole of ntdll.** Under one of ntdll's own locks no heap memory is taken or given back, no NT call is made and nothing of the program's is read, written or called. What is needed is copied before, what is answered is given after. Exceptions that stay:
- *a heap's own lock*: the heap asks for and gives back its memory under it;
- *the loader's lock*: `DllMain` and the loads run under it, as on Windows;
- *the pool's lock*: a sleeping worker is woken under it, by the one call that wakes a thread. It takes no lock that a program can hold.

`resource.rs`, `functable.rs`, `trees.rs` and `debuginfo.rs` still have locks of their own that nobody has checked against the rule. Their groups (D1428, D1430, D1431) do that.

**What was wrong.** Each was shown on the DLL before, in both widths unless it says otherwise:
- *A pool that is closed* was freed while objects still used it. Work posted after that, or an object closed after it, wrote into freed memory.
- *A thread that holds the process heap* (`HeapLock`) and sets a timer, arms a wait or posts work could wait for ever for a thread of the pool, and that one for the heap.
- *A wait object* that two threads arm at once could take two places. One stayed armed after the wait was closed, and its callback ran on freed memory.
- *A wait that is armed again* could lose a signal. If it was armed again for the same event, a signal that the wait thread had taken was told to nobody. If it was disarmed first, that signal could end the new wait, and the next signal was not heard. Replacing is one step now, and what a wait thread finds out counts for the arming that it looked at.
- *A timer that deletes itself* while another thread deletes its queue was finished twice.
- *Each timer queue* with `WT_EXECUTEINTIMERTHREAD` left a pool and a thread for ever.
- *A bad pointer* for the place of a pool, work, group, timer, queue, registered wait or user stack left what had been made.
- *32 bits:* `RtlCreateUserThread` wrote 16 bytes over the caller's 8-byte `CLIENT_ID`, with a wrong thread id in it, or failed with 0x80000002.
- *Answers* unlike Windows': see below.

**A closed pool.** On Windows callbacks that are queued when the pool is closed, and those posted later, do not run. A wait for them returns if it cancels, and otherwise never. Here they do not run either, but every wait ends: standing for ever helps no program. `m11_ntdll_pool own` checks that part, since Windows does not pass it. Before, minwine ran them, and `m9_pool_races` expected it; that program passes on Windows now (run A33).

**Answers as native runs A31 to A33 show them** (`docs/m11-evidence/typed/`):
- *Raised:* 0xC000000D for NULL as an object, callback or place, for an unknown flag of an environment and for a negative number of threads. The functions for a pool's priority and stack sizes answer it. A NULL wait object is an access violation.
- *Pools:* a maximum that is raised starts threads for the work queued; a minimum may lie above the maximum; an unknown priority is refused; a new pool tells the image's stack sizes; a new thread takes the pool's base priority and a running one keeps its own.
- *Callback instances:* each action at the return can be asked for once, and NULL is refused. An action that fails raises 0xC000070B to 0xC000070E in the pool's thread, which ends a program that does not handle it. `CallbackMayRunLong` is asked once, and not at all if the environment said that the callback runs long.
- *Waits:* an object that is signaled already ends a wait whose time is 0. An object that no pool can wait for (mutex, section, token, key, directory, symbolic link, completion port, keyed event, a closed handle) raises 0xC000070A.
- *Timers and registered waits:* a second deletion raises 0xC000000D; an update of a deleted timer succeeds without effect.
- *Threads, stacks:* the handle is written before the ids; the size of a stack is rounded as Windows does it.
- *Tracing:* a provider's traits are set once. D1416 took the 0x1F of a second time for a wrong group.

**Different from Windows, and left so.**
- A second deletion of a timer, or of a wait, by its own callback: Windows ends the process, or the first deletion never returns. Here one of the two raises, and it may be the other one.
- A wait object whose time cannot be read is stuck on Windows; here it stays as it was.
- `RtlCreateUserStack` commits all but the lowest page and has no guard page (D795). For impossible sizes it answers 0xC0000017 in two cases where Windows says 0xC000000D.
- An environment's activation context and race DLL are not looked at.
- nt-layer, not ntdll: a delay of 0 answers 0 and not 0x40000024, a thread made with an event for its process 0xC0000002 and not 0xC0000024, and a bad security descriptor is ignored.

**Inferred.** NULL as a semaphore or a mutex raises like the other three; a DLL that cannot be freed raises 0xC000070E; tracing class 3 without its byte is refused; the order of the actions at a callback's return. Not repaired, by reading only: a callback that is queued while no thread can be started waits for the next one that can; the packet of an operation whose `TP_IO` was freed too early is the program's error (Learn).

**Proof.** Old and new ntdll were compared line by line on random calls, both widths, with a rule for each repair. No line is left without one. Posting work is faster in both widths. Making and closing objects is slower by 10 to 30 ns, timers and waits by up to 100 ns, in 32 bits by up to 300: the pool counts who uses it, and a wait is told apart from the one before. The times are medians of 9 interleaved runs, in ns:

| | 64 old | 64 new | 32 old | 32 new |
|---|---|---|---|---|
| post work and wait for it | 848 | 734 | 1,012 | 593 |
| post 64 and wait | 33,626 | 27,732 | 33,817 | 28,686 |
| 64 simple callbacks | 28,065 | 25,410 | 27,055 | 29,263 |
| 64 work items (`QueueUserWorkItem`) | 32,240 | 29,611 | 36,213 | 37,438 |
| make and close work | 25.6 | 37.6 | 38.9 | 48.4 |
| set and clear a timer | 392 | 461 | 647 | 672 |
| arm and disarm a wait | 568 | 659 | 895 | 1,038 |
| arm a wait, set its event, be told | 1,218 | 1,278 | 1,761 | 2,066 |
| make and delete a queue timer | 612 | 707 | 859 | 913 |
| register and unregister a wait | 784 | 801 | 1,010 | 1,218 |
| make and close a pool | 41.5 | 67.8 | 51.0 | 78.4 |
| make a thread and wait for it | 44,013 | 43,329 | 105,087 | 107,735 |
| `EtwEventWrite` without a session | 1.3 | 1.3 | 1.5 | 1.8 |

The measurements of D1426, old to new: allocate and free 32 bytes 8.4 to 7.9 | 13.8 to 13.7, 3000 bytes 20.8 to 20.5 | 29.2 to 28.9; `RtlSizeHeap` 9.4 to 9.5 | 13.3 to 13.0; an absolute full path 107 to 91 | 146 to 119, a relative one 104 to 130 | 151 to 155; an environment query that finds 457 to 562 | 554 to 739, one that does not 509 to 606 | 602 to 778; the current directory 10 to 55 | 11 to 56; an expansion 559 to 573 | 603 to 747. Loading, opening and attributes: 0.98 to 1.02 of the time before.

**Tests.** `m11_ntdll_pool`, `m11_ntdll_threads`, their `m11_wow64_` forms and `m11_ntdll_pool own`. Windows passes them (run A34), but for `own`. `m11_ntdll_threads_probe`, `m11_ntdll_threads_follow_probe` and `m11_ntdll_instance_probe` asked for the rest.

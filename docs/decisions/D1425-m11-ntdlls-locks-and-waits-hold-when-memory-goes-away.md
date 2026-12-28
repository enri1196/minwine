# D1425. M11: ntdll's locks and waits hold when a word's memory goes away

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The locks and waits of ntdll.dll (address waits, critical sections, SRW locks, condition variables, run-once, barriers, resources, lists, handle tables, fiber-local storage) take and give typed pointers and statuses. While ntdll holds one of its own locks it runs none of the program's code: it calls none of its functions, and reads its memory only with a load that can fail. It is the first of eight groups of ntdll (D1425 to D1432). It amends D73, D108, D783, D1131, D1218, D1275 and D1277.

**What was wrong.** Each was shown on the DLL before, in both widths unless it says otherwise:
- *A wait whose address or compare value is not readable* read it with the wait table's list locked. An exception handler that ran there, and every thread that woke or waited in the same list, stood for ever.
- *`TryEnterCriticalSection` in a 32-bit process* took the count of sleeping threads for a wake-up that nobody had taken, and gave a held section to a second thread.
- *A barrier that a thread deletes and frees once its own call has returned*, as Microsoft allows, was still read by the threads on their way out: an access violation.
- *A list entry that another thread pops and frees* while a pop reads its link: an access violation. Windows starts the pop again.
- *FLS:* the 1025th thread could set no value. A callback ran twice when a thread ended during `FlsFree`. `FlsFree` came back while a callback of its index still ran in an ending thread, whose code a program unloads next. The index was handed out again while `FlsFree`'s callbacks ran. A callback of `FlsFree` that waited for an ending thread stood for ever.
- *Answers* that differ from Windows': the flags and the default of a section's spin count, a spin count of more than 24 bits, the statuses of run-once calls that do not fit, a shared release of a free SRW lock, a misaligned list head.

**A load that can fail.** `try_load` is one instruction of ntdll's own. `KiUserExceptionDispatcher` sends an access violation at that instruction to the end of the function, which answers `None`, before a debugger or a handler hears of it. A pop whose load fails looks at the list again: if the entry is no longer first it starts over, else it reads the link as before and the fault is the program's. A caller may hold a lock during such a load, so nothing else may come out of it. Nothing else can: the runtime refuses `PAGE_GUARD` (D36, D1156) and nonzero debug registers (D87, D1106), so neither a guard page nor a data breakpoint raises anything there. Whoever adds one of them has to let `try_load` answer that exception as well, for its caller to raise with nothing held. The runtime sends no exception through the instrumentation callback (D990). A program that single-steps its own thread steps through the whole locked stretch, as through every other lock of ntdll. Inferred: that Windows does this in 32 bits too. There its pops share a lock (native run A16).

**Waits.** The value is compared once before anything is held, where a fault belongs to the program, and once with `try_load` while the list is locked, before the thread goes into it. That load runs no code of the program's, also when it fails (an access violation or an error of the file behind the page). A word that is gone ends the wait, whose caller must look again anyway. A thread that waits for a list's lock gives the processor away with a call that does not run the instrumentation callback, because it cannot be suspended meanwhile and the callback may wait for the thread that wants to suspend it (read from the code, no test). The value to compare is read once. The first form of this repair compared after the thread was in the list, with nothing held: a changed value then cost a second turn of the list's lock and often an alert, and contended SRW locks lost 17 to 30 %.

**Barriers.** The count and the number of the phase are one word. A thread is in the wait list, under a key of barrier and phase, before it counts itself in, and reads nothing of the barrier after that. The last one starts the next phase and wakes the list by its key alone. The memory of a barrier is minwine's own layout, as before.

**FLS.** A thread's array links the next one, so there is no limit but memory; its size and the place of a value stay (D688 rule 3). An index is free, open, closing or closed, and has a number that tells it from the next one of the same index.
- `FlsFree` takes values out, 16 at a time, and calls the callback with nothing held, until it finds none. The index stays good meanwhile, so a value that a callback sets gets its own callback. If it always sets another, `FlsFree` does not end, as on Windows.
- A thread's end leaves the value in place during its callback and drops what the callback set (run A14). `FlsFree` waits for such a callback, also for one whose thread was terminated in it, which never ends (run A18: Windows does too).
- *Different from Windows:* there `FlsFree` of an index inside its own callback, and a second `FlsFree` while the first runs, wait for ever. Here the first succeeds at a thread's end, and the others are `ERROR_INVALID_PARAMETER`.

**Different from Windows, and left so.** `LockCount` of a held section keeps the classic form (0; Windows has -2). A deleted section has `LockCount` -1, not 0: a thread that enters it later would wait for ever. `RTL_CRITICAL_SECTION_FLAG_FORCE_DEBUG_INFO` gives no debug information. An exclusive release of a free SRW lock leaves it free, and a release of the wrong kind lets go of the lock; on Windows it cannot be taken again. No program can rely on these. The spin count that a section shows is Windows' 0x020007D0; how long minwine spins with it stays 256 rounds (D108).

**Tests.** `m11_ntdll_locks` and `m11_wow64_ntdll_locks`, 18 checks each; Windows passes all in both widths (run A17). The DLL before failed 13 of them in 64 bits and 12 or 13 in 32, in each of three runs. `m11_ntdll_locks_probe` asked for the rest (runs A13, A14, A16 and A18, `docs/m11-evidence/typed/`).

**What no test shows.** By reading only: a value that a thread set while its index was being freed stayed for the next owner of the index; `RtlFlsAlloc` and `RtlAllocateHandle` took an index or an entry before they touched the program's variable, and a fault there lost it.

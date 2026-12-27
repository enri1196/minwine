# D1358. M11: dbghelp is typed, and its dumps and walks end

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1417
- **Superseded by:** —

**Decision.** dbghelp.dll is converted as uxtheme was (D1357): its exports, its imports and its own functions say in their types what a pointer, a handle or an address is, where they took a `u64`. The user approved the conversion on 2026-12-27. What the DLL reads and writes is still what D774, D782, D1193, D1202, D1240 and D1254 say, but for the repairs below. It amends D774, D782, D1193 and D1254.

**Types.**
- An `Address` is a number that a program asks about. It becomes a pointer only through `place()`, which says no to a 64-bit address that a 32-bit program does not have.
- `Modules::lock()` gives the loader's module list, and unlocks it when it is dropped. A `Module`, its path and its exports borrow from it, so none can be used after the lock is gone.
- `Threads` owns the threads a dump stopped, and lets them go on when it is dropped. `Turn` is a process's turn to write a dump.
- `SESSIONS` is one lock for the live session handles and the modules loaded into them. There were two.
- `Error` is the error a function leaves.

**Races that are gone.**
- Two threads that wrote a dump at once stopped each other, and the process hung for ever. Dumps are written one after the other.
- A dump, `SymFromAddr` and `SymGetModuleInfo64` read a module's name and headers after they gave up the loader lock. If another thread freed the module meanwhile, the program ended with an access violation. The lock is held while they are read.
- A dump waited for the loader lock without end. A crash in a `DllMain` whose filter leaves the report to another thread, and waits for it, hung. The lock is tried for a second, and then the list is read without it. An owner that is still busy with a load then can change the list meanwhile; no such case was seen.

**What programs see, besides.**
- `StackWalk64` walks another thread of a 64-bit program. It read the calling thread's stack bounds, unwound nothing and gave the same frame for ever.
- A walk whose stack pointer points nowhere ends. In 64-bit code it did not, or ended the program with an access violation.
- A dump with a thread whose stack pointer points to no readable memory is written, and that thread's stack is empty. The whole dump failed with `ERROR_WRITE_FAULT`.
- A `MINIDUMP_EXCEPTION_INFORMATION` without pointers gives a dump without an exception (inferred), and a NULL `Symbol` gives `SymFromAddr` `ERROR_INVALID_PARAMETER` (inferred). Both ended the program.
- A dump into a file opened for overlapped I/O is written. It answered FALSE, and its writes ended later, into a stack that was used for something else.
- In a 32-bit program an address past 4 GB is in no module. Its upper half was dropped.

**The unwinder.** The 64-bit walk runs `rtl::unwind` in dbghelp itself, not through ntdll's `RtlVirtualUnwind`, which reads the calling thread's stack only. What lies in the caller's stack or in the function's image is read directly, everything else through `NtReadVirtualMemory`, which answers an error where a direct read would fault. A walk of 26 frames takes 5 to 6 µs, and took 8 to 10. With `NtReadVirtualMemory` for every read it took 62 µs; that was rejected.

**What it rules out.**
- No heap memory while the other threads are stopped, not from `ProcessHeap` either: a stopped thread may hold the heap's lock, and a crash may have broken the heap.
- `Turn` is no `SpinLock`: a thread that waits for one cannot be stopped, and the dump would wait for it.

**Checks.** Cases `m11_dbghelp_edges` and `m11_wow64_dbghelp_edges` have 25 checks each. With the old DLL some fail in each of their three groups in 64-bit code, and in two of the three in 32-bit code. A throwaway program made 60,000 random calls in each of four runs, and none of the 240,000 lines of results differs between the old and the new DLL. Of 140 walks per width no frame differs, but for addresses of the host. Dumps have the same streams, sizes and places. A dump of the test program takes 31 to 40 µs instead of 19 to 24, a symbol 1.2 to 1.7 instead of 0.9 to 1.2. There is no run on Windows yet.

# D75. M6 scope, the thread model in detail, and refinements of D69 to D74 (M6)

- **Status:** active
- **Recorded:** —
- **Milestone:** M6
- **Amended by:** D436, D536, D795, D805, D836, D978, D1018, D1106, D1107, D1216, D1427, D1642
- **Superseded by:** —

Answered by the user at the start of M6, then refined while building it.

**Scope.** The plan's M6 list, what the corpus needs, the cheap families around them, and a thread pool (below). Moved: fibers to later (`IsThreadAFiber` is implemented and answers FALSE); `RtlResource*` to later; the thread locale and UI language to M8; CPU sets, group affinity, profiling, `GetThreadTimes` and `QueryThreadCycleTime` to later; keyed events, event pairs, cross-VM events, UMS, ETW, WNF, debug events, the `Exp*SList` labels and the old `NtCreateThread` to wontfix or later; `Get/SetThreadContext` to M7. The non-goals of plan §1 (suspending a running thread, `TerminateThread` of a running thread, APCs) are exported and fail closed.

**Scheduling hints.** Priority, base priority, affinity, ideal processor, priority boost and the thread description are recorded by the broker and reported back by the query calls. None is applied to the host.

**Entry return: the Windows rule.** Every thread, the main one included, starts at `ntdll!RtlUserThreadStart(start, argument)`, which calls `RtlExitUserThread` with the start routine's return value. `RtlExitUserThread` ends the process (`RtlExitUserProcess`) if the caller is the last thread (`ThreadAmILastThread`), else runs `LdrShutdownThread` and `NtTerminateThread(-2)`. So a program whose entry point returns while other threads run keeps running until the last one exits. This changes D55's shutdown sentence: process shutdown runs when the last thread returns, not when the entry point does. `NtTerminateThread(-2)` of the last thread ends the process with its code (D71).

**Named objects.** kernelbase maps `Global\x` to `\BaseNamedObjects\x`, and bare names and `Local\x` to `\Sessions\1\BaseNamedObjects\x` (session 1, `PEB.SessionId`). The broker has the two flat directories and nothing else: `RootDirectory` must be NULL (a real handle is `STATUS_OBJECT_TYPE_MISMATCH`), a path under them is `STATUS_OBJECT_PATH_NOT_FOUND`, the directory itself `STATUS_OBJECT_TYPE_MISMATCH`. Names are case-sensitive unless `OBJ_CASE_INSENSITIVE` is given (kernelbase always gives it); the directory part always matches case-insensitively. A name lives as long as one handle to its object.

**Threads in the broker.**
- `MinwineCreateThread(Handle*, Access, Attributes, Flags, StartAddress, Info*)` returns the handle and writes `{ThreadId: u64, Slot: u32, 0: u32}` to `Info`. If the reply cannot be copied out, the handle is closed as an orphan and the thread, which the runtime will never start, ends at once (otherwise it would keep the process alive forever).
- `MinwineThreadStart(Teb)` is another private broker call, made by every thread (the main one too) before its first guest instruction. The broker records the TEB, and the call blocks on the start gate while the thread is suspended. It returns `STATUS_SUCCESS`, or the exit reply if the thread was terminated before it ran. A second call is `STATUS_ACCESS_DENIED`.
- `NtTerminateThread` and `NtSuspendThread` of another thread work only while it has not run guest code (it has not called `MinwineThreadStart`, or waits at its start gate); a thread that runs gets `STATUS_NOT_IMPLEMENTED`. `NtTerminateThread(NULL)` is the caller unless it is the last thread (`STATUS_CANT_TERMINATE_SELF`).
- `NtSetInformationThread(ThreadZeroTlsCell)` is `STATUS_NOT_IMPLEMENTED`: kernelbase's `TlsFree` zeroes the cell in every thread itself, through the list of TEBs kernelbase keeps (each thread adds itself in kernelbase's `DLL_THREAD_ATTACH` and leaves in `DLL_THREAD_DETACH`; ntdll cannot export a private function for it, since every export must be in the reference list). A thread created with `SKIP_THREAD_ATTACH` is not in the list.
- Thread objects of other processes do not exist: `NtOpenThread` takes only this process's id or 0, and never a name.

**The ring with threads (refines D64, D71).**
- Reply kind 2 is "exit thread": the calling thread ends with the status as its code.
- A worker stops after an exit-thread or exit-process reply, and when its call is cancelled or no longer served (D72): it writes no reply then.
- After reading an exit-thread reply, the guest thread stores `RELEASED` (`0xFFFFFFFF`) in its slot's `req_seq` and never touches the slot again. The broker reuses a retired slot only when it sees that marker, and then resets both counters to `FRESH_SEQ` under the broker lock before the slot is handed out. A worker for the new thread starts once the create call returns.
- When the child dies, the supervisor cancels every engine wait (through its own handle on the engine, not the broker lock, which a worker may hold in a blocking host call), then wakes the workers as in M5.

**The gateways.** `Completion` gains `ExitThread(code)` and `Park`. `InProcessGateway::call` dispatches under the broker lock, runs a blocking call after releasing it, and retries a byte-range lock under the lock again; a cancelled or unserved call returns `Park`. Each guest thread has its own gateway (`gateway::Gateways` gives one per slot: the shared in-process one, or a `RingGateway` on the slot) and its own `CallCtx`.

**Parking (refines D72).** The runtime keeps a table of its threads with a park state each: running, in a broker call, or parked. After `NtTerminateProcess(NULL)` succeeds, the dispatcher sends every other thread a reserved real-time signal (glibc's `SIGRTMIN`) and waits at most 100 ms until each is parked or in a broker call (whose reply will never come: its call is cancelled or unserved). The handler, on the alternate signal stack, parks the thread at once if it runs guest code or gate assembly, and otherwise only flags it; `sys` tracks "running host Rust code" per thread, and the gate parks a flagged thread when the dispatcher returns. A thread whose in-process call comes back as `Park` parks too. `RtlExitUserProcess` takes the loader lock, the PEB lock and the process heap's lock before `NtTerminateProcess(NULL)`, so no thread is parked holding them.

**Thread start in the runtime.** `NtCreateThreadEx` (`Local`) checks its arguments, calls `MinwineCreateThread`, builds the guest stack (the requested sizes, else the exe's, with a guard page) and the TEB, and spawns the host thread, which gets a host gate stack, an alternate signal stack, its gateway, GS and its park state, then calls `MinwineThreadStart`. Unless `THREAD_CREATE_FLAGS_SKIP_THREAD_ATTACH` was given, the runtime then allocates the thread's static TLS blocks and runs every module's TLS callbacks and `DllMain(DLL_THREAD_ATTACH)` in initialization order under the loader lock, skipping modules with thread calls disabled, as process attach is run (M4). Then it enters `RtlUserThreadStart`. `LdrShutdownThread` runs the detach calls in reverse order and frees the blocks; when the thread's last guest call returns with an exit-thread result, the host thread frees the guest stack and the TEB, releases its slot and ends.

**In-process exit.** `run_guest` runs the guest main thread on a host thread of its own and waits for the process to end: the first thread whose guest call ends the process records the code and wakes it. Remaining host threads die with the process (`exit_group`).

**The thread pool** (decided by the user while M6 was built): the Windows layout.
- The pool lives in ntdll as the native `Tp*` exports: `TpAllocPool`, `TpAllocWork`/`TpPostWork`, `TpAllocTimer`/`TpSetTimer`, `TpAllocWait`/`TpSetWait`, the cleanup groups, `TpSimpleTryPost`, the `TpCallback*OnCompletion` helpers and `TpDisassociateCallback`.
- kernelbase exports the documented names: as forwarders to ntdll where the signatures match (`SubmitThreadpoolWork` = `TpPostWork`, `SetThreadpoolTimer` = `TpSetTimer`, ...), as thin wrappers that turn the status into the last error where they do not (`CreateThreadpoolWork` and the other constructors, `TrySubmitThreadpoolCallback`, `SetThreadpoolThreadMinimum`, `CallbackMayRunLong`). kernel32 forwards to kernelbase.
- Guest-side only, with no broker call of its own. Workers start on demand up to the pool's maximum (at most 128: the ring has 256 slots). One timer thread sleeps until the next deadline. A wait thread runs `NtWaitForMultipleObjects` over up to 63 armed waits plus a wake event; more armed waits start another wait thread.
- `QueueUserWorkItem` and `RegisterWaitForSingleObject`/`UnregisterWait(Ex)` are built on the pool, in kernelbase.
- `CreateThreadpoolIo` and the rest of thread-pool I/O move later: they need completion ports.

**A bug the threads exposed.** `sys::entry` saved only RBX, RBP and R12 around a guest call, relying on the guest to preserve R13 to R15. A guest that leaves through the exit path abandons its frames without restoring anything, so the host's R13 to R15 came back as the guest's. M2 to M5 got away with it because nothing after the exit used them; the guest main thread's host thread (`run_guest` on its own thread) does. The entry frame now saves every SysV callee-saved register, with a regression test.

**Ring spin (D70), measured.** `cargo xtask bench`, release build, 16 CPUs, three runs each, before and after the spin (2 µs on both sides, none on one CPU):

| call | in-process | ring, before | ring, after |
|---|---:|---:|---:|
| `NtClose(invalid)` (trivial) | 227 to 237 ns | 2572 ns | 370 to 374 ns |
| `NtWriteFile(NUL, 256 bytes)` | 607 to 613 ns | 3176 ns | 816 to 837 ns |

The trivial call is 85% faster, far past the 30% bar, so the spin stays. The benchmark's tight loop is the best case: a call that arrives more than 2 µs after the last one pays the futex as before, plus 2 µs of spinning on the worker's processor. This is the follow-up to D68's numbers.

**What the goldens settled** (D74: the exact statuses come from the oracle). `ResumeThread` of a thread that has ended succeeds and returns 0; suspending one fails. Creating an object under a name that exists with another type is `STATUS_OBJECT_NAME_COLLISION` without `OBJ_OPENIF` and `STATUS_OBJECT_TYPE_MISMATCH` with it. `RtlTryEnterCriticalSection` returns a full `ULONG`, since kernel32's `TryEnterCriticalSection` forwards to it. An environment's `FinalizationCallback` runs after every callback of the object, not once when it is freed. A one-shot pool timer still reports itself set after it fired. Where the pinned Wine differs from Windows (`SetThreadpoolWaitEx` and `SetThreadIdealProcessorEx` are stubs there, its thread description functions return `HRESULT_FROM_NT(STATUS_SUCCESS)`, it lacks `MutantOwnerInformation`, and it accepts a bad wait type, a duplicate in a wait-all, a short `ThreadBasicInformation` and an unknown thread class), `m6_selfcheck` checks the documented Windows result instead (D49).

**Conformance.** `cargo xtask conformance` gains `--repeat N`, for the exit criterion of 1000 runs in a row. Every run also fails if a process outlives it: once minwine exits, nothing may still have the case's work directory as its working directory (the guest child inherits it). This is how "process exit with threads running leaves nothing behind" is checked, for every case.

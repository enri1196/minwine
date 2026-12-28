# D1445. M11: kernelbase's memory, waits, threads, processes and modules are typed

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The second area of kernelbase.dll is converted as D1444 did the first: memory and heaps, waits, namespaces and mappings, threads, thread storage and fibers, processes and their creation, snapshots, the thread pool and timers, debugging, error reports, modules, and the security functions. A lock count is changed in one step. No name, and nothing else of the program's, is read or written under a lock. What is made is not lost when the program's place for it is bad. Native runs B27 to B30 (`docs/m11-evidence/typed/`) say what Windows does. It amends D740, D795 and D798.

**Types.** `HLocal`, `HPool`, `HWork`, `HPoolTimer`, `HPoolWait`, `HPoolIo`, `HCleanupGroup`, `HTimerQueue`, `HQueueTimer`, `HRegisteredWait`, `DllDirectory` and `HWaveOut` are types of their own; modules, heaps (`HHeap`, D1426), tokens, SIDs, access lists, fibers, snapshots and callbacks have theirs. `PebLock`, `HeldHeap` and the owners of tokens, blocks and mappings let go when they are dropped.

**Defects of the DLL before.** Each part named here is one of `m11_kernelbase_threads`, `_modules` or `_security` and fails there, in both widths:
- *Counts and texts.* Two threads that used `GlobalLock` or `LocalLock` on one block lost counts (`M-count`). `IsBadStringPtr` faulted when the page went while it was read, or when a character lay in two pages (`M-going`, `M-odd`).
- *Calls that then waited for ever.* A name read with the list of namespaces locked (`S-hold`), restart settings written under their lock (`P-restart`), and a list of modules written with the loader's lock held (`P-list`): after a bad pointer the next call never came back.
- *Lost or left over.* `CreateProcess` started a child that nobody had a handle of (`P-lost`). A debug event, a snapshot, a marker, a timer or a registered wait without a place was lost or stayed (`D-place`, `N-lost`, `L-threads`, `L-modules`, `L-security`). A thread that was made a fiber left the fiber's memory behind (`T-fiber`).
- *Two threads at once.* A snapshot or a marker was freed twice (`N-free`). The name of a module was read from memory that another thread had freed (`P-module`, `F-goes`). `GetStartupInfoA` gave two first callers two texts (`P-start`). Two writers of one page of code could leave it writable (`W-stays`).
- *A SID that changes while it is copied* was written behind its room and left an entry that was not as long as its SID (`Y-copy`, `Y-ace`).
- *Waits.* `WaitForDebugEvent` began its time again at each APC (`D-apc`). `K-answers` and `T-name` also failed.
- `S-barrier` fails there too, but its repair is ntdll's (D1425).

**What is answered now as Windows does** (`M-answers`, `S-names`, `S-space`, `T-answers`, `P-answers`, `K-answers`, `F-names`, `F-answers`, `F-utf8`, `Y-errors`):
- `SetThreadStackGuarantee` keeps the guarantee, at least 8,192 bytes (4,096 in 32 bits), and gives the one before. D795 had it record nothing.
- `SetPriorityClass` ignores bits that name no class beside one that does. In the background mode the class reads as normal. D798 had inferred otherwise.
- `RegisterApplicationRestart` takes any flags; D740 had inferred `E_INVALIDARG`.
- A private namespace's alias is the same in other letters. A name that begins with a backslash is `ERROR_BAD_PATHNAME`, no name to open is error 6.
- `GetModuleFileNameA` cuts a UTF-8 name between two characters. Module names of 32,767 characters and more are refused. `GetModuleHandleEx` stores NULL for flags that it refuses. `LoadLibrary` takes no notice of spaces and dots behind a name; "." and ".." are error 6.
- `GlobalWire` and `GlobalFix` count a lock, `GlobalUnWire` and `GlobalUnfix` take one away. `VirtualProtect` of no bytes is error 87.
- A place that is NULL faults before there is an event, a search or a snapshot to lose. That `PssCaptureSnapshot` does it before it looks at the process is known from run B30; no test shows a difference to the DLL before.

**What is Windows' own.** Windows has the defects of `N-lost`, `N-free`, `P-module`, `D-apc`, `Y-ace` and most of the `L-` parts, and that two writers of one page of code can lose a write, which minwine has too. minwine does better in the others and nothing depends on it; these are the cases with `_own`, which are not asked of Windows.

**Known failure.** `GetProcAddress` waits while another thread is in a `DllMain` (part `F-lock`, cases `m11_kernelbase_modules_lock` and its 32-bit twin). Windows does not wait (run B28). The DLL before waited in two more functions. The cause is the loader in `crates/runtime`, whose lock this call needs. `GetModuleHandleEx` can now and then count a module that is being unloaded, for the same reason (part `F-ref`, cases `m11_kernelbase_modules_references`); Windows has that race too (run B30).

**Locks.**
- *The PEB's lock.* Under it kernelbase copies the environment into a block that is there already, and changes the bits of thread storage. It uses no heap and none of the program's memory. There is one NT call: `TlsFree` clears the slot of every thread (`ThreadZeroTlsCell`, D1216) before the slot is free for another.
- *The loader's lock* is taken only to list modules; the program gets its copy after it.
- *A heap's lock* (`HeapWalk`, and `GlobalLock` of an address that is no known block): the heap's own functions.
- *Spin locks* (namespaces, restart and recovery settings, error reports, callbacks for bad memory, peak numbers): a few instructions and copies into memory that is there already. A list that has to grow gets its new memory before the lock.

**Release builds and memory that is only looked at.** A place is looked at before something is made that a fault would lose. If nobody uses what was read, the compiler leaves the read out of a release build; the fault then comes later, and the block is lost. Debug builds do not show it. Such a look must be `read_once`, `probe_write` or `touch!`. Three were wrong: two of the areas here and one in ws2_32 (D1441).

**Speed.** `GlobalLock` and `GlobalUnlock` together, in ns, release builds, old DLL / new, three interleaved rounds:

| handle | 64 bits | 32 bits |
|---|---|---|
| a moveable block | 39–40 / 30–32 | 55–57 / 48–67 |
| a fixed block | 20–21 / 26–31 | 28–30 / 32–35 |
| an address that is no block | 38–40 / 3,170–3,200 | 0–4 / 13,000–13,900 |
| an address inside a block | 39–40 / about 3,200 | 55–61 / 13,150–21,000 |

With 100,000 blocks in the heap the numbers are the same. The last two rows are wrong uses, which the DLL before took for blocks.

**Where minwine still differs from Windows.**
- `SetThreadPriority`'s background mode is not kept per thread. `REALTIME_PRIORITY_CLASS` stays recorded as high (D798).
- `GetThreadDescription` of a name above 32,760 characters fails: `crates/nt-abi` limits the query to 64 KB.
- `CreateProcess` does not hand on the title, the position and the colours. The flag 0x400000 is error 50 and not 577. A bad application name faults and is not error 998.
- `CreateThreadpoolWork`, `Timer` and `Wait` without a routine are error 87; Windows raises 0xC000000D. `RemoveDllDirectory(NULL)` is error 87; Windows faults with a lock held.
- `FlsSetValue` of an index that is not allocated is error 87, a success on Windows.
- `LoadLibrary` of a path above about 1,024 characters is error 206; Windows loads it.
- A guard page is not told from others when it is touched (D36). `GetCurrentFiber` of a thread that is no fiber is NULL, a small number on Windows.
- `IsValidSid`, `IsValidAcl` and `IsValidSecurityDescriptor` fault for a bad place; Windows answers.

**What it rules out.** Reading or writing the program's memory under a lock. A call that can take the loader's lock, the heap or an NT call under the PEB's lock, but for the one above. A look at memory whose value nobody uses, unless it is volatile.

**Checks of the first three areas** (D1444, D1445, D1446) on a release set, after ntdll's second group (D1426) was merged:
- Every part of the five test programs was run by itself on the DLL before and on the new one, in both widths. On the new DLL each passes but `F-lock` and, in 32 bits, `F-ref` (above).
- Every conformance case: 1,224 ok, 79 failed. 76 of these are known failures of the machine that ran them and two are `F-lock`'s. The last, `m11_b_p12_settings_x86`, is a window test that failed once on the display that two runs share; on a display of its own it passes (3 of 3).
- With freed memory filled (`guest-dlls --release --fill-freed`, D1406), 277 cases of kernelbase, kernel32, ntdll, sockets, processes and waits: 274 pass. Two are `F-lock`'s; `m10_gl_window_lavapipe` passes on a display of its own (3 of 3).
- 180,622 answers to random calls in 15 groups, old DLL and new, in both widths. 15,299 differ. Each difference is matched by one of about 50 rules that name a repair above, one of D1444 or D1446, or one of D1426, but for 20 that were read one by one: string numbers above 16 bits, and what follows from a priority that is clamped now. Reads and writes of files have no difference.
- 15 misused types do not compile, among them a file as a module, a search for files as one for volumes, a module as a heap, a cookie as a context, and a narrow text for a wide one.
- `guest-clippy` in both widths, `check-guest-binaries`, `check-guest-unsafe`, `check-lints` and `api-status --check` pass. `check-lints` counts kernelbase's numbers when the whole DLL is done.

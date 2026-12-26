# D1350. M11: msi is typed, and a package stays open while something uses it

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** msi.dll is converted as msvcp140 was (D1349): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64` or a `u32`. The user approved it on 2026-12-26.

**Handles.** An `MsiHandle` is a type of its own. The table of the live objects is locked in the open, `OBJECTS.lock()`, and has a lookup for each kind: `database(h)`, `view(h)`, `record(h)`, `summary(h)`, `session(h)`. Another kind's handle is `ERROR_INVALID_HANDLE`, as before. Nothing calls the host, reads or writes the program's memory, or waits while the table is locked. A file, a registry key, a search, a loaded DLL and a process that msi opens are owners, which close when they are dropped.

**A string function is written once.** `MsiOpenDatabaseW` and `MsiOpenDatabaseA` are one function over the character `C`, which reads and writes a `GuestPtr<C>`. A `TextOut<C>` is a buffer with its count, and has the `ERROR_MORE_DATA` protocol.

**A package has owners.** `Package` is the package that the host has open. A database, a view, a stream field, a session, a call and a running install each have one of their own, and the host closes the package when the last one is dropped. Before, the host's id was copied, and closing a handle looked through the table for another holder. An install between two custom actions was not in the table.

**What programs see.**
- When a custom action left a database handle open and something closed it after the action, the running install lost its package and failed with 1603. It goes on now.
- `MsiOpenPackage` in another thread cleared the package that the running install had for its custom actions, whose `MsiGetActiveDatabase` then gave 0. The install's machine carries the package now, and there is no static for it.
- Two threads that fetched from one view could get the same row, and two that read one stream the same bytes. The row or the part is taken while the table is locked. If the call then fails, it is given back, unless another call went on.
- `MsiCloseAllHandles` closed every thread's handles. Learn: it "only closes handles allocated by the calling thread, and does not affect handles allocated by other threads, such as the install handle passed to custom actions". A handle knows its thread now.
- A string that could not be read for want of memory gave `ERROR_INVALID_PARAMETER` in some functions. It is `ERROR_NOT_ENOUGH_MEMORY`.

**Waits under a spin lock.** The install's log was written, and opened, while a spin lock was held, and a custom action server's question to the installing process waited for its answer under one. These are `RwLock`s now, which are made to be held across a wait (D1335). In the server, the link to the installing process is taken out before the action's return is sent, so a question from a thread that the action left behind cannot mix with it.

**What it rules out.** No function closes a package: it drops its owner. No static holds what belongs to one install, apart from the log that its machine lends to the custom action that is running.

**Checks.** Cases `m11_msi_threads` and `m11_wow64_msi_threads` fail six of their fifteen checks with the old DLL in both widths, and pass with the new one. They check Learn's rules; there is no run on Windows yet. A throwaway program called the exports with good, missing, wrong and too small arguments, 1269 lines of results, and installed, configured and removed packages with a log. The old and the new DLL gave the same results and the same log, for a 64-bit program, a 32-bit one, and a 64-bit one with a 32-bit custom action DLL. The instructions of every other DLL are the same.

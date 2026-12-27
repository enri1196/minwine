# D1351. M11: winhttp is typed, and of two threads one starts an operation

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** winhttp.dll is converted as msi was (D1350): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. The user approved it on 2026-12-27.

**Handles.** An `HInternet`, the program's `Context` and its `StatusCallback` are types of their own. The table of the live objects is locked in the open, `HANDLES.lock()`, and has a lookup for each kind: `session(h)`, `connect(h)`, `request(h)`. Nothing calls the host or the program, reads or writes the program's memory, or waits while the table is locked.

**A request has a key.** An `HINTERNET` is an address, and a closed one can come back for another object. What a function keeps while the table is not locked is a `RequestKey`, the handle with the host's id, which is never given again. Looking the key up finds that request or nothing.

**An operation is one value.** `Operation::Read { buffer, count }` has all that the completion of an asynchronous call needs, and `request.running` holds it from the accepted call to its completion. The check that the request is idle, the changes that the call makes to it, and the store of its operation are one step under the lock. Before, the pointers, the counts and a busy flag were separate fields, and some were written before the flag was looked at.

**What programs see.** Learn allows one operation at a time on a request. A second one is refused with `ERROR_WINHTTP_INCORRECT_HANDLE_STATE`, as before.
- A refused `WinHttpReadData` could take the running read's count pointer, a refused `WinHttpWriteData` could cut the running write short, and a refused `WinHttpSendRequest` changed the context that the running one's callback got. A refused call changes nothing now.
- Two threads in `WinHttpAddRequestHeaders` could lose headers, and two that set timeouts could undo each other's, or leave the host with other values than the DLL.
- When a `REDIRECT` callback closed its request and opened another one that got the same handle, the new request was told `HEADERS_AVAILABLE`.
- A call whose handle was closed while it started an operation returned FALSE, and the callback got `REQUEST_ERROR` too. The call returns TRUE now, and the callback says how it ended.
- In a 32-bit program with a 4 GB address space, a handle above 2 GB was `ERROR_INVALID_HANDLE` in the exports that took it as a signed pointer.
- Out of memory after a completion was taken from the host, its data was lost and the read reported 0 bytes, the end of the body. The room is made before the host gives the data. Where there is none, the call fails with `ERROR_NOT_ENOUGH_MEMORY`, and the callback thread tries again. Some other allocations ended the process and now fail the same way.

**No host call under a spin lock.** The callback thread was created, and the host was given the queue's event, while a spin lock was held. This is a `RwLock` now (D1335), as is `SETTINGS`, which is held while a handle's timeouts or redirect policy change on the host and in the DLL.

**What it rules out.** No function keeps an `HINTERNET` alone while the table is not locked, and no operation has a field outside its `Operation`.

**Checks.** Cases `m11_winhttp_threads` and `m11_wow64_winhttp_threads` fail eight of their twenty checks with the old DLL, and pass with the new one. In one run of the 32-bit program out of four they were six, as two of the checks need the threads to meet. `m11_wow64_winhttp_high` checks the handles above 2 GB, and fails with the old DLL too. They check Learn's rules; there is no run on Windows yet. The lack of memory was not tested. A throwaway program called the exports with good, missing, wrong and too small arguments, 1268 lines of results. The old and the new DLL gave the same results in both widths.

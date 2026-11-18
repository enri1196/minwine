# D362. CancelSynchronousIo and NtCancelSynchronousIoFile

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D363, D364
- **Superseded by:** —

`NtCancelSynchronousIoFile(ThreadHandle, IoRequestToCancel, IoStatusBlock)`
(new call 139, `Broker`, 3 arguments) asks the synchronous request that the
thread waits in to cancel. With a non-NULL `IoRequestToCancel`, it asks only
the request whose `IO_STATUS_BLOCK` is at that address. It reaches the
requests of D361: a pipe read, a listen, a directory change wait and a
flush. kernelbase's `CancelSynchronousIo(hThread)` calls it with no
`IoRequestToCancel`. kernel32 forwards it, and the API set row follows.

**The ledger.** `CancelSynchronousIo` was `wontfix` (D260 item 9, ledger
`wontfix-kept`), and `NtCancelSynchronousIoFile`/`ZwCancelSynchronousIoFile`
were `later` (post-M9). D224 changes a target only with the user's
confirmation. The user asked for this work on 2026-11-17: "let's begin with
1 and 2 so we can get CancelSynchronousIo / NtCancelSynchronousIoFile". The
rows move to M9 under Task 11's `overlapped-win32` family, as `partial`.

**Documented (Microsoft Learn, CancelSynchronousIo, Canceling Pending I/O
Operations).** The function cancels "pending synchronous I/O operations
that are issued by the specified thread"; "the handle must have the
THREAD_TERMINATE access right"; if there are no such operations it fails
with `ERROR_NOT_FOUND`; the cancelled operation fails with
`ERROR_OPERATION_ABORTED`, and it may also complete normally.

**Decision.**

1. *The thread handle.* A handle to a thread of this process, or the
   current-thread pseudo-handle, with `THREAD_TERMINATE`; otherwise
   `STATUS_ACCESS_DENIED`. Another object is `STATUS_OBJECT_TYPE_MISMATCH`,
   as is a thread of another process (minwine's limit: a process does not
   reach another's requests). A bad handle is `STATUS_INVALID_HANDLE`. The
   calling thread runs this call, so it waits in nothing:
   `STATUS_NOT_FOUND`.
2. *Found.* A synchronous waited request (D361) of that thread that is
   not yet terminal: a request the thread still holds (the cancel ends it
   at the hand-off), or one on the reactor (a ticket, D257). Otherwise
   `STATUS_NOT_FOUND`. That includes a regular-file transfer, which is
   short and has no request (D360, D312).
3. *The outcome.* As D255 and D258: the operation may win; otherwise it
   ends `STATUS_CANCELLED` with the bytes moved, and as an immediate
   request with no bytes it writes no `IO_STATUS_BLOCK`. `ReadFile` then
   fails with `ERROR_OPERATION_ABORTED`.
4. *Its own `IO_STATUS_BLOCK`.* Checked at decode (non-NULL, aligned, D45);
   written `(STATUS_SUCCESS, 0)` on success only, as D258's. Unverified.
5. *`NtCancelIoFileEx`* reaches another thread's waited synchronous request
   on the file too (D361; D258 item 1 amended). Whether Windows does is
   observed by the fixture (`cancelex-*`).

**Observed natively: not yet.** The fixture `m9_cancel_sync` checks the
documented outcomes and prints as `observe` lines what the pages do not
say: the bytes of an aborted read, both `IO_STATUS_BLOCK`s of
`NtCancelSynchronousIoFile`, `CancelIoEx` on a synchronous read, and a close
during a synchronous read. A native run decides those (D244), and a later
decision records any difference.

**Rules out.** Cancelling a regular-file transfer (D360); reaching another
process's requests; reporting success when nothing was reached.

**Amends.** D258 (item 1), D260 (item 9's `CancelSynchronousIo` stays
`wontfix-kept`).

Evidence: `crates/runtime/src/io/tests.rs`
(`cancel_synchronous_io_*`, `cancel_io_ex_from_another_thread_*`),
`tests/guest-progs/m9_cancel_sync.c`, `tests/conformance/m9_cancel_sync`;
D224, D255, D258, D260, D361.

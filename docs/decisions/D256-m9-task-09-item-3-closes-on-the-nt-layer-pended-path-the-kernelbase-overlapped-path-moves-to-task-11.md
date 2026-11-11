# D256. M9 Task 09: item 3 closes on the NT-layer pended path; the kernelbase OVERLAPPED path moves to Task 11

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

On 2026-11-11 the user decided that Task 09's completion item 3 ("No pending
operation relies on a guest-wrapper stack object remaining alive") is closed
by NT-layer tests alone: a request that has returned pending holds no
reference to an object of its caller's frame, and its `IO_STATUS_BLOCK`,
read data, event and APC go only to the guest addresses and objects taken at
submission. The kernelbase part of the item, the stack-local
`IO_STATUS_BLOCK` and offset that `ReadFile`/`WriteFile` pass today and the
use of `OVERLAPPED.Internal`/`InternalHigh` and `hEvent` for an overlapped
handle, moves to Task 11 as a named follow-up. Task 09 can then be `[DONE]`
and Task 10 can start.

**Context.** `docs/m9-implementation-tasks.md` §3 lets a task start only when
its hard dependencies are `[DONE]` and keeps a task with an open completion
item `[PROGRESS]`. Item 3 was open only for its kernelbase part (D255,
"Guest wrappers' stack objects"; the Task 09 execution record): the NT layer
already copies a write's data, the offset and the key in at decode, reads
through host staging and keeps only guest addresses. The kernelbase change
needs a request that can pend, which needs an asynchronous file object
(Task 11) and an executor that pends (Task 10). That makes a cycle: Task 09
item 3 waits for Task 11, Task 11 depends on Task 10, and Task 10 depends on
Task 09.

**Decision.**

1. Item 3 is ticked on NT-layer tests of `crates/nt-layer/src/pending.rs`
   that pend a request of an asynchronous file object, let the submitting
   frame return and drop everything it held, complete the request from
   another thread, and check that the copies go to the guest addresses
   captured at submission (the read data, then the `IO_STATUS_BLOCK`), that
   the event set is the one captured and the APC's argument is the captured
   `IO_STATUS_BLOCK` address, and that a stale id and a racing cancel still
   behave as D255 says. The test is named in the Task 09 record.
2. Task 11 inherits the kernelbase part as a named follow-up: an overlapped
   `ReadFile`/`WriteFile` passes `OVERLAPPED.Internal` as the
   `IO_STATUS_BLOCK` and `OVERLAPPED.hEvent` as the event, never a stack
   copy, and a test of a request that returns pending through kernelbase
   shows that the wrapper's frame is not written after it returns. The
   Task 11 section of the task file names this follow-up and this entry.
3. D255 is unchanged. Its contract, its publication order and its
   per-operation table stand; this entry only moves where the kernelbase
   evidence is owned.

**Not claimed.** The kernelbase path is not tested here. Nothing in Task 09
shows that `ReadFile`/`WriteFile` stop passing a stack `IO_STATUS_BLOCK`, or
that any guest request pends: no file object minwine can open is
asynchronous before Task 11, and no executor pends before Task 10. No native
Windows run is part of this closure.

**Rules out.** Ticking Task 11's "Pending operations complete after the
issuing wrapper has returned safely" on the NT-layer test above; reopening
Task 09 only because the kernelbase path is still synchronous.

Evidence: the Task 09 execution record and its closure entry in
`docs/m9-implementation-tasks.md`; D255.

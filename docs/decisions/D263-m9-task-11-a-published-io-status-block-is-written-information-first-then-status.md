# D263. M9 Task 11: a published IO_STATUS_BLOCK is written Information first, then Status

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** D255 publishes a request's `IO_STATUS_BLOCK` as one 16-byte
guest copy. With D260 that block is an `OVERLAPPED`, which a program may
poll from another thread without waiting for the event:
`HasOverlappedIoCompleted` (a macro reading `Internal != STATUS_PENDING`),
then `InternalHigh`, or `GetOverlappedResult` with `bWait` FALSE. A single
copy gives no order between the two members, so a poller could see the
final status with the old byte count.

**Decision.** Publication writes the block in two guest copies: first
`Information` (offset 8), then `Status` (offset 0, with its upper four
bytes zero). The x86-64 store order makes the status visible no earlier
than the information to every other thread. A fault on either copy is a
copy fault of the block (D255: `CopyOutcome::Faulted` at the block's
address; for a pended request no retry). Everything else in D255's order
stands: a read's data before the block, the block before the event, the
APC or port packet last.

**Not documented.** Microsoft Learn does not state the order in which the
system writes `Internal` and `InternalHigh`; `HasOverlappedIoCompleted`'s
documentation says only that it tests `Internal`. This is minwine's
choice, made so a documented polling pattern never reads a stale count.

Evidence: the Task 11 execution record; D255, D260.

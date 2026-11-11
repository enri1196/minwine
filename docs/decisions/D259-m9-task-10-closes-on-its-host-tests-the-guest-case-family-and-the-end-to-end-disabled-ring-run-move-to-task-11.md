# D259. M9 Task 10: closes on its host tests; the guest case family and the end-to-end disabled-ring run move to Task 11

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

On 2026-11-11 the user decided that Task 10 is closed on its host tests:
its three completion items are ticked with the evidence in its execution
record (D257, D258). Two items of the validation matrix for Task 10 move to
Task 11 as named follow-ups: the guest-visible `m9_uring_*` conformance family
(no-display: real regular-file and pipe traffic and the 10,000-request stress
run from a guest program), and the end-to-end run of the disabled-ring
diagnostic (the `minwine[guest]:` line after a refused asynchronous request).
Task 10 can then be `[DONE]`.

**Context.** Both moved items need a file the guest opens asynchronously.
Opening a file for overlapped I/O and the Win32 `FILE_FLAG_OVERLAPPED` path
are Task 11's work, and Task 11 depends on Task 10 (`docs/m9-implementation-tasks.md`
§5). Keeping them in Task 10 would make Task 10 depend on its own dependent.
This is the same cycle D256 resolved for Task 09 item 3.

**Decision.**
- Task 10 is `[DONE]` on: `runtime::io::tests`, `nt_layer::tests::m9_async`
  and the `sys` ring tests, which cover real file and pipe traffic, injected
  submission and completion errors, cancel/complete permutations, the disabled
  ring, and stop and failure; the 10,000-request stress and the 300-round
  cancel race at the host level.
- Task 11 owns the guest `m9_uring_*` family and the end-to-end disabled-ring
  run. Its completion items must include them, in addition to its own.
- What is NOT claimed: any guest-visible asynchronous file behaviour, and any
  native Windows behaviour (D258's thread-exit rule stays unverified until the
  native fixture in Task 11).

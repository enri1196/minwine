# D364. NtCancelSynchronousIoFile is call 148 after the merge with D344 to D349

- **Status:** active
- **Recorded:** 2026-11-18
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

Two branches appended calls after 138 at the same time:

- `feat/full_io_uring` (D360 to D363) took 139 for `NtCancelSynchronousIoFile`
  (D362).
- Pull request 1 (D344 to D349) took 139 to 147 for the timer and APC
  follow-ups (D345, D349).

The user asked on 2026-11-18 to merge both: "Can you merge this and the open
PR thanks". The pull request merged first and keeps its numbers.
`NtCancelSynchronousIoFile` becomes **148** (`Broker`, 3 arguments),
appended after 147. Nothing else about the call changes.

The call numbers are internal to minwine. The guest ntdll and the host are
built from the same table (`crates/nt-types/src/syscall.rs`), and no guest
binary built against 139 was released, so nothing else is renumbered. The
native Windows evidence of D363 does not depend on the number: Windows has
its own.

**Amends.** D362 (the call's number).

Evidence: `crates/nt-types/src/syscall.rs` (the table and its `lookup`
test), `docs/abi.md` (the table and the section "M9 cancelling synchronous
I/O").

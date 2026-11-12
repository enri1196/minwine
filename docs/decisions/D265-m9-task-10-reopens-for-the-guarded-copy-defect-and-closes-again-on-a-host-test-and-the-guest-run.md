# D265. M9 Task 10 reopens for the guarded-copy defect and closes again on a faulting-target host test and the guest run

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**The defect.** The reactor thread of Task 10 never installed the guarded-copy
fault handlers. Every publication's guest copy therefore failed as unprepared
(`sys::guest_copy`: `CopyError::Unprepared`): no data, no `IO_STATUS_BLOCK`,
the event still set. Task 10's host tests used `VecMemory`, which cannot
fault, so they could not see it. Task 11's guest-visible `m9_uring` family
found it once asynchronous files became openable from a guest program. The
fix is `6b60bcc` (the reactor thread installs the handlers, as every guest
thread does; a failure fails the ring with its reason). The defect is in
D255's publication contract, which D257 relies on.

**The rule.** `docs/m9-implementation-tasks.md`, rule 4 of the plan: reopen a
task to `[PROGRESS]` when later integration invalidates its contract or tests,
record why and which dependent tasks need revalidation, and do not rewrite the
original evidence as if it tested a later revision. Task 10's host tests
closed the task on evidence that could not reach the defect, so it reopens.

**Decision.** Task 10 is reopened to `[PROGRESS]` on 2026-11-12 and closes
again (`[DONE]`) when both of these hold:

1. A host test covers the guarded-copy path with a copy target that faults,
   without the guest:
   `runtime::io::tests::a_faulting_copy_target_fails_its_publication_and_the_reactor_goes_on`.
   A child process claims the guest range (per process, as the direct-memory
   tests do) and runs the reactor over `DirectMemory`. A good target's data
   and IOSB reach guest memory from the reactor thread. A read-only IOSB page
   faults only its own publication: the data copy comes first, the IOSB is not
   written, the event is set, the reactor reports no failure, and the next
   request completes.
   Mutation check: with the reactor thread's handler install removed, the
   good-target assertion fails (the IOSB stays `0xEE`), so the test covers the
   defect and is not satisfied by the faulting target alone.
2. The guest-visible `m9_uring` family that D259 moved to Task 11 passes under
   minwine on Linux: `cargo xtask conformance m9_uring m9_uring_held
   m9_uring_disabled`, all three `ok`, from the guest programs built at
   `005a571`.

**Dependent tasks and revalidation.** Task 11 depends on Task 10. Its
completion items use the reactor, and the guest `m9_uring` family found the
defect, so Task 11's guest checks are re-run on the fixed reactor (`6b60bcc`
and later). The re-run of its native fixture is the one still pending
(`docs/m9-implementation-tasks.md`, Task 11). Task 15 (pipe file objects)
depends on Task 10 and is still open; it inherits the fixed reactor.

**What is not claimed.** The host test uses a read-only page, not a page that
is unmapped while a request is pending. Native Windows behaviour is not
claimed here; it is Task 11's native run (D264, D244).

**Context.** D259 closed Task 10 on its host tests and moved the guest family
to Task 11. This decision does not change D259's scope: it adds the faulting
target test and the guest run as the closing evidence.

Evidence: `runtime::io::tests::a_faulting_copy_target_fails_its_publication_and_the_reactor_goes_on`;
`cargo xtask conformance m9_uring m9_uring_held m9_uring_disabled` (ok, ok, ok);
the Task 10 record and its reopening note in `docs/m9-implementation-tasks.md`;
D244, D255, D257, D259, D264.

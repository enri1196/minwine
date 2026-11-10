# D250. M9 Task 07: NtQueueApcThread refuses routines outside every loaded image (kept)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

`NtQueueApcThread` keeps D245's rule for M9: the `ApcRoutine` must lie in a
loaded, non-synthetic PE image, which is pinned for the process's lifetime when
the APC is queued (D232); a routine outside every loaded image (JIT code, a
heap or a private allocation) gives `STATUS_NOT_SUPPORTED`. The user decided on
2026-11-10 to keep this behaviour and document it. Nothing in the code changes.

**Windows** accepts any address as the routine and faults only when the APC
runs. This is a deliberate difference from Windows, not an unverified one.

**Why it is kept.** The image's pin is what keeps the routine's code mapped
until the APC runs (the D232 registration contract), and D232 leaves code
outside every image to a later owned-code lease that no M9 task provides.
Refusing at the call is visible to the program where a later fault in the
target thread would not be.

**Who is affected.** Only callers of `NtQueueApcThread` (and
`ZwQueueApcThread`) that pass a routine outside every image. `QueueUserAPC` is
not affected: it queues kernelbase's own dispatcher, so `pfnAPC` may be any
guest address, as on Windows (D245). The typed producer API
(`NtLayer::queue_user_apc_to`, Tasks 08, 11 and 12) does not check the routine;
its producers must pin the routine's image when the guest hands it over
(D245).

**Where it is documented.** `docs/abi.md` (call 84), the notes of
`ntdll.dll NtQueueApcThread` and `ZwQueueApcThread` in `api/status.txt`, and the
runtime test `queueing_checks_the_routine_and_pins_its_image`. The M9 ledger
(`docs/m9-api-scope.tsv`) has no note column; the rows keep their `partial`
status.

**Rules out** for M9: accepting a routine outside every image; a lease for
non-image code. A later task that needs one (a JIT that queues APCs into its
own code) records a new entry that replaces this one.

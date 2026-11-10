# D244. M9 Task 06 closed with its native Windows run deferred; Task 07 unblocked (M9)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

On 2026-11-10 the user decided that M9 Task 06 is closed as `[DONE]` although its third completion item (production needs no kernel sync device; the engine suites and the Windows conformance cases carry the evidence, D239) still lacks its native Windows run of `m9_wait_races`. The native run is deferred. It is recorded as an open follow-up, not as evidence. Task 07 may start on the Task 06 wait contract (D243) under the same condition.

**Context.** `docs/m9-implementation-tasks.md` Section 3 says a task starts only when its hard dependencies are `[DONE]`, and that a task whose completion item is blocked stays `[PROGRESS]`. Task 06's implementation, stress evidence and benchmark are complete (its execution record). Only the native Windows run is outstanding, and this machine cannot run it. The user chose to defer that run instead of holding Task 07.

**Decision.**
1. Task 06 is `[DONE]` with completion items 1 and 2 ticked on their evidence. Completion item 3 stays unticked and carries the note "deferred by D244". The deferred native run is the `native-windows` profile run of `m9_wait_races`, recorded under `docs/m9-evidence/task06-windows/` with `SHA256SUMS`, an OS build capture and an `observation.txt` as for Task 04.
2. Task 07 (APC queues and alertable waits) may start. Its dependency on Task 06 is satisfied for implementation by D244, not by the native run.
3. The same deferral applies to Task 07's native Windows fixture and its 1,000-repeat race validation on native Windows. Those runs are also open follow-ups, and Task 07 may not tick its completion item on Windows evidence until they are recorded. This entry does not waive any other item of Task 07 or of the definition of done.
4. Nothing from the deferred run may be recorded as a result. A Wine run is an oracle only (`claude.md`, the common definition of done) and does not close either item.

**Consequences.** The open native runs of Tasks 06 and 07 are gathered into one Windows session later. Task 07 must still satisfy its own Section 3 protocol on its completion items, using evidence it can produce here or that is deferred under this entry.

**Rules out.** Ticking a completion item of Task 06 or Task 07 on a Wine run; running the deferred native runs on this machine; reopening Task 06 for the sole reason that its native run is outstanding.

Evidence: `docs/m9-implementation-tasks.md` Task 06 execution record (commits `5b9a3d4` to `46f1ec6`), D243.

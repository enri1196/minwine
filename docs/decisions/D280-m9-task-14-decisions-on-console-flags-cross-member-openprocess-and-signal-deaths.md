# D280. M9 Task 14: decisions on console flags, cross-member OpenProcess and unrecorded deaths

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** D328
- **Superseded by:** —

**Decision.** The user decided three open choices of Task 14 (D278 stated the defaults in force) on 2026-11-13, accepting the recommendations given with them:

1. **Console flags.** (D328: `DETACHED_PROCESS` now gives NULL standard handles, as on Windows; `CREATE_NEW_CONSOLE` and `CREATE_NO_WINDOW` give the host streams, logged.) `CREATE_NEW_CONSOLE` and `DETACHED_PROCESS` are accepted on their own. The child keeps the host standard streams until the console object arrives in Task 40. Each creation that carries either flag writes a `Runtime::log` line saying so, so the difference is visible (plan §1, fail visibly). Both flags together keep returning `ERROR_INVALID_PARAMETER`, as the Windows documentation states.
2. **Cross-member `OpenProcess` is deferred.** `OpenProcess`, `NtOpenProcess` and `NtGetNextProcess` on a family member that is not the caller's own child keep returning `STATUS_NOT_SUPPORTED`. Task 14's exit does not include them. The work moves to Task 46 (the corpus and real-program blocker closure) and is started only when a corpus or target program needs it. The user asked that the capability be supported if a Windows program needs it.
3. **Unrecorded signal deaths and panics.** A child that dies by signal with no status record reports `STATUS_CONTROL_C_EXIT` for `SIGINT` and `STATUS_UNSUCCESSFUL` for any other signal (D278, unchanged). A host panic in the child records kind 3 with `STATUS_INTERNAL_ERROR` (`0xC00000E5`, plan §4.2), and the parent's exit code is that record's status. `nt_layer::tests::m9_process` now asserts this case.

**Context.** Opening a sibling or grandchild needs process records in the family arena, shared between members, a lookup by process id, publication of the exit code into shared memory (today only the parent receives it), and a new family object type with the lifetime rules of D277. That is an arena layout change (a version after 2), not a dispatch rewrite, and it is a multi-process design that no current corpus program needs. The Windows fixture (`m9_createprocess`) opens only the process's own child, which works.

**Consequences.**
- A program that opens a sibling or grandchild by process id gets `STATUS_NOT_SUPPORTED` until Task 46 or a later task lands the arena work.
- A creation with `CREATE_NEW_CONSOLE` or `DETACHED_PROCESS` runs with the parent's standard streams, which can differ from Windows until Task 40.

**Rules out.** Refusing the console flags outright (launchers commonly pass `DETACHED_PROCESS`), and silent acceptance without a log line.

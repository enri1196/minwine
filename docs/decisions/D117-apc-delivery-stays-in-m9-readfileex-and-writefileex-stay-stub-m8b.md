# D117. APC delivery stays in M9; ReadFileEx and WriteFileEx stay stub (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Decided by the user on 2026-10-28, on the blocker recorded in D116. The runtime
has no APC path (no NtQueueApcThread, NtTestAlert or user-mode APC dispatcher),
and the plan puts APC delivery in M9. The user chose not to pull it into M8b.

- `ReadFileEx` and `WriteFileEx` stay `stub`: they fail closed and are not
  implemented with a synchronous substitute. Their completion routines depend on
  APC delivery, which is M9's work.
- The corpus programs that import them (rg, fd, bat) do not call them in the
  recorded workloads, so no corpus case depends on them. A call fails visibly.
- Their scope rule moves from M4 (finished, so it would look like a defect) to M9
  in Task 21, with this decision as its record.
- `CancelIoEx` stays `partial` for the same reason: a synchronous request another
  thread is blocked in is not cancelled until the APC and wait machinery exists.

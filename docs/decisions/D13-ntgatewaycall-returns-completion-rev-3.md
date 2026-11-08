# D13. `NtGateway::call` returns `Completion` (rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

The guest runtime owns the threads, so it has to carry out a process exit. The gateway therefore reports `Completion::ExitProcess(code)` explicitly instead of encoding it in a status value.

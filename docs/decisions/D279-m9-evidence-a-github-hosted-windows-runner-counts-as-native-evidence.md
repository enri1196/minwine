# D279. M9 evidence: a GitHub-hosted Windows runner counts as native evidence

- **Status:** active
- **Recorded:** 2026-11-13
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** A manually dispatched run of `.github/workflows/m9-inherit-windows.yml` on a GitHub-hosted `windows-2025` runner is native Windows evidence for M9 fixtures. The user answered the open question raised by Task 08 (2026-11-13): yes. The build job's SHA-256 hashes, the run's outputs and its environment capture are committed under `docs/m9-evidence/` and named by a case's `windows-evidence` line, as Task 13 did.

**Context.** Task 08 left open whether a hosted runner, not a machine the user controls, can stand in for native Windows. Task 13 used one (runs `43295623096` and `43306899359`). Task 14's `m9_createprocess` needs the same kind of run before its native-windows profile can be claimed.

**Consequences.**
- A hosted run is evidence of the Windows image it reports (`winver.txt`, `environment.txt`), not of every Windows configuration. Each evidence folder must name its runner image and build revision.
- A run proves only the observations it prints. Fixtures still follow Microsoft's documentation, and `oracle = no` applies where Wine differs.
- Evidence is committed after the run and cited from the case, never recorded as a pass before it exists.

**Rules out.** Treating a local Wine run as native evidence (Wine is only an oracle, D1), and treating a successful hosted build without a run as evidence.

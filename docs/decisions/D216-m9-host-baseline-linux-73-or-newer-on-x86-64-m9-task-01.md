# D216. M9 host baseline: Linux 7.3 or newer on x86-64 (M9 Task 01)

- **Status:** active
- **Recorded:** 2026-11-07
- **Milestone:** M9
- **Amended by:** D1125
- **Superseded by:** —

Recorded 2026-11-07 from the user's M9 plan (`docs/m9-implementation-tasks.md`
§1). It replaces the host minimum of D2 (kernel 5.11) for M9 and later. D2
stays as history. The user's instruction removes any requirement to preserve
older host platforms, so there is no older-kernel fallback.

- Required: Linux 7.3 or newer, x86-64, with the facilities that the
  capability list in `docs/m9-validation-matrix.md` §3 marks as required, enabled
  and permitted. An administrator-disabled required facility is an unsupported
  host profile, reported with a precise diagnostic.
- The exact reference kernel is pinned in M9 Task 02 from a stable upstream
  release, never a release candidate. The plan's inspected release page lists
  7.3.3 (2026-11-06); Task 02 rechecks it. The host observed by this task runs
  7.3.1-1-cachyos.
- The minimum is not raised silently when upstream publishes a newer version.

Rules out: keeping 5.11-era compatibility paths for M9 features, and treating
an older kernel as a degraded but supported profile.

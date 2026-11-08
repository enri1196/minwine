# D199. Correction: the retained-row snapshot is stale (M8b Task 21)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06. The 153 rows of target/m8b/task21/disposition.tsv with
class `stub-retained` (status `missing`) are Task 21's phase-1 snapshot. They
no longer describe the checkout, and the Task 21 record's "153 missing" wording
must be read that way. The earlier explanation that these functions were
unbuilt was wrong.

Current status from `cargo xtask api-status --list <dll> --target M8`, joined to
the same 153 rows: 114 partial, 16 tested, and 23 `kernelbase.dll` exposures the
generator does not list directly. Those 23 inherit their target's status, as
`docs/api-coverage.md` describes for forwarders and API sets. None is missing.
The table is target/m8b/task21/retained/current-status-retained.tsv.

The frozen disposition.tsv stays unchanged as the phase-1 baseline. No status,
scope, code or manifest changed. The seventh report class (`missing-retained`
versus `stub-retained`, D181) has no retained row to label, so it stays formally
open until the user closes it.

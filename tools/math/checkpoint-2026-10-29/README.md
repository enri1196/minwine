# Task 11 checkpoint evidence, 2026-10-29

This is an archival copy of the completed D127–D132 validation checkpoint,
including coverage inherited from D124–D126. It records **failed acceptance**:
27 sequential commands, 24 zero exits, CI exit 1, debug/release reference
suites exit 101. Twelve reference tests pass; logarithm and extended scalar
gates fail. No new exposure is promoted to tested.

The files were copied byte for byte from
`target/m8b/task11/expansion/final/`, plus the named independent C/Decimal
witness outputs from its parent and `target/m8b/task11/logarithms/`.
`checksums.json` identifies the copied bytes. The local `.gitattributes`
preserves intentional empty final TSV fields and the raw workspace log
trailing blank line during Git whitespace checks; source checks are unchanged.
Large assembly dumps, binaries,
and build artifacts are excluded; original local target evidence is preserved.
The source-manifest records the 66 implementation/documentation files before
this evidence archive and handoff were added. Its old HEAD is the precommit
base `bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`, not the checkpoint commit.

- `validation.jsonl`, `summary.json`: actual command arrays, bounded timeouts,
  exits, elapsed times and corresponding raw logs.
- `numeric-summary.json`, `*-debug.tsv`, `*-release.tsv`: aggregate and per-mode
  input counts, worst ULP, flags/errors, failing witnesses, native libm and
  compiler identities. Approximate threshold remains 1 ULP; exact remains 0.
- `matrix.tsv`, `remaining.tsv`, `inventory-summary.json`: all 427 D122 pairs;
  90 tested, 109 partial, 228 missing. Inventory counts are this snapshot only.
- `extra-checks.jsonl`, `post-doc-checks.jsonl`: API/dependency/format/static
  instruction audits and final documentation checks.
- `goldens-before.json`, `restored-debug.json`: 212 unchanged golden hashes and
  matching restored debug/installed DLL hashes.
- `cbrt-*`, `logarithm-*-witnesses.json`, `logarithm-reference-probe.tsv`:
  independent reference-error diagnostics, never an accuracy-gate exemption.

**Do not run archived scripts in place.** They are preserved as evidence of
commands and collection logic. In particular, the archived `validate.py`
contains its original output directory. Copy/adapt collectors into a NEW
`target/m8b/task11/<family-or-session>/` before execution; never overwrite this
archive or historical target logs. Rebuild binaries and rerun appropriate
checks after new source changes. Existing reports do not certify future code.
No actual Windows execution was available. Static instruction inspection is
not execution on an SSE2-only processor/emulator.

The Task 11 continuation prompt (`docs/m8b-task11-handoff.md`) was removed after Task 11 closed; it is in git history.

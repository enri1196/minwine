# D113. The M8b corpus run descriptions and goldens are approved (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Approved by the user on 2026-10-28 as proposed in `docs/m8b-corpus-runs.md`.
The approval covers the 19 case descriptions (exact arguments, fixtures,
companions and stdin), the fixture bytes with their SHA-256 values, the
default comparison, and the three open items as proposed: glslang `out.spv` is
compared byte for byte, `sqlite3` runs on `:memory:`, and the Python bundle
uses its explicit companion list.

The fixtures are committed under `tests/conformance/corpus-*/`, and every case
has `source = corpus` and `since = M8`. The goldens were recorded with
`cargo xtask oracle` under `wine-11.20`, and two independent captures were
identical. All 19 recorded exit 0.

The first minwine baseline under `cargo xtask conformance --corpus` passed 0 of
19 cases. The later M8b closure and approved corpus exclusions are recorded in
D209 and D211. The baseline results are not a pass criterion.

Scope conflict, not resolved here: `api/scope.txt` assigns `msvcrt.dll` to the
later tier as a whole, while D107 and Task 07 build an msvcrt subset in M8b.
Task 06 or 07 must move the subset explicitly with the user (Task 19).

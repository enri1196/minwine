# D195. bcrypt.dll moves to M9 as a whole (M8b Task 19 follow-up to D194)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D736, D742
- **Superseded by:** —

Recorded 2026-11-06 on the user's decision. The whole of `bcrypt.dll` is M9
scope, not only `BCryptGenRandom`. `api/scope.txt` gets `plan bcrypt.dll *
M9`, placed before the later-tier whole-DLL rule so first match wins. The
`bcrypt.dll` tier stays `later`. Regenerated with `cargo xtask api-status
--write`: 64 exports now target M9, all still `missing`. `--check` and
`--strict` pass.

`docs/plan.md` changes to match: M9's "what games need" list gains
`bcrypt.dll`, and M11's typical areas list drops `bcrypt` and keeps `crypt32`.

Not changed here: `bcryptprimitives.dll`, the DLL behind the rg and gojq
blockers (D179, `needs=M11` in `tests/corpus/manifest.txt`). It is a separate
DLL with no scope rule, so this decision does not move it. Decided on the
user's instruction: `bcryptprimitives.dll` stays in M11, its rg and gojq
`needs=M11` tags stand, and `ProcessPrng` is not moved. No status was promoted,
and no implementation was made.

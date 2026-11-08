# D194. The python corpus case stays needs=M9 (M8b Task 19)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06 on the user's decision. The python case
(`python/python.exe`, `tests/corpus/manifest.txt`) stays excluded with
`needs=M9`. Its first missing function is `bcrypt!BCryptGenRandom` (D179).
D179 left the M9-or-M11 question open for review; this closes it as M9.

This departs from `docs/plan.md` §5, which places bcrypt hashing in M11. The
manifest already carries `needs=M9`, so the manifest is unchanged. Not done
here: `api/scope.txt`, `docs/plan.md`, and any `BCryptGenRandom`
implementation. Whether only `BCryptGenRandom` moves to M9, rather than bcrypt
as a whole, is still open and needs a scope entry before implementation.

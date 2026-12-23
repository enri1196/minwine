# D10. API coverage against the full known surface (rev. 3)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D1083
- **Superseded by:** —

**Decision.** Track every known API, not only the ones programs happen to hit:

- `api/reference/` holds generated lists of every x86-64 export mingw-w64 knows (1,169 DLLs, 98,883 exports) and every NT syscall name (j00ru's tables).
- `api/scope.txt` assigns tiers and target milestones.
- Status is derived from our `exports.def` files and `api/status.txt`.
- `cargo xtask api-status --check` runs in CI from M0.

**Why.** "Implemented percentage of all exports" is meaningless on its own, but "every known function has an owner milestone or an explicit `later`/`wontfix`" is a checkable property. The corpus report (`--corpus`) keeps priorities driven by real programs.

**Sources chosen.** mingw-w64's import library definitions are public domain, available offline, and cover the DLLs programs actually link against. j00ru's syscall tables give per-build presence, and we keep only names and flags. Wine's `.spec` files and Wine's completion percentages were rejected under D1. Wine's percentages also count stubs as done.

**Data format.** Plain line-based text files instead of TOML, so xtask needs no `serde`/`toml` dependencies and diffs stay one line per fact.

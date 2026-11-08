# D111. Proton is outside M8b; the installed Wine is the only reference (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Decided with the user on 2026-10-28. The M8b benchmark task plan
named two reference engines for its benchmark: the installed znver4 Wine
(D102) and the pinned GE-Proton11-7 (D101). GE-Proton11-7 is not installed on
this host, and the user has said Proton is not needed at this stage.

- Task 23 measures `minwine,wine` only. Its three-engine command, its Proton
  run, and its missing-engine prerequisite are removed from the plan.
- The M8b comparison of record is the two-engine report. D102 is unchanged:
  the installed Wine is the reference.
- The Proton pin (`tests/bench/engines.txt`), the `bench` default engine list
  and the Proton handling in `xtask` are not changed by this decision. Removing
  them is a separate change, to be made only if the user asks for it.
- The published M8a comparison (D101) stays as published.

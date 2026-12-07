# D736. bcryptprimitives.dll's ProcessPrng moves from M11 to M9 (amends D195, D568)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D742
- **Superseded by:** —

**Decision.** `bcryptprimitives.dll!ProcessPrng` is M9 scope, owned by
Task 46, and is implemented in this step (D737). Decided by the user on
2026-12-07. The other nine reference exports of `bcryptprimitives.dll`
are not moved: they stay `later`, they are not exported, and a program
that imports one gets D54's fail-closed thunk.

**Context.** D195 kept `bcryptprimitives.dll` and `ProcessPrng` in M11 on
the user's instruction of 2026-11-06, and D568 item 4 restated that for
Task 35. Since then two of the seven `needs=M9` corpus programs, fd and
bat, have been found to import `ProcessPrng` statically. Their next
missing DLL after it is userenv's `GetUserProfileDirectoryW` (D737). These
are Rust programs: the Rust standard library takes its random seed from
`ProcessPrng`, so any Rust program built with a recent toolchain imports
it.

**Amends.**
- D195: its paragraph "Not changed here: `bcryptprimitives.dll` ...
  `ProcessPrng` is not moved" is replaced for `ProcessPrng`. The `rg` and
  `gojq` `needs=M11` tags in `tests/corpus/manifest.txt` are not changed
  here. Only the user retags a corpus entry. For the record: rg's static
  imports that minwine lacked before this step were exactly
  `bcryptprimitives.dll!ProcessPrng` and `userenv.dll!GetUserProfileDirectoryW`,
  and both are provided now. gojq imports no missing DLL statically. Go
  loads `bcryptprimitives.dll` and looks up `ProcessPrng` at run time,
  which now succeeds. Whether either program passes is for a run to show.
- D568 item 4: "`bcryptprimitives.dll` and `ProcessPrng` stay M11" no
  longer holds for `ProcessPrng`. D568's other rules stand. In particular,
  advapi32's `SystemFunction036` (RtlGenRandom) stays post-M9.

**Bookkeeping.** `api/scope.txt` gets `tier bcryptprimitives.dll later`,
`plan bcryptprimitives.dll ProcessPrng M9` and `plan bcryptprimitives.dll
* later`. `docs/m9-scope-rules.tsv` gets rule `t46-prng` (owner T46,
family `target-blockers`). The API set contract `ext-ms-win-cng-rng-l1-1`
(host `bcryptprimitives.dll` in `api/apiset.txt`) now reaches our DLL.

**What this rules out.** Moving any other bcryptprimitives export, or
`RtlGenRandom`, as a side effect. Retagging corpus entries without the
user.

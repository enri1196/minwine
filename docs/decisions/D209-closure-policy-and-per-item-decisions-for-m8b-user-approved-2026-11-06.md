# D209. Closure policy and per-item decisions for M8b (user-approved 2026-11-06)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

Recorded on the user's approval of the closure recommendations. A task is DONE
when its exit criteria pass. Where a criterion cannot be verified here, the
task closes as a documented partial with each gap named in the decisions log.
Nothing below changes runtime behaviour by itself.

Task 14 (C++ exceptions and msvcp140), DONE with these accepted gaps:
- `catch (...)` in msvcp140 I/O functions: accepted gap (D169). User stream
  buffers that throw do not set badbit. Standard-conformance gap, not a glslang
  blocker.
- `_Lockit` kinds above 7, the converting `codecvt`, RTTI locators: deferred to
  post-M8b. No STL header download. Behaviour stays fail-visible.
- Non-`_SH_DENYNO` `_Fiopen`: unreachable from the public API (standard
  `basic_filebuf::open` always passes `_SH_DENYNO`). Closed.
- D165, D168 and D169 are accepted. Their Windows-only items are unverified and
  listed in D169. The `cxx-fixtures` workflow may be dispatched once; its result
  is recorded when it runs and does not gate closure.
- `cin >> int` is not added (outside the D166 subset). `cin >> double` covers
  stdin.
- vcruntime140 and vcruntime140_1 stay `--system32`-only for M8b (D164).
- The math reference waiver (Task 14 checkpoint) stands for this task. Task 22
  runs the full math reference.

Task 21 (retained APIs), DONE: `partial` is the accepted end state for M8b,
with the unverified choices in D196 to D199 and D182 to D186. The seventh report
class is closed (D200). The retained-row snapshot is corrected (D199).

Task 18 (locale and classification), NOT YET DONE. Remaining:
- `wcsxfrm` collation keys: implement from the 40 observed keys (D207) using the
  existing DUCET table. Waits for the `locale-time-probe` run that records them.
- DBCS lead bytes: implement `IsDBCSLeadByteEx` from the observed ranges for
  932, 936, 949, 950 and 1361. DBCS conversion paths stay partial.
- `_wgetcwd` exact-size ERANGE and the `_TRUNCATE` 0/80 split: recorded as
  observed edge cases; closed as documented partial unless a targeted probe shows
  a rule.
- Native lconv fields: the observed values are accepted as the spec.

Task 19 (corpus and loader), NOT YET DONE. Remaining:
- `AddDllDirectory` ordering: the unverified ordering is accepted and recorded.
- D104 to D106 audit items without tests: write the tests.
- Corpus exclusions: the current `needs=M9` and `needs=M11` tags are the
  accepted closure state. Their owning milestones are named.

Tasks 22 to 24 proceed after Tasks 18 and 19. Task 22 runs the full math
reference once in the background. Task 23 needs the user's commit authorisation
on a clean tree. Task 24 closes only if the startup and trivial-NT-call
criteria pass; a failing criterion is reported and M8b stays open.

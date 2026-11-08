# D142. Correctness-preserving MPFR/MPC mathematical acceptance (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

The user explicitly authorized: "Use MPFR/MPC; preserve accuracy" after the
full sampled diagnostics and exact native-reference counterexamples were
presented. This supersedes D122/Task 11's mandatory approximate-function
comparison against glibc; it does NOT change the <=1 ULP limit, exact-operation
0 ULP requirement, sample budgets, special classes, Windows effects, retained
427 pairs, Task 11 exit criteria or IMPLEMENTED=7. Task 12 stays untouched.
No commit/push/PR or installation/download is authorized.

Use unmodified installed MPFR for approximate scalar mathematical acceptance
and MPC for analytic complex components, with D136/D138/D141 verified rounding
and subnormal procedures. Missing libraries, unsupported operations, unresolved
intervals, nonzero child exits or insufficient samples FAIL visibly. Record
versions, library identities, exact counts, precision and worst witnesses.
Build host-only reference tools automatically for reference tests/CI; preserve
no_std safe allocation-free production cores and import-free guest DLLs.
Document host development/CI dependencies; no production library edge.

Retain every glibc numerical/class/effect comparison and its raw logs as
comparative diagnostics. Do not deliberately bias a candidate to a demonstrated
native error. Mathematical acceptance and independent Windows semantic/error/
handler/state checks must both pass. MPFR/MPC flags alone do not define Windows
behavior: in particular MPFR subnormalize can report underflow on exact tiny
results, whereas the D122 project contract requires inexactness plus tininess
after rounding. Derive these predicates explicitly from certified values and
ternary exactness. Keep all preexisting documented compatibility policies and
check their exact descriptors separately, including D126 log1p subnormals and
D122 signaling NaNs. This authorization cannot waive any unrelated failure or
serve as evidence for private Windows ABIs or handler behavior.

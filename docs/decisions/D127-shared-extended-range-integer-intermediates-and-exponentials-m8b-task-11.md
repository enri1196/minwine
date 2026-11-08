# D127. Shared extended-range integer intermediates and exponentials (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29, verified next free after D126.
Continue all remaining D122 entries, not a corpus-only subset. Preserve all
uncommitted D124–D126 work and its failed acceptance evidence. No new package,
production host-math path, unsafe exception or dependency. Extend the existing
safe math core, Function/Outcome/evaluate and reference/exposure harnesses.

Share D126's independently derived full-product Q120 multiplication and
bounded binary quotient in a private fixed module. A private normalized
integer intermediate stores a sign, 121-bit significand and explicit binary
exponent. Addition aligns integers, multiplication uses the full 256-bit
product, quotient uses binary long division, square root consumes exact
radicand bit-pairs by the restoring integer method. These are internal math
primitives, not another provider or ABI framework. Each operation contributes
at most a few units at 120 fractional bits; cancellation and discarded tails
must be included in each caller's error budget. No approximate primitive is
used as an E-contract exact operation or promoted by sampling alone.

For exp/exp2/expm1 reduce to x=k*ln(2)+r with |r|<=ln(2)/2 using explicit
integer rounding and D126's interval-derived ln(2). Evaluate
exp(r)=sum(r^j/j!), j=0..48, by exact rational recurrence in extended
intermediates, then scale by 2^k before the existing destination packer.
The analytic tail is below 2^-260; the conservative normalized kernel and
reduction error allowance is 2^-104 relative over the finite result domain.
For expm1, subtract one before final packing; for |x|<1/2 use its Taylor sum
starting at x to preserve cancellation. Tiny corrections, exact exp2 integer
powers, +/-zero/infinity/NaN and directed range endpoints are separate paths.
Record independently generated range/reduction and cancellation boundaries,
coefficient formula, interval precision and reproduction commands under tools.
Provenance: NIST DLMF [4.2.19](https://dlmf.nist.gov/4.2.E19) and the
exponential addition law, independently implemented without foreign tables.
Required approximation bound stays <=1 ULP in every native precision/mode.

Public Microsoft contracts: [exp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/exp-expf),
[exp2](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/exp2-exp2f-exp2l),
and [expm1](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/expm1-expm1f-expm1l).
Keep core numerical IEEE limits separate from owning DLL error adaptation.
The exp page's infinity INVALID/_DOMAIN entry is a documented Windows
adapter policy, with no assertion of actual Windows execution. Proper Windows
private _dexp/_fdexp/_ldexp and normalization mutation/ABI checks remain
unavailable, unimplemented and explicitly retained. All new exposures remain
partial until numeric, special, effect and ABI gates actually pass.

# D134. Function-specific binary range-transition tuples (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29 after D133. Close the identified
sampling gap for public hypot/pow candidates without changing their kernels
or relaxing the mandatory native comparison. No new package or dependency.

Generate tuples with Python standard-library exact Fraction and independently
repeated 240-/300-digit Decimal arithmetic. For hypot, fix one operand at
selected representable fractions of the maximum finite value, then compute
the other as sqrt(T*T-x*x). Include T=maxfinite, the nearest overflow midpoint,
and the next power of two, plus minimum-normal/tininess midpoints, exact
Pythagorean triples, and very unequal exponents. Both precision-specific input
anchors must agree between working precisions. This avoids the previous
generic Cartesian set missing the curved overflow surface. Squares and sums
for the threshold construction are exact integers/rationals before sqrt.

For pow, choose exact binary bases above/below one (including each immediate
neighbor), and independently solve y=ln(T)/ln(x). T includes maximum finite,
the nearest overflow midpoint, the next power of two, minimum normal, its
half-minsubnormal neighbors, and half/one/one-and-a-half minimum subnormal.
Input anchors are obtained directly from high-precision values with an
independent integer nearest-even packer, never by double rounding through
binary64 for binary32. Include negative-base odd/even integer neighborhoods
and reciprocal bases. Test +/-16 encoding neighbors in EACH input coordinate,
operand interchange for hypot, and signs. Preserve generated exact tuples,
target formulas, working precision and certificates under tools/math.

Extend the existing native run_references and exposure fingerprint/replay
paths; no parallel harness or DUT-located threshold. Finite results retain
<=1 ULP; zero/infinity/sign/subnormal/effects are checked separately and every
failure is retained. These added boundaries establish sampling coverage,
not acceptance of still-failing scalar candidates or Windows handler policy.

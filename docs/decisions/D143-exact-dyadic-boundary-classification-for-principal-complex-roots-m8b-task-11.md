# D143. Exact dyadic boundary classification for principal complex roots (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. D141's 17,871,456-tuple MPC stream found 44
real class failures, although every finite component is within 1 ULP. Tiny
imaginary corrections can disappear from the 121-bit denominator and change
which side of zero/minnormal the result rounds to. Fix the DUT, not the test.

For either nonnegative root component c of z=a+ib (b!=0), write A=a for the
real component and A=-a for the imaginary magnitude. The exact value satisfies
`4*c^4-4*A*c^2-b^2=0`. For c>=0 this polynomial's sign is the sign of c minus
the true component: its other root in c^2 is negative. Compare candidate native
values and exact dyadic halfway points using integer products and signed sums.
A 112-limb accumulator with low exponent -4352 covers all terms: halfway
c>=2^-1075, c<=2^513, degree-four terms through exponent 2054; midpoint mantissas
fit 55 bits and their fourth powers fit 256 bits. No coefficient approximation,
FP arithmetic, allocation, dependency or unsafe. Keep positive/negative sums
separate for exact cancellation and compare their full integers.

Use this exact refinement near zero/subnormal/normal boundaries; the existing
cancellation-free Wide approximation supplies all other <=1 ULP candidates.
Bracket neighbors from the approximate candidate, with a bounded exact binary
search fallback, then choose directed rounding or nearest with exact midpoint
tie/parity. Negative imaginary rounding swaps upward/downward magnitude modes.
Exact components have no spurious underflow; otherwise apply after-rounding
inexact/tiny flags. Axis cases remain separate. Validate all reported witnesses
against MPC, plus signed zero/halfway/minnormal regressions in both precisions
and all four modes. No acceptance bound or class requirement is relaxed.

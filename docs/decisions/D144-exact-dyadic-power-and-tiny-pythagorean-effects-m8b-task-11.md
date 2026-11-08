# D144. Exact dyadic power and tiny Pythagorean effects (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation while building the D142 independent effect
oracle. Approximate functions can have exact dyadic special results; do not
report underflow for an exactly representable tiny result. In hypot's tiny
range, native subnormal encodings are exact integer minsub units. Test
`a_units^2+b_units^2=result_units^2` in u128 and return an exact outcome when
it holds (e.g. hypot(3,4) minsub units =5). Other nonzero pairs keep the strict
inexact/after-rounding-tininess behavior. FTZ still follows D122's explicit
flush policy, including flags for flushing an exact subnormal.

For powers, express |x|=m*2^e with m odd, and positive y=N*2^k with N odd.
A dyadic result for k<0 requires m to be a perfect 2^-k power and e*N divisible
by 2^-k. Independently test repeated exact integer square roots of m (at most
five for a <=53-bit odd input; any larger root degree forces m=1, already the
existing power-of-two case). Form the resulting odd mantissa by checked
integer powers only while it fits the native precision, then use the existing
exact packer with its exact exponent. Negative y with m>1 has an odd denominator
and cannot be dyadic. Positive powers whose odd result exceeds native precision
cannot be exact even when the overall value is subnormal. This covers exact
integer and noninteger dyadic powers without routing them through log/exp.
All remaining approximations keep the same 1 ULP/error budget and flags.

Add both-precision/all-mode regressions for exact tiny integer and fractional
powers and exact tiny Pythagorean triples, including explicit FTZ/DAZ/old state.
No library, approximation coefficient, tolerance change or guessed Windows ABI.

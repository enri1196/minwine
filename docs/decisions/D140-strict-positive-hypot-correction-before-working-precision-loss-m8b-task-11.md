# D140. Strict positive hypot correction before working-precision loss (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation after the full D138 native-format stream found
real DUT overflow-class failures. For `(maxfinite,0x7be0000000000000)`, upward
hypot must overflow: both finite operands are nonzero, so the mathematical
result is strictly above maxfinite. At exponent gaps 61..64 the smaller square
can vanish in the 121-bit working sum; the previous >64 shortcut was too late.

Use the exact dominance limit for exponent gaps greater than
`(fraction_bits+3)/2` (>=28 for binary64, >=14 for binary32). If a is the
larger operand, `b/a < 2^(1-gap)` and
`0 < hypot(a,b)-a < a*(b/a)^2/2`.
The displayed gaps put this strictly below half a destination ULP, including
subnormals. Nearest/down/zero therefore return a and upward returns its next
encoding; maxfinite upward becomes infinity with overflow/inexact. Final
tininess remains after rounding. Keep both zero cases exact. This is an
analytic correction, not matching glibc or relaxing an accuracy bound.

The MPFR additional diagnostic also records the PREEXISTING D122 special
policy separately: MPFR cannot represent a signaling NaN. Hypot(infinity,
sNaN) must therefore use the independent project NaN quieting descriptor,
not MPFR's result after its input has already become a mathematical NaN.
Record these policy tuples and assert their exact quieted payload in the
D138 tool. Keep finite mathematical/class comparisons unchanged. Native glibc
comparisons remain mandatory and unchanged.

D140 diagnostic addendum, before the corresponding harness edit: D126 already
requires Windows log1p(subnormal)=the input encoding, with underflow/inexact
and no errno report. Preserve that explicit compatibility rule. The MPFR tool
must assert that exact identity and count those cases separately, while still
recording their mathematical finite ULP distance (<=1). Mathematical rounding
can cross zero/minnormal in 12 retained rows; this does not authorize changing
the existing Windows contract. No other class or numeric failure is waived.

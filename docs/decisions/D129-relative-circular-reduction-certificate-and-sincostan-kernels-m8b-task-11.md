# D129. Relative circular reduction certificate and sin/cos/tan kernels (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before reducer/kernel implementation on 2026-10-29, after D128.
Extend the D124 integer reducer rather than adding another reduction framework.
Preserve its public signed 256-bit quarter-turn result and interval fixtures.
Add a private normalized 121-significant-bit radian residual extracted from
its full product; do not use the fixed 256-bit fraction as a radian input.

`tools/math/circular.py` independently recomputes 3072-/3328-bit pi intervals
and their agreed continued-fraction prefix through denominator >2^1026.
Best approximation of the second kind bounds every nonzero |q*pi-p| for
1<=q<=2^1026 below by the last convergent's certified positive error. The
current interval certificate yields a quarter-turn separation >2^-1086
from both integer and half-integer boundaries for every finite binary64
|x|>=1/4. Derivation: x=m*2^e, m<2^53. For e>=0, the integer/half-integer
boundary equations use q=n or 2n+1 <2^1026. For e<0, multiply by 2^-e;
|x|>=1/4 implies e>=-54, and the resulting q is <2^56. Converting the linear
form bound to quarter-turn distance loses less than 59 powers of two.
The existing reciprocal interval width <2^-1280 is thus at least 194 bits
smaller relatively, and cannot cross either boundary. For |x|<1/4, use the
exact decoded input directly. The ambiguity result remains explicit for
structural verification, never a guessed quadrant or silent zero fallback.
Preserve the full continued-fraction/error certificate and exact commands.

After complementing a negative residual, locate its highest nonzero bit
below the denominator shift and extract 121 normalized bits. Its relative
truncation error is <2^-120, plus the certified <2^-194 reciprocal error.
Multiply by the independently generated Q120 pi/2 before kernel evaluation.
Use the independent rational sin/cos Taylor recurrences, 32 terms each on
[-pi/4,pi/4]; the omitted tail is below 2^-290. Signed quadrant selection
produces sin/cos; their extended quotient produces tan without rounding the
small denominator to binary32/64. Conservative total relative budget 2^-108
for each nonzero finite sin/cos/tan result, plus final destination rounding.
Zero, infinity, NaN and final range effects are separate. All approximate
outputs retain the mandatory <=1-ULP native-reference gate without exemptions.

Literature/provenance: NIST DLMF [continued fractions](https://dlmf.nist.gov/1.12)
and [sin/cos power series](https://dlmf.nist.gov/4.19); best-approximation
proof and exact interval inequalities are retained in tools/math/README.md.
No foreign source or coefficient table. No package, unsafe exemption,
production sys/libm path or CPU-specific optional instruction is introduced.
The certificate addresses D124's global ambiguity and relative-cancellation
prerequisites, but numeric/effect/ABI acceptance remains to be measured.

D128 pre-acceptance corrections from development probes: signaling NaNs precede
pow's quiet-NaN identities and hypot's infinity/quiet-NaN selection, matching
the D122 arithmetic propagation rule. For unequal hypot operands separated by
more than 64 binary exponents, the true result is strictly above the larger
operand and less than half its ULP. Select that operand or its successor in
upward mode (including an actual directed overflow), rather than lose the
positive correction while aligning extended significands. These public
numerical rules do not infer any private primitive behavior.

# D128. Scalar dependency families using extended integer intermediates (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29 after D127. No new dependency,
unsafe exception, host-libm implementation or framework. All retained variants
and aliases remain in D122. New public candidates remain partial until their
whole contract, full seeded matrix and DLL replay actually pass.

Per-family algorithms and pre-implementation budgets:
- atan/atan2: reflect signs, invert |x|>1, and use the pi/4 addition transform
  (x-1)/(x+1) when 1/2<x<=1. The final argument is <=1/2. Evaluate the
  alternating odd series through degree 159 (80 terms), analytic tail <2^-165;
  independently interval-generate pi, pi/2 and pi/4. atan2 selects quadrants
  from representation signs/classes, including all signed-zero/infinity pairs.
  Budget <=2^-108 relative away from exact zero, plus final rounding.
- asin/acos: atan2 of x and sqrt((1-x)*(1+x)), with operand order exchanged
  for acos. Form the product before the extended integer square root; this
  preserves endpoint cancellation. Separate |x|>1 and exact endpoints/zeros.
  Budget <=2^-104 relative over finite nonzero results; <=1 ULP still measured.
- hypot: extended integer squares, sum and restoring sqrt with scaling in the
  explicit exponent. Infinity dominates quiet NaN; signaling inputs follow arithmetic NaN propagation. Zero axes return exact abs. No
  intermediate overflow/underflow. Budget <=2^-112 relative plus final rounding.
- cbrt: split the exact binary exponent modulo three, placing the significand
  in [1,8); 16 positive Newton steps y=(2*y+x/y^2)/3 from y=1. Above the root,
  error contracts quadratically; independently retain rational iteration bounds
  under tools. Reflect sign and restore the exponent. Budget <=2^-108 relative.
- sinh/cosh/tanh: for |x|<=1 use 40 odd/even rational Taylor terms, avoiding
  subtraction of nearly equal exponentials; otherwise combine exp(x), exp(-x)
  before division by two or quotient. Saturated tanh uses signed 1 or its
  interior neighbor by mode, never an overflowing intermediate. Budget <=2^-104
  relative where nonzero, including tiny odd results and overflow thresholds.
- asinh/acosh/atanh: use the logarithmic identities with extended products and
  sqrt. For small asinh, evaluate atanh(x/sqrt(1+x*x)) by the positive odd
  series; small atanh uses that series directly (80 terms, |t|<=1/2).
  acosh forms (x-1)*(x+1) before sqrt, preserving the endpoint. atanh uses
  half log((1+x)/(1-x)) outside the small interval. Sign/domain/poles and exact
  endpoints precede the algorithm. Budget <=2^-100 relative plus final rounding.
- powers: identify exponent integrality/parity exactly from the binary input;
  handle zero/unit/infinity/NaN identities before NaN propagation. Integer
  powers through |n|<=64 use exponentiation by squaring in extended precision;
  general positive magnitude uses exp(y*log(x)). Compute log's odd series with
  normalized 121-bit relative intermediates, rather than multiplying a rounded
  binary64 log or cancellation-limited Q120 absolute result by a huge exponent.
  Negative bases require integral exponents; signs follow exact parity. Budget
  <=2^-100 relative on finite nonzero nonexceptional output, explicitly subject
  to the same <=1 ULP gate, zero/subnormal transitions and effects.

These are candidate error budgets, not passing results. Coefficients are the
independent rational Taylor recurrences; pi and logarithmic constants come
from the existing rational interval tooling. Preserve all boundary inputs,
precision, generation commands and outputs under tools; native references
still resolve only to verified libm addresses and fail on a missing symbol.

Literature: NIST DLMF [inverse circular](https://dlmf.nist.gov/4.23),
[arctangent series](https://dlmf.nist.gov/4.24.E3),
[hyperbolic identities](https://dlmf.nist.gov/4.35),
[inverse hyperbolic forms](https://dlmf.nist.gov/4.37),
and [Newton iteration](https://dlmf.nist.gov/3.8.ii).
No source/table from Wine, ReactOS, musl, glibc or fdlibm is used.
Proper Windows private-exp/normalization contracts remain unverified and are
not inferred from these public numerical algorithms. D126 failures remain open.

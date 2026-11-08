# D148. Original analytic complex functions and precision refinement (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Retain all sixteen remaining analytic complex
bases, both native precisions, principal branches and signed branch-side zeros.
Construct exp/log, circular/hyperbolic pairs and inverse identities from their
defining power series and principal logarithm/root identities. Derive constants
with rational directed interval arithmetic; no foreign libm algorithm or table
is incorporated. Preserve the independently validated cabs/carg/csqrt baseline.

Use a private normalized fixed-size integer significand, with a const-generic
limb count. Six limbs provide 384 working bits for ordinary complex arithmetic
and the independently derived Bessel series. Forty limbs provide 2560 bits for
large power phases and near-cancelling identities. Arbitrary native cpow inputs
can multiply a logarithmic phase by a factor near 2^1024; a 121-bit product is
insufficient. The wide tier reserves 1024 bits for phase growth, 1074 bits for
native tiny results and over 400 guard bits. Products retain every partial
integer product before truncation; normalized division and roots refine an
independent 121-bit integer seed. Error accounting must include every discarded
low part, propagation through cancellation, series tails and reduction errors.
An unproved or untested region remains partial and is never silently replaced
with a zero or claimed complete.

Compute log modulus near the unit circle from the signed normalized delta
`(a-1)*(a+1)+b*b`, choosing a as the larger component, and use log1p(delta)/2;
rounding hypot to one first loses mathematical information. Preserve composite
tiny corrections jointly: in exp(a)*sin(b)/b, the leading change is a-b*b/6,
whose sign cannot be inferred from sin alone. Use cancellation-resistant
principal inverse identities and retain both sides of each branch cut.

D142 MPC is the mathematical acceptance oracle with the unchanged <=1 ULP
limit. Retain native C99/glibc diagnostics and separately enforce zero/normal/
subnormal/infinity/NaN classes, flags, CRT errors, handlers and state. Extend the
full raw-plus-stratified/boundary stream and actual Microsoft aggregate ABI
guest replay to every base and precision/mode, including binary powers. Record
derived constants, truncation certificates and actual test outcomes separately
from the algorithm plan. IMPLEMENTED remains 7; Task 12 remains untouched.

Primary mathematical identities: [DLMF 4.2](https://dlmf.nist.gov/4.2),
[DLMF 4.23](https://dlmf.nist.gov/4.23),
[DLMF 4.37](https://dlmf.nist.gov/4.37).

# D133. Independently derived error-function candidates (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29 at `d6694a7`, after verifying
the branch, clean tree and next free decision number. Extend the existing
safe integer intermediates, descriptors, verified native references and DLL
adapters for erf/erff/erfc/erfcf. No package, download, unsafe exception or
production host math path. These four exposures remain partial; the four
retained `_o_` exposures still require their own ABI evidence and replay.

For 0<=x<1, independently evaluate the alternating series
`erf(x)=2/sqrt(pi) sum((-1)^n*x^(2n+1)/(n!*(2n+1)))` through n=47.
The first omitted term bounds the error by `2*x^97/(48!*97*sqrt(pi))`;
the relative bound is below 2^-200. Erfc uses one minus this value only
on this interval, where erfc(x)>0.15 so cancellation loses fewer than
three bits. For x>=1, compute erfc directly as
`exp(-x*x)/sqrt(pi)/(x+(1/2)/(x+1/(x+(3/2)/(x+...))))`.
This is the equivalent all-x-denominator form of DLMF 7.9.1, obtained by
multiplying alternate levels by x and 1/x. Its positive adjacent convergents
bracket the value. Use depths 1024/320/128/64/48 on intervals starting at
1/2/4/8/16 respectively. Rational certificates must establish a relative
gap below 2^-120 at each lower endpoint. Denominator polynomials have
positive coefficients; their consecutive product has lowest degree one.
Thus x times the absolute gap decreases for x>=the endpoint; the lower
bound `x/(x*x+1/2)` gives the uniform relative bound from the endpoint.

Use D127's 121-bit normalized integer arithmetic and exponential, with
an initial conservative accumulated error allowance 2^-100 relative for
nonzero results. Backward positive fractions do not cancel. The square of
a binary32/64 input fits exactly in 106 bits. For x<32 the exponential
argument/reduction remains within the existing bound. Independently generate
Q120 1/sqrt(pi) using 384-/512-bit Machin intervals and integer square-root
enclosures, retaining both complete certificates. All coefficients are the
displayed rational recurrences; none comes from another runtime.

Use analytic saturation rather than losing a correction in the working
significand: x>=8 has erfc(x)<2^-96, so erf is signed one or its interior
neighbor, and negative erfc is two or its predecessor, selected by mode.
Finite positive x>=32 has 0<erfc(x)<2^-1480 and packs to zero or minimum
subnormal with underflow/inexact. Tiny erfc inputs below 2^-60 round around
one by the known sign of erf; zero and infinities have exact separate paths.
Arithmetic NaNs use the existing propagation policy. Underflow is after
rounding; erf's lack of errno reporting is an owning-adapter policy, distinct
from its numeric flags. Public erfc range errors map to ERANGE. Exact Windows
handler/corner evidence remains open; no guessed private ABI is added.

Provenance: NIST DLMF [7.6.1](https://dlmf.nist.gov/7.6.E1),
[7.9.1](https://dlmf.nist.gov/7.9.E1), and Microsoft
[erf/erfc](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/erf-erff-erfl-erfc-erfcf-erfcl).
Tooling must retain independent high-precision tail/transition inputs,
coefficients, precisions, commands and outputs. Native binary32/64 comparisons
keep all four modes, full raw/stratified budgets, boundary neighbors, state,
effects and <=1 ULP without exemptions. Existing failed gates remain failures.

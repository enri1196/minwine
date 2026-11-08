# D159. Independent interval contour reference for bounded-work Bessel orders (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Direct installed MPFR yn at n=x=4097 takes
about seven seconds even with native binary64 exponent limits; very large
turning-point orders cannot be validated by an unchecked order-length loop.
Keep the full signed-i32 samples and <=1 ULP requirement. Add a HOST-ONLY
reference using directed MPFR rectangular complex intervals for the original
Schlaefli--Sommerfeld Hankel contour
`H_n^(1)(x)=(pi*i)^-1 integral exp(x*sinh(t)-n*t) dt`, from negative infinity
to positive infinity+pi*i. This is independent of the DUT's factorial,
harmonic, Airy-polynomial and Debye-coefficient kernels. No reference output
is accepted unless its complete interval (arithmetic, quadrature and contour
tails) decides the requested native rounding, class and mandatory effects.

Near x=n deform the right contour to `t=h*(1+i*sqrt(3))*u`,
`h=(2/n)^(1/3)`, where the cubic real exponent decays; retain the left real
Laplace integral. Above the turning region deform through `t=i*acos(n/x)`
along the Gaussian direction `1+i`, scaled by `(x*x-n*n)^(-1/4)`. Below it,
evaluate J independently on its shifted circular coefficient contour and Y's
real saddle Laplace integral, with a bounded remaining contour correction.
Every omitted tail needs an explicit inequality and numerical interval bound;
undecided endpoints are failures requiring refinement, never a tolerance or
sample exception. In particular, a bound on a discarded Y correction must be
retained in its interval and refined if native rounding is undecided.

Integrate finite contours using the entire integrand's locally generated
Taylor coefficients `F_k=(1/k)*sum(j*E_j*F_(k-j))`; use directed rectangular
interval operations throughout. A local Cauchy bound on a circle four times
the segment radius supplies the omitted Taylor remainder. Independently test
against direct MPFR jn/yn where feasible, both precisions, all rounding modes,
small/large order and every contour partition. Preserve direct-MPFR and glibc
diagnostics, original-input semantic descriptors and the existing native
flags/error model. This decision authorizes reference implementation, not an
accuracy waiver or a claim that the full general-order family has passed.
Primary contour identity: [DLMF 10.9(ii)](https://dlmf.nist.gov/10.9.ii).

# D159 independent Bessel interval reference

This is host reference tooling. It does not use the DUT's Airy, Debye,
harmonic or factorial coefficients. `tools/math/certified-reference.c` routes
the mandatory order samples through it under D163, which also records the
cross-checks and the lowered order floor. An `UNDECIDED` interval is a failure to
resolve, never a permitted accuracy exception.

For positive integer n and positive x, use the Schlaefli--Sommerfeld identity

    H_n^(1)(x) = (pi i)^-1 integral exp(x sinh w - n w) dw,

with contour from negative real infinity to positive infinity + pi i.
See [DLMF 10.9(ii)](https://dlmf.nist.gov/10.9.ii). Thus J is the imaginary
part of the integral divided by pi; Y is minus its real part divided by pi.
The integrand is entire, so finite deformations introduce no singularity.

The implemented order range is 4096 through 2147483648. The reference reports
unsupported for x<=n/2; the independent saturation inequalities in D147 apply
there. NaNs, signed inputs, zero, infinity and negative order are handled by
the caller's original-input descriptor. All remaining regions are covered
below. Every MPFR arithmetic operation is directed. Rectangular complex
interval multiplication considers all real endpoint products. Sine/cosine
intervals use their global 1-Lipschitz bound about a directed midpoint, so no
unproved phase-reduction assumption enters the reference.

For an affine contour w(t)=a+d*t, integrate t from zero to one in equal
segments. At each midpoint, E=x*sinh(w)-n*w-offset. Generate E's exact Taylor
recurrence with directed intervals, then F=exp(E) by

    F_0=exp(E_0), F_k=(1/k) sum_{j=1}^k j E_j F_{k-j}.

Only even terms contribute to the symmetric segment integral. For segment
radius r, choose Cauchy radius R=4r. A rigorous bound on Re E throughout its
complex disk is

    Re(E_0).upper + sum_{j=1}^16 |E_j|_1 R^j
      + x.upper exp(|w_mid|_1+|d|_1 R) (|d|_1 R)^17/17!.

The final term follows from the exponential series and bounds all remaining
sinh Taylor terms; the linear n*w term has no omitted coefficients. If M is
the exponential of that bound, the omitted F-series integral is at most

    2r |d|_1 M (1/4)^(degree+1)/(1-1/4).

Both real and imaginary result intervals are widened by this amount. The
left real contour's imaginary part is exactly zero and is retained as such.
The reference returns complete intervals; it never selects a rounded answer
from a midpoint or from agreement at two numerical precisions.

Near the turning point, h=(2/n)^(1/3), v=(x-n)*h, and |v|<=24. Since n>=4096,
9/10<x/n<11/10. Keep the real contour from -20h to zero, then the ray from
zero to 14h*(1+i*sqrt(3)). For the omitted real tail, setting w=-h*u gives

    Re E <= 24u - (3/10)u^3,

so u>=20 has exponent at most -1920 and derivative at most -336. Its integral
is less than 2^-2000. For the right ray set w=(1+i*sqrt(3))*a. On 0<=a<=1,
the independently bounded sinh/cos power series gives

    sinh(a)*cos(sqrt(3)*a) <= a-a^3,
    Re[(1+i*sqrt(3))*cosh((1+i*sqrt(3))*a)] <= 1-3a^2.

For 1<=a<=pi/sqrt(3), cosine is negative and sine positive, so Re E<=-n*a
and its derivative is negative. At the retained ray endpoint the exponent is
at most -4096. The remaining ray has length below four, and the final
horizontal contour has a decreasing real exponent. Their combined integral
is below 2^-2000. Interval quadrature uses 80 and 56 segments respectively,
degree 128, and adds the discarded tail bound explicitly.

Below the turning point with v<-24 and n/2<x<n, put

    s=sqrt(n^2-x^2), alpha=acosh(n/x), chi=n*alpha-s.

For J, shift the coefficient circle to Re w=alpha. Its upper half gives J as
the imaginary integral divided by pi. Keep Im w from zero to 32/sqrt(s),
subtract its center exponent -chi during quadrature, and restore exp(-chi).
For theta in [0,pi], cos(theta)-1<=-2theta^2/pi^2. Since s<=n<=2^31, the
omitted normalized integral is below

    pi*sqrt(s)*exp(-2048/pi^2) < 2^-270.

For Y, retain the real saddle interval centered at w=-alpha, extending
32/sqrt(s) each way and clipped at zero. Subtract chi and restore exp(chi).
On the positive-t side of the Laplace saddle, normalized decay is at least
exp(-u^2/2). On the other side, writing d in [0,alpha],

    sinh(d)-d <= d*(cosh(d)-1)/3,
    alpha*coth(alpha)<8/5,

gives normalized decay at least exp(-u^2/5). The omitted left length is below
2^17, hence both omitted normalized tails together are below 2^-270. These
bound constants use ln(2)<7/10 and pi^2<10. Each bound is divided by sqrt(s)
to convert the scaled integration variable back to w.

Y's remaining contour correction is bounded rather than set to zero.
Integration by parts gives |integral_0^pi sin(x*sin(t)-n*t)dt|<=2/(n-x),
and the other real integral is at most 1/(n+x). Widen Y by
3/((n-x)*pi). If this interval does not decide native rounding, the correction
requires refinement; the tooling must not accept an undecided result.

Above the turning point with v>24, put s=sqrt(x^2-n^2), beta=acos(n/x), and
use w=i*beta+(1+i)*u/sqrt(s). Keep u from -min(beta*sqrt(s),32) to 32. The
saddle phase is computed in directed MPFR arithmetic with at least 512 extra
bits beyond the input exponent, including very large x. For a>=0 up to pi/2,
the ray's real exponent R satisfies R<=-s*a^2/pi. Beyond pi/2 it decreases
until the final horizontal contour. On the left ray, for 0<=a<=beta,

    R/s <= (a*cos(a)-sinh(a))/sin(a) <= -a^2/2.

Here s>1024 at both far-region partitions. Gaussian tail integration gives a
combined omitted contour bound below 2^-430/sqrt(s), explicitly added to both
components. When beta*sqrt(s)<32, the remaining left contour is real and
positive. Its upper bound is

    exp(n*beta-x*sinh(beta))/(x*cosh(beta)-n),

which is added to the real interval instead of discarded. Any remaining
native-rounding ambiguity requires refinement of that real integral.

Degree 96 is used for both far-region Gaussian integrals. Degrees and working
precision control interval width and runtime, not the accepted ULP bound.
The caller must check lower<=upper, native endpoint agreement, original-input
special classes, and exactness/range effects separately. In particular, being
close to a native number does not establish an exact mathematical result.

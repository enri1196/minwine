# D155. Complex nonfinite semantic descriptors remain separate from MPC accuracy

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** —

D142 does not delegate NaN/Windows semantics to MPC. C23 draft N3220 Annex G
specifies complex nonfinite result components, distinguishes required signs
from unspecified sign choices, and permits some optional invalid exceptions.
Use its original declarations and observable contracts, never foreign numerical
algorithms. Finite components remain subject to strict MPC <=1 ULP acceptance;
the exception below is confined to the explicitly named nonfinite case.

MPC 1.4.1 returns NaN+iNaN for cacosh(+-0+iNaN). Annex G.6.3.1 instead
requires NaN plus an imaginary half-pi with unspecified sign. The independent
semantic descriptor chooses positive half-pi, obtained from strictly rounded
MPFR pi intervals; preserves the original first NaN payload, quiets signaling
NaNs and raises INVALID for signaling input. Retain raw MPC bits alongside
each descriptor use. This is a required result-class correction, not a finite
accuracy or class waiver. Actual Windows results, handler/errno and permitted
sign choices remain separately unverified until captured on Windows.

Other implemented nonfinite table choices select a permitted Annex G sign and
are checked without masking class or sign: e.g. ccosh(NaN+i0) imaginary -0,
casinh(NaN+iInfinity) real infinity with the original real-input sign, and the corresponding conjugate
branches. Cpow's Annex G.6.5.1 explicitly permits spurious intermediate
exceptions; the current policy retains MPC's division-by-zero for a zero base
and nonzero exponent while requiring the certified result components. Do not
infer the Microsoft errno/handler contract from this mathematical policy.

Primary semantic source: [C23 draft N3220 Annex G](https://www.open-std.org/jtc1/sc22/wg14/www/docs/n3220.pdf),
G.6.3.1--G.6.3.6 and G.6.5.1. IMPLEMENTED remains 7; Task 12 untouched.

The finite ctan/ctanh acceptance path additionally certifies extreme decay
that exceeds MPFR's global exponent range. For growth magnitude h>16384,
`t=exp(-2h)<2^-32768`, and `D=1+2t*cos(2p)+t*t` lies strictly between 1/2
and 2. The small component `2t*sin(2p)/D` is strictly below 2^-32766,
so its exact native rounding follows from its certified sign and requested
mode; any nonzero small component raises after-rounding underflow. The large
component `(1-t*t)/D` differs from one with sign `-(cos(2p)+t)`.
Strict directed MPFR sine/cosine enclosures, refined through 16384 bits,
must prove the sine sign and `abs(cos(2p))>2^-16384`. Thus they prove which
side of one contains the exact value and determine its correct native rounding.
An unresolved sign/lower-bound certificate hard-fails. Preserve the raw MPC
tuple in retained witnesses, count every finite-range certificate separately,
and require the same <=1 ULP/class/effect limits; no sample is exempted.

Extreme finite powers use an independent logarithmic enclosure when MPC's
backend exponent saturation loses a component phase sign. Evaluate principal
Log(z) with strict directed MPC component enclosures; these finite native-input
logarithms fit MPFR's exponent range. Multiply each endpoint by the exact native
power components with directed MPFR operations to enclose both real growth and
phase. Refine until growth is proved outside +-32768 and the phase interval
has width below 1/2. Directed MPFR sine/cosine endpoint enclosures must prove
constant signs and nonzero magnitudes above 2^-16384; within that width no
critical point can be crossed with both signs constant. Axis phases that are
exact dyadic multiples of pi use correctly rounded MPFR sinpi/cospi and retain
their exact zeros. Growth above32768 with those nonzero component bounds proves
native overflow; growth below-32768 proves native underflow. Compute each
correctly rounded native saturation, exact-zero class and aggregate effects
from those strict bounds. Unresolved phase/growth certificates hard-fail;
retain raw MPC tuples and separately count these finite-range certificates.

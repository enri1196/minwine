# D139. Complex magnitude, argument and square root (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Extend existing ComplexFunction/Outcome and
Microsoft aggregate adapters for cabs[f], carg[f], csqrt[f], plus documented
legacy `_cabs(struct _complex)`. Do not add guessed `_o_` aliases. Reuse public
hypot/atan2 semantics and the original normalized integer Wide sqrt/divide.
For finite z=a+ib, compute r=sqrt(a*a+b*b) with extended exponents, then
`t=sqrt((r+abs(a))/2)`. When a>=0, return `(t,b/(2*t))`; when a<0 return
`(abs(b)/(2*t),copysign(t,b))`. This avoids cancellation of the small component
and intermediate native overflow/underflow. Axis/zero inputs are separate,
preserving signed branch-cut zeros and exact square roots. Explicit infinity
and arithmetic NaN descriptors precede finite arithmetic; qNaN payload/sign
handling is project D122, not an accidental C complex multiplication.

Use the existing 121-bit intermediates and a conservative normalized error
allowance 2^-108 in the finite cancellation-free path. Magnitude and argument
inherit the existing hypot/atan2 budgets and exact limits. This is not a claim
of passing acceptance: retain all >1 ULP, class and effect failures, especially
near axes and subnormal output boundaries. Final underflow is after rounding;
representation helpers and the D131 exact complex gate remain 0 ULP.

Native analytic references MUST use a separately compiled C99 complex shim,
native float/double complex types and verified dlopen/dlsym/dladdr symbols.
Never call GNU complex functions through Microsoft aggregate pointers or use
an exact polynomial model as a reference for analytic functions. Extend the
existing host reference target and aggregate guest case with full raw PLUS
stratified budgets, boundary Cartesian products, all modes, effects/state and
per-exposure ABI replay. Keep candidate statuses partial until all criteria.
No package installation, copied algorithms, production libm, unsafe exception
or parallel production framework.

Primary contracts: Microsoft [complex types/functions](https://learn.microsoft.com/en-us/cpp/c-runtime-library/complex-math-support),
[csqrt branch cut](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/csqrt-csqrtf-csqrtl),
[legacy _cabs](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cabs).
Full Windows analytic/legacy handler and corner observations remain open.

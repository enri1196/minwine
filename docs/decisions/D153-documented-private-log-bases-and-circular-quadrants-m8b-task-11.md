# D153. Documented private log bases and circular quadrants (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. The same Microsoft primitive reference fixes
_dlog/_fdlog/_ldlog base_flag0 as ln and every nonzero base_flag as log10, and
_dsin/_fdsin/_ldsin quadrant modulo4 as sin,cos,-sin,-cos. Implement these six
known numeric contracts with existing original log/circular kernels, constants
and their error budgets; no new approximation/table/dependency is introduced.
MSVC long double remains binary64, argument widths follow original declarations.

For negative quadrants, interchange Up/Down before evaluating, then flip the
result sign before final FTZ treatment. This preserves directed rounding;
negating an already rounded result in the original mode is incorrect. Process
original signaling NaNs before mathematical transforms. Apply existing D122
DAZ/FTZ and semantic outcome policies, report through the shared CRT handler
adapter with original arguments and private export names. These are candidate
policies: private Windows error/flag/handler corners remain explicitly partial.

Verify finite results at native precision against correctly rounded MPFR with
the unchanged <=1 ULP limit, all four modes,100,000 raw plus100,000 stratified
tuples per base/precision and exposure and all existing circular/log boundaries.
Reference negative quadrants by changing the MPFR rounding direction before
negation, never by rounding x+quadrant*pi/2. Retain glibc diagnostics and separate
nonfinite/state checks. Preserve private exp/norm and uncertain _o_ gaps.
Primary contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170).

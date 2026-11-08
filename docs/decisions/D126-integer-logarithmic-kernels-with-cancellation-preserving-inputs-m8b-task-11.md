# D126. Integer logarithmic kernels with cancellation-preserving inputs (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29; branch `m8b-corpus-runner`,
HEAD `bc5a052`. D126 was verified free. Extend the existing Function/evaluate/
Outcome interface for log, log2, log10 and log1p, both precisions; expose
UCRT's eight base names, ntdll log and msvcrt log10 through their own adapters.
The retained `_o_` names still need header/ABI evidence and exposure replay.
All 427 pairs remain Task 11; no new dependency, unsafe exception or framework.

Algorithm and provenance: normalize exact integer inputs to m*2^k with
3/4 <= m < 3/2. Evaluate log(m) = 2 sum(t^(2j+1)/(2j+1)),
t=(m-1)/(m+1), using signed Q120 integer arithmetic and 40 terms.
Here |t| <= 1/5 and the omitted tail is below 2^-190.
This is NIST DLMF [4.6.4](https://dlmf.nist.gov/4.6.E4), independently
implemented from the identity, without another runtime's source or tables.
The bounded 128-by-128 product and binary quotient use integer arithmetic.
Q120 kernel rounding is conservatively budgeted below 2^-110 absolute;
normalization/reconstruction with k!=0 uses Q108 and below 2^-96 absolute.
Keep k=0 at Q120 so inputs adjacent to one retain relative precision.
For log2 exact powers of two bypass the approximation. Base conversion uses
independently interval-derived ln(2), 1/ln(2), 1/ln(10), log10(2).
`tools/math/logarithms.py` must preserve 384-/512-bit interval certificates,
commands, exact rational coefficients, generated constants and boundary inputs.

For log1p form 1+x by exact Big integer addition/subtraction before normalization;
never round the sum to binary32/64. For non-subnormal |x| < 2^-54, the correction is negative
and less than half a destination ULP (both precisions); choose x or its numeric
predecessor according to mode/sign. Zero keeps its sign. Tiny inexact results
raise underflow only after rounding, per D122. The smallest ordinary log input
distance from one is 2^-53; the kernel budget leaves more than four guard bits
beyond binary64 rounding even there. These are pre-implementation error budgets,
not accuracy results: the <=1-ULP native-precision four-mode reference gate,
full sampling, boundaries, effects and guest replay are still required.

Windows contracts: Microsoft [log/log10](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log-logf-log10-log10f),
[log2](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log2-log2f-log2l),
and [log1p](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log1p-log1pf-log1pl2).
Zero/pole returns -infinity with DIVZERO and Pole; negative-domain arguments
return the indefinite quiet NaN with INVALID and Domain. Positive infinity is
unchanged. UCRT log/log10 quiet-NaN domain reports belong in the owning adapter;
ntdll never touches CRT errno/handlers. Successful calls preserve errno, controls,
x87 state and preexisting sticky flags. Inexact parity for nonexact finite
logarithms is not required against glibc where standards leave it unspecified;
assert domain/pole/range effects and exact log2 power effects independently.
Microsoft explicitly specifies that log1p subnormal inputs return the input
and raise UNDERFLOW without an errno report; implement that public contract
before the tiny normal arithmetic path. This is a Windows-specific effect
assertion, not adoption of a host libm algorithm.
Actual Windows execution remains unavailable: private exp/normalization mutation
and ABI checks could not be performed and remain open without a Wine substitute.

D126 implementation/acceptance result (2026-10-29): all ten new exposures
remain **partial**. Final debug/release measurements agree: log/log2 stay
within 1 ULP with no special/effect failures; log10 has 39 bound violations,
and log1p has five bound violations, eight special/classification and four
effect failures. Worst measured distance is 2 ULP. The mandatory new reference
gate fails (101 per profile), making CI fail (1). No bound/mode is waived;
independent C and 180-/220-digit Decimal witnesses investigate the reference
without replacing it. All four named guest math cases pass in both DLL
profiles. Existing exact 176-row/72,501,336-tuple regressions stay at 0 ULP.
The full matrix remains 427 pairs: 90 tested, ten partial, 327 missing, thus
337 unfinished pairs. Detailed commands/exits and final reports are in
`target/m8b/task11/logarithms/final/`; probes and earlier attempts are retained
in its parent. Proper Windows private-exp/normalization checks remain unavailable.
Task 11 stays PROGRESS, IMPLEMENTED=7, Task 12 untouched; nothing committed.

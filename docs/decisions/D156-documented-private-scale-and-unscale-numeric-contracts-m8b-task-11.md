# D156. Documented private scale and unscale numeric contracts (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Microsoft documents _dscale/_fdscale/_ldscale
as pointer multiplication by2^exp with a Windows signed-long exponent, returning
the classification of a nonfinite input or finite output. It documents
_dunscale/_fdunscale/_ldunscale as exact decomposition of finite nonzero input
into a signed mantissa of magnitude[0.5,1) and a signed-short exponent, with
the same classification rule. Implement those established numeric contracts
using existing safe integer scaling/packing and decomposition primitives.
MSVC long double is binary64. Finite result, exponent and return class require
zero ULP and independent exact rational/bit-model agreement.

The scale candidate adopts D122 arithmetic NaN, DAZ/FTZ, rounding, flags and
semantic outcomes, reported through the existing explicit App/Os adapter.
The unscale candidate performs raw exact decomposition without FP effects;
for zero/NaN/infinity it preserves input and leaves the exponent cell unchanged.
These unspecified secondary-output and private state/error policies are
declared project candidates, not observed Windows behavior. Keep every exposure
partial and retain those actual Windows mutation/effect/handler gaps explicitly.
No guessed _dexp or norm implementation follows from this decision.

Add typed actual-DLL tests for all six names and their five retained OS twins
(the reference contains no _o__fdunscale; do not invent that export),
100,000 raw plus100,000 stratified inputs per precision/mode/exposure, broad
signed32-bit scale exponents and underflow/normal/overflow neighbors, exact
mantissa/exponent/class references, mutation canaries and unaligned pointers,
bad-pointer faults, FTZ/DAZ/old flags and separate app/OS/legacy CRT state.
Independent references use rational powers-of-two/native rounding and exact
fraction decomposition, not another call to the DUT's packer.
Primary numeric/ABI contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
and original [corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h).

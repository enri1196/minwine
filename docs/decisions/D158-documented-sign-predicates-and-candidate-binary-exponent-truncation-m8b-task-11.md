# D158. Documented sign predicates and candidate binary-exponent truncation (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Microsoft specifies _dsign/_fdsign/_ldsign as
zero when the sign is clear and nonzero otherwise. Choose1 for the documented
true predicate using raw integer sign inspection, without claiming it is
Windows' exact nonzero encoding. Include all six reference-listed base/OS
exposures and preserve all existing FP state, NaN payload and errno.

The primitive reference describes _d_int/_fd_int/_ld_int as removing fractional
bits below a signed-short binary exponent, returning classification of the
nonfinite input or finite output. Interpret that numeric description as
truncation toward zero to a multiple of2^exp and implement with integer
mantissa masking and the existing exact packer. Finite output and class require
zero ULP against independent Fraction truncation. Both exponent signs and
extreme i16 values need coverage; no hidden floating-point rounding is used.

The candidate preserves raw zero/nonfinite inputs and performs no arithmetic
effects, including with signaling NaNs and FTZ/DAZ. Those are explicit project
policies. Exact Windows positive/negative exponent convention, pointer mutation,
state effects and sign's nonzero return encoding remain dedicated evidence gaps;
do not promote any exposure or present this interpretation as observed Windows.
Include all six reference-listed base/OS integer-pointer exposures and add a
standalone actual-Windows capture probe for concrete future comparison.

Extend seeded actual-DLL sign checks through100,000 raw plus100,000 stratified
inputs per precision/mode/exposure and all existing class/control boundaries.
Test integer mutation/return class with independent Fraction/bit references,
unaligned/canary/invalid-pointer cases and all old flags/FTZ/DAZ combinations.
Primary contracts: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
and original [math header](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h).

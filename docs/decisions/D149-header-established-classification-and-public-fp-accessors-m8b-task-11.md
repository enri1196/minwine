# D149. Header-established classification and public FP accessors (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Microsoft's original UCRT corecrt_math.h maps
fpclassify directly to _dclass/_fdclass/_ldclass and defines its exact signed
short codes: zero 0, normal -1, subnormal -2, infinity 1 and NaN 2. Implement
these three established value classifiers independently with integer field
inspection in a safe no_std private module. Preserve signaling NaN bits, old
flags, errno, rounding, FTZ/DAZ and x87: classification performs no arithmetic.
MSVC long double uses binary64. No constants, approximation or external math
implementation is needed; the error budget is exactly zero. A prototype alone
does not establish other private mutation contracts or exact sign encodings.
Keep private exp, normalization, uncertain _o_ and pointer-mutation gaps open.

The original float.h defines FLT_ROUNDS as __fpe_flt_rounds(). Implement its
public int(void) accessor by translating the current SSE rounding mode to C's
0=toward zero, 1=nearest, 2=upward and 3=downward codes. This query preserves all
state. The original signal.cpp establishes __fpecode as a writable pointer to
the current thread's initially zero FP error code. Reserve a separate four-byte
slot in the existing per-DLL PTD, preserving its lifetime and last-error rule.
Explicit raise(SIGFPE) temporarily supplies _FPE_EXPLICITGEN=0x8c through this
slot and the existing second handler argument, restoring the previous slot
value after a returning handler. Preserve existing non-FP signal behavior;
do not claim unimplemented hardware-signal or process/thread handler semantics.

Add seeded 100,000-tuples-per-mode typed actual-DLL checks for each classifier
and accessor, all classes and NaN payloads, current/old FP state, separate CRT
errno, last error, stable pointer/write persistence, actual thread isolation and
explicit signal-code restoration. New exports remain partial until the whole
D122 acceptance contract and relevant actual Windows evidence pass.

Primary ABI and state contracts: Microsoft's original
[corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h),
[float.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/float.h),
[signal.cpp](https://raw.githubusercontent.com/huangqinjin/ucrt/master/misc/signal.cpp)
and [PTD allocation](https://raw.githubusercontent.com/huangqinjin/ucrt/master/internal/per_thread_data.cpp).
Only declarations, constants and observable state contracts are used; no
floating-point algorithm or implementation table is copied.

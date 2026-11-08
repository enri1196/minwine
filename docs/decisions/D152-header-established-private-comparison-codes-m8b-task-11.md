# D152. Header-established private comparison codes (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. The Microsoft primitive reference specifies
_dpcomp/_fdpcomp/_ldpcomp return the OR of LT/EQ/GT ordering constants, and the
original header fixes their values to1/2/4 and unordered to0. Implement exact
binary ordering by integer inspection, treating signed zeros as equal and any
NaN as unordered. Reuse the established format ordering primitive. There is
no approximation or coefficient; numeric error is exactly zero.

The candidate explicitly performs no arithmetic: it preserves all existing
flags, controls, errno and payloads, and compares subnormal encodings without
DAZ flushing. This is a declared project policy, not a Windows observation.
Actual Windows signaling-NaN/status/DAZ effects remain an explicit partial
acceptance gap; do not promote these exports or claim those effects verified.
Keep _dsign absent because the primary reference specifies only zero/nonzero,
without establishing an exact nonzero Windows return encoding.

Check100,000 raw plus100,000 stratified tuples per precision/mode/exposure,
all class/sign combinations, equal values/zero signs, old flags and FTZ/DAZ,
using an independent exact integer/rational ordering model in actual DLL calls.
Primary contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170)
and original [math header](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h).

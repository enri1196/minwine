# D151. Header-established read-only private classifiers (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Microsoft's original corecrt_math.h declares
_dtest/_fdtest/_ldtest with _In_ pointers and signed-short returns, and its C++
fpclassify overloads directly return their results. This establishes the same
five exact classification codes as D149 and a read-only input contract, without
inferring behavior from their names or from Wine. Expose these three pointer
classifiers through guest ptr reads and the existing integer D149 core. MSVC
long double remains binary64; no input is normalized, quieted or modified.
Classification preserves all FP state and errno, with exactly zero ULP/error.

Extend every raw/stratified/boundary actual-DLL classification check to the
pointer forms, including unaligned inputs, mutation canaries, signaling NaNs,
all rounding/FTZ/DAZ/old-status combinations and actual invalid-pointer faults.
Keep each exposure partial pending complete D122 acceptance. This does not
establish the mutating norm/int/scale/exp contracts, exact sign return encoding,
comparison flags or any uncertain _o_ ABI; those gaps remain open.

Primary ABI/contract: original Microsoft
[corecrt_math.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/corecrt_math.h),
declarations at lines182–184 and C++ fpclassify overloads at lines279–295.
Only those declarations and API mappings establish behavior; no floating-point
algorithm or implementation table is copied.

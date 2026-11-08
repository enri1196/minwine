# D145. Scalar standard floating-environment controls (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. Add fegetround/fesetround/feclearexcept/
fetestexcept using the existing D135 safe Windows-field translation and
constrained SSE2 boundary. Microsoft's public fenv.h defines FE rounding as
_MCW_RC's bits 8..9 and FE exception masks as the five Windows status bits
0..4, excluding the denormal-operand status. On x64 these APIs affect SSE
state, preserving x87. Query operations change no state. Clearing affects
only requested supported status flags, preserving denormal, controls and other
sticky bits. Unsupported round values return nonzero without a state change;
valid modes return zero. Do not expose arbitrary safe MXCSR writes.

Extend math_control's independent 100,000-state-per-mode actual-DLL tests for
all four APIs, all rounding/FTZ/DAZ/old status combinations supported by the
processor, unsupported modes, thread isolation and separate CRT errno. ABI
argument/return widths follow the Microsoft declarations. Reference export
metadata's historical `data` label for these names is not a function prototype;
the public header/doc contract and typed DLL calls are authoritative. Do not
hand-edit generated reference metadata.

The two-word fenv_t/fexcept_t object format includes implementation-specific
encoding (_Fenv0/_Fenv1); do not infer it merely from the public structure or
substitute the Linux layout. Those remaining object APIs require an established
encoding contract and stay missing. No guessed private export or new package.
Primary ABI: Microsoft's original [UCRT fenv.h](https://raw.githubusercontent.com/huangqinjin/ucrt/master/include/fenv.h)
(header only; no inline implementation copied), Microsoft
[fegetround/fesetround](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fegetround-fesetround2),
[feclearexcept](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/feclearexcept1),
[fetestexcept](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/fetestexcept1).

# D135. Public x64 floating-point control/status (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation, following D134. Implement the documented
`_control87`, `_controlfp`, `_controlfp_s`, `_statusfp` and `_clearfp` contracts
using the existing SSE2 boundary. x64 reads/changes MXCSR only; preserve x87,
status bits during control changes, and unrelated/reserved hardware fields.
Translate Windows exception masks/status (INVALID=0x10, DENORMAL=0x80000,
ZERODIVIDE=8, OVERFLOW=4, UNDERFLOW=2, INEXACT=1) independently from their
architectural bit positions. Rounding is Windows bits 8..9 versus MXCSR 13..14.
Denormal control uses SAVE=0, FLUSH=1, operands-only=2, results-only=3 in bits
24..25. `_controlfp` and its secure version preserve the denormal exception
mask; `_control87` may alter it. The secure routine reports the resulting
control, not the previous value. Precision control is unsupported on x64 and
invokes the existing invalid-parameter policy with EINVAL if it returns.

Put the pure bit translation in safe no_std crt. The permitted intrinsic
boundary reads the hardware capability mask with FXSAVE before changing
optional DAZ: unavailable bits must never be loaded. Expose constrained
Windows control operations, not arbitrary safe raw control-register writes.
Clear only the six architectural status flags for `_clearfp`, returning the
previous translated flags. Pointer writes stay in guest-common's boundary.
No dependencies, guessed private aliases, production host math or acceleration.

These are exact nonnumeric state operations: no coefficient/error allowance.
Test the independent Windows/architectural field truth table, all 64 status
and mask combinations, all rounding/FTZ/DAZ states, preserved bits, seeded
100,000 state tuples per exposure/mode, actual DLL calls, separate CRT errno,
invalid handler behavior and bad output pointers. Keep statuses partial until
all required integration/environment acceptance is established. Broader fenv
objects and private error/exception APIs need independently established ABI.

Primary contracts: Microsoft [_control87/_controlfp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/control87-controlfp-control87-2),
[_controlfp_s](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/controlfp-s),
[_statusfp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/status87-statusfp-statusfp2),
[_clearfp](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/clear87-clearfp).
No change to the existing native-libm acceptance rule is authorized or made.

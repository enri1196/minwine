# D138. Correctly rounded native-format MPFR diagnostics (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation, after D137. Add a second, independent host
reference execution mode to the D136 tool for full sampled-stream diagnostics.
MPFR guarantees correctly rounded operations at the requested precision. To
emulate binary64, set precision 53, emin=-1073, emax=1024; for binary32 set
precision 24, emin=-148, emax=128. Preserve the function's ternary rounding
result and pass it to mpfr_subnormalize under the SAME requested rounding
mode. This implements gradual subnormal rounding without double rounding;
simply converting an already-rounded small MPFR number would not suffice.
Exact native inputs fit these formats. Record mode, limits, precision, version
and library identity. Compare this reference with D136 directed intervals on
retained witnesses and explicit halfway/normal/subnormal/overflow limits before
using it over the complete existing sample stream.

This changes neither the 1 ULP accuracy requirement nor the mandatory glibc
acceptance gate. It adds mathematical numeric/class measurements and fails
visibly on disagreement. No installation, production dependency, new unsafe
or copied implementation. Full-bit flags/errno/handler contracts remain
independent; MPFR's flags do not define Windows behavior.

Primary API contract and IEEE emulation procedure:
[MPFR floating-point functions/subnormalize](https://www.mpfr.org/mpfr-current/mpfr.html#Floating_002dPoint-Functions),
[MPFR IEEE-754 emulation](https://www.mpfr.org/mpfr-current/mpfr.html#MPFR-and-the-IEEE-754-Standard).

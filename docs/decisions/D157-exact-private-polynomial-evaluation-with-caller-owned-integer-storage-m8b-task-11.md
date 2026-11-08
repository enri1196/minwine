# D157. Exact private polynomial evaluation with caller-owned integer storage (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation. The Microsoft primitive contract establishes
ascending coefficients and an i32 degree. D122 requires correctly rounded
exact-rational evaluation, including degrees0–32, rather than a second rounded
Horner implementation. Derive each finite term exactly as
`coefficient_mantissa * x_mantissa^i * 2^(coefficient_exponent+i*x_exponent)`.
Accumulate positive and negative integer terms separately at a common binary
exponent, subtract their complete magnitudes once, and round once. No internal
floating operation, copied polynomial routine or coefficient table is used.

Working storage is bounded from the native exponent/significand limits and the
actual nonnegative degree, not from a guessed cancellation guard count. Provide
safe indexed word access through a caller-owned storage trait. This follows the
existing safe-provider boundary: crt stays allocation-free/unsafe-free, while
the guest adapter owns one heap allocation and guest-pointer access. No package
or dependency is added. Degrees0–32 need only kilobytes even for the complete
binary64 range; larger valid degrees use the same exact algorithm and a checked
storage-size calculation. Resource exhaustion fails visibly and does not
fabricate a numerical result. Invalid negative degrees remain an explicit
private argument policy, not a claim about undocumented Windows behavior.

The core preserves all coefficient products/range and cancellation, extracts
at least native precision plus guard/round/sticky bits, and uses the existing
exact packer. Exact representable tiny results incur no underflow; inexact
final tiny results do. Apply documented project DAZ/FTZ and signed-zero rules
explicitly. Quiet original signaling NaNs with INVALID and retain payload
policy; exact Windows private special/error/handler corners remain partial.
OS twins use D154 explicit ownership, without swapping ambient state.

Verify against an independently structured Python Fraction model that forms
exact rational powers and sums then rounds directly, plus degree0/1/32,
catastrophic cancellation, recovered intermediate range, both native formats,
all rounding/denormal/sticky states and actual typed DLL pointer/ABI tests.
Require0 ULP, correct classes/flags and unchanged state. Preserve the complete
100,000 raw plus100,000 stratified per precision/mode numerical budget and
>=100,000 tuples/mode per DLL exposure. Partial bookkeeping remains until all
independent and Windows-specific evidence is established.

Primary contract: Microsoft's
[floating-point primitives](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170),
_dpoly/_fdpoly/_ldpoly declarations and ascending-coefficient example.

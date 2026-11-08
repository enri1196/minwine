# D146. Preserve original signaling-NaN arithmetic descriptors in certified references (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before the reference-model edit. The first D142 full release suite
passes 16 tests; extended acceptance retains 64 pow class failures, with zero
finite bound, effect or semantic failures. They are `pow(sNaN,0)` and
`pow(1,sNaN)`: converting the signaling input to MPFR's mathematical NaN before
applying pow loses D122's signaling-NaN quieting/invalid rule, so MPFR returns
the quiet-NaN identity 1. The DUT correctly returns the first quieted original
NaN with INVALID and no semantic errno error.

Generalize the already required D122 original-input descriptor to ALL captured
approximate scalar arithmetic: if any relevant original operand is signaling,
assert the exact quieted FIRST NaN payload/sign and INVALID/Error::None before
comparing mathematical outputs. Count these policy cases explicitly. Ignore
unused operands for unary calls. Quiet NaN identity/Infinity cases continue
through the documented function-specific rules. No finite comparison, sample,
class requirement or error bound changes. This is reference input-fidelity,
not a production kernel change or a newly invented Windows behavior.

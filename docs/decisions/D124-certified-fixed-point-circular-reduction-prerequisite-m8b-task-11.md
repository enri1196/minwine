# D124. Certified fixed-point circular reduction prerequisite (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-28
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-28 at `bc5a052`. Implement a
safe integer Payne–Hanek-style reciprocal multiplication prerequisite,
not a floating division by a rounded pi. For finite binary64 `x`, multiply
its exact significand by independently generated `floor(2^2304 * 2/pi)`.
Bracket the product with the next integer reciprocal to certify the nearest
quadrant and residual sign; return an explicit ambiguity error if the bracket
straddles a half-integer or integer. Never guess. Return a signed 256-bit fixed-point
fraction of a quarter turn, with absolute error less than `2^-255`.
This absolute bound alone does not prove relative accuracy near trig zeros.
Tiny-argument paths, conversion to radians, polynomial kernels and their
complete function error budgets remain separate required work.

The generator uses Python's existing standard-library integer arithmetic:
no package, installation or production dependency is added. It encloses
`atan(1/5)` and `atan(1/239)` by directed integer rounding of each alternating
series term plus a bound for its tail. Machin's identity gives an interval
for pi; interval reciprocation certifies every emitted reciprocal bit.
Generate at 2560 working bits and cross-check at 2816 bits. Preserve the
script, certificate, inputs and commands under `tools/math/`.

Provenance: NIST DLMF [4.24.3](https://dlmf.nist.gov/4.24.E3) gives the
arctangent series. Machin's identity is independently verified by the tangent
addition formula with rational arguments and the first-quadrant range.
Payne and Hanek, *Radian reduction for trigonometric functions*, ACM SIGNUM
Newsletter 18(1), 19–24 (1983), is the algorithmic literature reference;
no implementation or table from another runtime is used.
See `tools/math/README.md` for the exact interval/error argument.

Private compatibility primitives remain required. The user confirmed in this
session that no actual Windows execution environment is available and asked
that missing proper checks be registered. Thus `_dexp`/`_fdexp`/`_ldexp`
and normalization mutation/ABI research are **unverified**, with no guessed
implementation or tested status. This is an evidence limitation, not a scope
change or permission to substitute Wine. Task 11 remains PROGRESS.

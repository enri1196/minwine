# D131. Exact complex construction, components and polynomial helpers (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-10-29
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded before implementation on 2026-10-29, after D130. Implement the twenty
retained E exposures: norm[f/l], _Cbuild/_FCbuild/_LCbuild,
_Cmulcc/_FCmulcc/_LCmulcc, _Cmulcr/_FCmulcr/_LCmulcr, creal[f], cimag[f],
conj[f], cproj[f]. No new dependency, unsafe exemption or reference framework.
Reuse the existing Outcome bits/extra as real/imaginary components and its
flag/error fields; extend the safe integer core with bounded sums of two exact
products. The existing 4,352-bit accumulator covers every alignment of two
binary64 products. Round EACH final component once, never an intermediate
product. Required error is exactly 0 ULP against independent rational models.

Representation functions preserve component bits, including NaN payloads and
signed zeros. Conjugation flips only the imaginary sign. Projection with any
infinite component returns positive infinity plus imaginary signed zero;
otherwise it preserves the input. These representation operations add no FP
flags. Polynomial helpers follow explicit IEEE component arithmetic (quiet
signaling NaNs, invalid infinity*zero/opposed infinities, directed cancellation
zeros, after-rounding tininess); these are project candidate edge policies,
not claims of actual Windows corner-case observation. Keep their Windows
error/handler and edge-behavior evidence gaps open and statuses partial.

Win64 uses Microsoft's aggregate structures, not GNU _Complex ABI. Use repr(C)
arrays of two f64/f32 at the DLL boundary; float complex is an eight-byte
aggregate and double complex a sixteen-byte aggregate. MSVC long double and
_Lcomplex components are binary64, never MinGW's extended-precision typedef.
Guest calls use explicit matching Microsoft-layout structures and check hidden
aggregate return, field offsets, shadow/register classes and per-DLL state.
The independent host model uses Python standard-library Fraction arithmetic
and integer-directed packing, not a copied Horner/product routine or glibc
norm symbol that does not exist. Preserve its exact seed/boundary protocol,
raw/stratified counts, commands, outputs and witnesses under tools/target.

Primary ABI/operation references: Microsoft [complex support](https://learn.microsoft.com/en-us/cpp/c-runtime-library/complex-math-support),
[construction](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cbuild-fcbuild-lcbuild),
[norm](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/norm-normf-norml1),
[complex product](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cmulcc-fcmulcc-lcmulcc),
and [complex-real product](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/cmulcr-fcmulcr-lcmulcr).
No foreign implementation/table is used. The analytic complex families still
require their separate branch-cut kernels and native-precision C reference
shim; exact component models do not establish their completion.

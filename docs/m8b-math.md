# M8b math test design (Task 09, D122)

This is the test specification for Tasks 10/11, written on 2026-10-28 at
`2b00751`. It adds no algorithms, features, dependencies, tests or accuracy
results. [D122](decisions.md#d122-m8-math-exports-exact-operations-and-reference-tests-m8b-task-09)
contains the complete export matrix (427 DLL/name pairs). No UCRT/ntdll math
target is dropped. The definitions below apply to every named variant and
alias, including retained functions the corpus does not import.

## Inventory and implementation boundary

Freeze inputs: D107, D119, first-match `api/scope.txt`, `api/status.txt`, the
generated x64 reference, and `target/m8b/imports/{missing.tsv,msvcrt-users.txt}`.
The latter covers companion DLLs, including `lua54.dll` and `python313.dll`.
`missing.tsv` alone is not an inventory of already implemented functions;
include the status/reference inputs and D119's complete subset too. At this
snapshot the reference SHA-256 is
`3b301c3d4e3f193dd4d7e2082849e1ffc2c83db662af459cb58fbdc46ab33110`,
scope is `188367ddc166b25ad442f0b3722a050727938a5d85d5ccf58eca1affaafaa074`,
missing-import inventory is
`76d8748ded3bb06b15ffc70228127d2558b8897de9968713ceaea0a50a0b6a44`.
These fingerprints identify design inputs, not future API-status expectations.
Regenerate imports with `cargo xtask api-status --corpus tests/corpus/bin`
after corpus changes, and reconcile additions explicitly in Task 21.

`crt::math` owns all safe, allocation-free algorithms and consumes a safe
operations interface. Providers in permitted guest files and host `sys`
supply precision-specific arithmetic/sqrt, optional hardware FMA and typed
environment access. Raw control-word writes are never exposed as arbitrary
safe integers: validate masks/reserved bits, preserve processor-required bits,
and use an owned snapshot/restore guard. No raw guest pointer, FFI, inline
assembly or `unsafe` enters `crt`, including its tests. Host tests call safe
`sys` wrappers. The interface is not an unsafe trait: an incorrect provider
can produce a wrong answer but cannot invalidate Rust memory safety.

Pass rounding mode, denormal mode and exception policy explicitly to the
algorithm; return numerical outputs plus semantic flags and error information.
Primitive providers must not rely on the optimizer respecting dynamic rounding
of ordinary Rust floating expressions. Instruction wrappers have observable
compiler side effects and cannot be folded into host libm or unrestricted
floating expressions. Scratch evaluation masks exceptions and restores all
incoming state before final flags are published. Restore state before calling
any guest callback, including on early returns. A flag raised by an intermediate
polynomial operation is not automatically a specified flag of the exported
function. Tests inspect this distinction.

SSE2 is required; optional AVX/FMA dispatch checks CPU **and OS** state. A
software FMA provider is always available. Compare hardware and software result
bits/flags on capable CPUs; force software in CI even on a capable host.
An SSE2-only job must execute the suite without SIGILL. Builds never use
`target-cpu=native`. The x87 environment is saved/observed as a preservation
check, not used to implement Windows binary64 by excess intermediate precision.

## References and CI gate to implement in Tasks 10/11

Add default-off `math-reference` features to `crt` and `sys`. `crt` may acquire
only a target-gated Linux/GNU/x86-64 **dev-dependency** on `sys`; the feature
enables `sys/math-reference`. `sys` must not depend on `crt`, which would
create a cycle. A `math_reference` integration-test target requires that
feature; the guest workspace and normal `crt` dependency closure never enable
it. These are the only dependency changes authorized by this design, for the
later implementation tasks. No third-party math/FFI/build crate is needed.

Within feature-gated `sys::math_reference`, safe Rust `reference_sqrt64`, etc.
call private `glibc_sqrt64` declarations with `link_name = "sqrt"`, linked to
`m`. Other types/functions use distinct names with the same rule. The DUT is
always `crt::math::sqrt`, etc.; never a host `no_mangle` C math symbol or an
unqualified `sqrt`. Export adapters are compiled in the guest workspace only.
No reference wrapper calls back into the DUT. `frexp`, `modf`, `remquo` and
environment functions copy foreign output pointers into owned Rust results in
`sys`, not in `crt` tests.

For complex references use a test-only C ABI shim in `sys` accepting separate
real/imaginary input and output pointers; it calls glibc complex functions
without reproducing their algorithms. This avoids assuming Microsoft's complex
struct ABI equals SysV C `_Complex` ABI. Build it only with the target/feature
gate, using system `cc` with `-fno-builtin -fno-fast-math -frounding-math`, no
LTO and no new build package. Real/imaginary extraction, construction, norm,
integer and classification helpers can also use independent exact bit/rational
test models; they have no requirement for a nonexistent same-named glibc symbol.
Map Windows `long` (32 bits) explicitly: do not use host `lrint`/`lround`'s
64-bit `long` as a Windows range oracle. Use the host long-long reference plus
an independent 32-bit representability check. Windows
[`_scalb`/`_scalbf`](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/scalb)
take a 32-bit `long` exponent: compare with an appropriately adapted
`scalbn` reference, not GNU `scalb`'s floating-exponent signature.
Never round a binary64 result to binary32 as a
stand-in for the native `*f` reference: that can double round.

CI must run, with bounded timeouts, both the existing default suite and:

```sh
rustc -Vv
cargo -V
ldd --version
cc --version
cargo test -p crt --features math-reference --test math_reference -- --test-threads=1
cargo test -p crt --release --features math-reference --test math_reference -- --test-threads=1
cargo xtask check-lints
cargo xtask check-guest-unsafe
cargo xtask check-guest-binaries
```

These feature/test names are future commands, not commands run by Task 09.
Wire both reference invocations into the host CI gate/`xtask ci` in Task 10
(extend it for the rest of the matrix in Task 11). Report an unavailable target
or symbol as a failed gate. Do not use an ignored test, weak symbol, try-and-skip
logic, or the implementation as fallback. Record one fixed smoke call for
every **used** reference symbol, including environment and pointer-output calls,
before sampling. Linking and smoke execution must succeed on the actual CI
glibc; listing exported symbols alone is insufficient. Resolve/record the
loaded reference library paths, GNU version, ELF build ID and file SHA-256.
Inspect the linker map/ELF symbols to establish that reference calls resolve
there and DUT names resolve to Rust `crt`, with no host math-symbol definitions
in the DUT. A test that substitutes an incorrect mock DUT must be detected by
the comparator (a separate harness check, not an accuracy result).

The current reference host is glibc 2.44, rustc 1.97.0
(`2d8144b7880597b6e6d3dfd63a9a9efae3f533d3`, LLVM 22.1.6), Cargo 1.97.0
(`c980f4866`), GCC 16.2.1 (20260810), Linux x86-64/GNU. Keep the existing
Rust pin and CI runner (`ubuntu-24.04`); do not silently upgrade CI to reproduce
the local glibc. Version differences get separate reports, with no exemption
from the bounds. No new glibc pin is needed for this decision.

Build the ordinary host/guest paths with the feature off and audit their
dependency closures/imports. In particular ntdll imports nothing; CRT DLLs may
import only their declared guest DLLs, never `libm`, host C math or a compiler
libm fallback. The CLI's unrelated system dependencies are not evidence that
`crt` implements math via libm. Preserve all lint levels quoted in D122.

## Numerical and observable acceptance

For each call save both MXCSR and x87 environment, set the requested mode,
mask traps for host comparison, disable FTZ/DAZ, seed errno with a sentinel,
and test with both clear and preexisting sticky flags. Run reference and DUT
from **separate identical snapshots**, capture their results/effects before
formatting or comparison can change flags, and restore the original environment
with a guard. Tests are serial on a thread and include multithread isolation
tests. Never compare errno numeric constants across Linux and Windows; compare
semantic categories through the adapters. `doserrno` remains unchanged by a
pure math error unless a particular Windows API explicitly says otherwise.

The E set is D107's entire exact group plus `fabs`, exponent/rounding/selection
aliases and the exact auxiliary operations in the table below. A correct
finite nonzero E result has identical bits to the correctly rounded specified
operation; an exactly representable answer must never incur rounding. A
hardware instruction needs its precision/rounding argument checked; a software
implementation needs an exactness argument (integer decomposition, enough
precision plus guard/round/sticky information, or interval exclusion of the
rounding midpoint). FMA must preserve the full intermediate product/range and
round once. Random agreement with glibc is not that argument.

| Operations (all retained precisions and aliases) | Result contract and decisive independent checks |
|---|---|
| `sqrt`, `fma`, `fdim`, scaling (`ldexp`, `scalbn`, `scalbln`, `_scalb`) | Round the exact real operation once in the active mode. Check sqrt neighbors by exact integer squares, FMA by exact significand product/sum including cancellation and range recovery, fdim's positive exact difference or +0, and scaling by exact exponent/significand arithmetic. |
| `floor`, `ceil`, `trunc`, `round` | Respect their own direction; `round` ties go away from zero. Signed zero survives negative-to-zero cases. Integer/halfway neighborhoods establish independence from ambient rounding. |
| `rint`, `nearbyint`, `lrint`, `llrint`, `lround`, `llround` | First two and `*rint` follow active mode; `*round` ties go away. Integer conversions use Windows destination widths; out-of-range/NaN/infinite inputs are invalid, not saturation. Test the integer-indefinite result and invalid effect separately; `nearbyint` preserves an old inexact flag without adding one. |
| `fmod`, `remainder`, `remquo` | fmod uses quotient truncated toward zero; remainder/remquo use nearest integer quotient with ties even, independent of ambient mode. Exact significand division verifies the residual and zero sign. Check remquo's quotient sign and at least three low bits independently (not glibc's unspecified extra quotient bits). |
| `frexp`, `modf` | Check both outputs, exact reconstruction and sign, subnormal normalization and finite fraction interval. Pointer copy-out is an ABI check. Integer frexp output for NaN/infinity is unspecified and is not asserted. |
| `fmin`, `fmax`, `copysign`, `_chgsign`, `fabs`, `nextafter` | Selection/sign/step bits are exact. Project zero-tie rule: min(-0,+0) = -0, max(-0,+0) = +0 in either argument order. nextafter compares equality first (return target, including its zero sign), otherwise takes exactly one representable step toward target. |
| `logb`, `_logb`, `ilogb`, class/sign/compare helpers | Exponent extraction and Windows classification/ordering codes are exact. Zero/infinity/NaN and integer exponent sentinels are separate cases, not finite ULP samples. |
| `nan`, `nanf` | Parse payload strings safely, produce a quiet NaN. Record construction bits as a project policy, but do not claim glibc/Windows payload identity without a specified contract. Invalid tokens still produce the specified NaN category. |
| Integer abs/div families | Exact integer result and quotient/remainder identity in the defined domain, with Windows widths and truncation toward zero. Minimum-integer abs and overflowing division are outside the C defined domain; zero-divisor/overflow exception ABI probes are separate, not glibc numerical comparisons. |
| Complex construction, extraction, conjugation, projection | Exact components/sign changes; projection of an infinite input has infinite real component and correctly signed zero imaginary component. Treat branch-side signs separately from component ULPs. |

For every A function (real transcendentals, Bessel and analytic complex math),
the sampled finite result must be within **1 representable step** of glibc in
the same precision and mode. Complex outputs must pass component by component;
a vector norm cannot hide an inaccurate small component. `norm*` and complex
multiply helpers use an independent exact rational component model rather than
a fictitious glibc `norm` symbol; require correctly rounded components for
these polynomial operations. Accept no Bessel exception without another
decision with its named function/domain/bound. Even a single failing input
fails the gate and is retained for replay. Arguments and coefficients come
from our derivations, never from glibc/musl/fdlibm/Wine implementation tables.

For finite **nonzero** results use D122's ordered-bit distance (`~bits` for
negative, `bits | sign_bit` for positive; absolute difference, fixed-width
unsigned arithmetic). Check classification first. If either result is zero,
require both to be zero with equal signs; if either is infinite require both
to have the same infinity/sign; if NaN is expected require a NaN of the required
quiet/signaling class. Do not turn infinity/finite, zero/subnormal, or opposite
zero signs into an allowed distance of one. Never subtract NaN bit patterns.
No relative-error metric or printed `%.15g` output establishes these bounds.

Each case has separate assertions/counters for:

1. Finite accuracy/exact bits and integer/secondary outputs.
2. Signed zero and its sign for both inputs and all outputs.
3. Infinity classification/sign and specified finite-to-infinite boundaries.
4. Quiet/signaling NaNs, propagation versus generated NaN, and payload policy.
5. Subnormal input/result preservation; normal/subnormal and subnormal/zero
   transitions. Gradual underflow and FTZ/DAZ records are separate.
6. Domain/invalid and pole/divide-by-zero behavior.
7. Overflow (inexact plus overflow, correct infinity or finite endpoint for
   mode/sign) and underflow (tininess **after rounding** plus inexact for the
   IEEE numerical operations). Exact tiny answers must not spuriously acquire
   IEEE underflow; Windows APIs may additionally report a documented range
   error, checked independently.
8. Required/forbidden flag deltas, preserved old flags/control, errno category,
   unchanged doserrno, handler calls/arguments/overridden result, and trap path.

Computed invalid results are quiet NaNs; the project's default generated
encoding is negative canonical quiet NaN (`fff8000000000000`/`ffc00000`).
Arithmetic propagation quiets a signaling NaN and records invalid unless a
Windows function explicitly forbids that effect. Bit-only sign/abs operations
preserve payload and quiet/signaling bits while changing only specified sign
bits. Generic NaN tests compare categories, not host-chosen payload/sign;
dedicated bit-transform tests check their stronger preservation rule.
For arithmetic with several NaNs, choose the first NaN operand in argument
order after applying function-specific invalid/special cases. This propagation
policy is explicit project behavior, not a claim that Windows guarantees a
particular payload. `fmin`/`fmax` choose the numerical operand for one NaN,
quiet a both-NaN result, and add no flags/errno/handler effects per the Windows
contract, including with signaling input. Use Windows self-checks where glibc
flags or zero selection differ.

Required effects are not all glibc effects. In particular `nearbyint` forbids a
new inexact, `rint` requires it for finite nonintegers, and exact residual/sign/
decomposition/selection operations add no inexact for an exact result. For
`floor`/`ceil`/`trunc`/`round` choose no new inexact (C permits this choice).
A functions do not promise exact inexact-flag parity where the standards leave
it unspecified; require preservation of existing flags and the documented
domain/pole/range effects. The per-function test descriptor must enumerate
required and forbidden effects before its implementation is accepted. A
reference discrepancy is a failed investigation, never permission to replace
the Windows contract with glibc's errno or `_matherr` behavior.

`__setusermatherr` registration and callback ownership are per DLL; test null,
replacement, handled/unhandled return, a handler changing the proposed result,
and errno preservation versus default error reporting. `__fpecode` returns the
owning CRT's per-thread error-code cell. `_fpieee_flt` is tested with synthetic
supported/unsupported floating-point exception records and callback mutation,
plus real masked/unmasked guest exceptions. `_except1` gets the compiler-helper
ABI/exception-record tests, not an invented same-named host libm comparison.
ntdll's math adds hardware effects but does not access another CRT's errno or
handler. Pure successful CRT math leaves the caller's errno sentinel alone.

Control APIs have exact masked-update/return-state tests, invalid-control and
null/bad output-pointer cases, and x64's unsupported precision-control path.
`_control87` and `_controlfp` differ on the denormal exception mask; test it.
Map `fe*` constants and `fenv_t`/flag-object layouts at the guest ABI boundary;
never memcpy a Linux host `fenv_t` into a Windows guest record. Test save/set,
hold/restore, clear/test, flag-object round trip, unsupported rounding values,
`_statusfp`, `_clearfp` and `_fpreset`, with independent MXCSR observation.
`__fpe_flt_rounds` must reflect each effective rounding mode. The FMA3 enable
APIs return effective capability/selection, not merely the last requested bit.

## Primitive contracts (P in D122)

The documented Microsoft primitive families are retained; they cannot be
dropped merely because glibc lacks their symbol names. Classification, sign,
unordered/ordered comparison, pointer classification, truncation below a binary
exponent, power-of-two scaling and unscaling get independent bit/integer
models. Check mutated values, integer/exponent outputs and return class codes.
Compare `_dlog`'s base choices to the appropriate log/log10 reference and
`_dsin`'s quadrant choices to the signed sin/cos references, avoiding a rounded
`x + quadrant*pi/2` in the reference path. `_dpoly`'s coefficients are in
ascending degree; test exact rational polynomial evaluation (0-ULP correctly
rounded result) with controlled arrays, degree and coefficient/input bits,
not another copy of the DUT's Horner evaluation. Include degree 0 and 1 and
degrees up to 32 with cancellation, overflow and underflow.

For `_dexp`/`_fdexp`/`_ldexp`, Microsoft's current primitive page describes
construction from `y * 2^exp`, despite the helper name and its extra input
pointer. The page also warns about these compatibility primitives. Preserve
that documented description as a behavior hypothesis, **not verified Windows
behavior**: before implementing this family in Task 11, probe Windows' actual
mutation/classification and input dependence and record a correction if needed.
Normalization helpers similarly need all mutated 16-bit words and return
values checked against the Windows ABI, not just the normalized real value.
These are explicitly retained implementation research obligations; they do
not justify inventing an algorithm from a name or reducing M8 scope. Do not
mark their API status `tested` on a guessed composition. No user decision is
needed to retain them; Task 11 cannot close until these contracts are verified.

## Deterministic sampling

Use SplitMix64, fully specified so that a PRNG package is unnecessary. Each
output advances state modulo 2^64 by `0x9e3779b97f4a7c15`; mix by xor with
right-shift 30, multiply by `0xbf58476d1ce4e5b9`, xor with right-shift 27,
multiply by `0x94d049bb133111eb`, then xor with right-shift 31. All products
wrap at 64 bits. The initial state is exactly the seed, before the first
advance. Consume outputs in argument order, including integer arguments.

| Stream | Initial state (hex) | Use |
|---|---|---|
| binary64 | `4d38425f4d415448` | Full-bit binary64 operands and integer arguments |
| binary32 | `4d38425f46333221` | Native binary32 operands from low 32 bits; no binary64 narrowing |
| boundaries | `424f554e44415259` | Stratified mantissas, boundary traversal and auxiliary coefficients/tags |
| state/ABI | `454e565f41424921` | Valid control/state transitions and ABI sequence generation |

Reset streams per base function, precision, rounding mode and provider. Do not
salt with unstable hashes or test ordering. Start aliases at their base's
identical stream; their replay is separate ABI coverage, not extra independent
accuracy samples. A replay index plus bits identifies a failure independently
of future PRNG or test ordering changes.

For **each unary binary64 numerical function**, use 100,000 raw 64-bit draws
and, additionally, 100,000 exponent-stratified draws in **each** of the four
modes. For a binary function draw 100,000 ordered pairs plus 100,000 stratified
pairs; for a ternary function draw the same counts of triples. Thus fma gets
400,000 raw triples and 400,000 stratified triples across four modes, not
100,000 shared between modes. Binary32 variants get the same counts of native
32-bit operands. MSVC long-double variants repeat binary64 counts. Raw NaNs
and infinities count in raw sampling but enter separate classification checks.

For stratified binary64 operand `j` at tuple index `i`, exponent field is
`(i + 683*j) mod 2047`, sign is the next PRNG output's high bit, and fraction
is its low 52 bits. This covers both signs and every finite exponent including
zero/subnormal for each operand; stride 683 is coprime to 2047. Binary32 uses
`(i + 85*j) mod 255` and low 23 fraction bits. Integer arguments use low bits
at their Windows ABI width; additional boundary sets supply extreme integral
exponents and Bessel orders. Functions with output pointers sample only their
input values, not random addresses. Functions with extra integer/control
arguments sample tuples: e.g. `ldexp(x,n)`, `_jn(n,x)` and `_dpoly(x,table,n)`.
Complex unary/binary functions consume two/four scalar inputs per tuple.

Do not let an invalid domain exhaust the test budget: after raw and stratified
sets, add **100,000 domain-valid inputs/tuples** per function/mode whenever fewer
than 100,000 finite comparisons were reached. Map to the domain with an
explicit function descriptor (positive finite for logs, [-1,1] for inverse
circular functions, |x|<1 for atanh, x>=1 for acosh, valid Bessel-y domain).
Generation must be independent of a DUT result. Record the supplemental count.
Out-of-domain cases still test error behavior and are never silently discarded.

`nan` payloads and control/error APIs lack a binary64 mathematical input: give
each 100,000 deterministic token/state/record cases plus their boundary matrix,
and record a nonnumeric metric, not fictitious ULPs. The `_fltused` data symbol
gets export-kind/value/access ABI checks rather than sampling. For primitive
polynomials use the tuple budget for inputs/degree/coefficients. Repeat
documented secondary modes (log base, sine quadrant) over the complete numeric
budget, not a single arbitrary flag value.

## Targeted additions to every seeded run

All numerical families get both signs of zero, minimum/maximum subnormal,
minimum normal, maximum finite, infinities, several signed quiet/signaling NaN
payloads, exact integers, and adjacent representable values. Enumerate bit
neighbors (at least 16 on either side) of each applicable boundary. Explicit
binary64 anchors include `0000000000000001`, `000fffffffffffff`,
`0010000000000000`, `3fe0000000000000`, `3ff0000000000000`,
`4330000000000000`, `7fefffffffffffff`, and their sign variants; use the
corresponding native binary32 encodings, not decimal-parsed approximations.

| Family | Additional boundary requirements |
|---|---|
| Rounding/conversion | ±half integers, ties even/away, adjacent values, ±2^23/2^24 and ±2^52/2^53; Windows i32/i64 conversion endpoints and one input step beyond. |
| sqrt/FMA/fdim | Exact squares and halfway-square tests; product low bits, halfway sums, huge product with finite cancellation, opposing infinities, 0*infinity, tiny cancellation and both zero signs. |
| Residuals/scaling/stepping | Exact quotient ties, divisors of radically different exponent, quotient overflow without residual overflow, zero divisor, infinite dividend/divisor, powers of two across all exponents, subnormal/normal and finite/infinity steps. |
| exp/log/power | Neighborhoods of 0 and ±1, exact powers of two, overflow/underflow thresholds for every mode, expm1/log1p cancellation, negative-base integral and nonintegral exponents, odd/even transitions near 2^52/2^53, 0^0, x^0, 1^infinity and all signs. |
| Circular/reduction | Every reduction-table boundary used by the actual algorithm; neighbors of multiples of pi/2, quadrant switches, zeros and tangent poles over small and extreme exponents through maximum finite. Derive neighbor encodings with documented high-precision tooling/intervals, never host `n*pi` as ground truth. |
| Inverse/hyperbolic/cbrt/hypot | Domain endpoints ±1, acosh(1), atanh poles, tiny arguments, overflow transitions, cbrt exact cubes, hypot large/small unequal operands without intermediate overflow/underflow. |
| erf/gamma/Bessel | erf/erfc tails and cancellation, gamma/lgamma poles at nonpositive integers, sign changes/overflow; Bessel roots and ±16 neighbors, order/argument transition regions, n = 0, ±1, small and very large i32 orders including endpoints. Root brackets must be independently generated, not located by the DUT. |
| Complex | Both sides of every branch cut with ±0 imaginary/real component, origin, poles, mixed infinities/NaNs, disparate component exponents and cancellation. Check each component, branch-side signs and conjugation identities separately. |
| Environment | All four round modes, FTZ and DAZ combinations as supported by MXCSR_MASK, every individual/preset sticky flag, unrelated preexisting flags, masks and reserved bits; no clobbered x87 controls; FMA enabled/disabled/unavailable. |

Each future algorithm's reduction partitions/constants add their exact input
boundaries and midpoint hard cases to a committed fixture before its accuracy
claim is accepted. Record how any high-precision vectors were generated; a new
tool dependency requires a separate decision first. These targeted sets and
independent exact models supplement sampling; none can be replaced by passing
the approved corpus vectors or rounded guest output.

## Evidence and guest replay

Write machine-readable rows under `target/m8b/math/<run-id>/`, plus a summary.
Each row identifies the DLL/export/base function, contract E/A/S/P, precision,
round mode, FTZ/DAZ, CPU/provider/dispatch, seed, sample-set and counts, reference
versions/identity, and max finite ordered distance. For **each function and
mode**, keep the exact maximizing input bit tuple, integer arguments, secondary
flags/coefficients/tag bytes, DUT/reference output bits, integer/secondary
outputs, flags and semantic error categories. Keep a witness even if max is 0;
record `not-applicable` with reason for nonnumeric functions, never a false
zero-ULP result. Distinct providers/precisions/glibc versions get distinct rows.
Record separate counts and first witnesses for every special/state failure,
since an apparently good finite maximum can coexist with a broken NaN or errno.

Add a replay option accepting these exact hex inputs and environment, plus
unit-test fixtures for regressions. Gate on zero special/state failures, zero
E-distance violations and zero A distances above 1; a missing descriptor,
empty finite set, missing reference or missing exposure replay is a failure.
Report subnormal/zero transitions as special failures even when encodings are
adjacent. Numerical maxima are **pending until Tasks 10/11 run**, not assumed
to be zero by this document.

Replay every retained DLL/export alias with the same numeric/special inputs
through guest cases using dynamic imports or explicit imports, so header
inlining/builtins cannot accidentally test the compiler. Check Win64 register
classes, shadow space, preserved registers, pointer output width/order/faults,
complex structure return ABI, data-versus-code exports and per-DLL errno/
handler ownership. Full 200,000-tuple-per-mode accuracy is required for each
base implementation; each alias/exposure replays at least 100,000 input tuples
per relevant mode plus all targeted cases. Confirm `_o_` call signatures from
the Windows headers/ABI rather than assuming the prefix alone proves a safe
forwarder. No alias may make a second CRT own the caller's state.

Unmasked exceptions run as individual bounded guest processes and check full
NTSTATUS/SEH records and control restoration. Distinguish a required exception
from an unexpected SIGILL or harness fault. Windows-specific state differences
use self-checking `oracle = no` cases (D49); Wine is not the Windows or numerical
exactness oracle. Rounded `%.15g` goldens remain D107 integration tests only.

Task 21 audits the entire D122 matrix and its named already-later msvcrt
ledger. It must not advance M8 with unimplemented private/complex/alias entries,
or claim `tested` from a 1-ULP maximum alone. This design intentionally leaves
the implementation/research to Tasks 10/11 while freezing its full obligation.

## Task 10 implementation arguments (D123)

The exact core operates on binary encodings and uses no host float arithmetic.
Normal values decode to an integer significand times a power of two; subnormal
values use the same identity without the hidden leading bit. Every normal or
subnormal source encoding therefore has an exact integer representation.

- Integral rounding splits that significand at the binary point. The removed
  leading bit and OR of all lower bits distinguish below-half, halfway and
  above-half exactly; sign and retained parity select the prescribed direction.
  No decimal arithmetic or large additive rounding constant is involved.
- `frexp` moves the most significant nonzero bit to the fraction interval and
  adjusts the exponent inversely. `modf` partitions significand bits at the
  binary point. Neither loses bits, including for minimum subnormal. Signs and
  exceptional encodings have explicit separate branches.
- Finite residuals normalize significands, then perform binary long division.
  Before each doubling the partial remainder is below the divisor, so a u64
  holds both values even at binary64 precision. The last quotient bit records
  parity for remainder's halfway ties. Selecting the complementary remainder
  when needed gives nearest-even quotient semantics without forming an
  overflowing floating quotient or product. The final residual is representable.
- FMA forms the exact 106-bit product, aligns it and the exact addend by binary
  exponent, then adds/subtracts magnitudes before rounding. The bounded 68-word
  accumulator covers every binary64 product/addend exponent separation and
  cancellation; it never saturates a product at the destination range. Exact
  cancellation chooses the rounding-contract zero sign.
- Packing reads the full retained significand, guard and sticky bits once.
  It handles carry, subnormal rounding, directed overflow endpoints and
  after-rounding tininess. `ldexp` changes only the exact binary exponent;
  `fdim` selects +0 or uses the exact difference accumulator. The shared packer
  is therefore their only rounding point.
- Selection, abs/copy-sign and nextafter transform encodings directly. They
  cannot accumulate arithmetic error. Nextafter's range flags are specified
  independently from representability, including an exact subnormal step.
- Positive finite square root uses SSE2 at the destination precision and
  explicit rounding in a private masked gradual-underflow environment, then
  restores incoming controls/flags. Zero, infinity, negative input and NaN
  classification precede that instruction. No excess precision is used.

Independent exact unit vectors exercise ties, cancellation after intermediate
overflow, signed zeros and the normal/subnormal midpoint. The debug/release
reference suite adds the complete seeded/stratified and targeted matrix; those
measurements complement these arguments, rather than proving them by sampling.
The reference provider now uses explicitly verified libm addresses (D123),
because the host compiler runtime can supply hidden same-named functions.
NaN/selection rules, the permitted integral-rounding inexact choice, exact
residual effects and after-rounding tininess have their own assertions where
glibc's observable behavior differs; numerical bounds remain zero ULP.

## Task 10 results and replay

On 2026-10-28, the complete Task 10 suite passed in debug and release: each
profile made **65,581,352 calls**, covering 19 function families (the D107
group plus fabs), both precisions and all four modes: 152 report rows. Every
row's worst finite ordered distance was **0**. The 100,000 raw and 100,000
stratified counts per function/precision/mode are supplemented by the boundary
matrix and domain-valid inputs. A passing sample result complements the
exactness arguments above; it is not a proof by random sampling.

Per-run `target/m8b/math/<run-id>/results.tsv` preserves reference symbol/library
addresses, glibc/toolchain versions, library hashes/build IDs, counts, special
and separately checked policy cases, and the maximizing input bits plus full
DUT/reference outcomes (secondary outputs, flags and errors). The latest
successful profiles are also copied to `exact-debug.tsv` and `exact-release.tsv`.
Host CI runs both profiles under a bounded command and uploads the entire
report directory even on failure, preserving per-run/per-version evidence.

Replay a particular input without rerunning the whole sample matrix:

```sh
MINWINE_MATH_REPLAY='fma,64,0,7fefffffffffffff,4000000000000000,ffefffffffffffff,0' \
  timeout 120s cargo test -p crt --features math-reference --test math_reference \
  replay_exact_math_case -- --exact
```

Fields are function, precision (32/64), mode (0 nearest/even, 1 down, 2 up,
3 toward zero), three hexadecimal input encodings and a signed decimal ldexp
exponent (0 otherwise). Replay never disables the full CI suite.

`math_exact` passes against debug and release DLLs. It exercises 72 numeric
exposures/aliases with 100,000 tuples per mode, boundary replay, old flags,
FTZ/DAZ, separate CRT errno/handlers, seeded state transitions, controlled
callback conversions, pointer exceptions and five actual unmasked SIMD SEH
types. `math_smoke` separately matches its pinned `wine-11.20` golden, with
math printed as `%.15g` solely for ABI/format integration. The ten exact unit
tests and SIMD mask/priority regression test also pass. Detailed command exits
and initial resolved failures are in Task 10's execution record.

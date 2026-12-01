# M8b math test design (Task 09, D122)

This is the test specification for Tasks 10/11, written on 2026-10-28 at
`2b00751`. It adds no algorithms, features, dependencies, tests or accuracy
results. [D122](decisions/D122-m8-math-exports-exact-operations-and-reference-tests-m8b-task-09.md)
contains the complete export matrix (427 DLL/name pairs). No UCRT/ntdll math
target is dropped. The definitions below apply to every named variant and
alias, including retained functions the corpus does not import.

## Current mathematical reference contract (D142)

On 2026-10-29 the user explicitly authorized **"Use MPFR/MPC; preserve accuracy"**.
Approximate scalar acceptance now uses correctly rounded MPFR; analytic complex
components use MPC directed intervals with exact native rounding. **The <=1 ULP
limit, exact 0 ULP limit, 427-pair scope, original seeds/budgets and independent
Windows state/error/handler/special-class requirements are unchanged.** All
glibc bit/class/effect comparisons and first/worst witnesses are retained as
diagnostics. Historical execution records below preserve the rules/results
that applied when they ran; D142 supersedes their approximate glibc gate.

Reference tools build automatically for the existing host reference test target.
MPFR/MPC/GMP are unmodified host-only development/CI dependencies, never a
production implementation. Missing tools/libraries, unsupported operations,
unresolved intervals, dropped inputs, >1 ULP, class, semantic-error or required
flag disagreements fail. Native-format MPFR preserves ternary information
through subnormalize; underflow is derived from inexactness and final tininess,
not copied blindly from MPFR's underflow flag. MPC intervals independently
check its native-format component emulation. Details and commands are in
`tools/math/README.md` and D136/D138/D141/D142. No user package installation or
download was performed. IMPLEMENTED=7 and Task 12 remain unchanged.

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

The current reference host is glibc 2.44, rustc 1.100.1
(`20ddd01716a87c0fcf06ae4752d85a4abc15bcdf`, LLVM 23.1.5), Cargo 1.100.1
(`3acc79c0c`), GCC 16.2.1 (20261122), Linux x86-64/GNU (D622; before it
rustc 1.97.0 with LLVM 22.1.6 and GCC 16.2.1 20260810). Keep the existing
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
| `rint`, `nearbyint`, `lrint`, `llrint`, `lround`, `llround` | First two and `*rint` follow active mode; `*round` ties go away. Integer conversions use Windows destination widths; out-of-range/NaN/infinite inputs are invalid, not saturation. D130 corrects the invalid lrint/llrint result to Microsoft's documented zero with invalid; lround/llround invalid-return verification remains open. Test result and invalid effect separately; `nearbyint` preserves an old inexact flag without adding one. |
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

## Task 11 prerequisite implementation (D124, incomplete)

The first prerequisite is `crt::math::reduce_pi_2`, integer reciprocal
multiplication across the finite binary64 exponent range. It returns a
quadrant modulo four and a signed 256-bit fraction **of pi/2**, rather than
a rounded radian remainder. The certified absolute error is less than
`2^-255` in these units, conditional on a successful interval certification.
Nonfinite inputs and an uncertified quadrant/residual sign return explicit
errors. No ambient FP instructions, allocation, provider or unsafe code is
used. This is not yet a full-domain sin/cos implementation: a caller still
needs a radian conversion/kernel error budget, tiny paths, and a resolution
of any ambiguity return before claiming the entire declared domain.

`tools/math/README.md` supplies the derivation, literature, exact bound and
reproduction commands. The generator preserves its 2560-/2816-bit directed
integer certificates and independently derives the 2304-bit reciprocal table;
its 3072-bit pi-division intervals produce 4,980 boundary fixtures. The existing
`math_reference` integration target now checks those fixtures and runs 100,000
raw plus 100,000 stratified reduction inputs in each of four rounding modes
(800,000 total), checking range, sign symmetry and unchanged MXCSR/x87 status.
These seeded **invariant checks do not compare random residuals with an
independent accuracy oracle**, and are not per-export ULP or ABI acceptance.
The rational fixtures check absolute residual error and quadrants independently
of the production reciprocal table and limb multiplication.

`python3 tools/math/inventory.py` emits the entire D122 matrix, checks all
427 unique DLL/name pairs against the generated reference and actual export/
status files, and preserves absent entries as `missing`. The pickup inventory
has 74 existing `tested` entries and **353 missing**. No new DLL export is
implemented in this prerequisite checkpoint, no API status is promoted, and
no golden is changed. `IMPLEMENTED` stays 7.

The user confirmed no Windows execution environment is currently available.
Proper Windows mutation/classification/ABI checks for private primitives
therefore could not be performed. `_dexp`/`_fdexp`/`_ldexp` and normalization
behavior remain unverified; no guessed behavior or Wine substitute is accepted.
All other remaining families, alias/type/data/error/control exposures, full
reference sampling and new focused guest cases remain required by D122.
Task 11 stays PROGRESS. Raw checkpoint logs and matrix:
`target/m8b/task11/`; full exact-operation reports remain under
`target/m8b/math/`.

## Task 11 exact auxiliary extension (D125)

The next independent group exposes sixteen UCRT names: `scalbn`, `scalbnf`,
`scalbln`, `scalblnf`, `_scalb`, `_scalbf`, `logb`, `logbf`, `_logb`,
`_logbf`, `_chgsign`, `_chgsignf`, `_finite`, `_finitef`, `_isnan`, `_isnanf`.
No `_o_` ABI is inferred from a prefix: those matrix entries remain open.
This extension does not implement the exponential/logarithmic A families.

Scaling shares the exact integer packer described under D123; there is no
new rounding stage or coefficient. All Windows exponent parameters are i32,
including `scalbln`'s `long`. Reference `scalbln[f]` explicitly widens that
i32 to GNU `long`; GNU `scalb` is not called. `_scalb[f]` goes through the
existing ldexp algorithm with its own exported error name. A new
`takes_exponent` descriptor keeps integer sampling, targeted exponents and
handler argument conversion consistent for all three base functions.

For finite nonzero `x=m*2^e`, logb is exactly
`e + floor(log2(m))`. Counting the highest integer significand bit gives
that exponent without an approximate logarithm; its magnitude is at most
1074, so it is exactly representable in either destination format. Special
values are separate branches. Pole errors now have an explicit semantic
variant mapped to `_SING` (2) and UCRT ERANGE. NaNs quiet according to D122;
the UCRT adapter additionally reports Microsoft's documented domain error,
without inventing an invalid flag for a quiet NaN.

Sign reversal flips only the representation's sign. Finite/NaN helpers use
exponent/fraction categories, ignoring FTZ/DAZ and adding no flags, errno,
doserrno or handler effects. The representation contract preserves all NaN
payload and signaling bits where no arithmetic is specified.

The existing reference target is extended to 22 numeric bases, 176
function/precision/mode rows, including native `logb[f]`, `scalbn[f]` and
`scalbln[f]` at verified libm addresses. Each row retains 100,000 raw plus
100,000 stratified tuples, optional domain supplementation and explicit
maximizing inputs. Scaling additionally tests every power exponent through
both range endpoints, +/-16 encodings around one and both input signs.
The exponent/sign/category model test adds an independent integer normalization
model, the complete bit boundary set, and 200,000 inputs per precision/mode.
Its non-ULP records are `target/m8b/math/auxiliary-{debug,release}.tsv`.
The new `math_aux` guest case dynamically calls all sixteen names, 100,000
raw tuples per name/mode plus signed +/-16 boundary neighborhoods. It checks
return register classes, i32 exponent arguments, preserved controls/sticky
flags, FTZ/DAZ for representation helpers, UCRT errno and unchanged msvcrt
errno/doserrno; focused probes check pole/quiet-NaN reporting and handler
replacement/arguments. Scaling exposure replay compares the common operation;
independent numerical accuracy is established by the native host references.

Raw validation and the updated full matrix live in
`target/m8b/task11/auxiliary/`. Private primitive Windows evidence remains
unavailable as confirmed by the user; the rest of Task 11 remains required.

D125 validation results (2026-10-28): full debug **and release** numeric
reference tests pass, **72,501,336 calls each, 176 rows each, all 0 ULP**,
with required special/effect assertions. Both independent-model profiles pass;
these are bit/category records, not invented glibc references. `math_aux`
passes against debug/release DLLs, together with `math_exact` and `math_smoke`.
All 21 sequential validation commands exit 0; debug DLLs are restored at the
end. Sixteen status entries are promoted only after these checks, bringing
the full D122 audit to 90 tested / 337 missing. Latest expanded numeric reports
are `target/m8b/math/exact-{debug,release}.tsv`; snapshot copies, model rows,
commands/exits and summary are retained in `target/m8b/task11/auxiliary/`.
The historical Task 10 measurements above retain their original 152-row scope.

## Task 11 logarithm candidates (D126, incomplete; 2026-10-29)

Four base functions now share a safe allocation-free integer kernel:
`log`, `log2`, `log10`, `log1p`, each in binary64 and native binary32.
The Function/Outcome/Environment/Operations boundaries remain the existing
framework; no new provider operation, dependency, unsafe exception or host
math path is introduced. The owning DLLs adapt ten new **partial** exposures:
eight UCRT names, ntdll `log`, msvcrt `log10`. No `_o_` signature is inferred.
The complete D122 audit is **90 tested, 10 partial, 327 missing**: 337 pairs
still lack full acceptance. No family or alias is moved out of Task 11.

Algorithm, constants and precision arguments were recorded before coding in
D126. `tools/math/README.md` gives the independent derivation from DLMF 4.6.4,
Q120 term/product/quotient rounding bounds, cancellation-preserving Q120 path,
Q108 large-exponent reconstruction, and exact log2-power paths.
`tools/math/logarithms.py` retains rational 384-/512-bit interval certificates,
Q120 constants, exact coefficient formula and every power/partition/input
boundary. Both generator outputs and the independently regenerated guest
boundary/header files are checked for freshness. Log1p forms 1+x exactly in
the existing Big accumulator, without a rounded float addition. Microsoft's
[public subnormal identity contract](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log1p-log1pf-log1pl2)
is asserted independently, including UNDERFLOW and no errno report.

The native reference descriptor/table adds all eight glibc symbols, strictly
resolved via D123's verified libm handle. The address-table length is now
derived from the descriptor count. Missing symbols still fail. Every call
seeds reference errno with 7103; every log tuple also runs from identical
clear and preexisting-sticky snapshots, with complete incoming MXCSR/x87
preservation assertions. Each base/precision/mode has 100,000 raw plus 100,000
stratified tuples and all boundary neighbors. No domain supplementation is
needed because the valid finite counts already exceed 100,000. Inexact parity
for nonexact finite logarithms is not required; specified domain/pole/range,
exact log2 powers, NaNs, zeros and subnormal transitions remain independent
checks. Unexpected effects remain failures, not a new exception policy.

The reference gate collects every function/mode row before failing, retaining
maximum-distance inputs, full outcomes and first special/effect witnesses in
TSV and raw logs. An individual replay fails on collected approximate errors
as well as exact errors. Both debug and release have real failing log10/log1p
results: the bound remains 1 ULP and no missing descriptor, unsupported mode,
reference error or selected input is skipped. These candidates are not tested.
The earlier exact reports continue to require 0 ULP for every exact base.

`math_log` dynamically replays each new DLL/name in every mode with the same
100,000 raw inputs and every targeted boundary. Its generated host-core
fingerprints include result bits and exception flags; they establish the
Win64 adaptation, not numerical accuracy. Separate checks verify both CRTs'
errno/doserrno ownership, handled callback result mutation, original state
before callbacks, ntdll's lack of a CRT owner, x87 and control preservation,
FTZ/DAZ, and actual unmasked domain/pole SEH. All four named math cases pass
against debug and release DLLs, while the independent numeric gate still fails.
No rounded golden or host-core fingerprint is used as an accuracy reference.

Independent investigation sources are `tools/math/logarithm-reference-probe.c`
(explicit libm dlsym/dladdr, no Rust linkage) and
`tools/math/logarithm-witnesses.py` (180-/220-digit Decimal arithmetic).
For downward log10 input `3feffffffffffff8`, candidate `bcbbcb7b1526e512`
and glibc `bcbbcb7b1526e514` differ by 2 encodings. The independent signed
real-value residuals are about -0.328 ULP and -2.328 ULP. For toward-zero
log1p input `3fdffffffffffff1`, candidate `3fd9f323ecbf9841` and reference
`3fd9f323ecbf9843` differ by 2, with independent residuals about -0.948 and
+1.052 ULP. These diagnostics support further investigation; they do not
satisfy, replace or exempt the mandated native-precision reference comparison.
Log1p also retains minimum-normal/subnormal and documented Windows-subnormal
classification/effect discrepancies for explicit resolution.

Reproduce the failing numeric witness (must exit nonzero):

```sh
MINWINE_MATH_REPLAY='log10,64,1,3feffffffffffff8,0,0,0' \
  timeout 120s cargo test -p crt --features math-reference --test math_reference \
  replay_exact_math_case -- --exact
```

All raw runs, actual exits and profile-specific tables are under
`target/m8b/task11/logarithms/`, with the final sequential contract under
`final/`. Detailed counts and exits are in Task 11's execution record and
`numeric-summary.json`. The two preceding checkpoints remain historical
passing evidence for their smaller exact/reduction subsets. The current
checkpoint fails numerical acceptance and CI. Task 11 remains PROGRESS;
IMPLEMENTED is still 7, and Task 12 has not started. Actual Windows execution
is unavailable: proper private-exp and normalization mutation/classification/
ABI checks could not be performed, and no guessed implementation is supplied.

D126 final measurements: per profile, 176 exact rows / **72,501,336** tuples
at 0 ULP, plus 32 logarithm rows / **11,358,528** tuples (both sticky snapshots)
at worst 2 ULP. Log/log2 have no bound/special/effect failures. Log10 has 39
bound violations; log1p has five bound, eight special/classification and four
effect failures. The new ABI replay uses **373,744** binary64 / **135,286**
binary32 tuples per exposure/mode, including common +/-16 neighborhoods of
5 and 7. Final 24-command validation has 21 zero exits, CI exit **1**, and
whole debug/release reference exits **101** each. Raw final metadata:
`target/m8b/task11/logarithms/final/{validation.jsonl,summary.json,numeric-summary.json}`.
Debug DLLs restored, 212 tracked oracle goldens unchanged. This is a failed
acceptance checkpoint; no new API is promoted to tested.

## Task 11 scalar/integer/complex expansion (D127–D132, 2026-10-29; PROGRESS)

This expansion adds 99 candidate exposures while retaining the earlier D124–
D126 work. The full matrix now has **90 tested, 109 partial and 228 missing**;
337 pairs still lack complete acceptance. All 427 remain Task 11 scope. The
new candidates comprise 51 scalar DLL/name pairs, 28 integer/quotient/tag/
classification/data pairs, and 20 complex construction/component/product
pairs. Every retained ntdll/msvcrt name is present; UCRT has 175 of 403 names
present. Export presence and ABI fingerprints are not numerical completion.

Algorithms, before-coding error arguments and primary references are in D127–
D132 and `tools/math/README.md`. No package, downloaded code or foreign libm
algorithm/table is introduced. `fixed.rs` extracts the earlier integer
multiply/divide unchanged; `wide.rs` adds a private normalized 121-bit
significand and explicit exponent, signed sums, products, division and square
root. Safe allocation-free no_std kernels use those integers throughout.
Exponential Taylor reduction uses the independently certified ln2; exp2
separates integral powers exactly; expm1 uses a direct series near zero.
Atan reduces to a rapidly convergent odd series; inverse trig uses stable
atan2/square-root identities; hypot uses extended exact-domain products and
explicit very unequal operands; cbrt uses independently bounded Newton steps;
hyperbolic/inverse functions and powers reuse these primitives. D132 records
analytic signs/bounds for corrections below working precision, including exact
pow(x,1) and directed subnormal atan2 limits. These are candidates with the
same <=1 ULP obligation, not an assertion of proven correct final rounding.

The circular implementation preserves D124's public signed 256-bit fraction
OF pi/2. Its new internal path retains the full reciprocal product and
normalizes the residual before multiplying by independently certified pi/2.
It never treats the public fraction as radians. Tiny inputs bypass reduction.
The 3072-/3328-bit continued-fraction interval certificate in
`tools/math/circular-certificate.json` supplies two adjacent unimodular
convergents beyond the finite-input denominator bound. The elementary proof
in `tools/math/README.md` gives a positive quarter-distance bound greater than
2^-1086 and reciprocal relative error below 2^-194; ambiguity cannot be
silently guessed. Independent sin/cos Taylor kernels and extended tan quotient
follow. The proof closes reducer prerequisites, not the final trig ULP or
Windows-effect acceptance. Original interval-vector/invariant tests remain.

D130 extends the existing Function/Outcome descriptors with typed integer
returns and remquo quotient residues. Verified dlopen/dlsym references call
actual native-precision integer-return functions. Windows long is i32, GNU
long references are adapted through an independent signed-range check.
Invalid lrint/llrint returns zero with INVALID per Microsoft's public contract;
D130 corrects the earlier blanket integer-indefinite wording. Invalid
lround/llround return policy remains provisional. Remquo compares exact
residuals and signed low three quotient bits, with guarded four-byte copyout.
_fpclass, NaN tags, integer abs/div and writable _fltused have nonnumeric
metrics. The new actual integer-fault intrinsic remains in the permitted
boundary, with no unsafe in crt. Integer overflow probes initially asserted
divide-by-zero; the actual runtime reports integer overflow for MIN/-1.
The corrected probes verify those real exceptions and retain the failed logs;
this is not a report of Windows execution.

D131 uses the existing bounded Big accumulator for sums of two full products,
with a single final rounding per component. Norm, complex-complex and complex-
real products have a 0 ULP target. Representation helpers preserve payloads,
signaling bits and signed zeros. Microsoft complex is an aggregate, not GNU
_Complex ABI: explicit 8-/16-byte structures check the float register class
and double hidden aggregate return, including binary64 MSVC long-double
variants. The independent Python Fraction stream supplies exact expected
bits, flags and semantic errors for 100,000 raw + 100,000 stratified tuples
per operation/precision/variant/mode, common boundaries and special Cartesian
combinations. Every tuple also checks native-state preservation with clear
and preexisting sticky flags. Development result: **7,362,372 tuples,
14,724,744 core calls, all exact 0 ULP**, no effect/error mismatch.

The reference harness now covers 51 scalar bases, native binary32 separately
from binary64. Exp/inverse/circular/etc gates retain full raw/stratified/domain
supplementation/boundary budgets in every rounding mode. Existing exact/log
rows and byte-reproducible generation remain separate. Native reference
addresses, library/toolchain identities, errno sentinel, flags and witnesses
are retained; a missing descriptor fails rather than bypassing a comparison.
No inexact parity is required for nonexact finite transcendental outputs;
other class/effect mismatches remain failures. Full semantic descriptors for
all new complex/Windows handler policies and FTZ/DAZ mode matrices are still
acceptance work, not implied by a numeric pass.

The scalar development run reaches **5 ULP** against glibc cbrt, plus real
log10/log1p and expm1/class/effect failures. A standalone system-C probe with
verified dlm addresses reproduces cbrt(1) upward as `3ff0000000000002` while
the exact mathematical root is 1. The worst retained cbrt witness
`c06a40c14bca2a8a` differs by five encodings; 180-/220-digit independent
Decimal Newton diagnostics give candidate residual about +0.850 ULP and
reference -4.150 ULP. These identify a reference discrepancy, do not change
or waive the required <=1 ULP gate. Candidate behavior is not biased to a
known incorrect host result. Raw diagnostics and source commands remain in
`target/m8b/task11/expansion/` and `tools/math/elementary-{reference-probe.c,witnesses.py}`.

`math_more`, `math_more_aux`, and `math_complex` dynamically check the actual
DLL adapters with per-exposure raw replay and boundaries, control/x87/old
flags, separate CRT state, quotient/aggregate returns, invalid output pointers,
conversion callback mutation, exact representation and real integer SEH.
Complex arithmetic replay derives its expected fingerprints from the
independent rational stream; scalar fingerprints remain DUT ABI checks only.
Targeted complex cases separately assert exact errno/effects and FTZ/DAZ.
No integration golden was rounded, edited or generated by hand.

Function-specific binary range-transition tuples, per-exposure unmasked-FP/
handler replay and full FTZ/DAZ matrices remain incomplete beyond the existing
common Cartesian/generated scalar boundaries and targeted probes. They remain
acceptance gaps even where normal finite ULP comparisons pass.

Proper Windows execution could not be performed: the user has no environment.
Private _dexp/_fdexp/_ldexp and normalization mutation/classification/ABI remain
unguessed and absent. Remaining _o_ signature/replay evidence, invalid integer
return corners, tag payload identity, complex handler/edge behavior and data
values remain explicit gaps. Independently implementable work also remains:
erf/erfc, gamma/Bessel, analytic complex, public state/control/error APIs and
optional acceleration controls. The lack of Windows does not defer those
families. Keep Task 11 PROGRESS, IMPLEMENTED=7 and Task 12 untouched.

Final sequential/profile evidence for this expansion is recorded in
`target/m8b/task11/expansion/final/{validation.jsonl,summary.json}`; the final
numeric aggregate is `numeric-summary.json`. The 27-command driver records
24 zero exits, CI exit 1, and whole debug/release reference exits 101 each.
All seven named math cases pass in both DLL profiles, with debug DLLs restored
and all 212 tracked golden files unchanged. Workspace tests, guest clippy,
format/lint/unsafe/binary checks pass. Extra API strict/dependency/instruction
audits pass; no SSE2-only execution emulator was available.
All previous D124–D126 logs and execution records remain historical evidence.

Final numeric profile measurements (both debug and release, identical aggregate
results; raw per-mode witnesses in `expansion/final/numeric-summary.json`):

| Gate | Rows | Tuples per profile | Worst ULP | Bound / class / effect failures |
| --- | ---: | ---: | ---: | --- |
| Existing exact | 176 | 72,501,336 | 0 | 0 / 0 / 0 |
| Logarithms | 32 | 11,358,528 | 2 | 44 / 8 / 4 |
| Extended scalars | 152 | 74,258,608 | 5 | 388,026 / 41,243 / 1,698 |
| Remquo | 8 | 5,957,160 | 0 | 0 / 0 / 0 |
| Integer/category | 40 | 8,034,840 | nonnumeric | exact model passes |
| Exact complex | 36 | 7,362,372 | 0 | exact bits/flags/error pass |

Tuple totals include the one initial descriptor smoke input per scalar/integer
row. Complex tuples run with both clear and preexisting native state, giving
14,724,744 core calls per profile. Across these six gates each profile checks
179,472,844 tuples; these counts do not establish untested environment/ABI/
handler acceptance. Logarithms and extended scalar gates each fail; the other
twelve tests pass in both whole reference suites, which exit 101. CI exits 1
at the debug gate. Exp, acos, cosh, tanh, asinh, acosh and cos have no numeric
bound/class/effect mismatch in this matrix, but their other acceptance gaps
remain and their statuses stay partial. The 388,026 extended bound failures
are 387,380 cbrt and 646 expm1 comparisons, without any 1-ULP waiver.


## D133–D134 continuation: error functions and binary range transitions

D133 adds safe integer erf/erfc with a 48-term alternating series below one,
positive continued fractions for the complementary tail and directed analytic
limits. The independently generated Q120 reciprocal-sqrt-pi constant and exact
rational convergent certificates bound truncation below 2^-120 and conservatively
budget accumulated normalized error below 2^-100. Algorithm/proof/provenance and
480-/560-digit positive-series boundary derivations are in `tools/math/README.md`.
The four UCRT exports are partial. Microsoft documents no errno error return
for erf; the adapter preserves numerical flags while clearing its semantic errno
error. Erfc retains range errors and the existing handler path. Windows handler
and corner observations are still unavailable.

D134 independently derives 640 hypot/pow range anchors, including overflow,
minimum normal/subnormal and negative-base parity endpoints; native packing
avoids binary32 double rounding. Host and guest both expand +/-16 neighbors of
each input coordinate. It adds 164,272 binary tuples/profile without reducing
seeded budgets. Boundary presence alone does not establish acceptance.

Final whole debug/release results agree:

| Gate | Rows | Tuples/profile | Worst ULP | Bound / class / effect failures |
| --- | ---: | ---: | ---: | --- |
| Existing exact | 176 | 72,501,336 | 0 | 0 / 0 / 0 |
| Logarithms | 32 | 11,358,528 | 2 | 44 / 8 / 4 |
| Extended scalars | 152 | 74,422,880 | 5 | 388,026 / 41,855 / 3,094 |
| Error functions | 16 | 3,226,608 | 0 | 0 / 0 / 0 |
| Remquo | 8 | 5,957,160 | 0 | 0 / 0 / 0 |
| Integer/category | 40 | 8,034,840 | nonnumeric | exact model passes |
| Exact complex | 36 | 7,362,372 | 0 | exact bits/flags/error pass |

Total **182,863,724 tuples/profile**; 13 tests pass, two fail in both suites
(exit 101), and CI exits 1. Full 29-command validation has 26 zero exits;
all seven named math guest cases pass with both profiles. Actual commands,
exits and timings are in Task 11's D133–D134 execution record; fresh reports
are `target/m8b/task11/error-functions/final/`. Existing golden bytes remain
unchanged and debug DLLs were restored and verified.

New binary surfaces retain 612 more class / 1,396 more effect failures;
finite bound counts are unchanged. Hypot has 600 class / 1,832 effect failures
and pow 19 / 534. Both finite maxima are 1 ULP, but those failures block their
acceptance. Exact independent sqrt intervals at 2,304/2,432 bits diagnose five
native hypot result discrepancies in 28 calls (including subnormal/normal
nearest classification); `binary-witnesses.py` and its separately linked C
reference probe preserve the evidence. They are diagnostic, not exemptions.
Other reference defects and all remaining class/effect failures stay open.

The full D122 matrix is **90 tested + 113 partial + 224 missing = 427**.
All 337 unfinished pairs remain Task 11; IMPLEMENTED=7 and Task 12 unchanged.
Gamma/Bessel, analytic complex, state/control/error APIs, optional acceleration
controls, private/alias research, complete seeded FTZ/DAZ/handler/unmasked-record
acceptance and failed scalar reference gates remain independent work. Proper
Windows evidence remains unavailable for documented private exp/normalization
ABIs and mutation, uncertain `_o_` signatures, invalid integer results, tag/data
values and complex/handler corners. The task is not blocked only on Windows.

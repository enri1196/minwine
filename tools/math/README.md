# Task 11 circular reduction prerequisite (D124)

`python3 tools/math/generate.py` generates the Rust reciprocal table,
`reduction-certificate.json`, and `reduction-vectors.txt`. `--check` regenerates
in memory and fails on any byte difference. Python 3 and its standard library
are the only tooling requirements; no package is installed or imported.

The source series is NIST DLMF [4.24.3](https://dlmf.nist.gov/4.24.E3).
Machin's identity `pi=16 atan(1/5)-4 atan(1/239)` follows from two rational
tangent doublings and one subtraction; the script verifies the resulting
tangent is exactly 1. Since `0<4 atan(1/5)-atan(1/239)<pi/2`, this identifies
pi/4 without a rounded numerical constant. The reciprocal multiplication
strategy follows Payne and Hanek, *Radian reduction for trigonometric
functions*, ACM SIGNUM Newsletter 18(1), pp. 19–24 (1983). No foreign source
code or coefficient table is used.

For each alternating arctangent term at working scale `Q=2^2560`, enclose
the positive magnitude between integer floor and floor+1. Add/subtract these
intervals. Once the next term is below one unit, bound the entire alternating
tail between zero and that signed unit. The pi interval is
`[16*a.lower-4*b.upper, 16*a.upper-4*b.lower]/Q`.
The two integer divisions `floor(2^(2304+2561)/pi.upper)` and the analogous
lower endpoint must agree. This proves the table is `floor(2^2304*2/pi)`.
Repeat at 2816 working bits and require identical output. The JSON certificate
retains both complete integer intervals, precision, term counts and output.

For binary64 `|x|=m*2^e`, `m<2^53` and `-1074<=e<=971`. Multiplication
by the 2304-bit reciprocal is exact in 37 u64 limbs. Set `s=2304-e`;
`1333<=s<=3378`. The exact `|x|*2/pi` lies between `m*C/2^s` and
`m*(C+1)/2^s`, an interval narrower than `2^-1280` for every finite input.
Rounding both endpoints to the nearest integer certifies the quadrant.
An interval crossing a half integer or an integer returns `Ambiguous`, never
an invented quadrant or residual sign. Removing the integer part and truncating the magnitude to 256
fraction bits adds less than `2^-256` absolute error. Hence the returned
signed quarter-turn fraction differs from the exact fraction by less than
`2^-255`. Negation changes both the quadrant and the residual sign.
Zero preserves the input sign. Nonfinite inputs return `NonFinite`.

This primitive computes a fraction of pi/2, not a radian remainder. Its
absolute error does not establish relative error for very small residuals.
It is deliberately not wired to a DLL until a complete kernel error argument,
small-argument path, special cases and reference evidence are present.
The ambiguity return must be resolved before claiming full-domain trig
completion (e.g. by more precision or a proved exclusion bound).

Boundary fixtures use 3072-bit pi **division intervals**, independently of
the DUT reciprocal/product/limb arithmetic. They cover both signs, endpoints,
all exponent bands at stride 17, and +/-16 encoding neighbors of high-precision
multiples of pi/4 and pi/2 at stride 31 through exponent 1023. Conversion of
each interval endpoint to a binary64 anchor must agree. Rust tests compare
quadrants, sign and the fixed fraction against these rational enclosures.
These prerequisite checks are not the D122 per-export accuracy/ABI suite.

`python3 tools/math/inventory.py > target/m8b/task11/matrix.tsv` audits every
pair in the frozen D122 matrix against the reference exports, DLL export lists
and `api/status.txt`. It fails on count, duplicate, reference or export/status
inconsistencies. This is an inventory, not a runtime acceptance test or a
replacement for `cargo xtask api-status`.

## D126 logarithm generation and candidate kernels

`python3 tools/math/logarithms.py` generates Q120 floor constants, the
384-/512-bit certificates, full binary32/binary64 boundary anchors and their
C replay form. `python3 tools/math/logarithms.py --check` requires every
output to be byte-identical. This uses Python standard-library integers,
`fractions` and `struct`; no installation or dependency is involved. The
coefficient of degree `2*j+1` is exactly `2/(2*j+1)`, j=0..39. There is no
copied minimax coefficient/table or foreign algorithm implementation.

Provenance: [DLMF 4.6.4](https://dlmf.nist.gov/4.6.E4). For t=1/q,
`ln((q+1)/(q-1)) = 2 sum(1/((2j+1) q^(2j+1)))`.
Enclose each positive term by its directed floor/floor+1 at the working
scale. Bound the unevaluated tail after N terms by
`2*q^(-2N-1)/((2N+1)*(1-q^-2))` (each later denominator is larger).
Use q=3 for ln(2), q=9 for ln(5/4); ln(10)=3ln(2)+ln(5/4).
Interval reciprocal/division yields 1/ln(2), 1/ln(10), log10(2).
Both endpoint Q120 floors must agree. Repeat with 128 extra working bits.
The complete intervals, term counts and agreed constants are retained in
`logarithm-certificate.json`.

An exact positive input is normalized to `m*2^k`, 3/4<=m<3/2. Its logarithm
series has |t|<=1/5. Forty terms leave a tail below 2^-190. Division and
128-by-128 products truncate towards zero at 120 fractional bits. The quotient
error is <one Q120 unit, the squared-term error <one unit, and subsequent term
errors contract by at most 1/25 (plus multiplication truncation). Bounding
all forty divisions/sums with a deliberately loose 1024-unit allowance gives
absolute kernel error <2^-110; normalization contributes <two additional
Q120 units. Base conversion multiplies by an interval-derived Q120 constant.
When k=0 the Q120 result retains cancellation near one. For nonzero k,
|log(x)|>=log(4/3), and reconstructing at Q108 avoids i128 overflow even for
k=-1074. Rounding/truncation and accumulated constant error stay below 2^-96.
The integer product retains the full 256-bit product before the Q120 cut;
no hardware rounding state participates. The final existing packer performs
explicit destination rounding, with gradual underflow/tininess after rounding.
Exact log2 powers and log(1) bypass the inexact kernel.

For log1p, exact Big integer addition/subtraction forms 1+x before
normalization, including near -1 and when an ordinary float sum would lose x.
For tiny **normal** |x|<2^-54, log1p(x)-x is negative and strictly below half
an ULP. Choose x or the numeric predecessor by rounding mode. Microsoft's
[log1p table](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/log1p-log1pf-log1pl2)
separately specifies subnormal identity with UNDERFLOW and no errno report;
that explicit Windows policy precedes normal arithmetic. DAZ/FTZ still obey
the explicit D123 environment contract. NaNs, poles and negative domains use
the existing Outcome/error adaptation, with separate DLL owners.

The boundary fixture enumerates every power-of-two input, every normalization
partition (3/2 times a power), both signs, minimum/maximum subnormal/normal,
maximum finite, NaNs/infinities, and log1p neighborhoods of -1, zero, 2^-54,
1/4, 1/2, 3/4, 1, 3/2, 2, 5, 7, 10. Expand each finite anchor by +/-16 encodings.
Duplicates are removed in numeric host sampling; the ABI replay deliberately
uses the exact generation order with duplicates retained, and records its count.

`logarithm_exposure_fingerprints` in the existing host reference target derives
`tests/guest-progs/math_log_replay.h` from the **host core**, using 100,000 raw
inputs plus all boundary inputs per base/precision/mode. Regenerate explicitly:

```sh
MINWINE_MATH_GENERATE_LOG_REPLAY=1 timeout 600s cargo test -p crt --features math-reference --test math_reference logarithm_exposure_fingerprints -- --exact
```

Ordinary tests require the header to match without writing it. These FNV word
fingerprints check actual dynamic Win64 results and flags against the host core;
they are **not numerical accuracy references or oracle goldens**. Each new DLL
exposure replays the full input set. Numeric acceptance remains the separate
mandatory native-precision glibc gate, including errno/state metadata and exact
witnesses. Candidate log10/log1p have observed failures; no tolerance change,
ignored test, fallback reference or passing ABI fingerprint can close them.

Independent reference investigation (no DUT linkage):

```sh
cc -std=c11 -O0 -Wall -Wextra -Werror -fno-builtin -fno-fast-math -frounding-math tools/math/logarithm-reference-probe.c -ldl -lm -o target/m8b/task11/logarithms/reference-probe
timeout 120s target/m8b/task11/logarithms/reference-probe > target/m8b/task11/logarithms/reference-probe.tsv
timeout 120s python3 tools/math/logarithm-witnesses.py > target/m8b/task11/logarithms/independent-witnesses.json
```

The Decimal witness calculation repeats at 180 and 220 decimal digits. It
investigates the real-value rounding independently of both Rust and glibc;
it does not change the mandatory 1-ULP comparison. For log10 downward input
`3feffffffffffff8`, DUT `bcbbcb7b1526e512` is about -0.328 real ULP from the
high-precision value and glibc `bcbbcb7b1526e514` about -2.328 ULP. Keep this
failed reference gate explicit rather than biasing the algorithm to its host.

Final D126 profiles use the complete common boundary set, including 5 and 7.
The final sequential reports are under `target/m8b/task11/logarithms/final/`;
the parent directory retains earlier raw attempts and independent probes.

## D127–D129 extended integer intermediates and circular separation

`wide.rs` stores 121 significant bits and a separate binary exponent. Its
primitive multiplication reuses the independently derived D126 full product.
Addition aligns integer significands; quotient uses exact remainder bits;
sqrt consumes radicand bit-pairs with an integer remainder and trial root.
No floating expression, unsafe code, allocation or processor environment is
involved. Each intermediate is approximate; final E operations still use the
original exact core. Integer division by a small rational denominator uses
`m=n*q+r`, then `(q<<k)+floor((r<<k)/n)` before normalization, retaining the
full working precision without constructing an overflowing shifted numerator.
Analytic series may stop once a decreasing term no longer changes the working
sum; their geometric/factorial tails are included in the stated guard budgets.

`python3 tools/math/elementary.py [--check]` derives Q120 pi/pi2/pi4 constants
from independent 384-/512-bit Machin intervals, exact rational Newton bounds,
and applicable elementary boundary anchors. Coefficients are the rational
factorial recurrences (exp, sin/cos, sinh/cosh) or odd reciprocal integers
(atan/atanh/log), never another runtime's table. The Newton certificate starts
with a deliberately loose relative error <=7/3 after the first cbrt step on
[1,8], then applies the exact error recurrence
`e_next=e^2*(3+2e)/(3*(1+e)^2)`. Each bound is rounded OUTWARD at 512 bits.
The 16-step bound is below 2^-130 before working-arithmetic error. All outputs,
precision, terms and generation inputs are retained in the certificate JSON.

For circular reduction run `python3 tools/math/circular.py [--check]`.
It recomputes 3072-/3328-bit intervals for pi, proves every quotient of the
continued-fraction prefix agrees at BOTH interval endpoints, and stops at
consecutive convergents p_k/q_k, p_next/q_next with
`q_k<=2^1026<q_next`. Their determinant is exactly +/-1 and their certified
linear-form errors have opposite signs. The complete prefix, both convergents,
intervals, determinant, error signs and lower error bound are committed in
`circular-certificate.json`.

The best-approximation bound here has an elementary integer proof. Every
integer pair (p,q) has a unique INTEGER representation
`a*(p_k,q_k)+b*(p_next,q_next)` by the determinant identity. Suppose
`0<q<q_next`. If a and b are both positive, q>=q_next; if both negative,
q<0. If b=0, positive q implies a>=1, giving error at least |e_k|.
For opposite signs the two error contributions have the SAME sign because
consecutive errors have opposite signs; since a is nonzero their sum has
magnitude at least |e_k|. The a=0 case has q a nonzero multiple of q_next and
is excluded. Thus every such q and every integer p satisfies
`|q*pi-p|>=|q_k*pi-p_k|`. This uses exact lattice identities and certified
interval signs, not a numerical search over floating inputs.

For a binary64 magnitude x=m*2^e>=1/4, m<2^53, e>=-54. Distance of
`t=2*x/pi` from an integer n corresponds to `|2*x-n*pi|/pi`; distance from
a half integer corresponds to `|4*x-(2*n+1)*pi|/(2*pi)`. When e>=0 these
are integer linear forms with denominator <=2^1026. When e<0 multiply by
2^-e: their denominator is below 2^56 (n<x+1/2, m<2^53), and conversion back
loses at most 57 binary powers since 2<pi<4. Integer n=0 instead has t>1/8.
Using 59 powers conservatively, the committed certificate gives separation
strictly above 2^-1086 from either kind of boundary. The D124 reciprocal
interval has width strictly below 2^-1280, hence cannot cross either boundary.
Its relative error is below 2^-194 even at the conservative minimum residual.

`reduction::radians` uses that full product, masks all integer bits, locates
the highest residual bit and extracts a NORMALIZED 121-bit significand with
explicit exponent. Truncation adds <2^-120 relative error. It multiplies by
the independently generated pi/2 before the sine/cosine kernels. Inputs below
1/4 are decoded exactly and bypass reduction. The original public 256-bit
QUARTER-TURN result is preserved; it is never treated as radians. Structural
ambiguity remains an explicit error, never a guessed fallback. A failure in
sampling remains a failure even though the certificate excludes the case.

Provenance: [DLMF continued fractions](https://dlmf.nist.gov/1.12),
[sin/cos series](https://dlmf.nist.gov/4.19),
[exponential series](https://dlmf.nist.gov/4.2.E19),
[inverse circular](https://dlmf.nist.gov/4.23),
[hyperbolic identities](https://dlmf.nist.gov/4.35),
[inverse hyperbolic](https://dlmf.nist.gov/4.37),
and [Newton iteration](https://dlmf.nist.gov/3.8.ii).
These error arguments are prerequisites; every exposed approximation still
requires the unchanged <=1-ULP native-reference, effect and ABI gates.

### D130 integer and representation auxiliaries

`windows-abi-evidence.json` records the installed public target headers and
compiler identities. `Function::integer_width` selects Windows i32 versus i64
returns before any floating NaN propagation. Native integer references have
typed integer-return dlsym calls (never reuse a floating-return signature).
The host `integer_returns_and_category_models` gate runs 100,000 raw and
100,000 stratified samples for every base/precision/rounding mode, plus the
common encodings and +/-16 neighbors around signed 32/64 conversion limits.
Invalid Windows results and classification categories use explicit independent
models. The earlier wrong-return-register harness failure is retained in
`target/m8b/task11/expansion/integer-model-debug.log`; it was corrected, not
accepted. Valid integer returns and remquo residuals must be exact. Integer
results, payload tags, classification and writable markers are not ULP rows.

`math_more` dynamically replays all scalar exposures from D127-D130, checking
actual register/secondary-output ABI, flags, control preservation, separate DLL
errno/doserrno, four-byte quotient copyout guards, invalid pointers, conversion
callback replacement, and real integer divide faults. `math_more_aux` repeats
the integer/state probes without the scalar fingerprint loop. Fingerprints
are DUT ABI replays, not independent accuracy references. Regenerate only with:

```
MINWINE_MATH_GENERATE_EXTENDED_REPLAY=1 timeout 600s cargo test -p crt --release --features math-reference --test math_reference extended_exposure_fingerprints -- --exact
```

Invalid lround/llround returns, nan string payload identity, marker value and
private `_o_` exposures still need Windows evidence. Do not promote them from
partial merely because a project-policy replay passes.

### D131 exact complex models

`complex_model.py` uses only Python standard-library `Fraction` and integer
rounding. `--stream` emits `MWCX1\0\0\0`, followed by 64-byte little-endian
records described by `<8B6QIB3x`: operation, precision, rounding, type variant,
input-set kind, three reserved bytes; four component inputs; expected real and
imaginary bits; flag delta; semantic error; padding. Operations are norm,
complex product, and complex-real product. Variants are binary64, binary32,
and MSVC long double (binary64). Modes follow nearest/down/up/toward-zero.
Sets are 100,000 raw, 100,000 exponent-stratified, then boundaries. SplitMix64
seeds and per-component stratification follow D122. Each tuple is checked with
clear and preexisting native flags. The pure core must leave native state
unchanged while reporting its own component flags. The host owns and reaps
the model process even on failure.

Boundaries include all common +/-16 encodings in axis, equal-component,
conjugate/cancellation, scaling and overflow combinations, plus signed-zero,
infinity and quiet/signaling-NaN Cartesian tuples. Products are exact rational
polynomials with one final rounding per component. FTZ/DAZ and Windows handler
policies remain separate acceptance work. No glibc `norm` approximation or
foreign complex routine supplies expected outputs.

```
MINWINE_MATH_GENERATE_COMPLEX_REPLAY=1 timeout 1200s cargo test -p crt --release --features math-reference --test math_reference complex_exact_rational_model -- --exact
```

That command generates `math_complex_replay.h` from the independent expected
outputs after the exact gate passes. `math_complex` then calls all twenty E
exports through explicit Microsoft aggregate layouts, checking 100,000 raw
inputs per exposure/mode and its explicit common/Cartesian boundary sets. Construction,
components, conjugation and projection preserve representation bits without
raising FP flags. Analytic complex functions require a different native C
reference shim and branch-cut sampling; this model does not establish them.

### D132 tiny directed corrections

The symbolic bounds and rational-divisibility argument are recorded in D132.
`tiny_analytic_corrections_cross_directed_boundaries` checks cases whose cubic
correction is far below the working significand, including smallest/largest
subnormals, minimum normals, both signs and every mode. This fixes actual
candidate errors rather than matching glibc's contradictory tiny witnesses.
The full reference gate remains <=1 ULP with exact class/effect comparisons;
no Bessel or host-reference exemption is introduced.

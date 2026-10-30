# Prompt for the next agent: continue M8b Task 11

Continue implementation in `/home/enrico/Projects/minwine` on branch
`m8b-corpus-runner`. This is an incomplete implementation checkpoint, not a
passing CI checkpoint. Work autonomously on the remaining independent work;
do not stop to ask whether to continue.

## Verify the checkpoint before editing

The expected committed checkpoint is the commit that added this handoff. Resolve its
full SHA with:

```sh
git log -1 --format=%H -- docs/m8b-task11-handoff.md
```

Compare it with `git rev-parse HEAD`, verify the branch and inspect tracked and
untracked changes. The precheckpoint base was
`bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`. Preserve any newer user changes;
never reset the tree to this snapshot. The checkpoint commit includes the
previously uncommitted D124–D132 work and its documentation, tools and tests.
The user explicitly authorized that commit. The later D133–D134 continuation
is intentionally uncommitted: preserve its tracked/untracked files. HEAD
remains `d6694a783b848de9a85eefa080e6ca49182d445f`; inspect the diff rather than
expecting a clean tree. Fresh evidence is under
`target/m8b/task11/error-functions/`. Further commits, pushes and PRs
are not authorized unless the user asks again.

Tasks 01–10 are DONE. Task 11 is PROGRESS. Keep `IMPLEMENTED = 7` and do not
start Task 12. No dependency installation or download is authorized.

## Read first

- `claude.md` and any applicable `AGENTS.md` (none were found at this checkpoint).
- `docs/m8b-implementation-tasks.md`: execution rules, validation contract,
  Task 10, Task 11 and ALL its execution records, including the latest numeric
  and 29-command validation tables (26 zero exits, three failed commands).
- `docs/decisions.md`: D103, D107, D119, D121–D145. D146 should be next; verify
  the latest number before allocating any decision.
- `docs/m8b-math.md` **in full**, and `docs/m8b-progress.md`.
- Relevant M8 sections of `docs/plan.md`, `docs/abi.md`,
  `docs/api-coverage.md`, `docs/m8b-corpus-runs.md`, `api/scope.txt`,
  `api/status.txt`, `api/STATUS.md`, and `api/reference/exports-x64.tsv`.
- `tools/math/README.md` and `tools/math/checkpoint-2026-10-29/README.md`.

## Critical scope and current coverage

Task 11 owns **all 427 D122 DLL/name pairs**: 403 UCRT, 14 ntdll, 10 msvcrt.
Do not narrow implementation to corpus imports. Variants/aliases are exposures
of shared algorithms, not hundreds of distinct algorithms.

Current audited matrix: **90 tested + 113 partial + 224 missing = 427**.
Thus **337 pairs remain unfinished**. The original expansion added 99 candidate
exposures (51 scalar, 28 integer/representation/quotient/data, 20 exact complex),
all partial; D133 adds four partial UCRT error-function names. The earlier ten
logarithm candidates are also partial. No candidate
was promoted just because its finite numeric subset or ABI fingerprints pass.
All 14 retained ntdll and all 10 msvcrt names are present; UCRT has 179/403
present. Presence is not complete acceptance. Reaudit with:

```sh
python3 tools/math/inventory.py
```

The 224 missing pairs at this snapshot partition into ten native gamma/
Bessel entries, 39 analytic/legacy complex entries, 66 private primitives
(including variants/aliases), 87 other `_o_` exposures and 22 native state/
control/error/optional-acceleration entries. Exact current names are in
`target/m8b/task11/error-functions/final/remaining-missing.tsv`; the archived
`remaining.tsv` is historical. Current source/status inventory is authoritative.

The user has **no actual Windows testing environment**. Proper Windows checks
could not be performed. Record that fact; it does not block independent
implementation. Do not guess private behavior, substitute Wine behavior, or
promote unverified implementations. Keep each specific evidence gap open.
Task 11 is substantially incomplete, not merely awaiting Windows checks.

## Existing implementation to extend

Inspect the existing Function/Outcome/Environment/Operations interfaces and
host/guest tests first. Continue these cores and adapters; do not create a
parallel framework.

- `crates/crt/src/math/mod.rs`: formats, safe exact arithmetic, Big accumulator,
  explicit semantic errors/flags, descriptors, conversions and dispatch.
- `fixed.rs`, `wide.rs`: shared integer multiply/divide and private normalized
  121-bit significand with explicit exponent, signed sums/products/division/
  square root. No production floating arithmetic or host-libm path.
- D124 `reduction.rs`/`reduction_constants.rs`: original `reduce_pi_2` returns
  a signed **256-bit fraction OF pi/2, not radians**. 4,980 independent interval
  vectors and 800,000 seeded invariants/profile are prerequisite evidence.
- D129 adds an internal full-product normalized residual and radian conversion,
  plus independent circular kernels in `circular.rs`. Continued-fraction and
  interval certificates address global cancellation/ambiguity prerequisites
  (relative reciprocal error below 2^-194). The original public reducer output
  is preserved. These proofs alone do not establish final trig accuracy.
- D125 exact auxiliary exports: scalbn[f], scalbln[f], _scalb[f], logb[f],
  _logb[f], _chgsign[f], _finite[f], _isnan[f]. Windows long exponent is i32;
  explicit Pole maps to _SING/ERANGE. Remaining `_o_` ABI evidence stays open.
- D126 `logarithm.rs`/generated constants: log/log2/log10/log1p with exact 1+x
  formation and explicit Windows log1p subnormal identity policy.
- D127–D129 `exponential.rs`, `elementary.rs`, `circular.rs`: exp/exp2/expm1,
  inverse trig, atan2, cbrt/hypot, hyperbolic/inverse functions, pow, sin/cos/tan.
  Constants/certificates/boundaries are independently generated under tools.
- D130 `integer.rs`: typed i32/i64 return conversions, ilogb, lrint/llrint,
  lround/llround, remquo signed quotient modulo eight, FPclass, NaN tag policy,
  integer abs/div, compiler marker. Invalid lrint/llrint return zero+INVALID
  per Microsoft docs, correcting D122's earlier blanket integer-indefinite
  wording. Invalid lround/llround returns remain provisional. Real divide
  faults live only in the permitted `guest-common/intrinsics.rs` boundary.
- D131 `complex.rs`: exact construction/components/conjugation/projection,
  norm and complex/complex-real products using exact two-product sums and one
  final component rounding. DLL boundaries use Microsoft 8-/16-byte aggregates,
  not GNU _Complex ABI. MSVC long double and _Lcomplex components are binary64.
  Python Fraction supplies independent exact arithmetic references. This does
  not implement analytic complex families or resolve Windows edge/handler ABI.
- D132 explicitly handles directed tiny analytic corrections that disappear
  in fixed working precision, exact pow(x,1), and tiny atan2 exact-binary ratios.
  Do not regress these to match a known incorrect host result.
- D133 `error_functions.rs`/`error_constants.rs`: erf/erfc with original integer
  series/continued fraction, exact tail certificates and independent positive-
  series boundary generation. Four UCRT names stay partial. Targeted FTZ/DAZ,
  separate CRT state, erfc handler replacement and real unmasked underflow pass;
  full seeded environment/Windows handler policy remains open.
- D134 `binary_boundaries.py`: 640 independent hypot/pow anchors at 240/300
  digits, direct native-precision packing and +/-16 neighbors of each input
  in the native and guest replay. `binary-witnesses.py`/standalone C probe use
  exact sqrt intervals to diagnose retained native discrepancies, not exemptions.
- Existing reference harness: `crates/sys/src/math_reference.rs` and
  `crates/crt/tests/math_reference.rs`, currently 53 scalar bases, separate
  exact/logarithm/extended/error-function/remquo/integer/complex gates and exact-bit replay.
- Existing DLL state/error/handler adapters:
  `guest-dlls/{guest-common,ucrtbase,ntdll,msvcrt}/src/math.rs`.
  Preserve independent CRT errno/doserrno/handlers and import-free ntdll.
- Guest cases: `math_exact`, `math_smoke`, `math_aux`, `math_log`, `math_more`,
  `math_more_aux`, `math_complex`. Headers distinguish DUT scalar ABI
  fingerprints from independent Fraction-derived complex expected outputs.

## Remaining implementation and evidence work

Continue dependency order using shared primitives: finish exp/log acceptance;
trig/inverse and powers; hyperbolic/cbrt/hypot/error-function acceptance; gamma/Bessel;
analytic complex; remaining exact/private/state/control/error/data functions;
all retained type variants and aliases. Missing independent families are still
Task 11 work. Do not stop after only a convenient small subset.

Record each family's algorithm, provenance, precision and error budget in a
new decision **before coding**. Independently derive constants/coefficients;
preserve formulas, inputs, precision, commands, outputs and primary citations
under `tools/`. No copying Wine, ReactOS, musl, glibc or fdlibm algorithms/tables.
No package without a decision; downloads/installations need authorization.

Private `_dexp`/`_fdexp`/`_ldexp` and normalization mutation/classification/ABI
research specifically require actual Windows evidence and remain absent.
Do not confuse private `_ldexp` with public standard `ldexp`. Unverified `_o_`
signatures cannot be inferred from their prefix. Additional explicit gaps:
invalid lround/llround returns, NaN tag payload identity, _fltused value,
complex corner/handler policies and private variants. Keep their statuses honest.

D134 now samples function-specific hypot overflow and pow range transitions,
adding retained failures. Investigate those witnesses and any remaining boundary
gaps; do not mistake added sampling for passing acceptance.
Full FTZ/DAZ matrices, independent semantic-error descriptors and per-exposure
handler/unmasked-FP replay remain incomplete for new candidates. Passing a
normal finite ULP matrix or a targeted probe does not clear these criteria.

## Current authorization and implementation continuation

The user subsequently requested completing Task 11's math library and explicitly
authorized **"Use MPFR/MPC; preserve accuracy"**. D142 replaces approximate glibc
acceptance with MPFR/MPC mathematical acceptance; all <=1 ULP/class/Windows
semantic/effect/state requirements remain. Glibc raw comparisons stay diagnostic.
No commit/push/PR or Task 12 work is authorized. All newer working-tree changes
must be preserved. D135–D145 add control/status, scalar FE controls, gamma,
analytic magnitude/argument/root and reference/correctness fixes. Fresh evidence
is under `target/m8b/task11/{control,gamma,analytic,certified,mathematical-acceptance}/`.
Read their latest source/decisions; the D133/D134 tables below are historical.
Full final validation of this later continuation is still in progress.

## Accuracy and reference contract

Follow `docs/m8b-math.md` completely, including the user-authorized D142 update.
Exact functions require **0 ULP**;
approximate functions **<=1 ULP**, with no Bessel exception. Per base/precision/
relevant mode use **100,000 raw PLUS 100,000 stratified tuples**, domain-valid
supplementation and all specified targeted boundaries. Each alias/exposure
needs >=100,000 tuples per relevant mode plus boundaries.

Fixed SplitMix64 seeds:

- binary64: `4d38425f4d415448`
- binary32: `4d38425f46333221`
- boundaries: `424f554e44415259`
- state/ABI: `454e565f41424921`

Check signed zeros, NaNs, infinities, subnormals, secondary outputs, flags,
errors, handlers and state separately; retain maximum and first-failure
witnesses and replay. D123 references must use verified dlopen/dlsym libm
addresses, fail on missing symbols and record library/toolchain identity.
Use native precision, including typed integer returns. Future analytic complex
references need a native-precision C shim; do not pass Microsoft aggregates
to GNU complex function pointers or treat polynomial models as analytic refs.

Do not loosen the accuracy/class/effect gate, skip modes/inputs or bias a kernel
to match a demonstrated native error. Correctly rounded MPFR/MPC results now
decide mathematical acceptance under D142. Preserve glibc disagreements as
diagnostics; they alone neither establish nor block mathematical acceptance.
No numerical pass alone clears the other requirements for tested status.

## Last completed validation: known failures, not a passing checkpoint

Latest fresh evidence: `target/m8b/task11/error-functions/final/`, with
`validation.jsonl`, `summary.json`, `numeric-summary.json`, `extra-checks.jsonl`
and `invariant-audit.json`. All earlier local evidence is preserved. The
committed `tools/math/checkpoint-2026-10-29/` is historical D124–D132 evidence.
Never overwrite prior evidence: use a NEW directory for every subsequent run;
copy/adapt archived drivers before executing them.

Latest sequential validation: **29 commands, 26 exit 0**, **CI exits 1**,
whole debug/release references **exit 101 each**. Both profiles have **13
passing tests and two failures**, `logarithms_against_glibc` and
`extended_math_against_glibc`. Numeric aggregates agree:

| Gate | Rows | Tuples/profile | Worst ULP | Bound / class / effect failures |
| --- | ---: | ---: | ---: | --- |
| Existing exact | 176 | 72,501,336 | 0 | 0 / 0 / 0 |
| Logarithms | 32 | 11,358,528 | 2 | 44 / 8 / 4 |
| Extended scalar | 152 | 74,422,880 | 5 | 388,026 / 41,855 / 3,094 |
| Error functions | 16 | 3,226,608 | 0 | 0 / 0 / 0 |
| Remquo | 8 | 5,957,160 | 0 | 0 / 0 / 0 |
| Integer/category | 40 | 8,034,840 | nonnumeric | exact model passes |
| Exact complex | 36 | 7,362,372 | 0 | exact bits/flags/error pass |

Total **182,863,724 tuples/profile**. Complex runs clear/sticky snapshots,
14,724,744 core calls/profile. Extended bound failures remain 387,380 cbrt
and 646 expm1; log bounds 39 log10 and five log1p. D134 adds 164,272 binary
boundary tuples/profile, 612 class failures and 1,396 effect failures.
Hypot totals 600 class / 1,832 effect failures; pow 19 / 534, both <=1 ULP
finite distance. Exact/error-function/remquo/integer/complex gates pass;
those passes do not establish full exposure/environment acceptance.

Retained independent C/Decimal diagnoses include upward cbrt(1) as 1+2 ULP,
and worst cbrt `c06a40c14bca2a8a`, DUT `c017c6cdd538124c` vs native
`c017c6cdd5381251`. Independent residuals are about +0.850 vs -4.150 ULP.
D134 adds exact sqrt interval diagnoses at 2,304/2,432 fractional bits:
28 calls, five glibc result mismatches. Nearest hypot of
`(0000000003fffff0,000fffffffffffff)` correctly rounds to max-subnormal;
glibc returns min-normal. Four other directed discrepancies are near overflow.
The diagnostics do NOT waive the native gate or prove all failures resolved.

All seven named math guest cases pass with debug AND release DLLs. Workspace
tests, host/guest clippy, fmt, generators, API strict/freshness, lint/unsafe/
binary checks pass. Static release DLL audits found no AVX/FMA, SSE4-rounding,
POPCNT/LZCNT/TZCNT; no SSE2-only execution emulator is available. Production
crt has no normal dependencies; ntdll has no host math dependency. Restored
debug DLLs match `target/guest/system32/`. All 212 existing tracked oracle
goldens are byte-identical; no oracle capture was made.

Development attempts and corrected harness issues remain recorded: the initial
unqualified exact unit filter selected zero tests; the fully qualified test
was rerun and passes. A post-run audit initially parsed the inventory preamble
as a TSV header, then was corrected to locate `dll\t`. Earlier D130/D131
typed-return/aggregate/integer-fault probe corrections remain historical. None
of these attempts is represented as a passing validation.

## Required validation after further implementation

Run the full contract sequentially, bounded, recording actual exits/failures:

```sh
timeout 600s cargo xtask guest-dlls
timeout 120s cargo xtask check-guest-binaries
timeout 600s cargo xtask guest-progs
timeout 1800s cargo xtask conformance
timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings
timeout 1800s cargo xtask ci
```

Also explicitly run every new M8 case while IMPLEMENTED=7, including all seven
named math cases above; run whole debug/release references with
`cargo test -p crt [--release] --features math-reference --test math_reference
-- --test-threads=1` under bounded timeouts, appropriate guest profiles, fmt,
workspace tests, guest clippy, check-lints and check-guest-unsafe. Preserve raw
reports/witnesses and restore debug DLLs afterward. Generate any rounded
integration goldens ONLY with `cargo xtask oracle`; preserve existing golden
bytes. Update exports/status honestly, regenerate `api/STATUS.md` via xtask,
and update Task 11's execution record, decisions, math design/results/progress.

Keep crt safe, allocation-free and no_std. No production sys/host-libm/std-math
path. Preserve unsafe restrictions, separate DLL state and import-free ntdll.
MSVC long double is binary64. SSE2 baseline; optional acceleration requires
CPU AND OS checks and a fallback.

## Use Codegraph

Discover `codegraph_*` tools with projectPath `/home/enrico/Projects/minwine`.
Start with context and one focused explore; continue named searches, trace,
relationships and impact before shared-interface changes. Last session exposed
only context/explore/search/node/trace; dedicated impact/callers/callees/status
were unavailable. Indexing worked, with some pending-sync banners and absent/
incorrectly resolved qualified-call edges. Report unavailable tools/indexes;
use narrow source fallbacks for missing/stale details. Shell is appropriate
for documentation, Git and validation. No parallel agents are required.

Finish by reporting current coverage, decisions, worst ULP, actual validation
exits, precise remaining independent work and specific Windows evidence gaps.
Keep Task 11 PROGRESS until ALL criteria pass; never call this a Windows-only
blocker or advance to Task 12. Leave further changes uncommitted.

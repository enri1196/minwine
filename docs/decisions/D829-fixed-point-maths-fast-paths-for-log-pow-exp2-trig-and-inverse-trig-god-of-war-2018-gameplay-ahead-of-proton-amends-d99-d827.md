# D829. Fixed-point maths fast paths for log, pow, exp2, trig and inverse trig; God of War (2018) gameplay ahead of Proton (amends D99, D827)

- **Status:** active
- **Recorded:** 2026-12-12
- **Milestone:** M11
- **Amended by:** D830
- **Superseded by:** —

**Decision.** `log`, `log2`, `log10`, `pow`, `exp2`, `sin`, `cos`, `tan`,
`atan`, `atan2`, `asin` and `acos`, in both formats, get D827's
treatment. Each has a fixed-point evaluation with a proven error bound.
The fast path answers only in round-to-nearest-even, and only when the
value is farther than that bound from a rounding boundary. Every other
case takes the existing correctly rounded path, unchanged. binary64 runs
at Q124 (Q116 where the range needs it). binary32, `expf` included, tries
a Q62 path with 64-bit multiplies first, then the Q124 one. The results
are bit for bit the existing ones, flags included. With these and three
smaller CRT changes, God of War (2018) gameplay runs at 332 fps under
minwine against 314 under Proton.

## The profile (observed)

The 1080p gameplay of D827 (CONTINUE, 45 s standing) was profiled with
`perf record -e cycles:u` over 30 s of the window. Guest code was
resolved from the fixed DLL bases (`docs/abi.md`) and `nm`. Call counts
came from LBR branch stacks (`perf record -b`): the external calls that
land on each guest export.

- The six job workers ran at 0.79 cores each under both engines. Of
  their samples, 86 % were the game itself, a quarter of that in its
  semaphore spin. ucrtbase took 9.3 %: `exp_wide`, `__udivti3`,
  `sincos_wide`, `log_wide`, `atan_wide`, `Wide::sqrt`. ntdll's
  `RtlQueryPerformanceCounter` took 1.1 % and `memcpy` 1.2 %. System
  time was negligible: no locks, heap, page faults or system calls to
  speak of.
- The game's main thread was the limiter at D827: 1.0 core, 3.47 ms per
  frame against Proton's 2.46. It spent 18.9 % in ucrtbase, the same
  functions.
- `powf` was the hot maths call (453 calls in the LBR sample, against 69
  for `expf`, 18 for `acosf`, 16 for `cosf`, 8 for `asinf` and 6 for
  `atan2f`). `exp_wide` with `log_wide` is `powf`. The rarer calls cost
  microseconds each: a 120-step `Wide::div`, a 122-step `Wide::sqrt`, an
  80-term odd series.

Notes and data: `target/perf-work/s5-summary.txt`, `s5-play.data`,
`s5-lbr-calls.txt`.

## The method

- Tables and constants come from `tools/math/fast_tables.py`. Exact
  integer series are summed at 400 bits, each value rounded to nearest,
  into `crates/crt/src/math/fast_constants.rs`. `--check` regenerates
  the file and compares it. They include ln 2, 1/ln 2, 1/ln 10, pi, pi/2
  in Cody–Waite parts, 2/pi, a 256-entry reciprocal and `-ln` table for
  the logarithm, `atan(j/64)` for j = 0..64, and the series
  coefficients.
- Logarithm: `x = m 2^k`. `m`'s top 8 fraction bits pick a 10-bit
  reciprocal `r`, so `z = m r - 1` is exact and `|z| < 2^-8`. Then
  `ln m = -ln r + ln(1 + z)` by its series. `log2` and `log10` multiply
  by a constant.
- `pow`: `2^(y log2 a)`, with `y k` exact and `y g` within a bound. It is
  limited to `|y| < 2^9` and `|y log2 a| < 2^10`. The exact cases are
  answered before the fast path, as before (powers of two and
  `exact_dyadic_power`).
- `exp2`: integers are excluded (exact). The rest is `2^n e^(u ln 2)`,
  using D827's Q116 Taylor series (now `exp_fast::exp_q116`).
- `sin`, `cos`, `tan`: no reduction below 1/2. Up to 2^24, Cody–Waite
  with pi/2 in a Q100 and a Q164 part (exact products). Beyond, D129's
  exact reduction. `tan` divides with a Newton reciprocal.
- `atan`, `atan2`, `asin`, `acos` share one angle routine. It swaps to a
  ratio of at most 1, takes `j = round(64 t)`, and computes
  `atan(j/64) + atan((t - j/64) / (1 + t j/64))`. It declines ratios
  below 2^-60. `asin` and `acos` take `sqrt((1 - |x|)(1 + |x|))`,
  computed exactly in 256 bits, then rooted by Newton.
- The error bounds are stated in each function's comments, in units of
  the value they bound. A path answers only when the rest after rounding
  is more than `err + p 2^-100` away from the half-unit point.
- binary32's Q62 paths (`fast/single.rs`) use the same methods with
  fewer terms. Their bounds are about 2^-55 relative, so about one input
  in 2^20 declines to the Q124 path.

## Proof (observed)

`crates/crt/src/math/fast/tests.rs`:

- `large_comparison` (ignored, run by hand): 1,000,000 inputs per
  function and format. Each is checked against the existing path in
  round-to-nearest, and every 97th in all four directed modes. binary32
  runs twice, with the Q62 paths on and off. All 39 rows were equal
  (`target/perf-work/s6-large-comparison.log`). The inputs include huge
  and near-`k pi/2` trig arguments, subnormals, values next to 1, and
  `y` beyond `pow`'s range. Fast-path answer rates were 99.8–100 % for
  log, trig and inverse trig, 96 % for `atan2`, 94 % / 90 % for `exp2`,
  and 84 % / 67 % for `pow` (which is given out-of-range `y` on purpose).
- `fast_paths_agree_with_the_existing_paths`: 1,500 per function and
  format, in `cargo test`.
- `close_calls_take_the_existing_path`: a window widened to 2^-58 or
  2^-29 forces declines. The outcomes are still the existing ones.
- `edges_agree`: zeros, ±1, powers of ten, subnormals, the format
  limits, infinities, pi/2, pi, 1e22, 2^24, in nearest and upward.
- `tables_agree_with_the_existing_series`: the generated tables against
  `log_wide` and `atan_wide`.
- `division_and_root_bounds`: the Newton quotient is within 32 units and
  the root within 24, against exact integer arithmetic.
- `small_agrees_with_pack`: see below. 400,000 magnitudes × 2 formats ×
  5 modes.

## Smaller CRT changes

- `crt::math::small` (called by every `Wide::pack`, `convert` and the
  integral paths) built a 68-word `Big` per call: a 544-byte zero fill.
  It now rounds the 128-bit magnitude directly, through the same tail as
  `pack` (`rounded_parts`). `small_agrees_with_pack` compares it with the
  `Big` version.
- ucrtbase's `finish_outcome_in` converted the second argument to
  binary64 on every call. It is only used by a `_matherr` report, so it
  is now converted only when there is an error to report.
- guest-common's `publish` skips `LDMXCSR` when the flags it raises are
  already set, which is the common case once a game's INEXACT is set.
  The architectural effect is the same; the exception delivery for
  unmasked flags is unchanged.

## Benchmarks

New workloads `math-*` (`tests/guest-progs/bench_math_*.c`, `bench_math.h`;
amends D99). Each makes one call of the engine's own `ucrtbase.dll`
export, found with `GetProcAddress`, cycling over 1,024 fixed inputs.
Results are checked against the function's range. ns per call, median of
10 samples:

| workload | before | after | Wine 11.23 | Proton GE 11-7 |
|---|---:|---:|---:|---:|
| math-powf | 1676.4 | 64.4 | 5.5 | 5.6 |
| math-pow | 1662.6 | 200.4 | 10.4 | 10.5 |
| math-sinf | 1185.1 | 42.4 | 3.5 | 3.5 |
| math-sin | 1161.1 | 84.3 | 4.8 | 4.6 |
| math-cosf | 1185.7 | 41.9 | 3.3 | 3.5 |
| math-tanf | 1526.9 | 52.0 | 1.7 | 1.9 |
| math-atan2f | 1787.8 | 41.5 | 6.2 | 5.7 |
| math-acosf | 1701.4 | 81.2 | 3.6 | 3.8 |
| math-asinf | 1537.8 | 82.4 | 4.4 | 4.6 |
| math-expf | 122.5 | 38.0 | 2.4 | 2.5 |
| math-exp2f | 924.5 | 39.5 | 1.6 | 1.7 |
| math-logf | 527.1 | 31.8 | 1.8 | 1.9 |
| math-log | 519.2 | 84.4 | 2.6 | 2.7 |

"Before" is bcb38bfe (D827). Wine's and Proton's maths are not
correctly rounded; minwine keeps its correctly rounded results and flags,
and the fast paths change only the time taken. It is still 10 to 20
times slower per call. What is left is the fixed-point series and the
guest wrapper (MXCSR reads, the outcome's publication).

## Game (observed)

God of War (2018), 1080p gameplay. The recipe is D827's: headless owned
sway, the private sink, MangoHud FPS-only, `DXVK_CONFIG` with no sync
and no frame cap, a read-only copy of the user's profile, and the release
guest DLL set (D821). Three runs per engine, one engine at a time, on a
quiet machine. The user's Steam client was running for both engines.
Notes: `target/perf-work/s7-summary.txt`.

| | minwine (3 runs) | Proton cachyos-slr (3 runs) |
|---|---:|---:|
| mean fps | 335.5 / 330.3 / 329.9 | 314.3 / 314.7 / 312.7 |
| p95 / p99 frame | 3.51–3.57 / 3.60–3.66 ms | 3.64–3.70 / 3.72–3.88 ms |
| 1 % / 0.1 % low | 3.66–3.75 / 3.83–4.10 ms | 3.79–4.23 / 3.89–5.46 ms |
| engine CPU per frame | 24.1–24.3 ms | 26.4–26.9 ms |
| main thread per frame | 2.46 ms (0.81 cores) | 2.43 ms |
| each job worker per frame | 2.42 ms | 2.41 ms |
| dxvk-cs per frame | 3.02 ms (saturated) | 3.19 ms (saturated) |
| dxvk-descriptor per frame | 1.15 ms | 0.36 ms |

At D827, minwine ran 287.5 fps, with its main thread at 3.47 ms and its
workers at 2.94 ms per frame. Both engines are now bound by `dxvk-cs`.

On the 1280x720 menu, once per engine: minwine 530.1 fps (1 % low
2.43 ms, engine 15.1 ms per frame), Proton 500.5 fps (2.51 ms, 16.5 ms).

## What this rules out, and what is left

- No approximate results. A path that cannot decide declines, so the
  correctly rounded path stays the reference. Directed rounding modes
  never take a fast path.
- No VM values, no game or DXVK patching.
- Left: `dxvk-descriptor` still takes the gate for device-level Vulkan
  commands (D827 kept them there). It is off the critical path today.
  `pow` and the binary64 trig paths sit at Q124 (84–200 ns). A Q62
  binary64 path with Q124 behind it would cut those calls further.

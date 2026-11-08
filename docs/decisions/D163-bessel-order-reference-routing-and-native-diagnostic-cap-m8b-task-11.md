# D163. Bessel order reference routing and native diagnostic cap (M8b Task 11)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

D159 built the contour reference but left it unwired. This decision wires it
into `tools/math/certified-reference.c` for the `jn`/`yn` samples. No sample,
format, mode or bound changes: 100,000 random and 100,000 stratified tuples plus
boundaries per function, format and rounding mode, <=1 ULP, exact class and
effects under D142.

Routing for each tuple with |n| >= 4096 and finite nonzero x (`yn`: x > 0):

1. x <= n/2: saturation. J_n(x) <= (e/4)^n < 2^-2200 and |Y_n(x)| > 2^2200, so
   the native result follows from the sign and the rounding mode.
2. x >= 8n^2: MPFR's own asymptotic path, which is immediate.
3. Otherwise the D159 contour enclosure, cached per order and |x|. An interval
   that does not decide the native rounding exits 5 and is a failure, never an
   exception.

Below |n| = 4096, and for special inputs, MPFR answers directly. Negative orders
reduce with C_-n = (-1)^n C_n (DLMF 10.4.1) because MPFR stalls or requests an
impossible allocation for some of them at large x. The identity applies to
function values only. At infinity MPFR's documented limit is +0 for every order,
which is also the D142 rule in `crates/crt/src/math/bessel.rs`, so it is not
negated there.

The floor is 4096 rather than D159's 4097. MPFR's cost at |n| = 4096 rises steeply
below its asymptotic threshold: over 240 s for `jn(4096, 2^23)` when stopped, and
over 40 s for `yn` from 2^16 up, against about 7 s for the contour. Binary32 pairs
every order with 2^23 +/- 16 and the 16 values below 2^24, so a first run on the
4097 floor stopped reading input for at least 12 minutes and was stopped by hand.
Binary64's 2^52 and 2^53 lie outside that band. The D159 proof conditions were
rechecked at n = 4096 (`tools/math/bessel-reference.md`): |x-n|/n <= 0.0744 at the
turning point against the required 1/10, s >= 1550 against 1024, and (e/4)^4096 is
still below 2^-2200.

The retained glibc diagnostic stops above |n| = 65536, because its work is
proportional to |n| (3.6 s per call at n = 10^9, twice per tuple). Those tuples
still reach the certified reference and the DUT's sticky-flag check; the report
counts them (`# native diagnostics skipped`, 3,223,536). glibc rows remain
diagnostics under D142, as do their 373,033 bound differences below the cap. The
run's length also keeps the test `#[ignore]`d: this evidence is recorded
per run and is not part of the routine gate.

Evidence (`target/m8b/task11/`):

- `bessel-4096-crosscheck-20261102-121857/compare.txt`: contour against direct MPFR
  at n = +/-4096 in both formats and all four modes, including the turning point,
  saturation and negative x: 584 of 584 identical.
- `bessel-stream-dry-20261102-121857/`: every tuple classified from the real
  stream. No random tuple has |n| < 4096 with large x. All 222,656 unique MPFR-routed
  tuples with |n| >= 2 and |x| >= 16 complete in 0.74 s in one process.
- `bessel-orders-full-20261102-125002/`: full run, 6.4 hours on 16 shards.
  count=4,853,056, bound_failures=0, effect_failures=0, semantic_failures=0,
  contours=55,849 (45,034 distinct), max_precision=768. The 8 shards without class
  failures report worst_ulp=0. class_failures=72, all x = +/-infinity with n in
  {-1, -3, -4097}, DUT +0 against a reference -0.
- `bessel-replay-20261102-191329/`: those 72 were the reference's error, from
  applying the identity at infinity (MPFR called directly returns +0). After the fix,
  the captured stream (4,853,056 tuples) splits into 182,776 contour tuples and
  4,670,280 others. All of the others, including the 480 at infinity, pass under the
  fixed reference: worst_ulp=0, every failure counter 0.

**Scope of that evidence.** The final reference differs from the full run's by the
one infinity condition, which contour tuples never reach, so the 182,776 keep the
full run's certification. No single uninterrupted run has been made with the final
tool; about 6.5 hours would produce one.

This settles the n = INT_MIN and near-0.5 J2 diagnostics recorded earlier: the
certified reference accepts the DUT there, and the differences are glibc's. It says
nothing about Microsoft's result: Windows has not been observed for these exports,
including the sign at infinity, where glibc returns -0 for some inputs and MPFR +0.
`tools/windows-capture/cpow_probe.c` now records `_jn` and `_yn` at both infinities.
`_jn`, `_yn` and their `_o_` twins stay `partial` with that gap named. IMPLEMENTED
remains 7.

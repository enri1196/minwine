# D162. Zero imaginary sign of cpow for a positive real base (M8b Task 11)

- **Status:** active
- **Recorded:** 2026-11-01
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded with the fix, 2026-11-01. Commit `2acb890` extended the cpow rule
"imaginary zero is negative when the exponent's real part and the base's
imaginary zero differ in sign, or in round-down" from the exact unit base to
every finite nonzero positive real base with a real exponent. It was tuned in
a session whose installed MPC was 1.3.1 (Task 11 record, 2026-10-31). D155
names MPC 1.4.1, and this host has had `libmpc.so.3.4.1` since 2026-04-24.

Evidence:

- MPC 1.4.1 returns +0 for the 36 tuples the rule changed: base in
  {min subnormal, min normal, 1-ulp, 1+ulp, 2, the three pi/2 neighbours,
  max finite} plus i0, exponent 0.5 plus or minus i0, round-down, both precisions.
  With `2acb890` the certified boundary probe and the release acceptance in
  `target/m8b/task11/ci-release-20261101-213510/` each fail on exactly those 36.
- Actual Windows (`tools/windows-capture/cpow_probe.c`, ucrtbase.dll
  6.2.26100.33648, Windows build 26100, all four modes): every tuple with a
  positive finite real base, zero imaginary base and zero imaginary exponent
  (496 tuples, 62 per precision and mode) returns imaginary +0. Windows does
  return -0 elsewhere (1,080 of 14,112 records, for example a zero base).
- The 496 Windows tuples were fed through the certified reference
  (`analytic-reference --compare`). Non-unit bases: 144 tuples, 0 class
  failures, so MPC 1.4.1 and Windows agree. Unit base with a finite real
  exponent: 144 of 288 tuples differ. MPC 1.4.1 gives -0 in every mode when the
  exponent's real part is negative (including -0), and in round-down for
  every exponent. Windows gives +0.
- Windows cpow is not correctly rounded. Against the certified reference, the
  whole 14,112-record capture has 6,133 bound and 2,516 class component
  failures. For example, it returns 0x1fffffffffffffff with inexact for
  (2^-1022)^0.5 in round-down, where the exact result is 2^-511.

Decision. D142 governs finite components, including the class of an exact
zero: the MPC 1.4.1 certified reference is the acceptance oracle, and Windows
output is not a mathematical reference. `2acb890`'s extension is reverted.

### D162 addendum: exact and signed-zero cpow operands (2026-11-02)

The certified probes above fix two coordinates, so a non-unit real base was only
ever tested with exponent 0.5. A four-coordinate grid over the signed values
{0, 1, 2, 0.5, 3, 1.5, 4, least subnormal, largest finite} measured the gap
against MPC 1.4.1: 32,328 mismatches before this addendum (no ULP-bound failure,
22,648 class, 9,680 effect), with finite-operand defects as well as zero signs.
For example `sub^1` raised underflow on an exact result, `(1+i)^2` left phase
noise in an exact zero, and `0^(-1+i)` returned NaN where the result is infinite.

Fix, all from observed certified values and exact arithmetic, none from another
libm:

- A real base with a real exponent takes its magnitude from the certified scalar
  `pow`, with the result's sign and quadrant from the exponent's parity, so exact
  and tiny results stay exact. A negative base with any other fraction keeps the
  general phase path.
- The zero imaginary part follows the signed-zero sum
  Re(Log x)*Im(y) + Im(Log x)*Re(y): negative only when both terms are negative
  zeros. A negative base with an integer exponent uses Re(Log x)*Im(y) with the
  parity. -1 and the unit keep the earlier rule. Past the certified extreme-power
  growth (|Re(y Log x)| > 32768) the zero is positive.
- Integer exponents use exact repeated multiplication with IEEE signed-zero
  products while the digits fit (`POWER_DIGITS`), and report exactness truthfully.
  The inverse flips the zero imaginary sign only when |z^n|^2 is a power of two.
- `z^(+-0 +- i0)` follows the exact comparison of |z|^2 with one.
- A diagonal base with a real exponent has the exact phase y*(odd)*pi/4.
- `z^(+-0.5)` uses the cancellation-free principal root.
- A zero base with a negative real exponent is `+inf + iNaN` for every Im(y).

The certified reference gains the same exact phase for diagonal bases
(`certified-complex-reference.c`); it previously aborted on them as an unresolved
certificate. `analytic_pow_grid_probe` keeps the region in the certified gate:
268,768 tuples, worst 1 ULP, 0 bound, class, effect or semantic failures.
`analytic_boundary_development_probe` (77,616), the development and raw probes
and `analytic_complex_mathematical_acceptance` (47,757,008) still pass with 0
failures, and regeneration leaves `math_analytic_replay.h` byte-identical.
Logs: `target/m8b/task11/cpow-final-20261102-082601/`, full-grid measurements in
`target/m8b/task11/pow-grid-*/`.

Left out of that gate, each for a named reason and recorded rather than waived:

1. Nonfinite operands (21,200 class and 12,672 effect records in the full grid).
   D155 does not delegate them to MPC, and Annex G.6.5.1 defines cpow through
   cexp(c*clog(z)), so MPC is not the required answer here. Windows is the
   remaining evidence.
2. Exact zero signs that MPC does not itself determine. MPC 1.4.1 returns
   different signs for the same input at native and at certified precision
   (`MPC interval/native-emulation disagreement`, 208 tuples such as
   `(3+3i)^-4`, `(3+3i)^64` and `(max-i*max)^4`), and another 32 tuples of
   `(3+3i)^1024` follow the same pattern. Past the working precision the sign is
   rounding noise, so it has no certified value. Annex G leaves it unspecified too.
   All 240 are left out by name; the values of these tuples still pass where the
   reference can decide them.

Open disagreement between the oracle and actual Windows, unchanged by this
addendum and the user's to settle: D142 selects MPC 1.4.1, whose signed-zero rule
gives -0 for some real-exponent tuples where the 496 captured Windows records
return +0 (144 unit-base tuples measured; the non-unit -0 tuples were not in that
capture). `tools/windows-capture/cpow_probe.c` now also captures the real-exponent
grid, so the next run measures it. Adopting Windows' zero sign would need a D155-style
semantic descriptor in `tools/math/certified-complex-reference.c` that keeps the
raw MPC bits, and the user's authorization.

Errno and flags are not settled by this decision. Windows reports errno 33 in
1,198 records and 34 in 502 records (zero base, overflow, nonfinite operands),
and flags such as inexact on exact square-root powers. D155 still forbids
inferring the Microsoft errno or handler contract from the mathematical
policy. cpow and cpowf stay `partial` under D161 with these gaps named.
IMPLEMENTED remains 7.

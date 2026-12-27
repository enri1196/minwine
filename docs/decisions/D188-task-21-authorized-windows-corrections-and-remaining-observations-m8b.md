# D188. Task 21 authorized Windows corrections and remaining observations (M8b)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D1329
- **Superseded by:** —

Recorded 2026-11-05 before this continuation's source edits. User approval:
"Let's have codex fix everything". Preserve all predecessor work. Correct
only artifact-backed expectations, retire contradictory Wine assertions under
D49, implement settled observations with regressions, and prepare additive
probes for unresolved inputs. Run 42085711142, Windows Server 2025 build
26100.33674 is the sole native evidence. No API promotion, scope/needs change,
Task22 work or commit is authorized. Tasks18/19/21 remain PROGRESS.

The final evidence/results addendum below will record exact tuples, closed
finding IDs and math-reference timings; an in-progress run is not a pass.


D188 expectation/evidence addendum (same session):

- normalize64 input1: old `(0,0)`, native `(0,-51)`
  (`target/m8b/task21/windows-run/probe_math-stdout.txt:38`); negative1:
  old `(0x8000000000000000,0)`, native same words/characteristic-51 (39).
- normalize64 maximum subnormal: old characteristic-2, native0 (45).
  Negative fraction3: old-2, native-50, same normalized words (105).
  Input1.0 and+infinity: old unchanged words, native `(0,1)` (29/31).
  Signaling NaN0x7ff0000000000001: old return2, native `(0,-51)` (34).
  normalize32 input1: old `(0,0)`, native `(0,-22)` (609);1.0f:
  old `(0x3f800000,-1)`, native `(0,1)` (599).
- Guest normalization model changes fpclassify/exponent-preservation to the
  characteristic/fraction rule across715 exact captured tuples (26-305,
  312-591,598-752). Uncaptured seeded tuples remain model checks only.
- Directed-overflow guest expectation: old+infinity, native max finite
  0x7fefffffffffffff/MXCSR7f88 for flags1/result7/cw7f80 (915/1081).
  That exact tuple is now the host regression too. The original host assertion
  instead used flags0x11/cw0xffc0/before0x1f82, for which no exact artifact
  line exists; its old expected infinity/MXCSRffea is preserved verbatim as
  an unverified comment and NEXT_old_host_cw observes it. No native value is
  invented for this absent tuple.
- Four other absent host normalization assertions are likewise retained
  verbatim as unverified comments, with captured-neighbor coverage and exact
  next_norm inputs:64-bit0x000c000000000000 and0x7ff8000000000001;
  32-bit0x00600000 and0x80000005. Their old expected values are not corrected
  by inference; the additional-unverified ledger preserves each claim.
- The236-call replay exposed six further Windows-disproved result+zero
  overflow rows: old+infinity, native negative infinity with default cw1f80
  (768/769/771 and962-964). Correct only these inputs; other zero/rounding
  combinations remain unverified and have NEXT_zero_overflow observations.
- Combined raises/code/state and every112-byte record are pinned by the
  exact236-call/40-record fixtures. Native flag0x80 is preserved via a bounded
  EXCEPTION_RECORD passed to the existing ntdll RtlRaiseException export;
  no new export/syscall or broader RaiseException contract is introduced.
  Precision0, zero Operand2, observed Cause/Enable/Status and case116's zero
  Result.Value replace the candidate expectations (857-948,1038-1114).
  Dispatch overrides are restricted to captured combined flag/mask tuples;
  all other mask combinations keep the prior candidate and remain unverified.

D188 oracle disposition: math_except1 retains150 original Wine-agreeing lines,
byte-identical and in order.56 contradicting lines are retired: App errno/
callback rows, raised/continued flag0 rows, and three OS+zero-overflow rows.
No recapture or hand-written replacement golden. math_except1_windows stays
oracle=no (D49) and asserts236 literal native calls including statusfp,
both errno cells, callback fields, flag0x80 and40 full records. The existing
case is preserved. The actionable NLS fixes also retire exactly two old Wine
lines (time pictures/no-seconds picture, native probe_nls806/815); every other
k32_nls_basics21 golden byte remains. The existing task21_native_windows D49
case replays all232 fixed-time observations, plus126 public wrapping controls
and six insert-overflow guard/terminator checks. Case files record the reason.

D188 findings disposition:1110 actionable rows closed, including176 of211
former observe-more rows;35 original rows remain unverified. Exact closed IDs,
changed files, passing tests and source lines are in
`target/m8b/task21/windows-findings/findings-closed.tsv`; every original open
ID has exactly one disposition between that file and
`target/m8b/task21/fix-all/findings-still-open.tsv`. The original7697-row
findings.tsv and211-row open snapshot remain unchanged. Closed IDs grouped:
MATH916; MSG111; NLS81; SEH1; PROBE-1 warning1 (counts are rows, never APIs). The remaining35
are four Ex-context ABI rows, four absent D185 pairs, twelve reading-layout,
nine additional-locale, two binary font-data and four live-clock rows.
Sixteen additional unverified input/contracts (including fullwidth B/b,
uncaptured legacy assertions, masks/ops/mutations/builds and the never-called
resource APIs) have explicit observations in additional-unverified.tsv.

D188 probe preparation: all four sources retain their original observations
and append named NEXT groups. Ex receives writable candidate contexts and
resource calls use a generated PE DLL with strings/messages and guarded
output cells. Math adds32x64 flag/mask combinations for both exports, ops,
callback and record mutation, zero rounding and absent normalization/cw inputs.
SEH adds repeated direct and actual privileged faults, always unwinding the
faulting instruction after observing the filter's return. NLS adds five D185
pairs, raw quoted/marker sweeps, partial reading-layout/locales/font queries
and clock brackets. All four cross-build with the prescribed freestanding
command and additionally Wall/Wextra/Werror; objdump shows KERNEL32 plus the
pre-existing ntdll SEH helper only. No new file/workflow step or timeout change.
MSVC and Windows rerun remain unavailable; no new Windows behavior is claimed.

D188 validation: workspace and no-fail-fast tests exit0; CI without
math-reference exits0; all11 named focused cases and k32_more exit0. All
required formatting/clippy/guest/structural/coverage checks have full logs in
fix-all. API status tokens match HEAD exactly; no promotion. Math-reference's
final result/timing/baseline comparison is recorded in the completion addendum
below, never inferred from a still-running log. Analytic/reference source
hashes match ad8876b for37 files. The read-only primary .git required a local
shared bare metadata copy for the exact detached baseline; it changes no
primary branch/ref/index. Thresholds and analytic implementation are unchanged.


D188 release-only correction (user instruction, 2026-11-05): the earlier
throughput and profiling diagnostics used debug builds; their timing numbers
are excluded from performance evidence. The two earlier debug math-reference
runs were stopped by the user at about 20:17 UTC with no result. Their
termination code101 is not a test failure. No further debug math-reference
run is authorized. The working-tree and exact ad8876b baseline acceptance
runs use --release and identical7200s bounds, sequentially without other
heavy builds. Their start/end UTC, exit codes and durations are recorded in
the completion addendum. The test covers152 units of at least200000 tuples
plus boundary grids, twice evaluating the DUT and streaming certified
references; a quiet log alone does not establish a hang.

# D187. Native Windows Task 21 observations and corrections (M8b)

- **Status:** active
- **Recorded:** 2026-11-05
- **Milestone:** M8b
- **Amended by:** D1448
- **Superseded by:** —

Recorded 2026-11-05 before implementation. Authority: GitHub Actions run
42085711142, artifact `task21-windows-probe-windows-2025-42085711142`,
verified under `target/m8b/task21/windows-run/` (all 27 manifest entries).
SHA-256 of `SHA256SUMS` itself:
`e17564c907ff36106d36324bcdcea8ab830c896bae85fe510594806de3943b66`.
Environment: Microsoft Windows Server 2025 Datacenter, 24H2, build
26100, UBR 33674 (26100.33674), en-US. DLL versions: ntdll/ucrtbase
10.0.26100.33648, kernelbase 10.0.26100.33438, kernel32 10.0.26100.33296.
The source record is commit ad8876b; all five hashes match the starting
sources after LF-to-CRLF conversion (Windows checkout), with no source
content drift. No artifact executable is run here. Evidence and per-line
findings live in `target/m8b/task21/windows-findings/`; this is one Windows
build's observation, not a cross-version contract or a test promotion.

**Corrections and implementation plan.**
- D183 says `_seh_filter_dll` returns 0 "for every code" and
  "unverified on Windows". All 66 DLL filter calls return 0, including
  mismatched record codes and NULL info; no handler call or reset occurs.
  Narrow the statement to the probed codes/modes on this build. The
  implementation agrees; the EXE control demonstrably calls handlers.
  Earlier Wine mismatched-record behaviour does not override Windows.
- D183 says wrapping is "never inside a word". Native RtlFormatMessage
  and its FormatMessageW control both break at the width boundary, using
  the last space when present; equality with the width already breaks.
  Fix `rtl::message`, pin exact native wrapping and star-slot observations
  with host and D49 guest regressions. D183's unsupported floating/%n
  inserts were chosen as STATUS_INVALID_PARAMETER; Windows emits their
  conversion letter, and `%n` does not store. Fix the guest adapter.
  Preserve success length in bytes including NUL, overflow length sentinel
  and NULL returned-length support, which native Windows confirms.
- D183's Ex "final ULONG flags" signature and ignored-flags claim are
  unverified: all four insert calls fault with C0000005 before any output,
  including flags 0. The no-insert NULL-length Ex call succeeds with
  `abc`, a NUL, and untouched 2a2a guards. Do not infer the Ex insert ABI
  from that success or manufacture an access violation in minwine.
- D185's SORT_STRINGSORT DUCET punctuation choice is disproved: apostrophe
  precedes hyphen. A case difference also precedes a trailing punctuation
  difference (`a- < A`). Defer a trailing ASCII punctuation difference until after case while
  retaining punctuation's position among letters. Numeric digit runs use leading-zero count to
  break equal-value ties (`02 < 2`, `007 < 7`). Pin the entire ASCII
  comparison matrix/order in host tests plus a D49 guest case. 0x1000 is
  SORT_STRINGSORT, 0x0008 SORT_DIGITSASNUMBERS; 0x1008 combines them.
  Four other D185 choices (Thai, Hangul, two kana orders) are NOT probed:
  retain their unverified status and recommend adding observations later.
- D183's `y` as `yy` is disproved for years ending 00..09: one `y`
  prints the unpadded final two digits. Fix and test this separately.
  Era `g`/`gg` gives A.D. on this build, agreeing with the retained choice.
- D184's `_dnorm` literal fpclassify reading is disproved. Normalize the
  fraction bits regardless of exponent (normal/NaN/infinity included),
  retain sign, clear exponent, return `1 - shift`; a zero fraction returns
  1. `_o__dnorm` agrees with `_dnorm` for all captured tuples. No MXCSR,
  guard word or errno changes are observed, including three MXCSR states.
  Add exact native-vector tests. Existing math expectations are protected
  by the assignment pending clarification; do not weaken accuracy gates.
- D184's `_except1` signature is operational for these captured calls,
  including the fourth-position double result, fifth-position MXCSR
  image, SEH/VEH and `_o_` state split. Its semantic claims are not all
  correct: directed overflow can saturate to max finite, errno changes,
  App matherr runs for op 20 (exp), OS matherr does not, combined flags
  can raise despite all masks, and raised records differ. Treat uncovered
  combinations, callback-modified returns, other operations and version
  stability as unverified. Record exact discrepancies individually;
  implement only independently pinned changes, not guessed ABI breadth.

Probe warning: replace `(char)0xaa` with `(char)(0xaa - 0x100)` in
`probe_nls.c`, preserving the byte 0xaa while avoiding MSVC C4310. The
whole build log contains no other compiler/linker warning. Imports already
include ntdll's single `__C_specific_handler` per D186 as well as KERNEL32;
keep that existing exception and add no imports. No native rerun is possible.

Microsoft Learn sources (read 2026-11-05):
- https://learn.microsoft.com/en-us/windows/win32/api/stringapiset/nf-stringapiset-comparestringex
- https://learn.microsoft.com/en-us/windows/win32/api/winnls/nf-winnls-lcmapstringex
- https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-formatmessagew
- https://learn.microsoft.com/en-us/windows/win32/intl/day--month--year--and-era-format-pictures
- https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/floating-point-primitives?view=msvc-170

These pages document flag meanings and the public formatting/primitives,
not RtlFormatMessageEx's insert ABI, `_seh_filter_dll`, `_except1`, or
Windows' exact collation weights. Such details are build-specific probe
observations or explicitly unverified. No Wine code/table is used. No
scope/needs/status vocabulary/milestone change or promotion is authorized.
The completion record below will give final files, tests and verdict counts.

D187 implementation/evidence continuation (same session):

- `crt::collation` corrects string-sort ASCII punctuation/trailing case and
  numeric leading-zero ties, leaving generated collation data unchanged.
  `crt/tests/task21_windows.rs` consumes all 4,756 successful native CMP
  rows and all six exact native ORDER lists under the probe's stable
  insertion sort. The native matrix itself has a cycle under string sort:
  `a- < A < a'b < a-`. This explains why a Rust total-order sort initially
  produced another list despite matching the pair matrix; no total-order
  guarantee is asserted. The probe's `failed_compares` is zero for every
  ORDER and counts API failures, not transitivity failures.
- `rtl::message` implements native boundary wrapping (including adjacent
  spaces) and one-star va_list shifting. `rtl/tests/task21_windows.rs`
  checks 126 native wrapping cases; the 126 FormatMessageW controls agree
  with those NT results. The separate public kernelbase FormatMessageW
  adapter still lacks width handling: that control-derived discrepancy is
  recorded observe-more rather than claimed fixed by the NT helper.
- `guest-dlls/ntdll/src/message.rs` emits unsupported insert letters; the
  corrected D49 `ntdll_rtlmessage21_windows` and new `task21_native_windows`
  check the native results, including NULL-length terminator/guard bytes
  and `%n` not storing. Insert-local truncation/NUL placement still differs
  in the SIZE sweep and needs a bounded insert stage/error propagation;
  exact remaining lines and rationale are in findings.tsv.
- `crt::nls` corrects `y` zero-padding; kernelbase accepts the genitive flag
  on day names and rejects DATE_MONTHDAY with ERROR_INVALID_FLAGS for W
  (the native capture rejects it; it is an Ex flag, correcting D183's
  ERROR_CALL_NOT_IMPLEMENTED choice). Host tests and D49 guest cases pin
  these. Native A.D. era agrees. Quoted time-separator deletion and the
  unexpected `ttt` result remain disagreements requiring isolated native
  token/hex-buffer observations, rather than guessed arbitrary-picture
  behaviour. Reading marks/font data/additional locales remain named gaps.
- `crt::math::private_construct::normalize` now matches every one of the
  715 captured normalization tuples in host replay. New exact-vector host
  tests and the D49 guest case pin characteristics, words and guards,
  including three MXCSR starts and the OS twin. Keep `_o__dnorm` in future
  probes: it separately observes an undocumented twin and state effects.
- `crt::math::except_support` and the guest primitive adapters correct
  directed overflow and the pinned error-report categories, App errno vs
  OS errno, and App-only op20 `exp` callback. The guest test covers all
  observed single masked categories (1,2,4,8,10h,20h) on both twins;
  the host test pins the pure decisions. D184's quotes "errno and the
  math-error handler are not touched" and "`_o__except1` is the same
  function" are superseded for those observed calls. General operation
  names, callback-modified results, combined-flag dispatch, raised flags
  0x80/record layout and cross-version ABI stability remain open. No
  `_dexp`/`_fpieee_flt` Windows observation is inferred from this run.
- Probe fixes: the in-range signed-char sentinel avoids C4310 while
  storing the identical byte; the `* va_list then %3` call now supplies
  slot4 (`L"ef"`), whose absence caused the fifth message-probe AV.
  The other four AVs are Ex insert calls and are not explained away as
  the same bug. All probes cross-build after the fixes; imports remain
  KERNEL32 plus D186's single ntdll SEH helper. Native MSVC/rerun remains
  unavailable; no artifact binary or newly built probe was executed.

The assignment prohibits changing existing math-test expectations. Those
expectations/goldens are left intact, including D184's now-disproved class
and overflow assumptions. Consequently full workspace tests/CI and the old
math conformance cases report real failures; the new independent native
regressions pass. This is not a waived gate or a claim that the failing
expectations agree with Windows. The user clarification remains pending.
All affected API statuses stay partial; only comments/test references change.
Tasks 18/19/21 remain PROGRESS, IMPLEMENTED=7. Final command exits, findings
counts and remaining prerequisites are recorded in the Task 21 execution
record and `target/m8b/task21/windows-findings/report.md`.

D187 final observation counts: 7697 rows; agree=6530, new-behaviour=42, disagree=1111, inconclusive=12, probe-bug=2. See the Task 21 execution record for exact validation exits; protected math expectations remain real failures.

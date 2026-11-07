# M8b progress

## Current closeout status — 2026-11-07

- Tasks 18, 19, and 21 are DONE under D209's documented-partial policy; see their latest closure records D211/D214 and the implementation-task headings. Earlier PROGRESS entries below are historical checkpoints.
- Task 22 and Task 23 are DONE. Task 23 measured clean commit `82b2e65942f2b94d2fff46d2bdfe5574e817b24b`; startup and NT-query criteria passed against installed Wine 11.21.
- Task 24 DONE under D215; M8 is complete and M9 is next.
- Corpus exclusions remain explicit: 7 require M9, 3 require M11; the nine eligible corpus programs pass.

## 2026-11-06 — Task 19 closure and XFRM data path (D211)

- FIXED malloc new-handler order/retry and UCRT _putenv OS synchronization.
- Two normal oracle=no contracts pass x3; 27 selected cases and nine corpus cases pass x3.
- msvcrt wildcard expansion and thread module lifetime accepted with CRT/loader owners.
- Task 19 DONE as a documented partial under D209; native/subset limits remain in D211.
- xfrm-table parser/generator, --check and exact three-key D204 sample; full 40 keys pending.
- wcsxfrm stays identity; Task 18 stays PROGRESS; no API status promotion/STATUS.md delta.
- Validation/logs: D211 and target/m8b/closure2/commands.tsv; no commit or push.

## 2026-11-06 — Task 18 native corrections (D203/D204, PROGRESS)

- Runs 42117821746/42215027991 fix per-DLL locale acceptance, results and cp.
- Run 42213276670 corrects mkdir NULL, freopen NULL path, single-wchar UTF-8,
  lone-surrogate wcrtomb, byte truncation and secure error counts; confirms files/time.
- Existing oracle=no regressions; all nine selected cases pass x3.
- Preserve query strings, wcsxfrm, CTYPE2/3, DBCS; exact cwd / pair returns stay open.
- Host/build/conformance/fmt/nonmath CI pass; API unchanged; guest clippy retains RaiseException failure.
- Logs and historical full-math timeout: target/m8b/task18/corrections/validation.tsv.
- No commits/push/branches/stash or golden/probe/workflow/math/scope/needs changes.

## Task 19 — Reached corpus blockers (PROGRESS, D178; 2026-11-05)

- Corpus: 9 of 19 approved cases pass (was 2): b3sum, glslang, hexyl, jq, lua54, nasm,
  sqlite3, xz, zstd. No case, fixture, argument vector, golden or `needs=` was changed.
- Fixed at the owning layer: kernelbase `InitializeCriticalSectionEx`/`AndSpinCount`
  returned ntdll's NTSTATUS as a BOOL (0 = FALSE), which fast-failed MSVC static-CRT
  startup (ninja, sqlite3) and failed python's app-local vcruntime140 `DllMain`;
  `LCMapStringW/Ex` case mapping over D177's table; ucrtbase streams, `_s` forms, new
  handler, threads, rand/rand_s, sorting, descriptors by name, calendar time and
  `strftime`; msvcrt's subset strings, classes, rand, sorting, clock, signal, abort,
  `_assert`, `_beginthreadex`, time, and `_setjmp`/`longjmp` forwarders. D178 has details.
- The remaining 10 stop at scope conflicts awaiting the user (D178): advapi32 (7za
  `OpenProcessToken`, busybox `CryptAcquireContextA`), combase (bat, fd), normaliz (curl),
  bcryptprimitives (rg, gojq), `DeviceIoControl` (lz4, FSCTL_SET_SPARSE),
  `GetActiveProcessorCount` (ninja), `PathCchSkipRoot` (python).
- New cases: `crt_corpus19`, `msvcrt_corpus19`, `k32_corpus19` (oracle, two identical
  captures each) and `crt_corpus19_windows`, `msvcrt_corpus19_windows` (D49),
  `k32_corpus19_subset` (subset contract). Host tests: `crt::sort`, `crt::fileinfo`,
  `crt::calendar`, `crt::errtext`, `crt::classification` case mapping.
- Open: `AddDllDirectory` (D114; needs loader user directories, a guest-ABI change), and
  the D104–D106 audit items without tests (execution record). Evidence: `target/m8b/task19/`.

## Task 18 — Locale, classification and UTC time (PROGRESS, D177; 2026-11-05)

- Implemented retained kernel classification/enumeration, separate UCRT/msvcrt locale
  categories and 152-byte lconv objects, UCRT per-thread snapshots, code-page accessors,
  multibyte/file-name paths and both _time64 exports. Fixed UTF8 sizing queries writing
  to NULL in the pre-existing kernelbase converters. Source/table provenance: D177.
- All five new named cases pass five repetitions; CRT trio and all ten msvcrt cases pass.
  Host CRT unit tests: 84 pass. Default conformance: 35 pass, 69 M8 cases skipped;
  IMPLEMENTED stays 7. Guest build/binary/clippy and strict API checks pass.
- CI exit 124; timed out in the unchanged analytic::analytic_complex_mathematical_acceptance test; release math and later CI checks were not reached. Workspace unit tests before the reference phase: 601 pass.
- Two common goldens were captured twice under Wine 11.21 and byte-compared; D49
  checks retain documented differences. No existing golden/corpus workload was changed.
- Corpus stays 2/19. Reached blockers advance: glslang to _get_stream_buffer_pointers,
  lua54 to _setjmp, nasm to _localtime64, xz to _open. All are Task 19; lz4 clock stays
  Task 19. Others retain their earlier load/CRT/crash blockers. Exact 19-case ledger and
  raw before/after outputs: target/m8b/task18/. No import-only coverage is called execution.
- Native Windows lconv/NLS verification remains open. The standalone no-CRT probe
  cross-builds and imports only Kernel32, but has no native Windows observations. API
  statuses remain partial. No Task 19 implementation, syscall change, math source change,
  dependency download, commit, push, branch, stash or PR. The Unicode data source was
  downloaded explicitly; no new runtime external dependency was added.

## Task 17 — Win32 file mappings (DONE, D173/D176; 2026-11-04)

- The user approved updated D173, including format-2 items 24-28 and choices 2(b), 11 as
  stated and 16(a). D176 records implementation choices; the task file has exact commands.
- Eight kernelbase wrappers and kernel32 forwarders call only ntdll. Updated Windows
  access/flag translation, NOACCESS compatibility, exact byte bounds, CommitSize, native
  open/duplicate/wait rights, mapped free/protect outputs, same-size truncation and flush
  categories/range/output rules now follow the approved subset. No syscall renumbering,
  host unsafe expansion or math changes. Statuses remain partial; IMPLEMENTED stays 7.
- Server 2025 format-2 run 41902627214 is archived under
  `tests/windows-probes/file_mapping/results/run-41902627214/`: all 33 groups pass, 1061
  stdout lines, empty stderr. It settles fixed p2_free, file rights/extension, native open,
  handle/name lifetime, occupied base, adjacent flush ranges and cross-view/file effects.
- Actual guest effects include independent-section sharing, live ReadFile coherence,
  COW isolation, actual read-only write fault, extension zero-fill, live views after handle
  closure and file readback/position. The RO fault remains a documented unobserved Windows
  rule. Disk durability is not inferred from file readback.
- New `k32_file_mapping_windows` and existing main/NT cases are oracle=no. Narrow
  `k32_file_mapping_probe` remains Wine 11.21 output, with all 25 printed API/query values
  rechecked against the new Windows capture and every golden file byte-identical. Wine's
  offset-at/past-end 87 differs from Windows 5; checked only by self-check (D49).
- Server 2025 K1/K2/K3 outputs and failed boundary flush base rounding are implemented;
  Server 2022 differences retained. Windows 10 remains deferred by the user. Other gaps:
  disk-full/unusual backing, native protect statuses, image unmap, restricted executable
  view rights, native named-create ordering/existing-size readback and physical durability.
- Known approved limits: modifier views/shared-to-COW conversion visibly unsupported;
  moved SEC attributes unsupported, large pages require privilege; written COW Protect
  remains WRITECOPY. No API status promotion or milestone completion claim.
- Non-math contract passed: guest builds and binary check; default conformance 35 ok,
  64 M8 skipped; CRT trio; five mapping cases each over five repetitions; fmt/clippy;
  workspace 596 tests; lint/unsafe/layer/API-set/benchmark/strict API checks. Windows/Linux
  kernelbase clippy and 9 native sys mapping tests pass. Math reference debug/release steps
  NOT RUN as instructed; no full `cargo xtask ci` claim.
- Current implementation evidence: `target/m8b/task17/d173/`; commands.jsonl lists exact
  commands, exits and logs. All 19 corpus before/after outputs/work files byte-identical.
  Earlier checkpoint evidence remains under `target/m8b/task17/`. Nothing committed/pushed
  or branched during this implementation session; source base remains master at 953f2a8.

Task 17 corpus ledger refresh (all 19 approved cases rerun; same before/after):

| Cases | Result / first reached blocker | Mapping evidence |
|---|---|---|
| b3sum, hexyl | pass | approved runs unchanged; no new mapping effect established |
| rg, gojq | `bcryptprimitives.dll` unavailable | stops before mapping |
| bat, fd | `combase.dll` unavailable | stops before mapping |
| curl | `normaliz.dll` unavailable | stops before mapping |
| 7za | `advapi32!OpenProcessToken` | stops before mapping |
| busybox | `advapi32!CryptAcquireContextA` | stops before mapping |
| glslang | `ucrtbase!___lc_codepage_func` | stops before mapping |
| jq | `ucrtbase!rand_s` | stops before mapping |
| lua54 | `msvcrt!_time64` | stops before mapping |
| lz4 | `msvcrt!clock` | stops before mapping |
| nasm | `ucrtbase!_time64` | stops before mapping |
| ninja, sqlite3 | fast-fail SIGSEGV (`0xC0000409`) | no mapping blocker reached |
| python | app-local `vcruntime140.dll` DllMain fails, exit 66 | stops before mapping |
| xz | `ucrtbase!setlocale` | stops before mapping |
| zstd | `msvcrt!_beginthreadex` | stops before mapping |

No eligible execution in this refresh exposes a remaining mapping blocker. This says nothing
about mapping paths hidden behind the earlier blockers. Keep those runs and retry after the
owning tasks repair them. No corpus case, fixture, argument vector or golden was changed.

## Task 15 — File sections specified (DONE, D170 for review; 2026-11-04)

- `docs/m8b-implementation-tasks.md` is authoritative; this entry is a summary.
- D170 designs file mappings: a `sys::mm::Backing` (dup'd file descriptor or
  memfd) shared by an NT section core and VA-manager views; names live only
  while handles do; views outlive every handle. Views are `MAP_FIXED_NOREPLACE`
  file mappings registered in the ownership ledger with the VM region, never a
  byte copy.
- Syscalls 76-80 allocated (`NtCreateSection`, `NtOpenSection` Broker;
  `NtMapViewOfSection`, `NtUnmapViewOfSection`, `NtFlushVirtualMemory` Local).
- Open for the user: approve D170 and its scope moves; a Windows probe run for
  the listed status checks. No code changed.

## Task 14 — msvcp140.dll built; glslang now stops in UCRT (PROGRESS, D169; 2026-11-04)

- `docs/m8b-implementation-tasks.md` is authoritative; this entry is a summary.
- Built: `guest-dlls/msvcp140` (base `0x3FF8_0700_0000`), exactly the 96 names
  of D166, at the layouts of the pinned `microsoft/STL` headers (field tables in
  `docs/abi.md`; layout reference only). Streams with virtual `basic_ios` and
  vtordisps, `cin`/`cout`/`cerr` over ucrtbase's FILEs, the classic locale and
  `codecvt`, exceptions through vcruntime140's `_CxxThrowException`, `_Lockit`,
  the thread helpers and `_Fiopen`. New pure logic: `crt::iostream` (num_put,
  num_get for `double`) and `crt::syserr`.
- D169 settles the `_MSVC_STL_VERSION` question: the pinned headers say 145
  and have no ABI-break switch; 143 and 145 both ship the msvcp140 ABI.
- New case `msvcp140_abi`: an `// abi: msvc` program drives the exports
  through the Microsoft ABI (68 self-checks, exit 0).
- corpus-glslang now loads msvcp140 and runs its static initializers; it
  stops at `ucrtbase.dll!___lc_codepage_func is not implemented`, a UCRT name of
  D166's ledger (Task 19), outside the MSVC DLL chain.

## Task 14 — C++ exceptions built; msvcp140 not started (PROGRESS, D168; 2026-11-04)

- `docs/m8b-implementation-tasks.md` is authoritative; this entry is a summary.
- Built: the engine in `crates/crt/src/cxxeh/` (FH3, FH4, ThrowInfo, matching,
  the frame algorithm, the catch-record chain; 17 host tests, hostile tables
  included); ntdll's consolidation frame (`minwine_consolidate`, an rtl unit
  test of its unwind codes); vcruntime140's `_CxxThrowException`,
  `__CxxFrameHandler3`, thread state and `__std_*`/`_purecall` helpers, plus
  `strchr`/`strstr` forwarders; the new `vcruntime140_1.dll`
  (`__CxxFrameHandler4`, base `0x3FF8_0600_0000`).
- Passing: the clang FH3 fixture (39 `yes`, the same bytes as Microsoft's
  runtime prints), the MSVC-built FH3 and FH4 images from Windows (uncommitted,
  the same output as on Windows), new cases `cxxeh`, `cxxeh_xdll`, five
  `cxxeh_term_*` and `vcrt_search`, debug and release DLLs; the M7 SEH cases.
  corpus-hexyl and corpus-b3sum (Rust, FH3) now pass; the table below predates
  that.
- Validation contract: every step exits 0 except the corpus step (the ledger's
  blockers, unchanged); the two `math_reference` runs of `cargo xtask ci` were
  not run (`target/m8b/task14/contract-20261104-080112/`).
- corpus-python is unchanged: its own `vcruntime140.dll` still fails in DllMain
  (shown to be the app-local copy). Without that copy it loads ours and stops
  at `ucrtbase!setlocale`.
- Not started: msvcp140.dll (96 names, D166) and the STL header fetch; so
  corpus-glslang still fails with `msvcp140.dll` not found.

## Task 11 — Closed (DONE; D162–D163; session 2026-11-02, closing runs 2026-11-03)

- Full `cargo xtask ci` passes (`target/m8b/task11/ci-full-20261103-073915/`,
  exit 0), including debug and release `math_reference` (28 passed, 1 ignored each).
- The 15 named math conformance cases pass in debug and release on the current
  tree (`target/m8b/task11/conformance-closure-20261103-103557/`).
- The closure definition holds: every retained math export is implemented except
  the 11 D161 deferred names; the math-family exposures stay `partial` (no evidence
  moved any status); `IMPLEMENTED = 7`.
- Measured in `api/status.txt`: 361 math `partial`, 63 `tested`. The earlier
  "353 partial" figure does not reconcile with this file and needs a decision.
- Windows-only evidence gaps stay open (D162, D163). Next: Windows stage 2 for
  the cpow real-exponent grid and `_jn`/`_yn` at infinity.
- Task 12 is not started.

## Task 11 — Error functions and binary range surfaces (PROGRESS, D133–D134; 2026-10-29)

- Started from clean `m8b-corpus-runner` / `d6694a783b848de9a85eefa080e6ca49182d445f`;
  read the full handoff and required context before editing. HEAD is unchanged.
- Added original integer erf/erfc kernels, independently certified Q120 constants
  and tail continued fractions, native binary32/binary64 references and four
  UCRT exposures. Independent 480-/560-digit positive-series tail boundaries
  avoid DUT threshold search. All four statuses remain partial.
- D134 adds 640 independently derived hypot/pow range anchors, 240-/300-digit
  derivations, direct native-precision encoding and +/-16 neighborhoods of
  both inputs in the host gate and actual guest ABI replay. No numeric kernel
  or acceptance tolerance changed for hypot/pow.
- Current audit: **90 tested + 113 partial + 224 missing = 427 pairs**;
  **337 unfinished**. UCRT 179/403 present, ntdll14/msvcrt10 present.
- Debug/release each check **182,863,724 tuples** with identical aggregates.
  New error family: **3,226,608 tuples, 0 ULP, zero bound/class/effect failures**.
  Exact/remquo/integer/complex gates pass. Logarithms still fail at 2 ULP;
  extended scalars at 5 ULP, 388,026 bound / 41,855 class / 3,094 effect failures.
  New binary boundaries add 612 class and 1,396 effect failures; no waiver.
- Independent exact sqrt intervals diagnose five native hypot result
  discrepancies in 28 diagnostic calls, including a nearest subnormal/normal
  misclassification. Native gates retain every failure and stay unaccepted.
- `math_more` tests every new exposure, supported FTZ/DAZ combinations,
  independent CRT state, handled erfc replacement and real unmasked underflow.
  All seven math guest cases pass in both final DLL profiles. This does not
  replace full seeded environment/handler/SEH-record acceptance or Windows data.
- Final sequential **29 commands: 26 exit 0**, CI **1**, whole debug/release
  references **101** each (13 tests pass, two fail). Workspace tests, guest
  clippy, fmt, generators, lint/unsafe/binary checks pass. Extra API strict,
  dependency and static release instruction audits pass; no SSE2-only emulator.
  Debug DLLs restored and verified; all 212 existing oracle goldens unchanged.
- Full commands/results and independent remaining scope are in Task 11's latest
  execution record. Fresh raw evidence: `target/m8b/task11/error-functions/`;
  final `validation.jsonl`, `numeric-summary.json`, `extra-checks.jsonl` and
  `invariant-audit.json`. All earlier evidence is preserved.
- Remaining independent families include gamma/Bessel, analytic complex,
  state/control/error and optional acceleration APIs, known-contract private
  helpers/aliases, full effect acceptance and failed scalar references.
  Private exp/normalization mutation/signatures, uncertain `_o_` ABIs, invalid
  integer returns, NaN tag/data/complex corners still lack proper Windows
  evidence. No Windows environment exists; behavior stays unguessed.
- Codegraph context/explore/search/node/trace used throughout; dedicated
  impact/callers/callees/status tools unavailable. Some qualified edges are
  absent or resolve incorrectly, so exact missing details use narrow fallbacks.
- **IMPLEMENTED=7**, Task 11 PROGRESS, Task 12 bytes unchanged. No dependencies
  installed/downloaded, no commit/push/PR. This is not a passing CI checkpoint.

## Task 11 — Historical shared scalar and exact complex expansion (PROGRESS, D127–D132; 2026-10-29)

- Verified `m8b-corpus-runner` at `bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`;
  preserved all prior uncommitted work and evidence. No commit/push/PR.
- Added **99 candidate DLL/name pairs**: 51 scalar, 28 integer/representation/
  quotient/data auxiliaries, 20 exact complex aggregate helpers. Current full
  audit: **90 tested + 109 partial + 228 missing = 427 pairs**. All 337
  unfinished pairs remain Task 11. No candidate has been promoted to tested.
- Every retained ntdll (14) and msvcrt (10) name is now present; UCRT has
  175/403 names present. Presence does not establish numeric or ABI acceptance.
- Independently derived extended integer intermediates now support exp/exp2/
  expm1, inverse trig, cbrt/hypot, hyperbolic/inverse, powers and full-domain
  circular candidates. D129's continued-fraction certificate resolves the
  reducer cancellation/ambiguity prerequisite for the new normalized residual;
  the original signed 256-bit fraction-of-pi/2 interface is preserved.
- D130 adds native-precision typed integer returns, quotient output, exact
  classification/tag/integer helpers and the compiler marker. D131 adds exact
  rational component/product models and Microsoft aggregate DLL calls; MSVC
  long double is binary64. D132 corrects directed tiny analytic limits.
- Development complex references: **7,362,372 tuples / 14,724,744 clear/sticky
  core evaluations**, every component exactly 0 ULP. Integer model and all
  three new guest cases pass both final DLL profiles. Full numeric aggregates
  match between debug/release: 179,472,844 tuples per profile; exact, remquo,
  complex and integer/model gates pass. Logarithms fail at 2 ULP and extended
  scalars at 5 ULP, with retained class/effect failures.
- Final sequential validation: **27 commands, 24 exit 0**; CI exits **1**,
  whole debug/release references **101** each (12 tests pass, two fail). All
  seven named math cases pass in both DLL profiles. Workspace tests, guest
  clippy, fmt, lint/unsafe/binary checks pass. Debug DLLs restored, all 212
  existing oracle goldens unchanged. API strict and dependency audits pass.
- Scalar acceptance remains failed: the final matrix reaches **5 ULP**
  vs native libm in cbrt; log10/log1p and other class/effect failures remain.
  Independent C/Decimal witnesses diagnose reference defects, including
  glibc upward cbrt(1)=1+2 ULP; the required <=1 ULP comparison is unchanged.
- Still missing: erf/erfc, gamma and Bessel, analytic complex, private
  primitives, state/control/error support, optional acceleration controls and
  remaining `_o_` exposures. Existing partial functions need full effect,
  Windows ABI/edge/handler and reference acceptance; unresolved gaps are not
  reclassified as Windows-only work.
- The user has no Windows environment. Proper Windows checks could not be
  performed. Private exp/normalization mutation/ABI, unverified `_o_`
  signatures and other documented Windows gaps remain open; behavior is not
  guessed and Wine does not substitute for that evidence.
- Codegraph context/explore/search/node/trace used. Dedicated impact/callers/
  callees/status tools are unavailable; some qualified-call edges are wrongly
  resolved or absent, and specific pending-source details use narrow fallbacks.
- Evidence: `target/m8b/task11/expansion/`; fresh final driver and raw exits:
  `final/validation.jsonl`. **IMPLEMENTED = 7**, Task 11 PROGRESS, Task 12 untouched.

## Task 11 — Historical logarithm checkpoint (D126; 2026-10-29)

- Branch/HEAD verified unchanged at `m8b-corpus-runner` / `bc5a052`;
  existing uncommitted work and historical evidence preserved.
- Added independently derived safe integer `log`, `log2`, `log10`, `log1p`
  kernels and native float variants; ten new DLL exports are **partial**.
  Exact 1+x formation preserves cancellation; generated 384-/512-bit rational
  certificates and full power/partition boundaries live under `tools/math/`.
- Full D122 audit: **90 tested + 10 partial + 327 missing = 427 pairs**.
  All **337 unfinished pairs** remain Task 11 work. This checkpoint has no
  new tested promotion and does not narrow the matrix to corpus imports.
- Debug/release numeric reports agree: existing exact 176 rows / 72,501,336
  tuples each still 0 ULP; logarithm 32 rows / 11,358,528 tuples each worst
  **2 ULP**, with 44 bound violations, eight special and four effect failures.
  `log`/`log2` satisfy <=1 ULP with no special/effect failures; log10/log1p
  remain unaccepted. Independently verified glibc discrepancies do not waive
  the gate. Both clear/preexisting flag snapshots are tested for each log tuple.
- Full sequential contract: guest-dlls, binary checks, guest-progs, default
  conformance and named CRT cases exit 0; **CI exits 1** at the new log gate.
  Explicit whole debug/release references exit **101** each. The other 21
  commands in the 24-command driver exit 0, including workspace tests, guest
  clippy/lints/unsafe and named `math_exact math_smoke math_aux math_log` in
  both DLL profiles. Debug DLLs restored; 212 existing golden files unchanged.
- `math_log` passes dynamic ABI replay for all ten new exposures, per mode:
  373,744 binary64 / 135,286 binary32 inputs, plus owners/callback/FTZ/DAZ/
  real unmasked domain/pole SEH checks. These fingerprints are host-core ABI
  evidence, not numerical references. No false ULP pass is inferred.
- Actual logs, failed witnesses, versions, independent C/Decimal probes and
  full/remaining inventories: `target/m8b/task11/logarithms/`.
- Next independent work still includes resolving log10/log1p acceptance,
  exp/log completion, circular/inverse/power/hyperbolic/error/gamma/Bessel/
  complex families, exact/private/state/control/error/data exports and aliases.
  Proper Windows private-exp/normalization checks could not be performed;
  behavior remains unguessed. This does not block other independent work.
- `IMPLEMENTED = 7`; Task 11 stays PROGRESS; Task 12 untouched; no commit,
  push or PR. Decisions and results are documented; changes remain uncommitted.

## Task 11 — Historical reduction/auxiliary checkpoint (D124–D125)

- Pickup verified branch `m8b-corpus-runner`, clean tree, HEAD
  `bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`, and Tasks 01–10 DONE.
- Added safe integer circular reduction with a certified 2304-bit reciprocal,
  signed 256-bit fraction of pi/2, and explicit nonfinite/ambiguity errors.
  Derivation, precision, certificates, boundary inputs and commands are in
  `tools/math/`; no downloaded package or foreign implementation/table.
- D125 adds sixteen tested UCRT exports: `scalbn[f]`, `scalbln[f]`, `_scalb[f]`,
  `logb[f]`, `_logb[f]`, `_chgsign[f]`, `_finite[f]` and `_isnan[f]`.
  Integer exponent/scaling logic is shared in safe `crt`; `Pole` maps to the
  owning CRT's `_SING`/ERANGE, with documented quiet-NaN domain reporting.
- Existing reference harness checks 4,980 rational interval vectors and
  800,000 seeded invariants per profile. This does not establish trig ULP
  accuracy; relative cancellation and ambiguity resolution remain open.
- Full sequential contract, workspace tests, guest debug/release math cases
  (including new `math_aux`), guest clippy/binary/unsafe checks and CI all
  exit 0. Expanded numeric reference suite: **72,501,336 calls per profile,
  176 rows, all 0 ULP**, plus independent exponent/sign/category models.
  Raw commands/exits/logs: `target/m8b/task11/auxiliary/validation.jsonl`;
  the earlier prerequisite-only evidence is `target/m8b/task11/validation.jsonl`.
- The complete D122 audit preserves 427 pairs: **90 tested, 337 missing**.
  API report regenerated; no golden altered, `IMPLEMENTED = 7`, no Task 12 work.
- The user confirms no actual Windows environment is available. Proper
  private primitive checks could not be performed. Their ABI/mutation behavior
  remains unverified; no guessed implementation is accepted.
- Remaining families, per-family decisions/error arguments, coefficient
  tooling, full reference sampling and guest ABI replay remain required.
  Task 11 is incomplete. Changes stay in the working tree; no commit/push/PR.

## Task 10 — Exact math (implemented, D123)

- Safe `crt::math` implements the exact group plus fabs for binary64/binary32:
  integer rounding, decomposition, residuals, stepping, scaling and a single-rounding
  software FMA; square root uses the small SSE2 provider. No production sys/libm edge.
- Added 73 DLL exposures (UCRT 66, ntdll 4, msvcrt 3), including 72 numeric
  names/aliases and msvcrt's independent math-error registration. Scope/status
  bookkeeping is updated; the rest of D122 remains Task 11.
- Debug and release host comparisons: 65,581,352 calls each, all 152 rows at
  0 finite ULP; independent special/effect checks pass. Reference addresses are
  verified in glibc libm, with retained metadata and exact-bit replay.
- Guest `math_exact` passes in debug/release, including all aliases, callback
  state and five real SIMD exception types. The tests exposed and fixed the
  runtime's denormal SIGFPE status mapping. Rounded `math_smoke` matches the
  pinned Wine golden; it is integration evidence, not an accuracy proof.
- Workspace tests (533), all 35 default conformance cases, CRT cases, full CI,
  guest clippy, import/export and lint checks pass. Evidence:
  `target/m8b/task10/`, `target/m8b/math/`; details and exactness arguments:
  `docs/m8b-math.md`. No commit/push/PR; M8 remains unfinished.

Running record for the M8b execution plan in `docs/m8b-implementation-tasks.md`.
Raw outputs live under `target/m8b/`; this file keeps the decisive lines.

## Task 01 — Inventory and baseline

### Execution record

```text
Execution record
Agent/session: Claude Code (Haiku 5.5), session 943d8a8b
Started: 2026-10-28
Decision: none (inventory only; no design change)
Changed files: docs/m8b-implementation-tasks.md (status marker), docs/m8b-progress.md (new)
Commands, exit codes, and decisive output: see below
Evidence directory: target/m8b/baseline/
Remaining prerequisites/failures: none for M8b: Proton is out of scope (D111).
No validation failures.
Finished: 2026-10-28
```

### Snapshot

- HEAD: `5156e262ee55ed96fdfb0d87a69fe2fcf1738401`, branch `master`.
- Worktree: untracked `docs/m8b-implementation-tasks.md` only (before this
  task's own edits).
- Toolchains: cargo/rustc 1.97.0; installed targets `x86_64-pc-windows-gnu` and
  `x86_64-unknown-linux-gnu`; llvm-mingw
  `/home/enrico/.local/share/llvm-mingw-20261006-ucrt-ubuntu-22.04-x86_64/bin/x86_64-w64-mingw32-gcc`;
  `/usr/bin/clang`, `/usr/bin/lld`.
- Wine: `/usr/bin/wine`, package `wine 11.20-1.1`, architecture x86_64_v4,
  repository `cachyos-extra-znver4` (the D102 reference).
- Proton pin: `GE-Proton11-7` (`tests/bench/engines.txt`). **Not installed.**
  Installed Proton-family builds are GE-Proton11-6, proton-cachyos-wineland
  and Proton-Wineland Latest. Not a prerequisite: M8b's benchmark is
  two-engine with the installed Wine (D111).

### Corpus hashes

`target/m8b/baseline/corpus-sha256.txt`: all 25 manifest files `OK`
(19 executables plus `lua54.dll`, the Python DLLs, `python313.zip` and
`python313._pth`). `sha256sum -c` exit 0.

Executables (19): `rg`, `fd`, `hexyl`, `sqlite3`, `jq-windows-amd64`, `zstd`,
`xz`, `gojq`, `7za`, `lua54`, `busybox64u`, `curl`, `bat`, `b3sum`, `lz4`,
`nasm`, `ninja`, `glslang`, `python/python`.

### Import coverage

Full corpus report: `target/m8b/baseline/api-status-corpus-full.txt`
(`api-status --corpus tests/corpus/bin --top 100000`, exit 0). It lists
imports only; it is not an execution result.

- Distinct corpus-imported `msvcrt.dll` symbols: **190**
  (`target/m8b/baseline/corpus-msvcrt-imports.txt`). None is implemented.
- Distinct corpus-imported `api-ms-win-crt-*` symbols: 159.
- Most-needed blockers by target: `MapViewOfFile` and `UnmapViewOfFile`
  (9 programs each, M8), `IsDBCSLeadByteEx` (M8), `GetStringTypeW` (M8),
  `localeconv` and `_time64` (M8). Many `msvcrt` and `GetExitCodeProcess`
  entries are `later`.

### M8 API lists (exports not yet `tested`)

Raw listings: `target/m8b/baseline/m8-list-<dll>.txt`.

| DLL | M8 entries | Status breakdown |
|---|---:|---|
| ntdll.dll | 272 | 272 missing |
| kernel32.dll | 190 | 190 missing |
| ucrtbase.dll | 2349 | 2127 missing, 128 implemented, 30 partial, 64 tested |
| vcruntime140.dll | 71 | 71 missing |
| kernelbase.dll | — | 114 implemented, 26 partial, 5 stub, 362 tested (status.txt rows). Its M8 entries are governed by kernel32's scope rules (`api/scope.txt:234-235`), so `--list` prints nothing for it. |
| msvcrt.dll | — | Its exports are `later`, so `--target M8` lists none. Corpus-imported symbols are listed above. |

The `ucrtbase` listing's non-missing entries (128 implemented, 30 partial,
64 tested) are the existing CRT surface; the per-status file is the source.

### Validation contract

Run sequentially by `/tmp/claude-1000/-home-enrico-Projects-minwine/943d8a8b-3d91-5836-a01b-3be839753a01/scratchpad/validate.sh`.
Logs and summary: `target/m8b/baseline/validation/`.

| Step | Exit | Decisive output |
|---|---:|---|
| `guest-dlls` | 0 | `copied 4 DLLs to target/guest/system32` |
| `check-guest-binaries` | 0 | `check-guest-binaries: ok` |
| `guest-progs` | 0 | 55 lines of `built ...` |
| `conformance` | 0 | cases `ok`; `crt_hello`, `crt_selfcheck`, `crt_strings` skipped (since M8, implemented up to M7) |
| `conformance crt_hello crt_selfcheck crt_strings` | 0 | `crt_hello: ok`, `crt_selfcheck: ok`, `crt_strings: ok` |
| `ci` | 0 | Rust unit suites `62 passed; 0 failed` and `42 passed; 0 failed`; `apiset-table --check: ok`; `api-status --strict: ok`; core tier 10703 exports (1341 tested, 505 implemented, 175 partial, 10 stub, 8672 missing) |

The three `fail` matches in `conformance.log` are the `k32_failfast_*` case
names, not failures.

The baseline has no M8 case that is not yet implemented, so no
`cargo xtask conformance <M8-case>` run is required here.

### Not run, and why

- `timeout 120s cargo xtask api-status --corpus tests/corpus/bin` was run
  (import coverage only; not a corpus execution test).
- No corpus program was executed under minwine or Wine in this task. That is
  Task 05.
- No installs, fetches, or downloads were performed.

## Task 02 — Approval of the corpus runner contract

- Approved by the user on 2026-10-28, as written in the plan (Task 02).
- Recorded in D112 (`docs/decisions.md`). D111 removed Proton from M8b first.
- Remaining: the exact argument vectors and fixture bytes for each run. They
  are approved in a later decision before any golden is recorded (Task 05).

## Task 03 — Corpus case parsing, manifest validation, and staging

- Implemented in `xtask/src/corpus.rs` and the case schema in `xtask/src/oracle.rs`.
- Tests: `cargo test -p xtask` 56 passed (manifest, malformed records, traversal, symlink escape, bundle staging, wrong hash, argument quoting, schema keys, gaps).
- Validation contract passed with exit 0 (`target/m8b/task03/validation/`); 35 existing conformance cases ok, unchanged.
- Eligibility gaps (19 executables without a corpus case) are reported, not enforced, until Task 04 and Task 05.

## Task 04 — Bounded execution and reliable comparison

- `run_bounded` reports exit, signal and timeout for case runs, Wine setup and shutdown, each with its own bound.
- Oracle captures go to `expected.new` and replace `expected` only after success.
- Unknown case names fail; `conformance --corpus` requires eligible corpus cases, their goldens and no manifest gaps.
- Validation contract passed (`target/m8b/task04/validation/`); 35 existing cases ok.
- Open: oracle leftover-process checks (shared Wine server); per-case env additions are not in the schema.

## Task 05 — Approved corpus cases and oracle goldens (in progress)

- Research done: every candidate vector ran twice under the pinned oracle Wine with identical output (`target/m8b/research/`, not committed).
- Proposal written: `docs/m8b-corpus-runs.md` (19 cases, fixtures with full SHA-256). Status: proposed, awaiting user approval.
- Blocked on approval: no fixture is committed and no golden is recorded until the vectors are approved in a decision.

## Task 05 — Corpus goldens and minwine baseline

- Approved as proposed: D113 and `docs/m8b-corpus-runs.md`.
- Fixtures committed under `tests/conformance/corpus-*/` (19 cases, `since = M8`).
- Goldens recorded with `cargo xtask oracle` (`wine-11.20`). Two independent captures are identical (`target/m8b/golden-run1` and `golden-run2`). All 19 exit 0.
- Baseline: `cargo xtask conformance --corpus` passed 0 of 19 (`target/m8b/corpus-baseline/conformance-corpus.log`). Product failures, not harness errors.

Reproduce one case: `cargo xtask conformance corpus-<name>`.

### Blocker ledger

Classes: **DLL** = a DLL is missing at load; **import** = a called import is not
implemented; **behaviour** = the program runs but the output or state differs;
**crash** = minwine ends with an exception and the first reached step is unknown.
"Owner" is the M8b task that is planned to fix it; "scope" marks a DLL the plan
has not put in M8b (see the conflicts below).

| Case | Exit (expected 0) | First reached blocker | Class | Owner | Current result |
|---|---|---|---|---|---|
| corpus-7za | 2 | `advapi32!OpenProcessToken` not implemented; user32, oleaut32, advapi32 unavailable (Task 05: `__set_app_type`; Task 08: `msvcrt!memset`) | DLL | scope | fail |
| corpus-b3sum | 1 | `vcruntime140.dll` not found | DLL | Task 12 | fail |
| corpus-bat | 1 | `combase.dll` not found; userenv, shell32 unavailable | DLL | scope | fail |
| corpus-busybox | 2 | `advapi32!CryptAcquireContextA` not implemented; advapi32, bcrypt, secur32, user32, ws2_32 unavailable (Task 05: `msvcrt.dll` unavailable; Task 08: `msvcrt!strcmp`) | DLL | scope | fail |
| corpus-curl | 1 | `normaliz.dll` not found; ws2_32, secur32 unavailable | DLL | scope | fail |
| corpus-fd | 1 | `combase.dll` not found; advapi32, shell32 unavailable | DLL | scope | fail |
| corpus-glslang | 1 | `msvcp140.dll` not found | DLL | Task 13-14 | fail |
| corpus-gojq | 2 | `bcryptprimitives.dll` not found (Go runtime panics before its heap) | DLL | scope | fail |
| corpus-hexyl | 1 | `vcruntime140.dll` not found | DLL | Task 12 | fail |
| corpus-jq | 2 | `ucrtbase!rand_s` not implemented; shlwapi unavailable | import | Task 19 | fail |
| corpus-lua54 | 2 | `msvcrt!_time64` not implemented (Task 05: `msvcrt.dll` unavailable; Task 08: `msvcrt!strlen`) | import | Task 18 (time) | fail |
| corpus-lz4 | 2 | `msvcrt!clock` not implemented (Task 05: `_initterm`; Task 07: `__C_specific_handler`; Task 08: `msvcrt!strlen`) | import | Task 18 (time; `clock` is not named there, else Task 19) | fail |
| corpus-nasm | 2 | `ucrtbase!_time64` not implemented | import | Task 18 | fail |
| corpus-ninja | 9 | unhandled SIGSEGV, fault address 0, fast fail (`0xC0000409`) | crash | Task 19 (investigate) | fail |
| corpus-python | 66 | app-local `vcruntime140.dll` DllMain failed during process init; version, ws2_32, bcrypt, advapi32 unavailable | behaviour, DLL | Task 14, scope | fail |
| corpus-rg | 1 | `bcryptprimitives.dll` not found | DLL | scope | fail |
| corpus-sqlite3 | 9 | unhandled SIGSEGV, fault address 0, fast fail (`0xC0000409`) | crash | Task 19 (investigate) | fail |
| corpus-xz | 2 | `ucrtbase!setlocale` not implemented | import | Task 18 | fail |
| corpus-zstd | 2 | `msvcrt!_beginthreadex` not implemented (Task 05: `__set_app_type`; Task 07: `__C_specific_handler`; Task 08: `msvcrt!strlen`) | import | Task 19 | fail |

Each failure's raw stderr is `target/conformance/<case>/stderr`.

Rerun after Task 08 (2026-10-28, `cargo xtask conformance --corpus`, msvcrt
shipped and installed by the prefix): 0 of 19 pass. The five msvcrt rows above
are updated (the earlier blocker is in parentheses); the other 14 rows reached
the same blocker as before. The msvcrt programs now get through startup and
stop at the first string or memory function our msvcrt does not export yet.

Rerun after the Task 08 follow-up (2026-10-28, `cargo xtask conformance
--corpus`): 0 of 19 pass. msvcrt now exports the stateless string and memory
functions the corpus reached: `strlen`, `strcmp`, `memset` (asked for), then
`strncmp`, `memcpy`, `strchr`, `strrchr` and `memmove`, each the first blocker
of a case in turn. The five msvcrt rows above are updated (the Task 08 blocker
is in parentheses): 7za and busybox now stop in advapi32 (scope), lua54 at
`_time64` and lz4 at `clock` (time), zstd at `_beginthreadex` (Task 19). No
case stops at a stateless string or memory function. The other 14 rows reached
the same blocker as before.

### Scope conflicts to take to the user (Task 19)

- **msvcrt.dll is later, but M8b builds a subset of it.** `api/scope.txt` (the whole-DLL rule near the end) assigns `msvcrt.dll` to `later`. D107 and Task 07 put a subset in M8b. Five manifest programs are msvcrt programs (7za, busybox, lua54, lz4, zstd). Task 06 or 07 must move the subset explicitly.
- **Later-tier DLLs needed by corpus programs:** advapi32, user32, oleaut32, bcrypt, ws2_32, shell32, shlwapi, version (all `later`), combase (`later`).
- **DLLs with no scope rule at all:** userenv, normaliz, bcryptprimitives, secur32. Corpus programs load them (rg, gojq, curl, bat, busybox). The plan does not place them in any milestone.

Moving any of these into M8b is a plan decision, so none is implemented here.

### Notes for later tasks

- Crashes (ninja, sqlite3) have no logged import before the fault. Task 19 must first reproduce them with a minimal trace.
- The python failure is in the app-local vcruntime140 DLL, not in our runtime. Task 14 must check whether that bundle is loaded from our DLL or the app's.

## Decisions on the import gaps (D114)

- `ReadFileEx`, `WriteFileEx`, `AddDllDirectory`: M4 gaps, fixed in M8b Task 19.
- `EnumSystemLocalesW`: moves to M8, as a documented partial subset (Task 18; scope change applied in Task 21).
- `FindFirstStreamW`, `FindNextStreamW`, `CancelIoEx`: stay `wontfix`. A corpus case that calls one stays red and reopens D114.

## Task 06 — msvcrt state, ABI and export subset (in progress)

- Draft: `docs/m8b-msvcrt-subset.md` (192 corpus-imported exports; FILE layout verified; probe in `target/m8b/probe/`).
- Open: heap ownership. Windows-observed behaviour is the process heap (probe under the oracle Wine), which conflicts with D107 "its own heap". Waiting for the user to choose (option A recommended).

- Heap decided: process heap, D115 corrects D107 (user chose option A).
- Still open for Task 06: classify the export kinds (function or data) for `_commode`, `_iob`, `__initenv` and the rest of the 14 unclassified names; the export emission pattern for data and variadic thunks; the test matrix.

## Task 19 — D114 gaps (implemented by a subagent, reviewed)

- Implemented: `FindFirstStreamW`, `FindNextStreamW` (tested), `CancelIoEx` (partial), `AddDllDirectory` (partial). Details in D116.
- Stub, per D117: `ReadFileEx`, `WriteFileEx`. APC delivery is M9.
- Review: `cargo test --workspace` passes; default conformance 35 ok.

## Task 07 — msvcrt startup and lock names (implemented, reviewed)

- New `guest-dlls/msvcrt` at 0x3FF8_0500_0000 with `__getmainargs` (partial), `__initenv`, `_commode`, `__set_app_type`, `__dllonexit`, `_amsg_exit` (partial), `_lock`, `_unlock`, `__lconv_init` (partial). Details in the execution record of Task 07.
- D118 (approved by the user): `_amsg_exit` exits 255 as the oracle shows.
- Review: `cargo test --workspace` passes; default conformance 35 ok; `msvcrt_state`, `msvcrt_selfcheck` and the other named cases ok; `api-status --strict` ok.
- Not yet: plain `minwine run` without `--system32` does not load our msvcrt (Task 08, with known-dlls). Corpus cases stop at `__C_specific_handler` (zstd) and `strlen` (lua54) when run by name.

## Task 07 — msvcrt allocation, errno, per-thread state and exit (implemented; two questions open)

- Added: `malloc`, `calloc`, `realloc`, `free` (process heap, D115); `_errno`, `__doserrno` in msvcrt's own FLS block, freed by the slot's callback, also for threads the CRT did not create; `atexit`, `_onexit`, `exit`, `_cexit`, `_c_exit`, `_exit` (implemented, no case ends with it), `_initterm`; data `__argv`, `_acmdln`, `__mb_cur_max`. The attach rolls back the lock table, FLS slot and exit table in reverse on failure; `FreeLibrary` gives the FLS slot back.
- Still partial, with exactly what is missing: `__getmainargs` (doWildCard has no effect; wildcard expansion is Task 19), `_amsg_exit` (the report always goes to stderr, never to a message box, and its text is not compared with Windows), `__lconv_init` (only the "C" `lconv`'s char fields; `localeconv` and the rest are Task 18).
- Cases: `msvcrt_state` extended and re-recorded with the oracle, new `msvcrt_threads` (oracle), `msvcrt_selfcheck` gains `realloc`'s ENOMEM (D49). All pass, 20 repeats each.
- Open: D120 (proposed) adds `ref msvcrt.dll _onexit` to `api/scope.txt`, because mingw's x64 import library omits `_onexit`, which the corpus imports. The D115 probe measured ucrtbase, not msvcrt. The pinned Wine's msvcrt allocates from its own heap. See `docs/m8b-msvcrt-subset.md`, "Heap ownership".
- Corpus by name (not a criterion): lz4 now passes `_initterm` and stops at `__C_specific_handler`, as zstd does; lua54 stops at `strlen`.

## Task 08 — msvcrt FILE, descriptors, legacy formatting (implemented)

- Added: descriptors over HANDLEs (heap table, no fixed limit), the file system by name, streams in the public 48-byte `FILE` with `_iob`/`__iob_func` and the legacy `getc` macro's fields, `sprintf`/`fprintf`/`sscanf` as assembly thunks (D103) with `vfprintf`/`_vsnprintf`/`_vscprintf`, `_environ`/`getenv`/`_putenv`, flush at `exit`/`_cexit`/detach. `crt::scanf` is new; `crt::printf` spells msvcrt's `1.#INF` family. D121 records the choices.
- msvcrt.dll left `docs/known-dlls.txt`; the prefix installs it, so a plain `minwine run` loads it.
- Cases: `msvcrt_stdio`, `msvcrt_varargs`, `msvcrt_legacy_float` (oracle), each `ok (20 runs)`.
- Corpus: still 0 of 19; the msvcrt programs stop at `strlen`, `strcmp` or `memset` (ledger above).

## Task 08 follow-up — strings, `tmpfile`'s place, exit flushing (user's decisions of 2026-10-28)

- msvcrt exports `strlen`, `strcmp`, `memset`, and, as the corpus reached them, `strncmp`, `memcpy`, `strchr`, `strrchr`, `memmove` (Task 07's stateless strings/memory). `msvcrt_state` covers them (oracle).
- `tmpfile` makes its file in the root directory of the current drive (Microsoft), deleted on close; `msvcrt_selfcheck` checks the place (D49: the pinned Wine uses the temporary directory).
- `_exit` and `_amsg_exit` flush nothing, also not at detach; the detach writes only what a stream still holds. New cases: `msvcrt_flush_detach` (oracle), `msvcrt_noflush_exit` and `msvcrt_noflush_amsg` (D49: the pinned Wine's detach flushes after `_exit`).
- D121 updated. Corpus: 0 of 19; the msvcrt programs now stop at advapi32 (7za, busybox), `_time64` (lua54), `clock` (lz4) and `_beginthreadex` (zstd).


## Task 12 — vcruntime140 memory and C SEH exports (implemented; the full CI run was stopped by the user and is not run)

- New `guest-dlls/vcruntime140` at 0x3FF8_0400_0000. It imports nothing and exports `memcpy`, `memmove`, `memset` and `memcmp` (guest-common's assembly), `memchr`, and `__C_specific_handler` as a forwarder to ntdll's. D164 records the choices.
- `check-guest-binaries` now checks each guest DLL's preferred base and import direction, and each forwarder target.
- New self-checking cases (D49): `vcruntime140_mem` (memory behaviour, calling convention, SEH through the DLL's handler export, the import table) and `vcruntime140_image` (base, exports, forwarder, relocation). Both are `ok (20 runs)`.
- Open: not installed into a prefix yet (user's decision, D164); not run on Windows; no oracle goldens (Wine 11.21 is installed, not the pinned 11.20).

## Task 13 — Microsoft C++ exception ABI, chain inventory, fixtures (done)

- D165 freezes the C++ exception contract that Task 14 implements: the FH3 and FH4 layouts, the throw record, matching, copying and destruction, cleanup, rethrow and nested exceptions, thread state, termination, and the ntdll interaction. ntdll's consolidation callback must move into a frame that unwinds to the catching frame.
- D166 inventories glslang's chain: 14 vcruntime140 names (9 not built yet), `vcruntime140_1!__CxxFrameHandler4` and 96 msvcp140 names. It reserves `0x3FF8_0600_0000` for vcruntime140_1 and `0x3FF8_0700_0000` for msvcp140. Pending: the scope answer, either (A) msvcp140 against Microsoft STL's layouts or (B) glslang moves to later scope.
- D167: `guest-progs` now builds `// abi: msvc` fixtures (clang for x86_64-pc-windows-msvc, lld-link). `cxxeh.cpp` is the first, an FH3 fixture that builds reproducibly; no conformance case runs it until Task 14. `tools/cxxeh/inspect.py` checks the metadata of the fixture, hexyl, b3sum and bat (FH3) and glslang (FH4). Pending: FH4 fixtures need Microsoft's cl, from the user's Windows machine or MSVC under Wine (a download).
- Not run: `cargo xtask ci` and the math reference suites (no math change).
- User's decisions (2026-11-03): D166 option A (glslang stays in M8b; `microsoft/STL` pinned at `e1ed3026…` as a layout reference only), and D167 option 1 (the user builds the FH4 and MSVC-FH3 fixtures on Windows). Task 13 stays in progress until those fixtures come back and pass; the pickup steps are in the Task 13 execution record.
- FH4 fixtures (2026-11-03): the user's Windows run built `cxxeh.cpp` with cl 19.51 (`/d2FH4` and `/d2FH4-`). All three images pass under Microsoft's runtime (39 `yes` lines). `inspect.py` first flagged 22 "no funclet start" errors: MSVC's FH4 catch funclets without exception handling of their own have `.pdata` but no language handler. The decoder and D165 were corrected, every image now checks ok, and D165 fast-fails the FH4 forms no binary shows. Task 13 is done; the Windows binaries await commit approval.

## Task 16 — NT sections and runtime view management (implemented; in progress until the CI math steps are decided)

- D170 is implemented: `NtCreateSection`, `NtOpenSection`, `NtMapViewOfSection`, `NtUnmapViewOfSection` and `NtFlushVirtualMemory` (76 to 80, with `Zw*` aliases). Sections are NT-layer objects in the shared namespace; views are `MEM_MAPPED` VA-manager regions mapping the backing (`sys::mm::Backing`) directly, never a byte copy; views outlive their file and section handles; a mapped file cannot shrink (`STATUS_USER_MAPPED_FILE`). D171 records the refinements.
- New cases (both `oracle = no`, the pinned Wine 11.20 being absent): `ntdll_section` (prints and checks the shared, copy-on-write, lifetime, query, flush, name and error behaviour) and `ntdll_section_selfcheck` (D170's choices). Both ok (5 runs); the unpinned Wine 11.21 passes the first and differs on the self-check's lines.
- Contract: everything passes except the not-run math_reference steps of `cargo xtask ci` (user's decision). Evidence: `target/m8b/task16/contract-20261104-175110/`.


## Task 20 — printf fprintf-to-file throughput (implemented; PROGRESS)

- D180 defines the first ready printf workload: 100000 checked fprintf records,
  C locale, wb, static 65536-byte full buffer, guest timing through final fflush.
  UCRT startup/setup and independent arithmetic/literal readback are outside timing.
  All 2600000 bytes are checked through a separate stream before writer close;
  stdout uses the unchanged MWBENCH 1 protocol and checksum=100000.
- The user waived the Task 19 order dependency; Task 19 stays PROGRESS.
- Fresh builds, binary checks, default conformance (35 ok, 65 skipped, 10 excluded),
  CRT trio, crt_corpus19, CI --without-math-reference (618 tests), manifest/strict
  API checks and all 11 benchmark smoke workloads pass. Independent host audit
  confirms every output byte. Evidence: target/m8b/task20/ and the Task 20 record.
- Task 20 stays PROGRESS because required guest fmt exits 1 on pre-existing
  guest-common/src/intrinsics.rs and ucrtbase/src/math.rs formatting. Those files
  and all math sources/tests are untouched. Host fmt passes. Existing-file owners
  must resolve formatting outside Task 20; rerun guest fmt before DONE.
- No comparison/speed claim, benchmark publication or milestone advancement.

## Task 18 follow-up — 2026-11-06 (D192/D193)

- Localeconv preserves mutations and refreshes retained pointers on relevant
  setters, with independent DLL generations. Cross-thread behavior is unverified.
- UCRT adds en-US, English_United States.utf8 and .65001; result strings/codepages
  remain unverified. msvcrt names and its known UTF8 divergence stay unchanged.
- Probe-only CTYPE2/3 masks and the five-page DBCS full sweep await Windows;
  runtime classification/DBCS behavior and the manual workflow are unchanged.
- CRT tests, guest build/binary/unsafe checks, probe build, both format checks,
  five-repeat focused conformance and CI --without-math-reference pass.
- Full CI timed out (124) in unchanged complex-math acceptance; extra guest
  clippy fails on unchanged unused RaiseException. Logs: target/m8b/task18/followup/.
- Goldens/status unchanged; all edits uncommitted on master.

## Task 21 retained Phase 1 — 2026-11-06 (D196)

- Re-derived all 153 historical exposures: 135 partial, 18 tested, 0 missing.
- Resources/messages: 29 existing functions, 57 rows; no new export or promotion.
- Six existing cases pass individually and three repetitions; pe/rtl host tests pass.
- Guest builds, binary/unsafe, API write/check/strict, host/guest fmt and diff checks pass.
- M8 missing before/after: 0/0 (core and all reference tiers).
- Corrected stale oracle/Ex ABI comments; retained unverified choices in D196.
- Logs: target/m8b/task21/retained/phase1-*.log; IMPLEMENTED=7, Task 21 PROGRESS.

## Task 21 retained Phase 2 — 2026-11-06 (D197)

- Ten version functions already exist; all 20 frozen exposures remain partial.
- Existing k32_file_version_subset passes individually and three repetitions.
- PE host tests, guest builds, binary/unsafe and API write/check/strict pass.
- Host/guest fmt and diff checks pass; no parser entry point changed.
- M8 missing before/after: 0/0; native failure/search/MUI choices remain unverified.
- Logs: target/m8b/task21/retained/phase2-*.log; IMPLEMENTED=7, Task 21 PROGRESS.

## Task 21 retained Phase 3 — 2026-11-06 (D198)

- 38 existing CRT functions, 76 exposures: 12 tested, 64 partial, 0 missing.
- All eleven named existing CRT/native-replay cases pass, including three repetitions.
- CRT host suite: 137 passed; no math source/test, status or golden changed.
- Guest builds, binary/unsafe, API write/check/strict, host/guest fmt and diff pass.
- M8 missing before/after: 0/0; existing unverified defaults retained in D198.
- Logs: target/m8b/task21/retained/; final CI without math-reference passes; guest clippy 101 (known import).
- No Phase 4 names remain; IMPLEMENTED=7, Task 21 PROGRESS.

## Task 18 CRT observation probe — 2026-11-06 (D202)
- Added crt_unverified/probe.c and README for D177/D182 files/conversions and D178 strftime.
- Added manual crt-unverified-probe workflow using the locale-time runner/capture/SEH pattern.
- No expected values or Windows results; explicit locales, SEH and raw bytes retain uncertainties.
- Sparse-only 3 GiB setup may skip; truly absent file timestamps cannot be forced by zero requests.
- Local checks/logs: target/m8b/task18/crt-probe/; native dispatch/artifact review and status decisions pending.

## Task 18 CTYPE2/CTYPE3 — 2026-11-06 (D206)
- Verified native run 42221195630: complete BMP, no gaps/overlaps/failures; all sampled masks agree.
- Byte-exact observation input and std-only xtask generator produce 1150/1477 u16 runs.
- GetStringTypeW kinds 2/4 write native per-unit masks; multi-unit/negative-count output remains unverified.
- Added exhaustive host checks and oracle=no k32_classification_ctype_windows (74 units/kind).
- Removed subset's contradicted 120 assertions; CTYPE1/validation/DBCS/wcsxfrm/goldens unchanged.
- CRT 140 tests, guest builds/binary/unsafe, five conformance cases x3, API checks/fmt and non-math CI pass.
- API remains partial; generated STATUS unchanged. Existing Windows guest clippy RaiseException failure: 101.
- Full math CI not rerun (historical analytic-complex timeout); logs: target/m8b/task18/ctype/.

## Task 14 closeout — 2026-11-06 (D208, PROGRESS)

- Collided unwind actions save the next state in existing dispatcher ScopeIndex; three host tests, no ABI/frame-layout change.
- New msvcp140_untested self-check directly covers all twelve previously uncalled streambuf exports.
- Standard guarantees and the three D169 Microsoft extension checks are labelled separately; no Windows observations claimed.
- Real cin input is tested with the existing double extractor; exact cin >> int remains open because its overload is absent.
- I/O catches await the user's design; Lockit/codecvt/RTTI await pinned-header download approval; nonstandard Fiopen prot stays deferred.
- Windows-only D165/D168/D169 observations remain open. Task 14 stays PROGRESS; IMPLEMENTED stays 7.

## Tasks 18/19 closure coverage — 2026-11-06 (D210)
- Verified both native LEADALL sweeps: 932=60, 936/949/950=126 each, 1361=113; no outside-range leads.
- Implemented only those lead queries; page 1200 uses the explicit no-error default; conversions stay partial.
- Added host boundary/all-byte checks and native-source oracle=no DBCS case; common goldens unchanged.
- Added CRT cleanup/FLS/invalid-handler/wide-env/descriptors/wildcards/floating integration tests.
- Revalidated D181-D183 aligned/env/stream-limit/scanf/secure-positional tests; 21 covered exports promoted.
- STOP: thread-module loader lifetime and reproduced malloc new-handler/_putenv OS-sync/msvcrt wildcard gaps.
- Native/partial extensions and dedicated floating oracle golden remain open in D210; both tasks stay PROGRESS.
- CRT 145, 25 cases x3 and non-math CI pass; STATUS regenerated/changed; logs target/m8b/closure/; all uncommitted.


## Task 18 XFRM analysis — 2026-11-06 (D212, STOP)
- Verified run 42259262682 SHA-256 and all 40 inputs/keys/required/ret against keys.tsv.
- Actual DUCET iterator/comparator: three encodings each match 1/40; three order reversals and two equality differences.
- STOP: native weights/tailorings cannot be derived from existing tables; no observed-input special cases.
- Full capture is now xfrm-table's default; parser integrity/subset test added; sample superseded for keys.
- Runtime stays identity; no CRT key/sizing test or new guest case; Task 18 stays PROGRESS.
- CRT 147/xtask 70 tests, 18 cases x3, guest checks, API/fmt and non-math CI pass; STATUS unchanged.
- Goldens/probes/workflows/math/scope/corpus tags preserved; logs and command exits in target/m8b/wcsxfrm/.

## 2026-11-06 — D214 English-US collation

- Verified run 42263530257 SHA-256, 14 CMP and 65536 WSX rows; prior 40 keys agree.
- CompareStringW flags 0: Windows BMP weights, 14/14 CMP; 0/165535 sampled mismatches.
- wcsxfrm: one compositional rule matches 40/40 native keys and required/ret.
- English-US only; nonzero flags/invariant and C identity retain prior behavior.
- D212 sizing defaults selected; exact/short native behavior and contextual/supplementary keys remain partial.
- Host and oracle=no guest coverage added; both APIs remain partial; common goldens unchanged.
- Task 18 DONE under D209; DBCS conversion, _wgetcwd/_TRUNCATE/lconv gaps stay documented.
- Validation commands/exits/logs: D214 and target/m8b/collation/commands.jsonl; no commit or push.

## 2026-11-06 — Task 22 release-candidate validation

- Scope: release guest DLLs (user decision: release pass suffices); IMPLEMENTED stays 7.
- Guest: `guest-dlls --release`, check-guest-binaries, check-guest-unsafe, guest-progs: all exit 0.
- `ci --without-math-reference` exit 0; default conformance exit 0; thread stress k32_prodcons and k32_tlsthreads 1000 runs each.
- Named M8 run (101 non-corpus since-M8 cases): 99 ok; the 2 failures were test-source bugs, fixed below and rerun ok (only those 2 rerun).
- Corpus: 9 eligible cases ok, 10 excluded with explicit needs=M9/M11; repeat 2 ok for all 9.
- 23 state/thread/SEH cases: 100 runs each, all ok.
- PE parse and NT decode fuzz: 600 s each, no crashes.
- Release math reference: 28 passed, 1 ignored (bessel::independent_bessel_orders, D163); 2111 s.
- Two fixes in test sources: crt_files21_windows initialises its stat buffer; vcruntime140_image expects strrchr (17 exports). Both oracle = no; no goldens changed.
- Logs: target/m8b/task22/.

## 2026-11-07 — Task 23 clean benchmark checkpoint

- Clean source checkpoint: `82b2e65942f2b94d2fff46d2bdfe5574e817b24b`.
- `timeout 3600s cargo xtask bench --engines minwine,wine --warmups 5 --samples 30` completed all 35 rounds for every ready workload; protocol failures: none.
- Report and raw evidence: `target/bench/82b2e65942f2/cachyos-pc/1794056579662177172-125333/` (`report.md`, `samples.tsv`, `summary.tsv`, `metadata.txt`). Wine is installed CachyOS znver4 Wine 11.21-1.1, x86_64_v4, not pinned; hashes and host details are recorded.
- M8 benchmark criteria pass against this current reference: `startup-entry` 1.852 ms vs 3.719 ms Wine; `nt-query` 134.754 ns/op vs 2635.347 ns/op Wine. No controlled-host noise baseline is claimed.
- Initial sandbox attempt failed before sampling because wineserver could not bind; same command completed after approved outside-sandbox execution. No source changes, commit, publication or push.
- Task 23 DONE. Task 24 closeout remains separate.

## 2026-11-07 — Task 24 M8 closeout (D215)

- `IMPLEMENTED=8`; default conformance exit 0 with all selected cases passing, including M8.
- Explicit corpus mode exit 0: 9 eligible programs pass; 7 exclusions need M9 and 3 need M11.
- `cargo xtask ci --without-math-reference` exit 0, including workspace/xtask tests, lint, unsafe, dependency, API strict, and generated-table checks. Task 22's release math-reference run: 28 passed, 1 ignored (D163).
- Redundant default `cargo xtask ci` stalled at `analytic_complex_mathematical_acceptance` and was stopped (exit 130); no pass is claimed. Runtime/math/guest code did not change after benchmark commit `82b2e65942f2b94d2fff46d2bdfe5574e817b24b`.
- `docs/plan.md` marks M8 DONE; D215 records the closeout. M9's first task is the SDL3-backed user32 window and message-loop foundation.

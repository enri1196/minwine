# D198. Retained CRT functions: existing implementation and unverified defaults (M8b Task 21)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06 after the passing D197 checkpoint, before Phase 3
validation. All 38 retained UCRT names already exist; their 76 direct/API-set
exposures comprise 12 tested and 64 partial rows, none missing. Reuse existing
crt::aligned, calendar, printf and scanf and UCRT's adapters; no dependency,
export, syscall, guest ABI or status change. Math sources/tests stay unchanged.

**Explicit unverified defaults retained, not new Windows observations:**
- Aligned heap uses requested-size metadata and preserves the original on
  reallocation failure. Zero-size/offset edge validation, metadata mismatch
  handling and new-mode integration remain unverified/incomplete (D181).
- _putenv updates the independent UCRT narrow/wide tables; OS synchronization
  and initial-snapshot breadth remain incomplete. No cross-CRT state sharing.
- _getmaxstdio reports the real stream limit; _setmaxstdio supports 20..512
  and fails visibly above 512 rather than advertising unavailable slots.
  The documented extension to 8192 remains unimplemented (D181).
- asctime/_wasctime and secure forms retain English formatting and per-thread
  buffers; ctime shared-buffer lifetime and exact native boundary checks
  remain unverified (D181). Existing checked calendar host tests are reused.
- Positional/secure printf retains D182's options/argument validation. The
  incompatible positional-type combination is not checked; %c encoding
  failures terminate rather than skip the character; count 0 with a buffer
  returns -1. Buffer exhaustion and conversion breadth remain partial.
- Scanf retains D183's unverified secure-field/errno and unconvertible-input
  choices; LEGACY_MSVCRT_COMPATIBILITY is ineffective; stream fields have a
  2048-character window; Unicode stream modes remain unsupported.
- Math helpers retain D184/D187/D188's current partial contracts and existing
  native-capture replays. Uncaptured _dexp family errno/flags/handler/NaN
  payloads and OS twins, normalization inputs/state/builds, _except1 masks/
  operations/callback mutations/builds, and _fpieee_flt Precision/Status/
  MXCSR clearing/other instruction forms remain unverified. Existing native
  artifacts are not new Windows execution; do not revise protected math
  sources/tests or claim that model-only generated tuples are observations.

Existing cases are reused, with no new tests or goldens: crt_task21 is the
explicit D181 subset (oracle=no); crt_printf21, crt_scanf21, math_except1
and math_fpieee_codes have recorded Wine 11.21 goldens. Their _windows cases
retain documented/native disagreements under D49. math_dexp_dnorm is oracle=no
because Wine lacks its primitives (only captured normalization tuples are
native observations); math_fpieee is oracle=no because Wine does not invoke
its handler. task21_native_windows replays the existing D188 artifact controls
and remains oracle=no. No assertion/golden/needs tag is changed.

Validation commands/exits follow after the checkpoint; logs/ledger are under
`target/m8b/task21/retained/`. All-reference/core M8 missing before: 0/0.
Phase 4 has no remaining names in this retained set, so no D199 work is opened.

D198 validation (all exit 0; log prefix `target/m8b/task21/retained/`):

- `timeout 600s cargo test -p crt --lib` — exit 0; `phase3-host-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `phase3-guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `phase3-check-guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `phase3-check-guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `phase3-guest-progs.log`.
- `timeout 1200s cargo xtask conformance crt_task21 crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows math_dexp_dnorm math_except1 math_except1_windows math_fpieee math_fpieee_codes task21_native_windows` — exit 0; `phase3-conformance.log`.
- `timeout 1200s cargo xtask conformance --repeat 3 crt_task21 crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows math_dexp_dnorm math_except1 math_except1_windows math_fpieee math_fpieee_codes task21_native_windows` — exit 0; `phase3-conformance-repeat.log`.
- `timeout 300s cargo xtask api-status --write` — exit 0; `phase3-api-write.log`.
- `timeout 300s cargo xtask api-status --check` — exit 0; `phase3-api-check.log`.
- `timeout 300s cargo xtask api-status --strict` — exit 0; `phase3-api-strict.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `phase3-host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `phase3-guest-fmt.log`.
- `timeout 30s git diff --check` — exit 0; `phase3-diff-check.log`.
- `timeout 300s cargo xtask api-status --list * --target M8` — exit 0; `phase3-m8-all.log`.
- `timeout 300s cargo xtask api-status` — exit 0; `phase3-api-summary.log`.

All-reference/core M8 missing after Phase 3: 0/0; all status tokens unchanged.

D198 final validation and preservation (2026-11-06):

- `timeout 1800s cargo xtask ci --without-math-reference` — exit 0; `target/m8b/task21/retained/final-ci.log`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — exit 101; `target/m8b/task21/retained/final-guest-clippy-windows.log`.
- `timeout 30s python3 target/m8b/task21/retained/scope_audit.py` — exit 0; `target/m8b/task21/retained/final-scope-audit.log`.
- `timeout 30s git diff --check` — exit 0; `target/m8b/task21/retained/final-diff-check.log`.

All 45 Phase 1–3 checkpoint commands exited 0, including affected host tests
(pe 30, rtl 74, crt 137), all 18 named conformance cases and their three
repetitions, guest builds/binary/unsafe checks, API write/check/strict,
host/guest formatting and diff checks. The extra Windows-target guest-clippy
command reproduces the existing unused ucrtbase imports.rs RaiseException
failure (101); it is not repaired outside scope. The guest-fmt warning in the
brief is not reproduced: all three current guest-format checks exit 0, and
intrinsics.rs/math.rs are byte-identical to the starting tree.

Full `cargo xtask ci` with math-reference is not run: D191/D192 record the
analytic_complex_mathematical_acceptance timeout, and the assignment selects
`ci --without-math-reference` as the final gate (exit 0). Do not imply full
mathematical acceptance. No PE/parser entry point changed; no new fuzz run.

Preservation audit: all original D192–D195 decision bytes are an unchanged
prefix; incoming scope/plan/generated STATUS changes are byte-identical to
the start. All api/status.txt tokens/tests, API reference/schema tables,
loader, ABI, nt-types, math sources/tests, workflow files, Windows probes,
goldens and corpus needs tags are unchanged. Of the starting tracked files,
only six documentation/comment files changed this run. Nothing committed,
pushed, branched, stashed, staged or submitted as a PR. No new family needs
a syscall/guest ABI/loader change; the existing retained-label decision is
still open. No native Windows execution is claimed. The exact commands,
exits and log paths are in target/m8b/task21/retained/commands.jsonl and
validation.tsv; report.txt and functions-and-gaps.tsv retain the handoff.

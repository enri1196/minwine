# D192. localeconv lifetime and probe coverage (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D1463
- **Superseded by:** —

Recorded 2026-11-06. Scoped follow-up to D191 at master e27e960; no new
Windows execution or evidence. D191's run 42117821746 observes
caller_mutation=5. This supersedes D177's earlier interpretation of Learn's
copied-values wording: ordinary localeconv calls preserve caller changes.

- **Lifetime.** Keep the shared guest-common writer, 152-byte public layout,
  field values, static strings and per-thread ownership. Each DLL has its own
  nonzero global generation (initially 1); zero in a thread means never built.
  localeconv rebuilds only when the recorded generation differs. Successful
  named LC_ALL/LC_MONETARY/LC_NUMERIC setters always rebuild the calling
  thread immediately, including setting the same locale again. Queries,
  rejected names/categories and LC_COLLATE/LC_CTYPE/LC_TIME setters do not
  rebuild or invalidate the object. A relevant global setter advances the
  generation when its stored state changes; a same-value setter refreshes
  only the caller. This reconciles D177's retained-pointer rule with D191.
- **Storage.** UCRT bytes 76..80 were unused: LOCALE_STATE uses a u32 at 72
  and LCONV begins at 80. Store its generation there. Append msvcrt's u32
  generation at 480, growing SIZE from 480 to 488 (8-byte allocation/fallback
  alignment). Its ptd uses heap::alloc(SIZE,true), which passes HEAP_ZERO_MEMORY
  to RtlAllocateHeap; both DLL fallbacks are initially zero as well.
- **Thread modes and initialization.** UCRT private setters and actual mode
  switches refresh only the calling thread directly; they do not advance the
  global generation. Query/repeated-mode calls preserve the object. No new
  startup path: first localeconv lazily builds. msvcrt __lconv_init still
  refreshes the caller, sets its independent UNSIGNED flag and advances its
  generation, including repeated initialization.
- **Explicit unverified minwine choices.** Other threads refresh on their next
  localeconv using their own current settings (including UCRT private
  snapshots), per D177. Thus a global relevant change can discard another
  thread's caller mutation even in private mode. Native Windows has not
  observed this cross-thread behavior, nor these mode-switch/same-value
  invalidation details. Preserve mutations across unrelated-category updates.
  Generation arithmetic wraps while skipping zero; full-cycle aliasing is
  unverified. Shared safe generation logic has host tests; guest checks cover
  mutation persistence, unrelated updates, same-value reset, retained pointers,
  DLL independence and explicitly labeled minwine cross-thread contracts in
  msvcrt_locale_time (outside the Windows-observation expectations).
- **Observe only.** Extend the SEH-wrapped probe helper to report CTYPE2/3
  masks for every existing sample unit while keeping the A success/error
  queries. Add LEADALL for all 256 bytes on each of 932/936/949/950/1361,
  leaving the sampled LEAD lines unchanged. README coverage is updated.
  The source hash recorded by the manual workflow changes; the workflow is
  untouched. Cross-building is not MSVC/native-Windows validation.
- **D191 open items.** Localeconv rebuilding on every call is closed by this
  implementation. UCRT acceptance is addressed by D193, with result mappings
  unverified and the legacy-name divergence still open. CTYPE2/3 still fail
  with 120; DBCS behavior/tests are unchanged and partial. Their masks/full
  byte evidence remain open until a new native probe run. No status/scope
  change and no common conformance golden change.

Validation (all logs below are relative to `target/m8b/task18/followup/`):

- `timeout 600s cargo test -p crt --lib` — exit 0; `crt-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `guest-progs.log`.
- `timeout 900s cargo xtask conformance --repeat 5 crt_locale_time crt_locale_time_windows msvcrt_locale_time k32_classification k32_classification_subset k32_nls_basics21 k32_nls_basics21_windows k32_nls21` — exit 0; `conformance.log`.
- `timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/locale_time/probe.c -lkernel32 -o target/m8b/task18/followup/windows-locale-time-probe.exe` — exit 0; `probe-build.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `guest-fmt.log`.
- `timeout 1800s cargo xtask ci --without-math-reference` — exit 0; `ci-without-math-reference.log`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu --all-targets -- -D warnings` — exit 101; `guest-clippy.log`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — exit 101; `guest-clippy-windows.log`.
- `timeout 30s git diff --check` — exit 0; `diff-check.log`.
- `timeout 1800s cargo xtask ci` — exit 124 at 1800 seconds; `ci.log`.
  Host fmt, math-feature host clippy and workspace tests passed. The debug
  math-reference run passed analytic_boundary_development_probe, then timed
  out in unchanged analytic::analytic_complex_mathematical_acceptance. The
  release math-reference run and later full-CI checks were not reached;
  the separate --without-math-reference run passed those non-math gates.

The extra host guest-clippy attempt initially found a nested-condition lint
introduced here, corrected before the passing guest build/conformance rerun.
The final Windows-target guest-clippy attempt fails only on the unchanged,
unused ucrtbase imports.rs RaiseException declaration (line 100). No unrelated
import/lint-policy change. Full CI/math-reference acceptance remains incomplete.
No math source/test was changed, no bound or timeout was waived, and no
pre-change full-CI run in this session proves this timeout predates the change.
The scope audit (`scope-audit.log`, exit 0) verifies protected files, the shared
lookup and sampled LEAD block are byte-identical to HEAD, and records source
and probe executable hashes. Nothing committed, pushed, branched or published.

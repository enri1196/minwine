# D197. Retained version functions: existing implementation and unverified defaults (M8b Task 21)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D834, D1446
- **Superseded by:** —

Recorded 2026-11-06 after the passing D196 checkpoint, before Phase 2
validation. All ten retained names already exist in kernelbase; the twenty
frozen DLL/API-set exposures resolve to partial, with zero missing.
Reuse crates/pe/resource_file.rs and the existing guest file-I/O wrappers;
no new parsing entry point, syscall, loader change, dependency or export.
No API status changes. No new native Windows observations.

**Explicit unverified defaults retained from D181:**
- PE32+ RT_VERSION/name 1, neutral/US-English/first language; no MUI merge,
  loader file-search breadth or ANSI query conversion. Resource root/fixed
  value validation remains the existing bounded no_std-compatible parser.
- File reads have a 256 MiB implementation limit (error 8), not a Windows
  limit. Missing resource directory maps to 1812, missing version to 1814,
  malformed input to 13, short read to 38, invalid flags/buffer to 87;
  precise native failure ordering and codes remain unverified.
- Copy at most the requested buffer length and return success on bounded
  truncation. The precise sizing/error/truncation behavior and ANSI buffer
  preparation remain partial, not an observed native contract.
- VerFindFileA/W support private app-directory placement only; shared-system
  placement, full search and in-use detection remain unimplemented. The
  existing unsupported shared flag fails visibly with return 4/error 120;
  invalid argument return 4/error 87 and partial-buffer details are choices
  requiring native evidence.

The existing k32_file_version_subset case performs independent real file
writes/reads and checks all ten names, malformed PE/version input and buffer
limits. It remains oracle=no because these are the explicit D181 subset and
unverified failure choices; there is no claimed Wine disagreement. No new
case or golden, and no oracle=no exemption introduced here.
Validation commands/exits follow after the checkpoint; logs/ledger are under
`target/m8b/task21/retained/`. All-reference/core M8 missing before: 0/0.

D197 validation (all exit 0; log prefix `target/m8b/task21/retained/`):

- `timeout 600s cargo test -p pe --lib` — exit 0; `phase2-host-tests.log`.
- `timeout 900s cargo xtask guest-dlls` — exit 0; `phase2-guest-dlls.log`.
- `timeout 300s cargo xtask check-guest-binaries` — exit 0; `phase2-check-guest-binaries.log`.
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; `phase2-check-guest-unsafe.log`.
- `timeout 900s cargo xtask guest-progs` — exit 0; `phase2-guest-progs.log`.
- `timeout 1200s cargo xtask conformance k32_file_version_subset` — exit 0; `phase2-conformance.log`.
- `timeout 1200s cargo xtask conformance --repeat 3 k32_file_version_subset` — exit 0; `phase2-conformance-repeat.log`.
- `timeout 300s cargo xtask api-status --write` — exit 0; `phase2-api-write.log`.
- `timeout 300s cargo xtask api-status --check` — exit 0; `phase2-api-check.log`.
- `timeout 300s cargo xtask api-status --strict` — exit 0; `phase2-api-strict.log`.
- `timeout 300s cargo fmt --all -- --check` — exit 0; `phase2-host-fmt.log`.
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 0; `phase2-guest-fmt.log`.
- `timeout 30s git diff --check` — exit 0; `phase2-diff-check.log`.
- `timeout 300s cargo xtask api-status --list * --target M8` — exit 0; `phase2-m8-all.log`.
- `timeout 300s cargo xtask api-status` — exit 0; `phase2-api-summary.log`.

All-reference/core M8 missing after Phase 2: 0/0; all status tokens unchanged.

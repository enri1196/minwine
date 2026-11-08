# D206. Windows-observed BMP CTYPE2 and CTYPE3 tables (M8b Task 18)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06. Authority: Windows Server 2025 build 26100.33674,
source b6454f8b4cd3aa18e232b50d3ae7dd9d015eebbd, run 42221195630,
`target/m8b/task18/windows-observations/run-42221195630-locale-time-bmp/`.
Read probe-stdout.txt, environment.txt, source.txt and SHA256SUMS; verified
all artifact hashes. The byte-for-byte repository input copy is included at
`tests/windows-observations/ctype/bmp-run-42221195630.txt`; SHA-256:
`b78ca11265cab3f249084b0fbd95b51a95a8d90f3ef4ac83a09ef208053b2779`.
Only this native observation supplies the new classification data (D1/D49).

Before generation, independently expanded each sweep: runs are contiguous,
ordered, nonoverlapping and cover 0..65535 exactly once per kind; every call
has ok=1 and exception=0. CTYPE2: 1150 runs, 12 distinct masks, maximum 11.
CTYPE3: 1477 runs, 57 distinct masks, maximum 34304. All bounds and masks
fit u16. All 26 samples per kind in run 42215027991 agree, as do the same
26 samples per kind in the sweep artifact (52 comparisons per kind).
A (0x0041): masks 1/32832; space (0x0020): 10/72. Verification log:
`target/m8b/task18/ctype/sweep-verification.log`.

`cargo xtask ctype-table` uses only std and existing xtask utilities, reads
the repository input and writes `crates/crt/src/ctype_data.rs`. Its --check
mode verifies exact generated-source freshness. It rejects gaps, overlaps,
reversed runs, incomplete sweeps, failure/exception runs and non-u16 values.
Preserve each observation run without additional merging or deduplication;
output is sorted (from,to,mask) tuples. `cargo xtask ci` also runs --check.
No generated data is hand-edited. Binary search (slice partition_point)
selects the complete run containing a u16, without a fallback mask.

Scope: GetStringTypeW kinds 2 (CTYPE2) and 4 (CTYPE3) now return success
and write the observed mask for each unit. Default chosen as instructed:
apply the same per-unit mask to multi-unit strings, including embedded NUL
and individual surrogate halves. Native multi-unit output is UNVERIFIED
until a probe passes several units at once. Preserve the existing negative
count interpretation (any negative count includes the terminating NUL);
its CTYPE2/3 output is also unverified beyond the per-unit observations.
CTYPE1, its table/coverage and validation, pointer validation, invalid-kind
errors, IsDBCSLeadByteEx/DBCS and wcsxfrm are unchanged. Preserve exact
pre-existing zero-count precedence: kind 1 returns 87; kinds 2/4 return 120.
The zero-count and negative-count defaults are compatibility regression
checks, not native evidence from this count=1 sweep. No new dependency,
API scope change or status promotion; GetStringTypeW remains partial because
CTYPE1 is still bounded and its broader Windows equivalence is unverified.
The status tests/comment now name k32_classification_ctype_windows.

Host tests `observed_run_boundaries_and_samples` check the first/last unit
of every run, full coverage and A/space; `every_unit_matches_windows_observation`
reads the repository observation and compares all 65536 units per kind. Both
cite the D206 input/run 42221195630. xtask's parser rejection test checks
invalid observation input rather than runtime classification semantics.
Guest case `k32_classification_ctype_windows` is oracle=no (D49), cites
run 42221195630 and the SHA-256 above, prints/checks 74 fixed units per kind
(samples, boundaries, BMP endpoints, maximum masks and surrogate units),
and verifies success plus output guards. Separate local regressions check
multi-unit/negative-count defaults and unchanged pointer/zero-count errors.

Conflict: k32_classification_subset (already oracle=no) asserted failure 120
for valid kinds 2/4 on A, contradicting native masks 1/32832. Remove those
two old gap assertions and replace them in the new Windows case. The common
k32_classification case only calls CTYPE1, with no CTYPE2/3 golden conflict;
it and its goldens are unchanged. k32_classification_windows does not exist.
Focused conformance also covers crt_locale_time_windows and msvcrt_locale_time
(both oracle=no; their existing native locale citations remain unchanged).
No oracle was invoked and no golden was edited or recaptured.

All logs below are under `target/m8b/task18/ctype/`. Exact command records
are also in `validation.tsv` and `commands.jsonl`.

| Command | Exit | Log |
|---|---:|---|
| `timeout 600s cargo xtask ctype-table` | 0 | `generate.log` |
| `timeout 300s cargo fmt --all` | 0 | `fmt-write.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` | 0 | `guest-fmt-write.log` |
| `timeout 600s cargo xtask ctype-table --check` | 0 | `table-check.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt-lib.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs-final.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `host-fmt.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `guest-fmt.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_classification_ctype_windows k32_classification k32_classification_subset crt_locale_time_windows msvcrt_locale_time` | 0 | `conformance.log` |
| `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` | 101 | `guest-clippy-windows.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |
| `timeout 30s python3 target/m8b/task18/ctype/scope_audit.py` | 0 | `scope-audit.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 30s git diff --check` | 2 | `diff-check-final.log` |
| `timeout 30s python3 target/m8b/task18/ctype/scope_audit.py` | 0 | `scope-audit-final.log` |
| `timeout 30s git diff --check` | 0 | `diff-check-clean.log` |

CRT library: 140 passed. Focused conformance: all five cases x3 passed;
the saved guest output contains 148 single-unit/mask pairs and failures=0.
`api/STATUS.md` is byte-identical after --write; source status stays partial.
The scope audit verifies exactly the 12 authorized files and an empty index,
master/HEAD unchanged, byte-identical CTYPE1/codepage functions and protected
files unchanged. Every fixed guest expected mask was rechecked against the
observation independently of the Rust table.

Known existing limitations: the extra Windows-target guest clippy exits 101
only on the unchanged unused `RaiseException` import in ucrtbase/imports.rs.
It is not fixed in this scope. Full `cargo xtask ci` with math-reference
was not rerun: the historical analytic_complex_mathematical_acceptance timeout
is pre-existing (D191/D192). The requested CI --without-math-reference exits 0;
this is not full mathematical acceptance. No native probe was rerun here.
Multi-unit/negative-count CTYPE2/3 output remains the chosen unverified default.
No requested implementation or validation remains unfinished. Nothing was
committed, staged, pushed, branched, stashed or submitted as a pull request.

The first post-record diff check found an extra blank line at the end of
decisions.md (exit 2); removed it before the final clean check.

# D211. Close Task 19 contracts and prepare observed XFRM data (M8b)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** —
- **Superseded by:** —

Recorded 2026-11-06. Started from clean master 326310c. User approval fixes
malloc/new-handler and UCRT _putenv OS synchronization, accepts the msvcrt
wildcard and thread-module-lifetime gaps, and prepares data only for wcsxfrm.
D1/D49 remain binding: Windows documented contracts and native observations
are authority; no Wine code/data, new goldens or new native execution.

**Item A — FIXED.** UCRT's existing allocation path now attempts allocation,
then, on failure with _set_new_mode(1), calls _callnewh with the original size.
A nonzero handler result retries allocation; zero/no handler returns NULL and
sets ENOMEM. Mode zero skips the handler. ENOMEM is set after the handler
rejects, not before it runs. The same retry helper covers existing alloc
callers and non-NULL realloc; multiplication overflow and zero/free rules are
unchanged. Host crt::allocation tests prove failure/handler/success ordering
and rejection termination without real memory exhaustion. Registered
crt_closure_new_handler (oracle=no, D49) retains --new-handler-contract and
checks mode zero/one, original size, errno order, rejection, repeated failure,
no-handler failure and successful allocation. No guest ABI/new NT entry.
Contract: D104 and Microsoft's [_set_new_mode](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/set-new-mode?view=msvc-170),
[_set_new_handler](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/set-new-handler?view=msvc-170)
and [_callnewh](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/callnewh?view=msvc-170).
These are documented-contract assertions, not a new native allocation capture.

**Item B — FIXED.** UCRT _putenv/_wputenv (and the existing _wputenv_s
wrapper) synchronize OS environment through existing kernelbase
SetEnvironmentVariableA/W -> ntdll RtlSetEnvironmentVariable. Both CRT table
updates are prepared before OS mutation, then published only on success.
Temporary name storage preserves the caller's input. Failure frees unpublished
copies and maps the existing OS error without publishing either table.
Registered crt_closure_putenv_os (oracle=no, D49) retains --putenv-os-contract:
add/replace/delete, both initialized CRT tables, ACP accent conversion, wide
and secure-wide setters, independent GetEnvironmentVariableW and
GetEnvironmentStringsW views, and input preservation. crt_task21 now loads
msvcrt before the mutation to test independent already-created CRT state:
loading it afterwards correctly snapshots the modified OS environment.
Post-mutation initial-environment snapshots remain OPEN (D181/D210); no claim
or stale-pointer dereference. No new NT entry, guest ABI or cross-CRT forwarding.
Contract: D104's environment bullet, D105/D181's retained environment audit,
and Microsoft [_putenv/_wputenv](https://learn.microsoft.com/en-us/cpp/c-runtime-library/reference/putenv-wputenv?view=msvc-170).

**Accepted gaps (explicit approval in this run, D209 policy).**

| Gap | Owner | Reason / retained behavior |
|---|---|---|
| msvcrt wildcard expansion | CRT argv owner, post-M8b msvcrt expansion work | D178's no-expansion subset is accepted. Existing crt_closure_argv tests that subset; --msvcrt-contract remains an opt-in failing expansion reproduction, not a passing conformance case. No expansion implemented. |
| Thread start-routine module lifetime | Loader/module-lifetime owner, post-M8b loader work | D178 does not retain the routine's module. Correct lifetime requires loader ownership/reference work, outside this run. No loader change or lifetime guarantee; existing FLS/thread cleanup coverage remains. |

Other retained partial/unverified edges remain named, not promoted: CRT owns
post-mutation initial snapshots, native aligned zero-size/offset/metadata
edges, default-abort/failfast evidence, streams above 512, Unicode text-mode
conversion, positive-device/pipe tty coverage and rand_s without rdrand.
CRT/NLS owns the previously unverified locale formatting/casing/error edges.
D210's direct floating-format self-check and existing oracle cases supply
integration coverage; a dedicated additional floating oracle capture remains
unavailable in this golden-preserving run. D209 closes unverifiable criteria
as documented partials; these are not new claims of Windows equivalence.

**Item C — DATA ONLY.** cargo xtask xfrm-table [probe-stdout.txt] [--check]
parses the locale probe's XFRM header and indexed rows and generates
tests/windows-observations/xfrm/keys.tsv (no runtime consumer). It rejects
missing/duplicate/failing headers, nonsequential indices, count/row mismatch,
missing key fields, invalid hex, inconsistent required/ret/key lengths and
keys longer than the probe's 64-unit buffer. Five host tests reproduce all
three exact D204 keys and exercise the requested refusal cases. CI checks
freshness alongside ctype-table.

The default committed input is
tests/windows-observations/xfrm/sample-run-42213276670-probe-stdout.txt:
ONLY apple, Banana and café from run 42213276670, Windows Server 2025
26100.33674 (D204). It preserves the original three lines and source hash.
The old probe did not print XFRM sizing calls: the normalized header/count
and indices are sample metadata, and required=ret is explicitly a derived
format placeholder, not an observed sizing result. Keys reproduce the probe
output before its NUL/guard units. This documented default avoids inventing
any of the other 37 observations. Once the full 40-string capture arrives,
commit the unmodified probe-stdout.txt here, change the default input and
regenerate; collation implementation follows that evidence. Until then
wcsxfrm remains the identity transform (D182/D204/D207). No runtime changes
for Item C. Task 18 stays [PROGRESS].

**Closure.** Task 19 is [DONE] as a documented partial under D209: all nine
untagged corpus executables pass their approved functional outputs/file-effect
checks three times, all ten existing needs=M9/M11 exclusions retain explicit
D209 approval and unchanged metadata, and D104-D106 retained subset contracts
have tests (D210 plus these fixes). No closure criterion remains unmet under
that policy; this does not claim the accepted gaps or native partial edges
are implemented, or that M8b/Task 18 is complete. No API status promotion:
only test references/remaining-gap comments change. api-status --write was
run and api/STATUS.md is byte-identical to HEAD. rtl was not touched.

Validation results follow; all logs are under target/m8b/closure2/.

| Command | Exit | Log (relative to target/m8b/closure2/) |
|---|---:|---|
| `timeout 300s cargo fmt --all` | 0 | `fmt-host-write.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` | 0 | `fmt-guest-write.log` |
| `timeout 300s cargo xtask xfrm-table` | 0 | `xfrm-write.log` |
| `timeout 300s cargo xtask xfrm-table --check` | 0 | `xfrm-check.log` |
| `timeout 600s cargo test -p xtask xfrm::tests` | 0 | `xfrm-tests.log` |
| `timeout 600s cargo test -p crt --lib` | 0 | `crt.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `check-guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `check-guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 crt_closure_new_handler crt_closure_putenv_os crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort k32_classification k32_classification_subset k32_classification_dbcs_windows crt_locale_time_windows crt_task21 crt_corpus21 crt_corpus19 crt_corpus19_windows crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows crt_hello crt_selfcheck crt_strings` | 1 | `conformance.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs-final.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 crt_closure_new_handler crt_closure_putenv_os crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort k32_classification k32_classification_subset k32_classification_dbcs_windows crt_locale_time_windows crt_task21 crt_corpus21 crt_corpus19 crt_corpus19_windows crt_printf21 crt_printf21_windows crt_scanf21 crt_scanf21_windows crt_hello crt_selfcheck crt_strings` | 0 | `conformance-final.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python` | 0 | `corpus.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 30s git diff --check` (final records) | 0 | `diff-check-final.log` |

Final CRT host tests: 147 passed. XFRM parser: 5 passed. All 27 selected
conformance cases pass three runs; nine corpus cases pass three runs with ten
approved exclusions. CI --without-math-reference exits 0, including the new
XFRM freshness check. RTL was not changed, so no separate rtl command was
required (workspace CI still exercises it).

Development correction: conformance.log exits 1 solely at crt_task21's stale
CRT-ownership fixture, which initialized msvcrt after changing the shared OS
environment. Move the initialization before mutation, preserving the ownership
assertion; guest-progs-final.log and conformance-final.log are the fresh passing
evidence. No golden changed to accommodate this correction.

Known pre-existing failures, not fixed or rerun: full cargo xtask ci's
math-reference timeout and Windows-target guest clippy's unused RaiseException
import. The successful CI command deliberately excludes math-reference; it
does not prove either excluded command passes. No network access/dependencies,
new NT entries, guest ABI change, loader change, commit, push, branch, PR or
stash. preservation.log verifies goldens, Windows probes, workflows, math
sources/tests, api/scope.txt, corpus manifest/tags and protected generated
reference/tables unchanged. api/STATUS.md remains byte-identical after --write.

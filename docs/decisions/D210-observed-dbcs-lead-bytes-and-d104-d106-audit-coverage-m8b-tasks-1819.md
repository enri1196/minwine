# D210. Observed DBCS lead bytes and D104-D106 audit coverage (M8b Tasks 18/19)

- **Status:** active
- **Recorded:** 2026-11-06
- **Milestone:** M8b
- **Amended by:** D891
- **Superseded by:** —

Recorded 2026-11-06. User-authorized implementation/test closure, no commit,
push, branch, stash, PR, network access or dependency. Starting HEAD is master
0fe29ef22c15457f2bf83f4a7e11c78138ae7a88. The actual initial tree also contains
D208's code, API-status and fixture changes, beyond the stated D209/task-heading
edits. Preserve all of them; the starting patch/status/hash manifest is under
`target/m8b/closure/`. This decision is appended after the preserved D209.
Tasks 18 and 19 stay `[PROGRESS]`; IMPLEMENTED remains 7.

**Item A, verified before implementation.** Read both probe-stdout.txt files:
`target/m8b/task18/windows-observations/run-42215027991-locale-time/`
(source 108fac4) and `run-42221195630-locale-time-bmp/` (source b6454f8).
Windows Server 2025 build 26100. Each has exactly 256 unique LEADALL bytes
for each of the five pages; both agree byte for byte on lead and LastError.
All outside-range bytes have lead=0, and all 1,280 calls per run retain the
LastError sentinel 4660. No difference from the requested ranges was found:

| Page | Inclusive hexadecimal ranges | lead=1 bytes per run |
|---|---|---:|
| 932 | 81-9F, E0-FC | 60 |
| 936 | 81-FE | 126 |
| 949 | 81-FE | 126 |
| 950 | 81-FE | 126 |
| 1361 | 84-D3, D8-DE, E0-F9 | 113 |

Input SHA256s are dbebb9bf651e70c36ca46f723222a9cd9a836f43bad847e184fea741ba152943
and b78ca11265cab3f249084b0fbd95b51a95a8d90f3ef4ac83a09ef208053b2779,
respectively. Counts, uniqueness and every out-of-range result are logged in
`target/m8b/closure/leadall-verification.log`.

`crt::classification::dbcs_lead_byte` returns Some(bool) for those pages
and for the specified non-DBCS pages; None preserves invalid-page error 87.
Kernelbase's existing export delegates to this host-tested helper and leaves
LastError alone for both successful lead/non-lead queries. No new export.
The query returns FALSE with unchanged LastError for 0, 1, 2, 3, 437, 1252,
20127 and 65001. Page 1200 is not a lead-byte page: Windows reports FALSE with
error 87 for every byte (run 42215027991), so the query keeps that error (the
helper returns None). An earlier draft of this item changed 1200 to FALSE with
unchanged LastError; that contradicted the observation and was reverted. Do not
extend `single_byte_page` or conversion.

Host tests cover every range's endpoints and immediate outside neighbors,
all 256 bytes and the observed counts, all specified non-DBCS pages, and
invalid pages. New `k32_classification_dbcs_windows` (oracle=no, D49) uses
fixed observed samples at every boundary and checks the LastError sentinel.
Remove the five installed pages from the obsolete rejection loop in
`k32_classification_subset`; invalid-page coverage stays there, while the
Windows case checks the observed values, including page 1200's error 87. No common golden changes or new
Wine conflict: the rejection loop was already in an oracle=no case.

**Still partial:** MultiByteToWideChar/WideCharToMultiByte DBCS conversion.
Their own `string.rs::resolve` selection does not call the lead-byte helper;
it and all conversion sources/tests remain unchanged. Lead queries for
other unsupported installed pages still fail 87. IsDBCSLeadByteEx therefore
retains partial status. `wcsxfrm` is not implemented here and remains open.

**Item B inventory and disposition.** The initial audit was listed before
implementation. The Task 19 D178 execution record is historical: D181-D183
already supplied several of its missing implementations/tests. No CRT, rtl,
loader, guest ABI, NT entry or thread-block layout changes for Item B.

| Audit item (D104-D106/D178) | Coverage / remaining work |
|---|---|
| Thread module reference | STOP: D178 does not retain the start routine's module; fixing lifetime needs loader work, forbidden in this run. No lifetime guarantee/test fabricated. |
| CRT/non-CRT FLS cleanup | New crt_closure: join CreateThread, _beginthreadex and _beginthread workers; errno/handler isolation; HeapSize sees the PTD live before exit and freed after join. _beginthread is joined through a duplicate while _endthread owns the original. PTD/errno offset-zero check is explicitly our internal regression, not a Windows ABI assertion. |
| _cexit, _c_exit, _exit, _Exit | Four new oracle=no cases: returning variants return; _cexit flushes before detach and runs LIFO callbacks once; independent DLL observer verifies post-UCRT-detach bytes and callback sequence. No-cleanup variants leave both callback tables and buffered bytes untouched. |
| exit, quick_exit, _crt_at_quick_exit | New exit and quick_exit cases directly call DLL exports: normal LIFO 21 versus quick-only LIFO 43, physical flush versus no flush, excluding the other table. |
| Onexit-table trio | New tables case: empty execute, preserve a populated table on init, LIFO, register another callback during execution (231), repeated execution and reuse. |
| abort, _set_abort_behavior | New abort case: masked flag updates/previous value, SIGABRT delivery, cleared-reportfault no-cleanup/no-flush effects. Watcher normalizes terminal code to a test verdict; it does not prove status 3. Existing crt_wassert oracle case separately checks abort status 3. Native default-reportfault observations remain open. |
| Thread-local invalid handler, _invalid_parameter_noinfo | New crt_closure: setter/getter/previous handler, local precedence, global fallback, zero detail arguments and worker isolation. Default failfast Windows observation remains unverified. |
| Aligned heap | Already tested by crt_task21 and crt::aligned::tests (D181); rerun. Native zero-size offset/mismatched metadata/new-mode gaps remain open, no invented expectations. |
| malloc/new mode | STOP on reproduced contract failure: opt-in --new-handler-contract requires the D104 handler call on allocation failure; returns 1 here. No fix or promotion. Explicit diagnostic uses GetProcAddress for malloc and disables compiler builtins. |
| _putenv | Existing crt_task21 tests both CRT tables (D181), rerun. Opt-in --putenv-os-contract reproduces missing documented OS synchronization (exit 1): STOP, no fix. Post-mutation initial snapshots remain open/unobserved; no stale pointer is dereferenced. |
| _initialize_wide_environment | New crt_closure directly calls it: OS fixture present in the wide table, initial getter, case-insensitive lookup and repeated initialization preserving the table. No post-mutation initial-snapshot claim. |
| Stream-table limit | Already tested by crt_task21 (D181), rerun. 20..512 supported; extension to 8192 stays partial. |
| Unicode text modes | New crt_closure checks documented D105 partial EINVAL and preserves text/binary mode behavior. Unicode conversion remains unimplemented, no Windows equivalence claimed. |
| _read, _write, _lseeki64, _close, _commit, _isatty | New crt_closure: physical CRLF through independent Win32 ReadFile, text CRLF/Ctrl-Z/EOF, seek clearing EOF, SET/CUR/END, binary preservation, zero-length, closed/invalid descriptor errors/handler calls. _isatty agrees with GetFileType on existing standard handles and a regular file; positive character-device and pipe branches remain unexercised. CreatePipe is unimplemented and was not added. |
| Wildcard argv | New crt_closure_argv: narrow/wide mode-2 expansion, ASCII-case-insensitive ordering (D104's existing default), directory prefix, star/question mark, no-match preservation and mode-1 literals. msvcrt's D178 no-expansion subset is labelled separately; opt-in --msvcrt-contract reproduces missing D104 expansion (exit 1): STOP, no fix. |
| Scanf, secure/positional printf | Already covered by crt_scanf21/crt_scanf21_windows (D183), crt_printf21/crt_printf21_windows and crt_corpus19_windows (D178/D182); rerun, no behavior change. Their recorded native/unimplemented encoding edges stay partial. |
| Floating-format integration | New direct __stdio_common_vsprintf self-check in crt_closure, D106 standard ties-to-even, legacy ties-away and exact representable f/e/g output. Existing common CRT/printf oracle cases rerun. A dedicated new UCRT floating-format oracle golden remains open: this run preserves all goldens, and the legacy rounding assertion stays in oracle=no per D106/D49; no new Windows observation is claimed. |

The three opt-in documented-contract tests intentionally fail on the existing
implementation, are retained in the sources, and are not registered as passing
conformance cases. Commands/results are under `target/m8b/closure/`; they do
not waive the gaps or assert that Windows behaves like our partial subset.
All routine implementation defaults are the existing documented ones; the
only runtime change in this item is the five lead-byte ranges.

**Bookkeeping.** Promote 21 previously implemented exports only after direct
coverage passes (the exact list/tags is in api/status.txt's D210 rows).
Keep all partial exports partial; retain implemented abort/_isatty and the
initial-wide-environment getter with explicit limits and test references.
Regenerate api/STATUS.md because these 21 statuses change. Preserve D208's
pre-existing status promotions. Both task headings remain `[PROGRESS]`.

**Validation.** Results, exact commands, initial development failures and
preservation hashes are under `target/m8b/closure/`. Final command results
are recorded below after the checks complete. Full math-reference CI's known
timeout and Windows-target guest clippy's unused RaiseException import are
pre-existing limitations; this run invokes CI --without-math-reference and
does not claim either excluded check passed.

All log paths below are relative to `target/m8b/closure/`.

| Command | Exit | Log |
|---|---:|---|
| `timeout 600s cargo test -p crt --lib` | 0 | `crt.log` |
| `timeout 900s cargo xtask guest-dlls` | 0 | `guest-dlls.log` |
| `timeout 300s cargo xtask check-guest-binaries` | 0 | `check-guest-binaries.log` |
| `timeout 300s cargo xtask check-guest-unsafe` | 0 | `check-guest-unsafe.log` |
| `timeout 900s cargo xtask guest-progs` | 0 | `guest-progs.log` |
| `timeout 1200s cargo xtask conformance --repeat 3 k32_classification k32_classification_subset k32_classification_ctype_windows k32_classification_dbcs_windows crt_locale_time_windows msvcp140_abi msvcp140_untested crt_closure crt_closure_argv crt_closure_exit crt_closure_cexit crt_closure_c_exit crt_closure__exit crt_closure__Exit crt_closure_quick_exit crt_closure_tables crt_closure_abort crt_task21 crt_scanf21 crt_scanf21_windows crt_printf21 crt_printf21_windows crt_corpus19 crt_corpus19_windows crt_wassert` | 0 | `conformance.log` |
| `timeout 300s cargo xtask api-status --write` | 0 | `api-write.log` |
| `timeout 300s cargo xtask api-status --check` | 0 | `api-check.log` |
| `timeout 300s cargo xtask api-status --strict` | 0 | `api-strict.log` |
| `timeout 300s cargo fmt --all -- --check` | 0 | `fmt-host.log` |
| `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` | 0 | `fmt-guest.log` |
| `timeout 30s git diff --check` | 0 | `diff-check.log` |
| `timeout 1800s cargo xtask ci --without-math-reference` | 0 | `ci.log` |

CRT: 145 passed. Final conformance: all 25 cases pass three runs each.
CI --without-math-reference exits 0. rtl was not changed; its workspace tests
also pass in CI, without claiming a separate cargo test -p rtl invocation.
api/STATUS.md changes only through --write: UCRT tested 165 -> 186;
implemented 147 -> 126. IsDBCSLeadByteEx and conversion statuses stay partial.
All goldens, probes, workflows, math sources/tests, corpus needs tags,
api/scope.txt, generated reference/table files and ABI are unchanged.
Preservation checks also confirm initial D208/D209 work and headings unchanged.

Development attempts retained: guest-progs-initial.log exits 1 because the
pinned headers omit thread-handler declarations; fixed by resolving their
existing exports with GetProcAddress. conformance-initial.log exits 1 because
CreatePipe is unavailable; the test now uses existing handles, without adding
an API. The first malloc diagnostic was optimized by the compiler; the final
explicit export call with -fno-builtin confirms allocation_is_null=1, errno=12,
handler_calls=0. No allocation-overflow bug is inferred from the earlier test.
The three final opt-in contract reproductions each exit 1 as recorded:
new-handler-contract.log, putenv-os-contract.log, msvcrt-wildcard-contract.log.
No Item B behavior was fixed. The full CI math-reference timeout and unused
RaiseException Windows-target clippy failure are not rerun or fixed here.

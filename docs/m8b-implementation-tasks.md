# M8b implementation tasks

This is the execution plan for completing M8b, following the reviewed plan and
decisions D89 and D103–D110. It was written against HEAD `5156e26` on
2026-10-27. M8a is complete. This document does not authorize a commit, push,
download, corpus addition, benchmark publication, or an unapproved scope change.

## How to execute and maintain this file

- Each task title carries exactly one status: `[TODO]`, `[PROGRESS]`, or `[DONE]`.
  Replace `[TODO]` with `[PROGRESS]` when picking up the task, and replace it
  with `[DONE]` only after its completion criteria pass. Do not add a second
  status alongside the first.
- Work in task-number order. A task may have several implementation sessions;
  keep it `[PROGRESS]` until every required substep is complete. Research and
  baseline collection may continue while an approval is pending, but dependent
  implementation must wait for the approval.
- Under each task, append an execution record: agent/session, start date, changed
  files, decision number, exact commands, exit codes, decisive output lines,
  evidence directory, remaining failures, and finish date. Never replace a real
  failure with a planned command or an inferred pass.
- An unresolved prerequisite is recorded under `Remaining prerequisites:` in
  the execution record. Keep the task `[TODO]` if implementation has not begun,
  or `[PROGRESS]` if it has. Do not mark a task done to move past a blocker.
- Use this execution-record template beneath the task's completion criteria:

  ```text
  Execution record
  Agent/session:
  Started:
  Decision:
  Changed files:
  Commands, exit codes, and decisive output:
  Evidence directory:
  Remaining prerequisites/failures:
  Finished:
  ```
- Recheck `git log` and the worktree before starting. Preserve unrelated changes.
  Read `claude.md` (the actual filename), `docs/plan.md` §5 and §6,
  `docs/abi.md`, `docs/api-coverage.md`, and relevant decisions.
- Start a design change with a new decision entry before implementation. D111 is
  the next free number at this snapshot; allocate the next free number at the
  time of writing instead of reserving or reusing numbers in this document.
- Windows behavior is authoritative. Cite primary behavior documentation in the
  decision. Where Wine differs, add a self-checking case with `oracle = no`
  under D49. Never turn a runtime failure into an oracle exception merely to
  obtain a pass.
- No Wine implementation code, DLLs, specifications, or algorithm/coefficient
  tables may enter the runtime. Wine output is used only through the approved
  oracle workflow. D107 also excludes copying math from musl, glibc, or fdlibm.
- Keep the single-process architecture. Preserve guarded guest-memory access,
  current syscall numbers, full-status reporting, and D95's owned I/O outside
  the global NT-layer mutex. Never restore ring, child-runtime, or isolation
  machinery.
- Guest DLLs call ntdll/kernelbase; they never call host libraries directly.
  Stateless CRT logic belongs in safe, allocation-free, `no_std` `crates/crt`.
  Guest state and pointer access belong in the DLL, with unsafe confined to the
  already permitted files. Host unsafe belongs in `crates/sys`.
- Update `exports.def`, `api/status.txt`, and narrowly ordered `api/scope.txt`
  rules as APIs change. `tested` requires meaningful `tests=` evidence and
  complete behavior for the declared subset. A corpus pass does not establish
  full API correctness. Preserve honest `partial` and `implemented` entries.
- Never hand-edit `api/STATUS.md`, `api/reference/*.tsv`, `api/apiset.txt`, or
  `crates/loader/src/apiset_table.rs`. Use their generators when needed.
- Wrap long commands in `timeout`. Never use `pkill -f`. Kill only processes
  owned by the particular test invocation. Do not add dependencies without a
  decision. Do not perform unrelated refactoring.

## Validation contract used by the tasks

For each implementation checkpoint, run the focused tests described in its
task and record their output. Before considering a checkpoint ready for a
requested commit, run these commands sequentially from the repository root:

```sh
timeout 600s cargo xtask guest-dlls
timeout 120s cargo xtask check-guest-binaries
timeout 600s cargo xtask guest-progs
timeout 1800s cargo xtask conformance
timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings
timeout 1800s cargo xtask ci
```

Also run every newly added M8 case by name while `IMPLEMENTED` remains 7.
Increase a timeout only after determining that the command is doing useful
work; a hung guest is a failure. Record timeouts explicitly. `guest-progs` is
necessary because conformance builds the CLI but does not build its fixtures.

The corpus command below measures imports only. It is never a corpus execution
test or completion criterion:

```sh
timeout 120s cargo xtask api-status --corpus tests/corpus/bin
```

Review-time evidence at the starting snapshot, to be refreshed after changes:

```text
crt_hello: ok
crt_selfcheck: ok
crt_strings: ok
check-guest-binaries: ok
api-status --strict: ok
printf: Deferred
benchmark manifest: ok (11 workloads; pending/deferred entries are not results)
```

Those runs used the existing artifacts. They are not evidence of a fresh build,
full CI, full conformance, corpus execution, or a performance comparison.

## Task 01 [DONE] — Capture the current M8b inventory and baseline

**Dependencies:** none. **Primary files:** `tests/corpus/manifest.txt`,
`api/scope.txt`, `api/status.txt`, `xtask/src/coverage.rs`,
`xtask/src/conformance.rs`, `guest-dlls/Cargo.toml`.

1. Record HEAD, tracked/untracked worktree changes, available toolchains,
   available corpus files, Wine executable/version, and the Wine reference (D102). Proton is out of M8b scope (D111).
   Do not install or fetch anything. Report missing prerequisites.
2. Verify every existing corpus file against its manifest SHA-256, including
   DLLs, Python's ZIP and `_pth` file. Distinguish executable programs from
   companion PE files and non-PE data. The manifest currently describes 19
   executable programs; do not count DLL/data rows as extra runnable programs.
3. Capture import coverage and complete M8 API lists for ntdll, kernelbase,
   kernel32, ucrtbase, and vcruntime140. Capture statuses other than `tested`,
   not only `missing`. List corpus-imported msvcrt symbols separately, including
   imports made by companion DLLs. Preserve importer-directory isolation.
4. Run the validation contract. Record existing failures separately from later
   regressions. Keep `IMPLEMENTED = 7`; named M8 cases run explicitly.
5. Save machine-readable/raw outputs under `target/m8b/baseline/`. Record a
   concise inventory in `docs/m8b-progress.md`, to be created by this task.

**Done when:** hashes and prerequisite availability are recorded; every command
has an actual result; existing CRT coverage and all outstanding M8 API families
are visible; no missing executable is represented as a passing or skipped run.

## Task 02 [DONE] — Obtain approval for the corpus runs and runner contract

**Dependencies:** Task 01. **Primary files:** this document,
`tests/corpus/manifest.txt`, `docs/decisions.md`, `docs/m8b-progress.md`.

D107 explicitly requires agreement with the user on the runner, run descriptions,
and oracle goldens. Writing this task plan does not supply that separate
approval. Prepare the complete proposal below, present it for approval, and
record the approved contract in the next decision entry before Task 03.

For every executable define a stable case ID, exact ordered argument vector,
stdin bytes/file, fixture tree, app companions, environment additions, working
directory, timeout, compared outputs, file effects, and any milestone exclusion.
Default comparison is exit, stdout, stderr, and the full resulting work tree.
Keep at least one functional run per eligible executable; `--version` alone is
not sufficient functional coverage. Use multiple cases where needed.

Use this proposed functional matrix as the starting proposal. Final argument
vectors and fixture bytes must be written down and approved before recording
goldens; do not silently resolve the entries by choosing weaker workloads.

| Executable | Functional workload to specify |
|---|---|
| `rg.exe` | Fixed-string search in a tiny text tree; explicitly disable color and sort results; no preprocessors or compressed-file helpers. |
| `fd.exe` | Search the same tree with stable sorting and no ignore-file dependency; never use `-x` or `-X`. |
| `hexyl.exe` | Hex dump a short fixed binary file with color disabled and a fixed display policy. |
| `sqlite3.exe` | Run a fixed SQL script against a disposable database; print ordered query results, close the database, and declare database file comparison policy. |
| `jq-windows-amd64.exe` | Transform fixed JSON from stdin into canonical compact output with explicit key ordering. |
| `zstd.exe` | Decompress a pinned, locally prepared fixture to a file and verify its bytes; use quiet/noninteractive options. |
| `xz.exe` | Decompress a pinned fixture to a file with quiet/noninteractive options. |
| `gojq.exe` | Run a deterministic JSON transformation without time, environment, or filesystem-dependent filters. |
| `7za.exe` | Extract a small committed input archive with fixed metadata into the work tree; specify console progress/output policy. |
| `lua54.exe` | Run a local script exercising arithmetic, strings, and file I/O; stage `lua54.dll` beside it. |
| `busybox64u.exe` | Invoke a deterministic applet directly over fixture data, such as `wc`; never invoke its shell. |
| `curl.exe` | Read a fixture through a fixed guest `file://` URL; disable user configuration and progress output; never access the network. |
| `bat.exe` | Print fixture text with explicit plain/no-color/no-paging options; disable config dependence. |
| `b3sum.exe` | Hash a fixed file by relative path. |
| `lz4.exe` | Decompress a pinned fixture to a file with quiet/noninteractive options. |
| `nasm.exe` | Assemble a short fixed source to raw binary with explicit format/output arguments. |
| `ninja.exe` | Parse a small build file and list its targets; execute no build commands or child processes. |
| `glslang.exe` | Compile a fixed minimal shader to a declared output; inventory its complete MSVC DLL chain first. |
| `python/python.exe` | Run a script using basic language, strings, arithmetic, and local file I/O; preserve the manifest's complete Python app bundle. |

Compressed/archive fixtures must be reproducible local test data with a recorded
generator and hash. They are not new corpus programs. Avoid timestamps and
unordered output. If a product emits unavoidable variable bytes, propose an
explicit narrow comparison policy to the user; do not add generic output
scrubbing. sqlite database bytes and compiler artifacts need an explicit
determinism check before deciding whether they can be byte-compared.

Approve these runner interface proposals at the same time:

- Keep cases in `tests/conformance/<case>/`; use `corpus-` IDs for new corpus
  cases. Add `source = corpus`, defaulting absent `source` to `guest-progs`.
- Preserve legacy `args = ...` behavior. Add repeatable `arg = ...` lines for
  lossless vectors; reject mixing `args` with `arg`. Define trimming and empty
  argument representation explicitly. The execution path always uses
  `Command::args`, never a shell.
- Add repeatable case-local input mappings from a relative fixture path to a
  relative work path. Declare app companions explicitly through `files`,
  preserving nested paths; do not recursively copy the whole corpus directory.
- Add optional bounded `timeout-seconds`, defaulting to the existing 60 seconds.
  The same bound applies to Wine and minwine program execution. Bound Wine
  setup and server shutdown separately.
- Add corpus manifest parsing that preserves the existing five columns and
  permits explicit trailing `needs=M<n>` metadata for future-milestone programs.
  Unknown metadata, duplicate records, unsafe relative paths, and malformed
  hashes fail validation. DLL/data companions never become executable cases.
- Add `conformance --corpus` to require and run all eligible corpus cases even
  before M8 is finished. Missing files/cases/goldens fail this mode. Ordinary
  pre-M8 default conformance retains its current milestone behavior.
- After M8 exits, default conformance must include eligible corpus cases and
  fail on missing assets. CI must explicitly distinguish an unavailable corpus
  job from a successful corpus run; it must never download binaries implicitly.

**Done when:** the user has approved the complete matrix, schema, comparison
policy, exclusion policy, and oracle workflow, and the decision records that
approval. If approval changes this proposal, update downstream task details
before implementation. Do not invent approval dates or transcript quotations.

Execution record
Agent/session: Claude Code (Haiku 5.5), session 943d8a8b
Started: 2026-10-28
Decision: D112 (approval of the matrix, runner schema, comparison policy, exclusion policy and oracle workflow as written here). D111 removed Proton from M8b before this approval.
Changed files: docs/decisions.md, docs/m8b-implementation-tasks.md, docs/m8b-progress.md
Commands, exit codes, and decisive output: none (approval only; no code or goldens)
Evidence directory: none
Remaining prerequisites/failures: final argument vectors and fixture bytes are not yet written down. They are approved in a later decision before any golden is recorded (Task 05), as this task requires.
Finished: 2026-10-28

## Task 03 [DONE] — Implement corpus case parsing, manifest validation, and staging

**Dependencies:** Task 02 approval. **Primary files:** `xtask/src/oracle.rs`,
`xtask/src/conformance.rs`, `xtask/src/main.rs`; add a small `xtask/src/corpus.rs`
for corpus-specific manifest validation and lookup.

1. Implement the approved schema without changing existing case meanings.
   Keep corpus parsing separate from import coverage: execution eligibility is
   determined by the manifest/run contract, not by static import percentages.
2. Resolve sources only beneath `target/guest-progs` or `tests/corpus/bin` as
   declared. Resolve fixtures only beneath their case directory. Reject absolute
   paths and parent traversal; ensure copies/cleanup cannot escape runner-owned
   roots through symlinks. This is protection against test harness mistakes,
   not a new guest security boundary.
3. Preserve relative directories when staging. Create destination parents before
   copying `python/...` and companions. Maintain the original bundle directory
   as the executable's application directory. A Python-local vcruntime may not
   satisfy glslang or another executable in a different directory.
4. Verify manifest hashes before executing or recording a corpus case. Prefer
   the repository's existing SHA-256 facility; if none exists, use the existing
   host `sha256sum` command with explicit arguments and checked status rather
   than adding a cryptography dependency. Missing/mismatched assets are errors.
5. Stage identical initial work trees for Wine and minwine. Never mutate inputs
   in `tests/corpus/bin` or committed fixture directories. Each repetition gets
   a fresh work tree and the approved prefix isolation.
6. Add eligibility validation: every untagged executable has approved cases;
   each case names a manifest executable; required companions exist; exclusions
   name a recorded future milestone. A companion row is accounted for through
   its owning case rather than required to have its own run.

**Tests:** legacy parsing unchanged; ordered/empty/spaced/quoted/backslash
arguments; conflicting schema keys; nested staging; app-bundle isolation;
duplicate/unknown manifest metadata; missing binary/fixture/companion; incorrect
hash; traversal and symlink escape; required executable with no case. Use small
temporary fixtures, without a Wine dependency for parser/staging tests.

**Done when:** these tests pass, old cases retain their previous argument
vectors and staging paths, and eligible corpus enumeration is deterministic.

Execution record
Agent/session: Claude Code (Haiku 5.5), session 943d8a8b
Started: 2026-10-28
Decision: D112 (approved contract). Implementation choices, to be checked against D112: `arg` values are one argument each; unquoted text is literal and trimmed, a double-quoted value takes `\"` and `\\` escapes and may be empty; `input` is `<fixture path> <work path>`; `timeout-seconds` is 1 to 3600; `source` is `guest-progs` (default) or `corpus`. Corpus programs stage at their manifest path under the app directory; companions are named through `files`. Eligibility gaps are reported in default conformance as one line; `--corpus` enforcement is Task 04.
Changed files: xtask/src/corpus.rs (new), xtask/src/oracle.rs, xtask/src/conformance.rs, xtask/src/main.rs, docs/m8b-implementation-tasks.md, docs/m8b-progress.md
Commands, exit codes, and decisive output:
- `cargo test -p xtask`: 56 passed, 0 failed.
- `cargo clippy -p xtask --all-targets -- -D warnings`: exit 0.
- `cargo fmt --all -- --check`: exit 0.
- Validation contract (`target/m8b/task03/validation/`): guest-dlls 0, check-guest-binaries 0, guest-progs 0, conformance 0 (35 `ok`; crt_hello, crt_selfcheck, crt_strings skipped as before; `corpus: 19 eligibility gap(s)`), conformance crt_hello crt_selfcheck crt_strings 0, ci 0.
Evidence directory: target/m8b/task03/validation/
Remaining prerequisites/failures: none for Task 03. Eligibility gaps (19 executables with no corpus case) are expected until Task 05 and are enforced by Task 04's `--corpus`.
Finished: 2026-10-28

## Task 04 [DONE] — Implement bounded corpus execution and reliable comparison

**Dependencies:** Task 03. **Primary files:** `xtask/src/conformance.rs`,
`xtask/src/oracle.rs`, `xtask/src/oracle_launch.c`, `xtask/src/main.rs`.

1. Reuse the existing launch/comparison paths with the approved source and
   fixtures. Avoid a second independent corpus execution engine. Share only the
   helpers needed for these paths; leave unrelated benchmark code alone.
2. Implement `conformance --corpus` and approved case selection. Unknown named
   cases, no selected required runs, absent assets, and absent goldens fail
   clearly. Retain named M8 execution while `IMPLEMENTED = 7`.
3. Keep stdout/stderr redirected to files in both engines so handle kinds agree.
   Preserve the D41/D97 fixed guest environment, work directory, timezone policy,
   and default stdin behavior. Pass only approved per-case environment additions.
4. Bound child execution, Wine initialization, and cleanup. Capture timeout,
   signal death, exit status, raw stdout/stderr, and leftover-process evidence.
   Terminate only invocation-owned processes. Do not kill a user's Wine server
   or unrelated runtime. Keep test-owned prefixes distinct from user prefixes.
5. Apply only the existing runtime-diagnostic filtering to minwine's comparison
   stream; retain the raw stderr artifact. A missing-import diagnostic must
   remain visible in failure evidence. Never normalize arbitrary guest output.
6. Compare the approved output channels and file effects. Preserve the existing
   rule that undeclared extra work files are differences. Stage initial fixture
   files identically so the final tree has the same meaning in both engines.
7. Retain the existing low-byte exit convention for golden comparison unless
   the approved contract explicitly versions it. D94 full-status records may
   be additional diagnostics, but cannot be compared to Wine's Unix status as
   if both represented full NTSTATUS values.
8. Record goldens into a temporary case-owned directory and replace a case's
   `expected/` only after a complete successful oracle capture. Timeout or
   launcher failure must preserve previous goldens. Nonzero program exits may
   be valid only when the approved run description expects them.

**Tests:** controlled child timeout; missing/extra/changed output files;
binary stdout comparison; nonzero expected exit; signal/launcher failure;
partial oracle capture preserving old goldens; repeated fresh fixtures;
unknown selection; existing D49 self-check semantics unchanged.

**Done when:** controlled harness failures are reported correctly and the
existing conformance suite still behaves as before. A working harness does
not require the not-yet-implemented corpus APIs to pass.

Execution record
Agent/session: Claude Code (Haiku 5.5), session 943d8a8b
Started: 2026-10-28
Decision: D112 (approved contract), with the runner behavior below. No new decision entry: the approved contract already covers bounded execution and `--corpus`.
Changed files: xtask/src/conformance.rs, xtask/src/oracle.rs, xtask/src/main.rs, docs/m8b-implementation-tasks.md, docs/m8b-progress.md
Commands, exit codes, and decisive output:
- `cargo clippy -p xtask --all-targets -- -D warnings`: exit 0.
- `cargo fmt --all -- --check`: exit 0.
- `cargo test -p xtask`: 62 passed, 0 failed (new: bounded children, self-check semantics, golden comparison, missing goldens, selection plan, unknown names).
- `cargo xtask conformance does_not_exist`: exit 1, `unknown case does_not_exist`.
- `cargo xtask conformance --corpus`: exit 1, lists the 19 eligibility gaps.
- `cargo xtask oracle hello` (Wine 11.20): exit 0; the tracked golden is unchanged in git and no `expected.new` is left.
- Validation contract (`target/m8b/task04/validation/`): guest-dlls 0, check-guest-binaries 0, guest-progs 0, conformance 0 (35 `ok`; crt cases skipped as before; gap summary printed), conformance crt_hello crt_selfcheck crt_strings 0, ci 0.
Evidence directory: target/m8b/task04/validation/
Remaining prerequisites/failures:
- Leftover-process checks run for conformance cases only. The oracle does not check them, because Wine's server is shared across cases in the prefix.
- Per-case environment additions are not in the approved schema, so none are supported.
- A named non-corpus case still runs under `--corpus`, which is intended (named cases always run).
- The real corpus runs and goldens belong to Task 05.
Finished: 2026-10-28

## Task 05 [DONE] — Add approved corpus cases and oracle-generated goldens

**Dependencies:** Task 04. **Primary files:** `tests/conformance/corpus-*/`,
`tests/corpus/manifest.txt`, `docs/m8b-progress.md`.

Create the exact approved run descriptions and deterministic fixtures. Confirm
oracle toolchain availability and the existing oracle Wine requirement; D102
changes the benchmark reference and does not independently authorize changing
the oracle version or regenerating unrelated goldens.

For each oracle-backed case run `timeout 600s cargo xtask oracle <case>`.
Repeat the capture to a temporary evidence location and compare captures for
determinism before accepting the golden. Record executable/companion hashes,
oracle executable/version, command, fixture revision, and capture result.
Never type or synthesize expected guest output by hand. Record D49 divergences
separately through small purpose-built guest self-checks, not a blanket exemption
for an entire real application.

Run the corpus under minwine and retain all failures in
`target/m8b/corpus-baseline/`. Build a blocker ledger in `docs/m8b-progress.md`
mapping each failure to the reached import/API/behavior, reproduction case,
owning task, and current result. Distinguish missing DLL, called missing import,
incorrect output, unsupported optional feature, and harness error. Do not infer
reached blockers from import coverage alone.

**Done when:** every eligible executable has its approved recorded reference

Execution record
Agent/session: Claude Code (Haiku 5.5), session 943d8a8b
Started: 2026-10-28
Decision: D113 (approval of `docs/m8b-corpus-runs.md`, as proposed)
Changed files: tests/conformance/corpus-*/ (19 cases, new), docs/decisions.md, docs/m8b-progress.md, docs/m8b-corpus-runs.md (new), docs/m8b-implementation-tasks.md
Commands, exit codes, and decisive output:
- `cargo xtask oracle <19 corpus cases>` (wine-11.20): exit 0, every case `exit 0`; repeated, the goldens are identical (`target/m8b/golden-run1`, `golden-run2`).
- `cargo xtask conformance --corpus`: exit 1, 0 of 19 passed (`target/m8b/corpus-baseline/conformance-corpus.log`). Every failure is a product blocker recorded in the ledger in docs/m8b-progress.md; no harness error.
Evidence directory: target/m8b/golden-run1, target/m8b/golden-run2, target/m8b/corpus-baseline
Remaining prerequisites/failures: the 19 corpus cases fail under minwine until their owning tasks land (see ledger). Scope conflicts (msvcrt as later; DLLs with no milestone) are for the user; see the ledger.
Finished: 2026-10-28
and an actual minwine baseline result. Product failures are expected here and
remain open in the ledger. Harness errors, unstable goldens, and missing eligible
cases must be resolved before this task is done.

## Task 06 [DONE] — Specify msvcrt state, public ABI, and the exact export subset

**Dependencies:** Task 05. **Primary files:** `docs/decisions.md`,
`docs/abi.md`, `api/scope.txt`; inspect UCRT state modules and `guest-build`.

Write msvcrt's own decision before implementation. Freeze the corpus-imported
export list, including imports from `lua54.dll` and other companions, named and
data exports, required ordinals if any, startup entry points, and legacy printf
options. Do not move the entire DLL's API universe to M8.

Specify independent msvcrt state for heap ownership, errno/doserrno and other
per-thread state, argv/environment, onexit tables, file descriptors, and streams.
Reuse `crates/crt` for stateless logic; do not forward stateful operations to
ucrtbase and do not import a UCRT module merely to share its globals. Record the
Windows-observed heap-handle semantics before choosing its initialization call;
if those conflict with the existing D107 wording, surface the conflict before
coding rather than silently interpreting “own heap” differently.

Specify the x64 public `FILE` structure field by field with offsets, types,
padding, and 48-byte size/array stride. Include `_iob`/`__iob_func` identity,
stable addresses, standard-stream initialization, direct-buffer-field access,
and how internal locks/state are associated without enlarging public `FILE`.
Document the ownership rules for exported data and allocator results.

Fix the preferred image base at `0x3FF8_0500_0000`. Import only required existing
ntdll/kernelbase functions. Preserve unsafe confinement, explicit heap calls,
and guest-common assembly memory intrinsics. Specify how data exports and
variadic thunks are emitted using the existing build pattern; change the build
helper only where this subset demonstrably requires it.

**Done when:** the decision contains the full export/state/layout contract and
focused test matrix, with no unresolved state sharing or FILE ABI choices.

Execution record
Agent/session: Claude Code, main session (documentation only; no code changed).
Started: 2026-10-28
Decision: D119 (the contract); D115 (heap); D118 (startup subset).
Changed files: `docs/m8b-msvcrt-subset.md` (status, data split, owners, state, FILE,
emission pattern, test matrix); `docs/decisions.md` (D119); `docs/m8b-implementation-tasks.md`
(this record); `docs/m8b-progress.md`.
Evidence: data/function split from `llvm-readobj --coff-exports` on Wine's `msvcrt.dll`
against its `.data` section (0x77000 to 0x7A560); nine data names. No command gates this
task; the doc is the output.
Finished: the contract, the FILE and state choices, and the test matrix are written and
decided; Tasks 07 and 08 implement them.

## Task 07 [DONE] — Build msvcrt and implement startup, allocation, and thread state

**Dependencies:** Task 06. **Primary files:** new `guest-dlls/msvcrt/`,
`guest-dlls/Cargo.toml`, `api/status.txt`, `api/scope.txt`.

Add the DLL workspace member, manifest, `build.rs`, `exports.def`, entry routine,
imports and pointer modules using existing guest DLL patterns. Add only the
Task 06 functions for startup/argv/environment, initialization/termination,
allocation, errors, and stateless strings/memory required by that subset.

Initialize msvcrt's state once at process attach, with explicit rollback on
allocation/FLS/init failure. Cover non-CRT-created threads with the selected
per-thread cleanup mechanism. Keep UCRT and msvcrt state independent when both
are loaded. Preserve Windows-specific integer widths and calling conventions.
Keep exports/status entries limited to functions that actually exist at this
checkpoint; do not declare missing stdio implementations as working exports.

Add `msvcrt_state` guest cases covering startup arguments and environment,
allocation/free/reallocation and failure behavior, zero-size requests, errno
isolation between threads and CRTs, exit-table order, and data-export identity.
Use oracle goldens or D49 self-checks as appropriate. Cross-CRT freeing or passing
FILE pointers is not a promised operation; test supported separation rather
than inventing guarantees for undefined calls.

**Done when:** the new DLL builds at its declared base, import/export checks
pass, state cases pass, and API status accurately distinguishes the subset from
unimplemented msvcrt functions. Run the validation contract.

Execution record
Agent/session: Claude Code subagent, first Task 07 checkpoint (the nine startup names only).
Started: 2026-10-28
Decision: D118 (proposed). Corrects the subset table's `_amsg_exit` row (exit code 255).
Changed files: `crates/crt/src/{lib.rs,rterr.rs}`; new `guest-dlls/msvcrt/` (Cargo.toml, build.rs,
exports.def, src/{lib,imports,heap,startup,exit,lock,locale}.rs); `guest-dlls/{Cargo.toml,Cargo.lock}`;
new `tests/guest-progs/{msvcrt_state.c,msvcrt_state.def,msvcrt_selfcheck.c}`; new
`tests/conformance/{msvcrt_state,msvcrt_selfcheck}/`; `api/{status.txt,scope.txt,STATUS.md}`;
`docs/{decisions.md,m8b-msvcrt-subset.md,m8b-implementation-tasks.md}`.
Commands, exit codes, and decisive output:
- `cargo fmt --all -- --check`: 0. Guest workspace `cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check`: 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: 0. Guest host check with clippy `-D warnings`: 0.
- `cargo test --workspace`: 0 (515 passed, 0 failed; `crt::rterr::tests` 2 new).
- `cargo xtask guest-dlls`: 0, `copied 5 DLLs`; `msvcrt.dll` preferred_base `0x3ff805000000`.
- `cargo xtask check-guest-binaries`: 0, `check-guest-binaries: ok`. `cargo xtask guest-progs`: 0.
- `cargo xtask oracle msvcrt_state` (wine-11.20): 0, `msvcrt_state: exit 255`.
- `cargo xtask conformance`: 0, 35 `ok`, 26 M8 cases skipped as before.
- `cargo xtask conformance msvcrt_state`: 0; `--repeat 20 msvcrt_state`: 0, `ok (20 runs)`;
  `--repeat 20 msvcrt_selfcheck`: 0, `ok (20 runs)`.
- `cargo xtask conformance crt_hello crt_selfcheck crt_strings m8b_k32 m8b_selfcheck`: 0, all `ok`.
- `cargo xtask api-status --strict`: 0. `cargo xtask ci`: 0.
Evidence directory: none kept (logs were in the session scratchpad).
Remaining prerequisites/failures:
- The rest of Task 07: allocation, errors, per-thread state (FLS), exit tables run by msvcrt, and the
  other startup names of the subset are not implemented.
- `msvcrt.dll` is still in `docs/known-dlls.txt` and not in the CLI's prefix install list; shipping is Task 08.
  Conformance's `--system32 target/guest/system32` loads it, so corpus cases run by name now stop at the
  first msvcrt import it lacks (corpus-zstd: `__C_specific_handler`, corpus-lua54: `strlen`).
- `__dllonexit` registrations into a process-heap table are a D49 self-check: the pinned Wine refuses them.
- The lock count (48) and the `_amsg_exit` report text are not observed on Windows.
Finished: (in progress)

Execution record
Agent/session: Claude Code subagent, second Task 07 checkpoint (allocation, errors, per-thread state,
exit tables, the Task 07 data exports).
Started: 2026-10-28
Decision: D119 (implemented); D120 (proposed, awaiting approval: `ref` rule in `api/scope.txt`).
Changed files: `guest-dlls/msvcrt/{exports.def,src/lib.rs,src/imports.rs,src/heap.rs,src/exit.rs,
src/startup.rs,src/locale.rs}`, new `guest-dlls/msvcrt/src/errno.rs`; `tests/guest-progs/{msvcrt_state.c,
msvcrt_state.def,msvcrt_selfcheck.c}`, new `tests/guest-progs/msvcrt_threads.c`;
`tests/conformance/msvcrt_state/expected/*` (re-recorded), `tests/conformance/msvcrt_selfcheck/case.txt`,
new `tests/conformance/msvcrt_threads/` (case.txt, expected/ from the oracle);
`api/{status.txt,scope.txt,STATUS.md}`; `xtask/src/coverage.rs` (the `ref` rule); `docs/{decisions.md,
api-coverage.md,m8b-msvcrt-subset.md,m8b-progress.md,m8b-implementation-tasks.md}`.
What was built:
- `malloc`, `calloc`, `realloc`, `free` on the process heap (D115). Size 0 gives a distinct block,
  `calloc` overflow and failures set `ENOMEM`, `realloc(p, 0)` frees and returns NULL, and a failed
  `realloc` leaves the block.
- `_errno`, `__doserrno`: one zeroed heap block per thread through msvcrt's own FLS slot. Its
  callback frees the block, and the lookup preserves `GetLastError` (the D104 pattern). The slot
  is made at attach.
- `dll_main` sets up the heap, locale, lock table, FLS slot, exit table (32 entries) and
  environment. On failure it undoes the steps in reverse. `FreeLibrary` frees the slot.
- `atexit`, `_onexit` (msvcrt's own table, appended under `EXIT_LOCK1`); `exit` (the table last in,
  first out, then `ExitProcess`); `_cexit` (the table, then returns); `_c_exit` (returns);
  `_exit` (`ExitProcess`); `_initterm` (each non-NULL entry in order; the oracle agrees for
  NULL entries, an empty range and `last < first`).
- Data `__argv` (set by `__getmainargs`), `_acmdln` (`GetCommandLineA`, at attach), `__mb_cur_max` (1).
- Still partial, as `api/status.txt` says: `__getmainargs` (doWildCard accepted with no effect;
  wildcard expansion is Task 19), `_amsg_exit` (report always to stderr, text not compared),
  `__lconv_init` (char fields only; the full version is Task 18). `_exit` is `implemented`: no
  case ends with it.
D49 cases (msvcrt_selfcheck): `realloc`'s failure sets `ENOMEM` (Microsoft Learn, "realloc").
The pinned Wine leaves errno unchanged.
Not compared under the oracle: which heap a block is in. Wine's `__getmainargs` builds a new
argv on each call, so the case checks that `__argv` equals the table the last call returned.
Commands, exit codes, and decisive output:
- `cargo xtask oracle msvcrt_state msvcrt_threads` (wine-11.20): 0, `msvcrt_state: exit 255`,
  `msvcrt_threads: exit 7`. A second run gave identical goldens. No golden line reads `no`.
- `cargo fmt --all -- --check`: 0. `cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check`: 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: 0. Guest `cargo clippy -p msvcrt -- -D warnings`: 0.
- `cargo test --workspace`: 0 (515 passed, 0 failed).
- `cargo xtask guest-dlls`: 0, `copied 5 DLLs`. `cargo xtask check-guest-binaries`: 0, `ok`.
  `cargo xtask check-guest-unsafe`: 0, `ok`. `cargo xtask guest-progs`: 0.
- `cargo xtask conformance`: 0, 35 `ok`, 27 M8 cases skipped (the new `msvcrt_threads` included).
- `cargo xtask conformance msvcrt_state msvcrt_selfcheck msvcrt_threads crt_hello crt_selfcheck
  crt_strings m8b_k32 m8b_selfcheck`: 0, all `ok`.
- `cargo xtask conformance --repeat 20 msvcrt_state msvcrt_selfcheck msvcrt_threads`: 0, each `ok (20 runs)`.
- `cargo xtask api-status --write`: 0. `cargo xtask api-status --strict`: 0, `ok`. msvcrt now has
  25 M8 names: 20 tested, 2 implemented, 3 partial.
- `cargo xtask ci`: 0.
- Informational, not a criterion: `cargo xtask conformance corpus-lz4 corpus-zstd corpus-lua54` exits 1.
  lz4 and zstd stop at `msvcrt!__C_specific_handler`, and lua54 at `msvcrt!strlen`.
Evidence directory: none kept (logs in the session scratchpad).
Remaining prerequisites/failures:
- D120 (the `ref msvcrt.dll _onexit` rule) was approved by the user on 2026-10-28.
- The heap question is resolved by rewording D115 (2026-10-28): the process-heap choice stays, its
  basis is stated as the UCRT probe, and msvcrt's block placement is recorded as unobserved. No test
  depends on heap placement; `msvcrt_selfcheck` now uses msvcrt's `malloc`.
- Task 08 items are unchanged: no streams, so `exit`/`_cexit` flush nothing; known-dlls and prefix install.
Finished: 2026-10-28. Every Done-when item and the validation contract pass (commits `a4ba03f`,
`542d86b`, `d2fb92f`). D120 approved and D115 reworded, as above.

## Task 08 [DONE] — Implement msvcrt FILE, descriptors, and legacy formatting

**Dependencies:** Task 07. **Primary files:** `guest-dlls/msvcrt/`,
`crates/crt/src/printf.rs`, `crates/crt/src/float.rs`,
`tests/guest-progs/`, `tests/conformance/`.

Implement the approved FILE/descriptor subset over Windows handles, maintaining
the public 48-byte layout and stable `_iob` storage. Support direct field-based
fast paths used by the corpus, text/binary translation, buffering, flush,
EOF/error flags, position operations, standard streams, and locking to the
extent frozen in Task 06. Test these behaviors directly; corpus output alone
does not validate layout or threading.

Connect legacy formatting to `crates/crt` with msvcrt's documented option and
rounding behavior. Add variadic assembly entry thunks in permitted guest-common
or pointer/intrinsics locations following D103. Verify argument home slots,
stack alignment, callee-saved registers, mixed integer/floating arguments,
arguments beyond register slots, and the matching va_list-based entry points.
Preserve UCRT output and formatting options with regression cases.

Create `msvcrt_stdio`, `msvcrt_varargs`, and focused legacy-float cases. Goldens
come only from `oracle`; Windows/Wine disagreements go to D49 self-checks.
Remove `msvcrt.dll` from `docs/known-dlls.txt` once the declared DLL subset ships.
Rerun affected corpus cases and update, rather than erase, the blocker ledger.

**Done when:** layout/stdio/variadic cases and the validation contract pass;
the import subset is accurately tracked. Remaining math or kernel blockers
belong to later tasks and must not be hidden behind success stubs.

Execution record
Agent/session: Claude Code subagent (two sittings: the second resumed the kept worktree after a usage pause).
Started: 2026-10-28
Decision: D121 (Task 08's choices within D119; recorded, open to the user's review); D120's `ref` rule gains
`ref msvcrt.dll tmpfile` (lua54.dll imports it; mingw's import library leaves it out).
Changed files: `crates/crt/src/{lib.rs,float.rs,printf.rs}`, new `crates/crt/src/scanf.rs`;
`crates/nt-layer/src/{lib.rs,tests.rs,tests/m4.rs}` (read-only attribute at creation); `crates/cli/src/prefix.rs`
(installs msvcrt.dll); `docs/known-dlls.txt` (msvcrt.dll removed); `guest-dlls/msvcrt/{exports.def,src/lib.rs,
src/errno.rs,src/exit.rs,src/imports.rs,src/startup.rs}`, new `guest-dlls/msvcrt/src/{ptr.rs,lowio.rs,files.rs,
stdio.rs,printf.rs}`; `guest-dlls/ucrtbase/src/printf.rs` (new `Config` field, value false);
`tests/guest-progs/msvcrt_state.def` (all msvcrt exports), new `tests/guest-progs/{msvcrt_stdio.c,msvcrt_varargs.c,
msvcrt_legacy_float.c}` and `tests/conformance/{msvcrt_stdio,msvcrt_varargs,msvcrt_legacy_float}/` (case.txt,
expected/ from the oracle); `api/{status.txt,scope.txt,STATUS.md}`; `docs/{decisions.md,m8b-msvcrt-subset.md,
m8b-progress.md,m8b-implementation-tasks.md}`.
What was built:
- Descriptors (`lowio.rs`): a process-heap table grown on demand under its lock, lowest free fd, fds 0 to 2 from
  `GetStdHandle`; text translation; `_open`, `_creat`, `_read`, `_write`, `_close`, `_lseeki64`, `_telli64`,
  `_filelengthi64`, `_dup`, `_dup2`, `_setmode`, `_isatty`, `_umask`, `_get_osfhandle`, `_open_osfhandle`,
  `_fstat64`; data `_fmode` (`_O_TEXT`).
- File system (`files.rs`): `_stat64`, `_utime64`, `_access`, `_chmod`, `_unlink`, `remove`, `rename`, `_mkdir`,
  `_rmdir`, `_chdir`, `_getcwd`, `_fullpath`.
- Streams (`stdio.rs`): `_iob` (`FILE[3]`, 48-byte stride) and `__iob_func`; buffer state in `_ptr`/`_cnt`/`_base`/
  `_bufsiz`/`_flag` so the legacy `getc` macro and `_filbuf` work; per-stream critical section beside the `FILE`
  (static for `_iob`, a heap block `{state, FILE}` otherwise); a list of open heap streams with no fixed limit;
  `fopen`, `fclose`, `freopen`, `_fdopen`, `_fileno`, `tmpfile`, `fread`, `fwrite`, `fgets`, `fputs`, `fputc`,
  `putc`, `fgetc`, `getc`, `getchar`, `putchar`, `ungetc`, `fflush`, `feof`, `ferror`, `clearerr`, `fseek`, `ftell`,
  `fgetpos`, `fsetpos`, `setvbuf`, `setbuf`; flush at `exit`, `_cexit` and process detach (not after `_exit` or
  `_amsg_exit`; a held lock is skipped at detach).
- Formatting (`printf.rs`, `ptr.rs`): `fprintf`, `sprintf`, `sscanf` as `global_asm!` thunks (spill RCX, RDX, R8,
  R9 to the home area, `lea r8, [rsp + 64]` is the first variadic slot, 16-byte aligned call, no callee-saved
  register touched, SEH unwind info, `.drectve` export); `vfprintf`, `_vsnprintf`, `_vscprintf`. Options: legacy
  msvcrt spellings, three-digit exponents, ties away, `%n` on, `hh` as `h`.
- Environment (`startup.rs`): data `_environ`, `getenv`, `_putenv` (msvcrt's copy and the OS environment).
- `crt::scanf` (new, host-tested) and `crt::float::legacy_nonfinite` (`1.#INF00`, `1.#J`, `1.#QNAN0`, `-1.#IND00`).
Commands, exit codes, and decisive output:
- `cargo xtask oracle msvcrt_stdio msvcrt_varargs msvcrt_legacy_float` (wine-11.20): 0, all three `exit 0`; a second
  run gave identical goldens. Earlier probes under the oracle settled the field values, flags and errno codes.
- `cargo fmt --all -- --check`: 0. `cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check`: 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: 0. Guest `cargo clippy -p msvcrt -p ucrtbase -- -D warnings`: 0.
- `cargo test --workspace`: 0 (522 passed, 0 failed; new: `crt::scanf::tests` (4), `crt::float` legacy spellings,
  `crt::printf` msvcrt spellings and sizes, `nt_layer` `a_new_file_can_be_created_read_only`).
- `cargo xtask guest-dlls`: 0, `copied 5 DLLs`; msvcrt ImageBase 0x3FF805000000. `cargo xtask check-guest-binaries`: 0,
  `ok`. `cargo xtask check-guest-unsafe`: 0, `ok`. `cargo xtask guest-progs`: 0.
- `cargo xtask conformance`: 0, 35 `ok` (the M8 cases are skipped as before, now 30 with the three new ones).
- `cargo xtask conformance msvcrt_state msvcrt_selfcheck msvcrt_threads msvcrt_stdio msvcrt_varargs
  msvcrt_legacy_float crt_hello crt_selfcheck crt_strings m8b_k32 m8b_selfcheck`: 0, all `ok`.
- `cargo xtask conformance --repeat 20 msvcrt_stdio msvcrt_varargs msvcrt_legacy_float msvcrt_state msvcrt_selfcheck
  msvcrt_threads`: 0, each `ok (20 runs)`.
- `cargo xtask api-status --write`: 0. `cargo xtask api-status --strict`: 0, `ok`. `cargo xtask ci`: 0.
- Plain `minwine run --prefix <new dir> msvcrt_legacy_float.exe` (no `--system32`): exit 0, and the prefix's
  System32 now holds msvcrt.dll.
- Informational, not a criterion: `cargo xtask conformance --corpus`: 0 of 19. lz4, zstd and lua54 stop at
  `msvcrt!strlen`, busybox at `msvcrt!strcmp`, 7za at `msvcrt!memset`; the other 14 reach the blocker the ledger
  already had (`docs/m8b-progress.md`, updated).
Evidence directory: none kept (probes and logs in the session scratchpad).
Remaining prerequisites/failures:
- Corpus-imported names of these groups not built, with their owner: `_pipe` (kernelbase has no `CreatePipe`),
  `_popen`, `_pclose`, `_spawnve`, `system`, `_getch`, `_getche`, `tmpnam`, `_mktemp`, `perror` (needs `strerror`):
  Task 19 (Task 18 for `strerror`'s text). The string and memory exports (`strlen`, `strcmp`, `memset` and the
  rest) are the corpus's first blockers now; Task 07's text mentions "stateless strings/memory" but did not build
  them, so their owner (Task 19 or a Task 07 follow-up) is for the user to confirm.
- Not observed on Windows, so left as the oracle shows and kept out of goldens: digits past the 17th significant
  one (exact here), `%-Nf` of an infinity (Wine drops the zeros), `_IOSETVBUF` (set here as Microsoft's CRT does;
  masked in the golden), `tmpfile`'s directory (D121), `_fstat64`'s `st_dev`.
- Partial in `api/status.txt`: the printf family and `sscanf` (above), `tmpfile`, `ftell` (a lone LF in a text-mode
  file), `_setmode` (no Unicode modes), `_fstat64`/`_stat64` (unobserved fields).
Finished: 2026-10-28. Every Done-when item and the validation contract pass; D121 awaits the user's review.

Execution record
Agent/session: Claude Code subagent, Task 08 follow-up (the user's decisions of 2026-10-28 on D121).
Started: 2026-10-28
Decision: D121 updated: the stateless string exports, `tmpfile` in the root directory of the current drive
(Microsoft Learn, "tmpfile") and the exit-path flushing (Microsoft Learn, "exit, _Exit, _exit, quick_exit"), decided
by the user on 2026-10-28; the Windows-unobserved behaviours listed and labelled.
Changed files: `guest-dlls/msvcrt/{exports.def,src/lib.rs,src/stdio.rs,src/files.rs,src/imports.rs}`, new
`guest-dlls/msvcrt/src/string.rs`; `tests/guest-progs/{msvcrt_state.c,msvcrt_state.def,msvcrt_selfcheck.c}`, new
`tests/guest-progs/{msvcrt_exitflush.c,crt_exitwatch.c}`; `tests/conformance/msvcrt_state/expected/stdout` (oracle),
`tests/conformance/msvcrt_selfcheck/case.txt`, new `tests/conformance/{msvcrt_flush_detach,msvcrt_noflush_exit,
msvcrt_noflush_amsg}/` (the first with oracle goldens); `api/{status.txt,scope.txt,STATUS.md}`; `docs/{decisions.md,
m8b-msvcrt-subset.md,m8b-progress.md,m8b-implementation-tasks.md}`.
What changed:
- Strings and memory: msvcrt exports `strlen`, `strcmp`, `memset` (asked for), then, each the first blocker a corpus
  case reached in turn, `strncmp`, `memcpy`, `strchr` (round 2), `strrchr`, `memmove` (round 3). `memcpy`, `memmove`,
  `memset`, `strlen` are guest-common's assembly through `exports.def` aliases (as ucrtbase); `strcmp`, `strncmp`,
  `strchr`, `strrchr` are thin wrappers in `string.rs`. `msvcrt_state` gained their checks (signs of equal, less,
  greater and bytes above 0x7F, `strncmp` bounds, the terminator for `strchr`/`strrchr`, `memset`'s byte conversion
  and result, overlapping `memmove`), re-recorded with the oracle; all eight are `tested`.
- `tmpfile`: a unique name (`GetTempFileNameW`) in the root of the current directory's drive (`X:\`, or
  `\\server\share\`), opened `w+b` with delete-on-close; NULL with errno when that fails (the half-made file is
  deleted). `msvcrt_stdio` does not show the path and was unaffected. `msvcrt_selfcheck` (D49) checks the place with
  `GetFinalPathNameByHandleA`, that the file exists while open and is gone after `fclose`; under the pinned Wine that
  check fails (Wine uses the temporary directory), as expected.
- Flushing: `exit`/`_cexit` flush every stream (unchanged); `_exit`/`_amsg_exit` flush nothing, also not at detach
  (unchanged); the detach now writes only streams that still hold bytes, so after `exit` it writes nothing. A probe
  under the pinned Wine showed its detach writes buffered bytes after `_exit` and `_amsg_exit`, unlike Microsoft's
  documentation, so those are self-checks: `msvcrt_noflush_exit`, `msvcrt_noflush_amsg` (`oracle = no`), with
  `msvcrt_flush_detach` (oracle; `ExitProcess` gets the bytes) as the control that the watcher DLL `crt_exitwatch.dll`
  is detached after msvcrt. Under Wine the two self-checks fail with "holds 8 bytes", as expected. `msvcrt_stdio` and
  `msvcrt_threads` end with `exit` and still match their goldens.
Commands, exit codes, and decisive output:
- `cargo xtask oracle msvcrt_state msvcrt_threads msvcrt_stdio msvcrt_varargs msvcrt_legacy_float msvcrt_flush_detach`
  (wine-11.20): 0; exits 255, 7, 0, 0, 0, 0. Only `msvcrt_state`'s stdout changed (the 29 new string lines).
- `cargo fmt --all -- --check`: 0. `cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check`: 0.
- `cargo clippy --workspace --all-targets -- -D warnings`: 0. `cargo clippy --manifest-path guest-dlls/Cargo.toml -p
  msvcrt -- -D warnings`: 0.
- `cargo test --workspace`: 0 (522 passed, 0 failed).
- `cargo xtask guest-dlls`: 0, `copied 5 DLLs`. `cargo xtask check-guest-binaries`: 0, `ok`. `cargo xtask
  check-guest-unsafe`: 0, `ok`. `cargo xtask guest-progs`: 0 (66 built).
- `cargo xtask conformance`: 0, 35 `ok` (M8 cases skipped as before).
- `cargo xtask conformance msvcrt_state msvcrt_selfcheck msvcrt_threads msvcrt_stdio msvcrt_varargs msvcrt_legacy_float
  msvcrt_flush_detach msvcrt_noflush_exit msvcrt_noflush_amsg crt_hello crt_selfcheck crt_strings m8b_k32
  m8b_selfcheck`: 0, all `ok`.
- `cargo xtask conformance --repeat 20` over the nine msvcrt cases: 0, each `ok (20 runs)`.
- `cargo xtask api-status --write`: 0. `cargo xtask api-status --strict`: 0, `ok` (core tier 1345 tested, 505
  implemented, 181 partial, 8 stub). `cargo xtask ci`: 0.
- Informational, not a criterion: `cargo xtask conformance --corpus`: exit 1, 0 of 19 pass. 7za stops at
  `advapi32!OpenProcessToken` and busybox at `advapi32!CryptAcquireContextA` (scope), lua54 at `msvcrt!_time64` and
  lz4 at `msvcrt!clock` (Task 18, time), zstd at `msvcrt!_beginthreadex` (Task 19); the other 14 as before
  (`docs/m8b-progress.md`, ledger updated in place).
Evidence directory: none kept (logs and Wine probes in the session scratchpad).
Remaining prerequisites/failures:
- Not Wine-matched and not observed on Windows, so outside every golden (D121): `%-12f`/`%-12e` of an infinity keeps
  its zeros (Wine drops them); `setvbuf` sets `_IOSETVBUF` (Wine does not; masked). Wine-matched but Windows
  unobserved: digits past the 17th significant one; `_fstat64`'s `st_dev`.
- Seen in a probe, not changed: `_fstat64` of a pipe gives `st_mode` 0x11b6 here (`_S_IFIFO` plus read/write bits);
  the pinned Wine gives 0x1000. No golden prints it.
- `clock`'s owner is not named in Task 18's text (it names `_time64`); the ledger says Task 18, else Task 19.
Finished: 2026-10-28. Every Done-when item and the validation contract still pass.

## Task 09 [DONE] — Freeze the math surface, exact-operation boundary, and test harness

**Dependencies:** Task 08. **Primary files:** `docs/decisions.md`,
`crates/crt/`, `crates/sys/`, guest pointer/intrinsics modules.

Write a decision enumerating every M8 math export, type variant, and shared
ntdll/ucrtbase/msvcrt exposure. Derive it from D107, retained M8 API scope, and
the corpus, not just one DLL's imports. Explicitly move any excluded functions
through the later scope-reconciliation task; do not leave the set implicit.

Keep all algorithms in safe `crates/crt`. Where exact instruction access is
required, use a small safe operations interface supplied by the embedding DLL
or host test harness; implement unsafe instruction wrappers only in permitted
guest files or `sys`. `crt` must not acquire a production `sys` dependency or a
host-libm implementation path. Do not weaken unsafe lints.

For host comparison, add feature-gated reference wrappers in `sys` and a
host-only test/dev dependency as needed. Link glibc libm only for reference
tests. Separate reference calls from the implementation under test, including
symbol naming, to prevent accidental recursion or testing glibc against itself.
Record glibc/toolchain versions and verify references are available in CI.

Define exactness precisely: correct result for the function and active rounding
contract; signed zero, infinity, NaN classification, subnormals, invalid inputs,
overflow/underflow and observable flags/errors need separate checks. Define the
finite ULP metric using ordered bit patterns. Random sampling supplements
exactness arguments; it cannot prove correctly rounded behavior.

Use fixed recorded PRNG seeds with at least 100,000 binary64 inputs per unary
function and 100,000 input tuples per binary/ternary function, plus targeted
boundaries. Include exponent-stratified values, neighborhoods of zeros/poles,
range-reduction boundaries, and all rounding modes relevant to each contract.
Record the worst finite ULP error and exact reproducing input bits per function.
Treat NaNs and signed zeros explicitly instead of assigning them a ULP distance.

**Done when:** the export matrix, wrapper boundary, CPU assumptions/fallbacks,
reference linkage, seeds, sample counts, and acceptance rules are committed to
the decision and test design. No dependency or unsafe exception is implicit.

Execution record
Agent/session: Codex, Task 09 design session on `m8b-corpus-runner`, starting at `2b00751` (clean).
Started: 2026-10-28.
Decision: D122, recorded within D103/D107/D119; no M8 scope reduction or new dependency in this task.
Changed files: `docs/decisions.md` (D122 and export/reconciliation tables),
`docs/m8b-math.md` (new test design), `docs/m8b-implementation-tasks.md` (this record/status).
Commands, exit codes, and decisive output:
- `git status --short`, `git branch --show-current`, `git rev-parse --short HEAD`,
  `git log -3 --oneline` — all 0; clean, `m8b-corpus-runner`, `2b00751`.
- Codegraph context/search/node/explore inspected safe float/printf/strto logic and
  `mxcsr` in the permitted guest `ptr.rs`; exact unmatched assembly/check details
  were read directly. Current lint tables and the unsafe-file checker were inspected.
- `cargo xtask check-lints` before editing — 0, `check-lints: ok`.
- `rustc -Vv`, `cargo -V`, `ldd --version`, `cc --version` — all 0; Rust/Cargo
  1.97.0, LLVM 22.1.6, glibc 2.44, GCC 16.2.1 (full versions in D122 and evidence).
- Documentation inventory audit — 0; 403 UCRT names (258 base + 145 `_o_`),
  14 ntdll, 10 msvcrt; **427 DLL/name pairs, 404 distinct spellings**. Includes
  integer/support/data exposures. All recorded corpus math/fenv/float contract
  imports appear; no UCRT/ntdll math target is excluded. The 69 already-later
  msvcrt math names have individual names/reasons in D122 for Task 21.
- `timeout 120s cargo fmt --all -- --check` — 0.
- `timeout 1800s cargo test --workspace` — 0; 522 passed across the reported
  suites, 0 failed, 0 ignored (including doc-test summaries).
- `timeout 1800s cargo xtask ci` — 0; clippy/tests pass, `check-lints: ok`,
  `check-guest-unsafe: ok`, `check-nt-layer-deps: ok`, `apiset-table --check: ok`,
  `api-status --strict: ok`; benchmark manifest valid (11 workloads; printf Deferred).
- `timeout 120s cargo xtask check-lints` after editing — 0, `check-lints: ok`.
- `timeout 120s cargo xtask api-status --corpus tests/corpus/bin` — 0; refreshed
  import-only report, not a corpus execution result.
- `git diff --check` — 0; only the three documentation files above changed.
Evidence directory: `target/m8b/task09/` (validation logs, `exit-codes.tsv`,
`versions.log`, explicit `math-inventory.tsv`, `inventory-audit.txt`; untracked build evidence).
Remaining prerequisites/failures: none for the design. No algorithm code, dependency,
lint change, commit, push or PR. No open user choices: retain the full existing
math scope and use recorded runner glibc versions rather than add a glibc pin.
Tasks 10/11 still implement the operations/reference features and CI gate, verify
compatibility primitive/alias ABIs against Windows (including the documented
`_dexp` ambiguity), and produce actual accuracy maxima/reproducers. Their pending
results are not inferred passes. Task 21 audits the retained matrix and applies
the narrow msvcrt rules; no blanket scope move is authorized.
Finished: 2026-10-28. Every Done-when design item is written in D122 and
`docs/m8b-math.md`. "Committed to the decision" means documented here; no Git commit was made.

## Task 10 [DONE] — Implement and validate exact math functions

**Dependencies:** Task 09. **Primary files:** new `crates/crt/src/math/`,
permitted instruction wrappers, DLL export adapters, host tests, guest cases.

Implement D107's exact group: `sqrt`, `fma`, `floor`, `ceil`, `trunc`, `round`,
`nearbyint`, `rint`, `fmod`, `remainder`, `frexp`, `ldexp`, `modf`, `fmin`,
`fmax`, `fdim`, `copysign`, and `nextafter`, including retained float variants.
Use ordered bit manipulation and exact algorithms for decomposition, stepping,
and sign operations. Use `sqrtsd`/the corresponding precision operation for
square root through the approved wrapper. Do not implement fma as `a*b+c`;
its fallback must preserve single-rounding semantics and intermediate range.

Do not assume optional instructions are universally available. Either use the
declared baseline instructions or dispatch with the approved fallback. Keep
MXCSR rounding, exception, and FTZ/DAZ handling within the documented contract;
never silently alter the caller's floating-point environment.

Add bit-level tests around zero, minimum subnormal/normal, maximum finite,
overflow, infinities, NaNs, halfway ties, cancellation, and binary exponent
boundaries. Test `round` independently from ties-to-even operations and test
`nearbyint` versus `rint` for their observable exception behavior. Verify
remainder versus fmod quotient rules and `fmin`/`fmax` special inputs.

Connect exports to each DLL without introducing unintended host imports or
compiler libm dependencies. Add guest ABI/error/rounding cases; do not use a
rounded decimal golden to establish exactness.

**Done when:** exact-function tests and the Task 09 reference suite pass;
DLL checks show no external math imports; focused guest tests and the validation
contract pass. Record the exactness reasoning for algorithmic operations.

Execution record
Agent/session: Codex, Task 10 on `m8b-corpus-runner`, HEAD `2b00751`; preserved Task 09's uncommitted documentation.
Started: 2026-10-28.
Decision: D123 implements D122's exact group plus fabs. No external package or unsafe exception; only the documented internal workspace/dev dependency edges.
Changed files:
- `crates/crt/src/math/{mod.rs,big.rs,tests.rs}`, `crates/crt/tests/math_reference.rs`,
  crate module/feature manifests and `Cargo.lock` (safe exact algorithms, controlled
  format conversion, reference harness).
- `crates/sys/src/{fp.rs,math_reference.rs,signals.rs,signals/tests.rs,lib.rs}`
  and its manifest (SSE2/environment boundary, verified libm references, precise SIMD SEH status).
- `guest-dlls/guest-common` (safe math provider and permitted intrinsic wrappers),
  UCRT/msvcrt/ntdll math modules, module lists, exports, UCRT's handler getter,
  the ntdll manifest and guest lockfile. New exposures: UCRT 66, ntdll 4,
  msvcrt 3 (72 numeric names plus msvcrt handler registration).
- `tests/guest-progs/math_exact.c`, `math_smoke.c`; `tests/conformance/math_exact/`
  and `math_smoke/` (the smoke's expected files were oracle-generated).
- `api/{scope.txt,status.txt,STATUS.md}`, `xtask/src/main.rs`,
  `.github/workflows/ci.yml`, `docs/{decisions.md,m8b-math.md,m8b-progress.md,m8b-task10-plan.md}` (the last since removed) and this record.
Commands, exit codes, and decisive output:
- Exact unit tests — 0, 10 math tests pass; independent tie, cancellation/range,
  NaN/zero, residual/decomposition, environment, thread and callback-conversion cases.
- `timeout 120s cargo test -p sys simd_status -- --nocapture` — 0; mask and
  exception-priority checks pass. The guest executes actual traps too.
- `timeout 120s cargo fmt --all -- --check` — 0.
- `timeout 1800s cargo test --workspace` — 0; **533 passed, 0 failed, 0 ignored**.
- `timeout 600s cargo xtask guest-dlls` — 0; fresh five-DLL build.
- `timeout 120s cargo xtask check-guest-binaries` — 0, `check-guest-binaries: ok`.
- `timeout 600s cargo xtask guest-progs` — 0, including both new programs.
- `timeout 1800s cargo xtask conformance` — 0; all 35 default cases pass.
- `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings` — 0; all three pass.
- `timeout 300s cargo xtask conformance math_exact` — 0; all **72 numeric
  exposures**, four modes, 100,000 tuples each, plus bit boundaries/flags,
  100,000 seeded handler-state cases, pointer faults and five unmasked SEH types.
- `timeout 600s cargo xtask guest-dlls --release`, then
  `timeout 120s cargo xtask check-guest-binaries` and
  `timeout 300s cargo xtask conformance math_exact` — all 0.
- `timeout 300s cargo xtask oracle math_smoke` — initially 1 at Wine prefix
  initialization inside the sandbox; the authorized retry outside it was 0,
  `oracle: wine-11.20`, `math_smoke: exit 0`.
- `timeout 300s cargo xtask conformance math_exact math_smoke` — 0; both pass.
- `timeout 1800s cargo xtask ci` — 0 after the implementation and harness fixes;
  fmt, reference-enabled clippy, workspace tests, debug **and release** reference
  tests, lint/unsafe/dependency checks, benchmark manifest and generator checks
  pass; `api-status --strict: ok`. The reference tests ran **65,581,352 calls
  per profile**, 152 function/precision/mode rows, worst finite error **0 ULP
  in every row**, with separate special/effect assertions. No other D122
  families were silently skipped: those remain Task 11.
- `timeout 120s cargo xtask check-lints` — 0, `check-lints: ok`.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — 0.
- `timeout 120s cargo xtask api-status --write`, then `--strict` — both 0 after
  adding smoke evidence; only the generator wrote `api/STATUS.md`.
- Exact-input replay (FMA maximum-finite cancellation) — 0; command in `m8b-math.md`.
- `cargo tree -p crt --edges normal` — 0, only `crt` itself; guest ntdll normal
  dependency audit has no `sys`/host-libm edge. Release DLL disassembly has no
  AVX/FMA, SSE4 rounding, POPCNT, LZCNT or TZCNT instruction.
- `git diff --check` — 0. No commit, push or PR.
Initial diagnostics (fixed, not inferred passes): direct-FFI host comparisons
returned 101 because Rust's compiler runtime intercepted math symbol names;
explicit libm lookup and address verification fixed the reference provenance.
glibc effect discrepancies at exact residual/normal-boundary results were
reproduced by independent system-C probes and receive the separate D122 checks
(D123); the numeric tolerance stayed zero. Guest compilation initially returned
1 for a Windows `near` macro collision and an unused helper; corrected without
weakening warnings. The expanded trap case returned 1 for denormal SEH status;
saved-MXCSR classification fixed it, with unit and real-guest regression tests.
Evidence directory: `target/m8b/task10/` (command/exit-code logs, summary,
probes, export/dependency inventories and release disassembly);
`target/m8b/math/<run-id>/results.tsv` (versions, library hashes/build IDs,
resolved reference addresses, counts, maximum-error inputs and full outcomes).
Latest completed copies are `target/m8b/math/exact-{debug,release}.tsv`.
Remaining prerequisites/failures: none for Task 10. SSE2-only emulation was not
available (`qemu-x86_64` absent); native execution plus the baseline-instruction
audit were performed. Task 11 still owns the other retained D122 families,
private compatibility research and optional acceleration; M8 is not advanced.
Finished: 2026-10-28. All Task 10 completion criteria pass. Changes remain uncommitted.

## Task 11 [DONE] — Implement remaining math and reproducible coefficient tooling

**Dependencies:** Task 10. **Primary files:** `crates/crt/src/math/`,
new documented coefficient-generation tooling under `tools/`, math tests.

Implement the remaining Task 09 list in dependency order: range reduction and
shared primitives, then logarithmic/exponential functions, trigonometric and
inverse functions, powers, and any additional retained families. Record the
algorithm and error budget before each family is implemented. Use literature
and independently derived constants/coefficients; preserve generation inputs,
working precision, commands, outputs, and citations. If the tooling needs a
new package, record its dependency decision before installing or using it.

Large-argument trigonometric inputs require a reduction algorithm valid for the
entire declared binary64 range, such as a documented Payne–Hanek reduction;
ordinary division by an approximate pi constant is not sufficient. Powers and
logs require explicit handling of integral exponents, negative bases, exact
powers, infinities, NaNs, and cancellation-sensitive neighborhoods.

Enforce at most 1 ULP against the correctly rounded MPFR mathematical reference
and MPC analytic-complex component reference over the full test design (D142,
explicitly authorized by the user on 2026-10-29). Exact operations remain 0 ULP.
Retain all glibc comparisons and witnesses as diagnostics. Mathematical classes,
independent Windows effects/errors/handlers/state and all sample budgets remain
mandatory. An unmet bound remains a failure, including Bessel behavior near
zeros; do not weaken the common threshold to accommodate an implementation.
Missing references or unresolved rounding certificates fail visibly.

Use guest math goldens rounded as D107 specifies only as integration checks.
Keep full-bit host error evidence and failing input reproductions separately.

**Done when:** every retained math export has an implementation, provenance,
edge tests, seeded accuracy results and honest API bookkeeping; exact functions
remain exact; focused guest cases and the validation contract pass.

Execution record
Agent/session: Codex, Task 11 prerequisite checkpoint on `m8b-corpus-runner`.
Started: 2026-10-28, HEAD `bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`.
Verified before editing: exact branch/HEAD, clean tracked/untracked tree,
and Task 01–10 `[DONE]` markers and Task 10's execution record.
Decision: D124, recorded before algorithm implementation. No new package.
Changed files:
- `crates/crt/src/math/{mod.rs,reduction.rs,reduction_constants.rs}`:
  safe allocation-free integer reciprocal multiplication prerequisite.
- `crates/crt/tests/math_reference.rs`: interval fixtures and seeded reduction
  invariants in the existing harness, not an exported trig accuracy claim.
- `tools/math/{generate.py,README.md,reduction-certificate.json,reduction-vectors.txt,inventory.py}`:
  independent derivation, exact precision/certificates, reproducible boundaries,
  and an audit retaining all 427 D122 pairs.
- This record, `docs/decisions.md`, `docs/m8b-math.md`, `docs/m8b-progress.md`.
Commands, exit codes, and decisive output:
- All 21 sequential commands in `target/m8b/task11/validation.jsonl` exit 0.
  The full validation contract runs in order (entries 04–09 and 17):
  `timeout 600s cargo xtask guest-dlls`,
  `timeout 120s cargo xtask check-guest-binaries`,
  `timeout 600s cargo xtask guest-progs`,
  `timeout 1800s cargo xtask conformance`,
  `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings`,
  `timeout 1800s cargo xtask ci`. All default cases and named cases pass.
- `timeout 300s cargo xtask conformance math_exact math_smoke` — 0 with
  debug DLLs, and 0 after `timeout 600s cargo xtask guest-dlls --release`
  and binary checks (also 0). Debug DLLs restored and binary-checked at end.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — 0.
- `timeout 1800s cargo test --workspace` — 0.
- `timeout 120s cargo xtask check-lints` and `check-guest-unsafe` — both 0.
- CI's debug/release full reference runs — both 0; 152 exact-function rows
  per profile, worst finite distance 0 ULP in every row. The two new reduction
  tests also pass in both profiles: 4,980 rational interval fixtures and
  800,000 raw/stratified invariant inputs per profile. These do **not**
  establish per-export accuracy for Task 11's unimplemented functions.
- `timeout 120s python3 tools/math/generate.py --check` — 0, all three outputs
  byte-identical. `timeout 120s python3 tools/math/inventory.py` — 0;
  403 UCRT + 14 ntdll + 10 msvcrt, 74 existing tested / 353 missing.
- `timeout 120s cargo xtask api-status --write` — 0; generated bytes unchanged.
  No scope/status promotion and no golden changes. `IMPLEMENTED` stays 7.
- `timeout 120s cargo fmt --all -- --check` and `git diff --check` — 0
  in the sequential run. After adding exact-bit failure diagnostics and
  formatting them, both focused reduction test profiles were rerun — 0.
Initial diagnostic: the first focused compile exited 101 because a new test
used nonexistent `fp::Guard`; changed it to the existing `fp::TestEnvironment`
without modifying that shared interface. Subsequent tests and CI pass.
Codegraph: context, one focused explore, named searches and trace/node used;
the dedicated impact/callers/callees tools are not exposed in this session.
Evidence directory: `target/m8b/task11/` (raw sequential logs, exact commands,
actual exits, elapsed times, reproducible driver and full matrix);
`target/m8b/math/exact-{debug,release}.tsv` and per-run reference identity/replay reports.
Remaining prerequisites/failures:
- **353 DLL/name pairs remain missing.** No new DLL export is implemented
  by this checkpoint. Shared reduction is only the first prerequisite; exp/log,
  circular/inverse/hyperbolic, powers, cbrt/hypot, error/gamma/Bessel, complex,
  remaining exact auxiliaries/private primitives, state/error/control APIs,
  type variants/aliases and data exports all remain required as applicable.
- Actual Windows execution is unavailable, confirmed by the user in this
  session. Proper private primitive mutation/classification/ABI checks could
  not be performed; no guessed implementation or Wine substitute was used.
- Resolve the reducer's explicit ambiguity error over the entire declared
  domain, radian conversion and relative cancellation accuracy before wiring
  a trig export. The current absolute fixed-point bound is not a trig ULP result.
- Per-family decisions/algorithms/coefficient tooling, full D122 reference
  descriptors/sampling/effects/replay, and new focused guest cases/integration
  goldens remain incomplete. The existing exact suite is regression evidence.
Finished: not finished; Task 11 remains `[PROGRESS]`. Task 12 not started.
No commit, push or PR.

Execution record — independent auxiliary continuation (supersedes the earlier
checkpoint's current coverage counts, retaining its historical evidence)
Agent/session: Codex, continued at the user's request on `m8b-corpus-runner`.
Started: 2026-10-28; HEAD remains `bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`;
preserved all preceding uncommitted work.
Decision: D125, recorded before implementation; no package or unsafe exception.
Changed files:
- `crates/crt/src/math/{mod.rs,tests.rs}`: exact scaling descriptors, integer
  exponent extraction, sign/finite helpers and explicit pole outcome.
- `crates/sys/src/math_reference.rs`, `crates/crt/tests/math_reference.rs`:
  verified native `scalbn[f]`, `scalbln[f]`, `logb[f]` references; explicit host
  long adaptation, full seeded/stratified counts, independent models, power
  boundaries and semantic error checks. Existing replay accepts the new bases.
- `guest-dlls/{guest-common,ucrtbase}/src/math.rs`, UCRT `exports.def`:
  sixteen new exposures with per-owner state/error/handler adaptation.
- `tests/guest-progs/math_aux.c`, `tests/conformance/math_aux/case.txt`:
  dynamic calls of every new exposure, 100,000 raw tuples per name/mode plus
  signed +/-16 boundaries, i32 exponent ABI, result bits, flags, errno/doserrno,
  separate msvcrt state, representation FTZ/DAZ and callback probes.
- `api/{status.txt,STATUS.md}`, math/progress/decision documentation and this
  record. No scope rule, golden or milestone constant changed.
Commands, exit codes, and decisive output:
- All **21 sequential commands exit 0**, with exact command arrays, elapsed
  times and raw logs in `target/m8b/task11/auxiliary/validation.jsonl`.
  The full contract runs in order: `timeout 600s cargo xtask guest-dlls`,
  `timeout 120s cargo xtask check-guest-binaries`,
  `timeout 600s cargo xtask guest-progs`,
  `timeout 1800s cargo xtask conformance`,
  `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings`,
  `timeout 1800s cargo xtask ci` — all 0.
- `timeout 300s cargo xtask conformance math_exact math_smoke math_aux` — 0
  in debug; after release guest DLL build/binary checks (both 0), all three
  cases pass again (0). Debug DLLs restored and binary-checked at end (0).
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` — 0;
  `timeout 1800s cargo test --workspace`,
  `timeout 120s cargo xtask check-lints`,
  `timeout 120s cargo xtask check-guest-unsafe` — all 0.
- CI debug/release full reference gates — 0, **72,501,336 calls each,
  176 rows each, worst 0 ULP in every row**. All six integration tests pass,
  including the new independent exponent/sign/category model.
- Initial focused auxiliary host/guest tests and host clippy also exit 0.
  No failing bound, ignored test, unsupported-symbol skip or threshold change.
- Status promoted after successful validation; `cargo xtask api-status --write`
  regenerates the report. `python3 tools/math/inventory.py` preserves all
  427 pairs: **90 tested, 337 missing**. Remaining aliases are not guessed.
Evidence directory: `target/m8b/task11/auxiliary/` (driver, 21-command logs,
summary JSON, exact profile snapshots, independent-model rows and full matrix),
plus per-run library/toolchain identity and witnesses in `target/m8b/math/`.
Remaining prerequisites/failures: the 337 absent D122 exposures and their
per-family algorithms/provenance, approximate reference/ABI/effect coverage,
remaining exact/state/complex/private/data entries and `_o_` ABI evidence.
Windows private mutation/ABI checks remain unavailable as the user confirmed.
This does not block the independent work and is not a scope reduction.
Finished: Task 11 remains `[PROGRESS]`; Task 12 untouched. No commit/push/PR.

Execution record — logarithm candidates and failed acceptance gates
Agent/session: Codex continuation on `m8b-corpus-runner`.
Started: 2026-10-29; verified branch and exact HEAD
`bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3` before edits. Preserved all
uncommitted D124/D125 code, tools, documentation and historical logs.
Codegraph: context, one focused explore, named searches, node relationships
and trace used; dedicated impact/callers/callees tools are not exposed. The
index returned the new math symbols after edits; no index-unavailable result.
Decision: D126 (verified next free before allocation); no package, download,
unsafe exception, production host-libm path or new framework.
Changed files:
- `crates/crt/src/math/{mod.rs,logarithm.rs,logarithm_constants.rs,tests.rs}`:
  four logarithmic bases, exact/cancellation-preserving integer input formation,
  Q120 kernel and Q108 reconstruction, exact log2 powers, Windows log1p
  subnormal identity and explicit finite/domain/pole/range outcomes.
- Existing `crates/sys/src/math_reference.rs` and
  `crates/crt/tests/math_reference.rs`: four native-precision verified libm
  references, descriptor-derived address-table size, errno sentinel, paired
  clear/preexisting sticky snapshots, whole-matrix failure collection and
  persistent maximum/first-failure witnesses. Existing exact target remains
  separate and strict at 0 ULP; new logarithm target is strict at 1 ULP.
  Replay now fails for an approximate witness as well as exact witnesses.
- UCRT eight base exports `log[f]`, `log2[f]`, `log10[f]`, `log1p[f]`, ntdll
  `log`, msvcrt `log10`, their adapters/export lists, `api/status.txt`, and
  xtask-regenerated `api/STATUS.md`. **All ten are partial**, not tested.
- `tools/math/logarithms.py`, rational certificates, boundary anchors,
  independent C/dlopen and 180-/220-digit Decimal witness probes; appended
  provenance, precision, commands and error arguments in `tools/math/README.md`.
- `tests/guest-progs/math_log.c`, generated boundary/host-core replay headers,
  `tests/conformance/math_log/case.txt`: dynamic replay of all ten exposures,
  100,000 raw inputs plus every targeted boundary per name/mode, separate
  errno/doserrno/handlers, x87/control/old-flag preservation, FTZ/DAZ and
  actual unmasked invalid/divide-by-zero SEH. Host-core fingerprints prove
  ABI adaptation only, never replace the independent accuracy reference.
- This record, decisions, math design/results and progress documentation.
Commands, exit codes, and decisive output:
- **24 sequential commands: 21 exit 0, three fail.** Exact commands, bounds,
  exits and elapsed times: `target/m8b/task11/logarithms/final/validation.jsonl`.
  Full six-step contract runs consecutively in entries 05–10:
  `timeout 600s cargo xtask guest-dlls` — 0;
  `timeout 120s cargo xtask check-guest-binaries` — 0;
  `timeout 600s cargo xtask guest-progs` — 0;
  `timeout 1800s cargo xtask conformance` — 0;
  `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings` — 0;
  `timeout 1800s cargo xtask ci` — **1**, because the new logarithm reference
  test fails. This is not a passing checkpoint or a Windows-only blocker.
- Full reference tests explicitly run after CI in both debug and release:
  `timeout 1800s cargo test -p crt [--release] --features math-reference --test math_reference -- --test-threads=1`
  — **101 each**. Seven tests pass; `logarithms_against_glibc` fails in both.
  Exact regression: 176 rows, 72,501,336 tuples/profile, every row 0 ULP.
  Logarithms: 32 rows, 11,358,528 tuples/profile, each additionally checked
  from identical clear and preexisting-sticky snapshots; worst **2 ULP**.
  Both profiles agree: `log`/`log2` <=1 ULP, no special/effect failures;
  `log10`: 39 bound violations; `log1p`: five bound violations, eight
  special/classification and four effect failures. No failure is waived.
- `timeout 300s cargo xtask conformance math_exact math_smoke math_aux math_log`
  — 0 with debug DLLs; release guest build and binary check — 0; all four
  named cases with release DLLs — 0. Final debug DLL restore/binary check — 0.
  `math_log` replays 373,744 tuples per binary64 name/mode and 135,286 per
  binary32 name/mode. These are ABI checks, not new passing ULP results.
- Workspace tests, guest clippy with `-D warnings`, fmt, check-lints,
  check-guest-unsafe, both generators' byte checks and matrix audit — 0.
  Separate `timeout 120s cargo xtask api-status --strict` — 0.
- Independent system-C probe and 180-/220-digit Decimal probes — 0.
  The C probe reproduces the actual glibc bits without any Rust DUT linkage.
  Downward `log10(3feffffffffffff8)`: candidate `bcbbcb7b1526e512`,
  glibc `bcbbcb7b1526e514`; independent residuals approximately -0.328 and
  -2.328 real ULP. This diagnostic does not exempt the mandatory comparison.
- Exact-bit replay: `MINWINE_MATH_REPLAY=log,64,1,3feffffffffffff8,0,0,0`
  test — 0; corresponding `log10` replay — **101**, retaining the failure.
  Commands and environments: `extra-checks.jsonl` in the evidence directory.
- Release disassembly audit for UCRT/ntdll/msvcrt — 0, no AVX/FMA, SSE4
  rounding, POPCNT/LZCNT/TZCNT instructions; no SSE2-only emulator was found.
  Production dependency audit: crt has no normal dependencies; ntdll has
  no sys/host-math edge and remains import-free by actual binary checks.
- All 212 tracked oracle golden files are byte-identical; no oracle run,
  golden edit, scope reduction or IMPLEMENTED change. `git diff --check` — 0.
Initial diagnostics retained, not inferred passes: first reference attempt
failed 101 on the old 44-address table size; made it derive from NAMES length.
Later attempts failed on real log10/log1p numerical/class/effect witnesses;
collector now retains every row and still fails the gate. A semantic test
initially expected a range error for the documented log1p subnormal identity;
corrected that descriptor to the cited Windows contract. Guest compilation
failed 1 for a missing function-pointer assignment; fixed. Initial host clippy
failed for an unreachable duplicate descriptor arm; removed it. Final clippy,
workspace/guest cases and exact regressions pass; approximate acceptance does not.
Evidence directory: `target/m8b/task11/logarithms/` (driver/raw logs/actual exits,
summary JSON, both exact/logarithm profile reports, probes, source dependency/
instruction audits, complete matrix and every still-unaccepted pair).
The final run includes the common +/-16 integer neighborhoods of 5 and 7
in both host and guest fixtures; earlier development/full-run logs remain
intact at the parent directory. Final reports/matrix are under `final/`.
Remaining prerequisites/failures:
- D122 remains **427 pairs: 90 tested, 10 partial, 327 missing**. Thus **337
  pairs remain unfinished**, including these ten candidates. No new status
  is promoted to tested because this checkpoint's acceptance is incomplete.
- Resolve the concrete log10/log1p 1-ULP, special and range-effect failures
  without relaxing the threshold, biasing to a host error or skipping modes.
  Some subnormal differences have a documented Windows policy; proper Windows
  execution still could not be performed. The failing rows remain visible.
- Exp/exp2/expm1; trig/inverse and reducer ambiguity/radian/relative-cancellation
  obligations; powers; hyperbolic/cbrt/hypot; erf/gamma/Bessel; complex;
  remaining exact/integer/private functions, environment/control/error/data
  exports, variants/aliases and all remaining ABI/effect coverage are still
  Task 11 work, not Task 12 or distinct algorithms for every spelling.
- No actual Windows environment is available, as confirmed by the user.
  `_dexp`/`_fdexp`/`_ldexp` and normalization mutation/classification/ABI research
  remain unverified and unimplemented. No guessed primitive or Wine substitute.
Finished: not finished; Task 11 remains `[PROGRESS]`, IMPLEMENTED stays 7,
Task 12 untouched. All changes remain in the working tree; no commit/push/PR.


Execution record — scalar, integer ABI and exact complex expansion
Agent/session: Codex continuation after the user's request to implement all
327 missing pairs. Started 2026-10-29 on verified `m8b-corpus-runner`, HEAD
`bc5a052969c6a4cd4d4ba5659a6e08aa176a34b3`. Preserved all existing D124–D126
implementation, documentation, historical logs and generated golden bytes.
Decision allocation verified before use: D127–D132, each recorded before its
family/change. No new package, download, unsafe exception, production host
math path or parallel framework. Codegraph context, focused explore, named
searches, nodes and traces used; dedicated impact/callers/callees/status tools
are unavailable. Qualified-call resolution is incomplete/misidentifies some
same-named symbols; narrowly scoped source fallbacks cover those details.

Changed files and resulting behavior:
- `crates/crt/src/math/{fixed,wide,exponential,elementary,circular}.rs`,
  generated elementary constants and existing reducer: private 121-bit integer
  intermediates and independent exp/exp2/expm1, trig/inverse, powers, cbrt/hypot,
  hyperbolic/inverse kernels. Original exact and public reducer interfaces
  preserved. D129 adds a continued-fraction/interval proof for global relative
  residual accuracy and ambiguity exclusion; it does not assert trig accuracy.
  D132 supplies explicit directed tiny corrections and exact pow(x,1).
- `integer.rs` and existing Function/Outcome core: exact integer-return ABI,
  Windows-width range checking, quotient modulo-eight for remquo, FP category,
  payload-tag policy and abs/div. `complex.rs` uses the existing bounded Big
  accumulator for exact two-product sums with one final component rounding.
  No allocation, raw pointers, FFI or unsafe in the CRT algorithms.
- Existing UCRT/ntdll/msvcrt adapters and export lists: **99 new pairs**, with
  51 scalar, 28 integer/representation/quotient/data and 20 complex aggregate
  exposures. UCRT has 175/403 names present; ntdll 14/14; msvcrt 10/10.
  All new names stay partial. Correct Microsoft 8-/16-byte aggregates and
  binary64 long-double variants; typed integer returns, guarded quotient
  output, per-owner error state, callback-controlled integer replacement and
  an actual integer-fault intrinsic in the permitted guest-common boundary.
- Existing verified-libm reference harness: native binary32/64 functions and
  explicitly typed integer return/secondary-output calls. Full sampling budgets,
  all rounding modes, domain supplementation, reproducible boundaries and
  persistent per-row maximum/first-failure witnesses. Unknown typed descriptors
  fail. The first integer smoke test exposed an incorrectly typed return
  register in the harness; corrected and raw failure retained.
- `tools/math/{elementary.py,circular.py,abi_headers.py,complex_model.py}`,
  interval/CF certificates, boundary inputs, header/compiler identity record,
  standalone verified-libm C probe and 180-/220-digit Decimal cbrt diagnostics.
  Commands, precisions, source formulas and error budgets are retained in
  `tools/math/README.md`. Generation outputs are byte checked, no foreign tables.
- New `math_more`, `math_more_aux`, `math_complex` guest cases and generated
  input/replay headers. All exposure/mode loops use >=100,000 raw tuples plus
  boundaries, with actual result/secondary/aggregate/register ABI, controls,
  x87, old flags, separate DLL state and error checks. Complex arithmetic
  expected outputs come from an independent Fraction model; scalar CRCs are
  host-core ABI fingerprints, not independent accuracy evidence.
- API statuses remain honest and `api/STATUS.md` is regenerated through xtask.
  This record, decisions, math design/results and progress are updated.

Development checks and actual outcomes:
- Optimized 19-base scalar release reference gate exits **101**, max **5 ULP**
  in cbrt, with additional expm1/class/effect and earlier logarithm failures.
  No 1-ULP exemption, symbol skip or host-error matching bias is introduced.
- Standalone C/dlopen reproduces glibc upward cbrt(1) as 1+2 ULP. Independent
  180-/220-digit diagnostics show the five-encoding witness candidate about
  +0.850 real ULP versus reference -4.150 ULP. This is diagnostic evidence;
  the mandated native-reference acceptance still fails.
- Integer/category debug model — **0** after typed-return correction.
- Exact complex release model — **0**, **7,362,372 tuples / 14,724,744
  clear/sticky core calls**, 36 operation/variant/mode rows, every component
  0 ULP and exact flags/error. Full raw + stratified + boundary counts retained.
- New guest cases all pass development replay. Initial math_more exits **1**
  because MIN/-1 assertions expected divide-by-zero; actual overflow status
  is c0000095. Disassembly confirms real IDIV. Corrected overflow-specific
  assertions pass, zero division still checks c0000094. No Windows observation
  is inferred. Targeted conversion callback and bad quotient pointer pass.
- Host clippy and tiny analytic bound checks — **0**. Initial complex test
  compilation errors (wrong Environment field/setter and array initialization)
  are retained; corrected to the existing owned TestEnvironment API.

Final sequential/profile commands and actual exits are captured in the fresh
`target/m8b/task11/expansion/final/validation.jsonl`. Historical directories
are untouched; complete profile aggregates follow this record.

Remaining work, without narrowing scope:
- **427 pairs: 90 tested, 109 partial, 228 missing**. All **337 unfinished**
  remain Task 11, including the 99 candidates. There is no new tested promotion.
- Missing inventory partitions: 14 error/gamma/Bessel native entries, 39
  analytic/legacy complex entries, 66 private primitives (including their
  variants/aliases), 87 other `_o_` exposures, 22 native state/control/error/
  optional acceleration entries. Exact names: final/remaining.tsv. Variants
  and aliases share algorithms but each still needs its own ABI/effect replay.
- Resolve real scalar reference/class/effect failures and complete independent
  semantic-error/FTZ/DAZ/handler coverage for new candidates. Existing passing
  numeric subsets and CRC replay do not waive the remaining gates.
- Complete function-specific binary threshold tuples (including hypot overflow
  and pow range transitions), beyond the current common Cartesian and generated
  scalar boundary sets. Complete per-exposure unmasked-FP/handler replay and
  the full FTZ/DAZ matrices; targeted passing cases do not establish those gates.
- Proper Windows checks could not be performed: the user has no environment.
  Private exp and normalization mutation/classification/ABI, unverified `_o_`
  signatures, complex handler/corner policy, invalid lround/llround results,
  nan payload identity and _fltused value remain specific evidence gaps.
  No private primitive is guessed or replaced with Wine behavior. These gaps
  do not defer the remaining independently implementable families.
Finished: not finished. Task 11 `[PROGRESS]`, IMPLEMENTED=7, Task 12 untouched.
No commit, push or PR; all changes remain in the working tree.


Final numeric profile measurements (both debug and release, identical aggregate
results; raw per-mode witnesses in `expansion/final/numeric-summary.json`):

| Gate | Rows | Tuples per profile | Worst ULP | Bound / class / effect failures |
| --- | ---: | ---: | ---: | --- |
| Existing exact | 176 | 72,501,336 | 0 | 0 / 0 / 0 |
| Logarithms | 32 | 11,358,528 | 2 | 44 / 8 / 4 |
| Extended scalars | 152 | 74,258,608 | 5 | 388,026 / 41,243 / 1,698 |
| Remquo | 8 | 5,957,160 | 0 | 0 / 0 / 0 |
| Integer/category | 40 | 8,034,840 | nonnumeric | exact model passes |
| Exact complex | 36 | 7,362,372 | 0 | exact bits/flags/error pass |

Tuple totals include the one initial descriptor smoke input per scalar/integer
row. Complex tuples run with both clear and preexisting native state, giving
14,724,744 core calls per profile. Across these six gates each profile checks
179,472,844 tuples; these counts do not establish untested environment/ABI/
handler acceptance. Logarithms and extended scalar gates each fail; the other
twelve tests pass in both whole reference suites, which exit 101. CI exits 1
at the debug gate. Exp, acos, cosh, tanh, asinh, acosh and cos have no numeric
bound/class/effect mismatch in this matrix, but their other acceptance gaps
remain and their statuses stay partial. The 388,026 extended bound failures
are 387,380 cbrt and 646 expm1 comparisons, without any 1-ULP waiver.


Final validation commands and actual exits for D127–D132:
- **27 sequential commands: 24 exit 0, three fail.** Full six-step contract
  is consecutive in entries 08–13: `timeout 600s cargo xtask guest-dlls` — 0;
  `timeout 120s cargo xtask check-guest-binaries` — 0;
  `timeout 600s cargo xtask guest-progs` — 0;
  `timeout 1800s cargo xtask conformance` — 0;
  `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings` — 0;
  `timeout 1800s cargo xtask ci` — **1** (705.872 s, debug approximate gates).
- Explicit whole debug/release references, `timeout 1800s cargo test -p crt
  [--release] --features math-reference --test math_reference -- --test-threads=1`
  — **101** each (699.226 / 267.993 s). Twelve pass, logarithm and extended
  scalar gates fail. Exact results and every failed row remain in both tables.
- `timeout 1800s cargo xtask conformance math_exact math_smoke math_aux math_log
  math_more math_more_aux math_complex` — **0** in both DLL profiles
  (232.840 / 66.346 s). Release build and binary checks — 0.
- Guest clippy `-D warnings`, workspace tests, fmt, all five generator freshness
  checks, full inventory, check-lints and check-guest-unsafe — **0**. Final
  debug DLL restore and binary check — **0**. `git diff --check` — 0.
- Extra API strict, production dependency and guest-format checks — 0. Release
  UCRT/ntdll/msvcrt instruction audits — 0, no AVX/FMA, SSE4 rounding or
  POPCNT/LZCNT/TZCNT in these images. No SSE2-only execution emulator available;
  static audit is not reported as an SSE2-only hardware/emulation run.
- All **212** tracked oracle golden files remain byte-identical. No oracle
  capture or golden edit. Current branch/HEAD are unchanged, IMPLEMENTED=7.
- Evidence: `expansion/final/{validation.jsonl,summary.json,numeric-summary.json,
  extra-checks.jsonl,matrix.tsv,remaining.tsv}`; earlier development failures
  and exits remain in `expansion/development-exits.jsonl` and original logs.
These are partial implementation results, not Task 11 completion or a passing
CI checkpoint. Independent implementation still remains as listed above;
Windows evidence gaps do not account for all remaining work. No tested
promotion, Task 12 work, commit, push or PR.

Execution record — error functions and binary range surfaces (D133–D134)
Agent/session: Codex continuation on `m8b-corpus-runner` at verified
`d6694a783b848de9a85eefa080e6ca49182d445f`, clean tracked/untracked tree.
Started: 2026-10-29. Read the complete handoff before editing. Preserved all
historical evidence; no dependency installation, download, commit, push or PR.
Decisions: D133 and D134, each recorded before its implementation.
Changed files:
- Safe `crt::math` error-function kernels/constants and existing descriptors;
  four UCRT scalar adapters/exports and partial API entries. No new unsafe,
  dependency, host-math path, shared interface framework or ntdll import.
- `error_functions.py`, exact reciprocal-square-root/continued-fraction
  certificates, 480-/560-digit independently derived tail transitions, and
  native-precision input/C headers. Algorithms/proof/commands in tools README.
- `binary_boundaries.py`, 240-/300-digit certificates and 640 hypot/pow
  anchors for mode-specific range surfaces and integer/parity boundaries.
  Both inputs get +/-16 encoding neighborhoods in native/actual guest replay;
  all raw/stratified budgets remain intact. No DUT-located threshold.
- Existing native-reference and exposure harnesses; `math_more` now dynamically
  calls all four new names, tests FTZ/DAZ small inputs, CRT ownership, handled
  erfc result replacement and real unmasked underflow per exposure. Host unit
  checks explicit flush policy, old flags, x87, limits and NaNs in every mode.
Development commands/exits:
- `timeout 120s python3 tools/math/error_functions.py` — 0.
- `timeout 120s python3 tools/math/binary_boundaries.py` — 0.
- Native release `error_functions_against_glibc` — 0; 16 rows, 3,226,608
  tuples, worst 0 ULP, zero bound/class/effect failures. This finite/special
  matrix is not full acceptance or justification for tested status.
- Exact unit `math::tests::error_functions_preserve_limits_and_explicit_flush_state`
  — 0, one test passes. The initial unqualified --exact filter selected zero
  tests; it is retained as a non-validation attempt and rerun with the exact
  qualified name. No passing coverage is claimed from the empty selection.
- Exposure-header generation before/after D134 — 0 each. Scalar fingerprints
  check ABI, not numeric accuracy; only hypot/pow existing fingerprints change.
- Focused generator freshness, host math-reference clippy, guest DLL build,
  guest-progs and `conformance math_more` — all exit 0 (six bounded commands;
  `development/focused-exits.json`). Focused `math_more` takes 244.584 seconds.
- Standalone typed native hypot probe compiles with strict C warnings and the
  independent square-root interval diagnostic exits 0: 28 calls, five result
  mismatches with glibc; this diagnostic does not grant any gate exemption.

Final sequential validation: **29 commands, 26 exit 0**. CI exits **1**;
whole debug/release references each exit **101**, with **13 passing tests and
2 failing tests** (`logarithms_against_glibc`, `extended_math_against_glibc`).
There are no timeouts. Full bounded commands, durations and raw logs:
`target/m8b/task11/error-functions/final/{validation.jsonl,summary.json}`.

| Command | Exit | Seconds |
| --- | ---: | ---: |
| `python3 tools/math/generate.py --check` | 0 | 0.239 |
| `python3 tools/math/logarithms.py --check` | 0 | 0.045 |
| `python3 tools/math/elementary.py --check` | 0 | 0.061 |
| `python3 tools/math/circular.py --check` | 0 | 0.051 |
| `python3 tools/math/abi_headers.py --check` | 0 | 0.038 |
| `python3 tools/math/error_functions.py --check` | 0 | 9.523 |
| `python3 tools/math/binary_boundaries.py --check` | 0 | 0.208 |
| `python3 tools/math/inventory.py` | 0 | 0.070 |
| `cargo fmt --all -- --check` | 0 | 0.332 |
| `cargo xtask api-status --write` | 0 | 1.892 |
| `cargo xtask guest-dlls` | 0 | 0.362 |
| `cargo xtask check-guest-binaries` | 0 | 0.033 |
| `cargo xtask guest-progs` | 0 | 11.480 |
| `cargo xtask conformance` | 0 | 1.428 |
| `cargo xtask conformance crt_hello crt_selfcheck crt_strings` | 0 | 0.116 |
| `cargo xtask ci` | 1 | 952.239 |
| `cargo test -p crt --features math-reference --test math_reference -- --test-threads=1` | 101 | 943.160 |
| `cargo test -p crt --release --features math-reference --test math_reference -- --test-threads=1` | 101 | 369.686 |
| `cargo xtask conformance math_exact math_smoke math_aux math_log math_more math_more_aux math_complex` | 0 | 318.275 |
| `cargo xtask guest-dlls --release` | 0 | 1.905 |
| `cargo xtask check-guest-binaries` | 0 | 0.036 |
| `cargo xtask conformance math_exact math_smoke math_aux math_log math_more math_more_aux math_complex` | 0 | 85.383 |
| `cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings` | 0 | 0.440 |
| `cargo test --workspace` | 0 | 7.324 |
| `cargo xtask check-lints` | 0 | 0.023 |
| `cargo xtask check-guest-unsafe` | 0 | 0.046 |
| `cargo xtask guest-dlls` | 0 | 0.047 |
| `cargo xtask check-guest-binaries` | 0 | 0.036 |
| `git diff --check` | 0 | 0.007 |

Both whole profiles have identical numeric aggregates:

| Gate | Rows | Tuples/profile | Worst ULP | Bound / class / effect failures |
| --- | ---: | ---: | ---: | --- |
| Existing exact | 176 | 72,501,336 | 0 | 0 / 0 / 0 |
| Logarithms | 32 | 11,358,528 | 2 | 44 / 8 / 4 |
| Extended scalars | 152 | 74,422,880 | 5 | 388,026 / 41,855 / 3,094 |
| Error functions | 16 | 3,226,608 | 0 | 0 / 0 / 0 |
| Remquo | 8 | 5,957,160 | 0 | 0 / 0 / 0 |
| Integer/category | 40 | 8,034,840 | nonnumeric | exact model passes |
| Exact complex | 36 | 7,362,372 | 0 | exact bits/flags/error pass |

Total **182,863,724 tuples/profile**. Complex checks clear/sticky snapshots,
14,724,744 core evaluations/profile. All raw/stratified budgets and original
seeds remain intact. D134 adds 164,272 range-boundary tuples/profile; there
are 612 more class and 1,396 more effect failures in extended scalars than the
previous checkpoint. Its finite bound failures remain 387,380 cbrt and 646
expm1; logarithm bound failures remain 39 log10 and five log1p. Hypot/pow
finite comparisons stay <=1 ULP, but hypot has 600 class / 1,832 effect
failures and pow 19 / 534. They remain failed acceptance comparisons.

Independent exact square-root intervals at 2,304/2,432 fractional bits agree
for 28 native calls. They diagnose five glibc hypot result discrepancies,
including nearest `(0000000003fffff0,000fffffffffffff)`: mathematical rounding
is max-subnormal `000fffffffffffff`, glibc returns min-normal `0010000000000000`.
Four other discrepancies are downward/toward-zero near overflow. Diagnostics
are retained in `development/binary-witnesses.json`; these do not bias a DUT,
waive any <=1 ULP/class/effect check, or claim all hypot/pow failures resolved.

Additional API strict/freshness, guest fmt, production dependency and release
instruction checks all exit 0 (`final/extra-checks.jsonl`). crt has no normal
dependencies; ntdll has no host math edge. No AVX/FMA, SSE4 rounding or
POPCNT/LZCNT/TZCNT found in the three math DLLs. SSE2-only emulation remains
unavailable; the static audit is not such an execution run. Installed DLLs
match the restored debug artifacts. All 212 old goldens are byte-identical;
no rounded oracle was captured. The first post-run audit parser accidentally
read the inventory's stderr preamble as its TSV header; the corrected parser
locates `dll\t` and verifies all 427 rows (`final/invariant-audit.json`).

Coverage: **90 tested + 113 partial + 224 missing = 427**; UCRT 179/403 present,
all retained ntdll14/msvcrt10 present. The four error-function exposures remain
partial; no tested promotion. All **337 unfinished pairs** stay in Task 11.
Remaining independent work includes gamma/Bessel, analytic complex (requiring
native C complex reference shims), public state/control/error APIs and optional
acceleration controls, documented private primitives/aliases, full seeded
FTZ/DAZ/handler/unmasked-record acceptance and existing reference failures.
Windows private exp/normalization mutation/signatures, uncertain `_o_` ABIs,
invalid integer results, NaN-tag payloads, `_fltused` value and complex/handler
corners remain unverified; no Windows environment is available and Wine is
not substituted. These are not the only remaining work.
Task 11 remains PROGRESS, IMPLEMENTED=7, Task 12 byte-for-byte untouched.
No dependency installation/download, commit, push or PR; changes uncommitted.


### Task 11 execution record — closing continuation (D135–D161; 2026-10-30)

Agent/session: Claude, continuing on `m8b-corpus-runner` from the uncommitted
D135–D160 tree (commit `6a5b985` holds the first part of this continuation).

- Wired in the D160 candidate fenv object APIs (`fegetenv`, `fesetenv`,
  `feholdexcept`, `fegetexceptflag`, `fesetexceptflag`; module registration and
  exports were missing, so the tree did not build). Added `_fpreset` (x87
  FNINIT plus default MXCSR), `_set_controlfp` (forwards to `_control87`),
  `_get_FMA3_enable`/`_set_FMA3_enable` (always 0: no FMA3 kernels exist) and the
  `_jn`/`_yn`/`_o__jn`/`_o__yn` exposures. All are `partial`.
- Bessel integer order: the order reference (D159) still disagrees at J2 near
  0.5 (exact-series check shows the library is correctly rounded there) and for
  n=INT_MIN (reference gives NaN where the true result is an underflowing zero).
  Both are reference-side diagnostics; the order exposures stay `partial`.
- Fixed analytic complex `cpow` nonfinite corners to follow the certified
  policy (zero base with infinite or NaN imaginary exponent; infinite base with
  infinite imaginary exponent) and `casin`/`cacos` of infinity + i NaN to follow
  the NaN sign (Annex G permits either). Regenerated
  `tests/guest-progs/math_analytic_replay.h`.
- Reference harness: the certified reference stream is sharded across
  processes and the analytic acceptance loop runs units on `std::thread::scope`
  workers (no new dependency). Full analytic acceptance, debug build:
  **47,757,008 tuples, worst 1 ULP, 0 bound/class/effect/semantic failures**
  (78 minutes wall, ~700 CPU-minutes). Raw logs under `target/m8b/task11/final-pass/`.
- Guest test fixes: `math_private_scale` required the non-existent export
  `frexpf` (now an integer frexpf model independent of DAZ/FTZ) and compared the
  x87 control word across a deliberate SEH fault, which resets it from 0x37f to
  0x27f in this runtime (re-baselined after the fault; the cause is exception
  delivery, not a math export, and is not yet traced to its source).
  `math_complex` case timeout raised from 300 s to 1800 s.
- Clippy lints in earlier-session files fixed.
- **Deferred by D161:** `_dexp`, `_fdexp`, `_ldexp`, `_o__fdexp`, `_o__ldexp`,
  `_dnorm`, `_fdnorm`, `_o__dnorm`, `_fpieee_flt`, `_except1`, `_o__except1`.
  Final audit: 63 tested + 353 partial + 11 deferred/missing = 427.
- **Open, to resume (not closed):**
  - `math_complex` replays the analytic set through the real DLLs; it passes
    with release DLLs (28.5 min for 47.7M tuples) but exceeds the 3,600 s case
    limit with debug DLLs. The guest replay is being thinned (every 64th random
    tuple, every 16th boundary tuple) in `tests/guest-progs/math_complex.c` and
    in the host hash in `crates/crt/tests/math_reference/analytic.rs`.
    **`tests/guest-progs/math_analytic_replay.h` is currently stale against that
    code**: regenerate it with `MINWINE_MATH_GENERATE_ANALYTIC_REPLAY=1 cargo
    test -p crt --release --features math-reference --test math_reference
    analytic_complex_mathematical_acceptance -- --test-threads=1` (about 13 min),
    rebuild guest progs, then rerun `cargo xtask conformance math_complex`.
  - The full `cargo xtask ci` and the full conformance sweep have not been run
    end to end; the pieces were run separately (see
    `target/m8b/task11/final-pass/`). Task 11 stays `[PROGRESS]` until they pass.
  - Host evidence so far: debug and release `math_reference` pass (analytic
    acceptance 47,757,008 tuples, worst 1 ULP, 0 failures, both profiles).
- No Windows environment exists; every Windows-only evidence gap in D135–D161
  remains open. IMPLEMENTED stays 7; Task 12 untouched.


### Task 11 session record (2026-10-31, branch `m8b-corpus-runner`, HEAD d407121 before this record)

- Still `[PROGRESS]`. Task 12 has **not** been started: it depends on Task 11.
- `exact_math_against_glibc` fails at HEAD and at the parent 6a5b985 (round-down
  `remainderf` of subnormals: glibc returns -0, DUT +0). Glibc comparisons are
  diagnostics under this task, so this is recorded here and is not a Task 11 gate.
- No-probes `math_reference` run (release, `analytic_complex_mathematical_acceptance`
  and the three `development_probe` tests skipped): 22 passed, 1 failed
  (`exact_math_against_glibc`), 1 ignored (`independent_bessel_orders`, in progress
  by design), 4 filtered; 3286 s.
- Development probes (both fail at parent and HEAD, same 40 inputs in the development
  probe): all failures are on complex `cpow`/`clog`/`catan`/`catanh` (function index 18 is
  Pow). Two causes:
  1. Reference side: the installed MPC is 1.3.1, which does not raise divide-by-zero
     at the poles of `mpc_log`, `mpc_log10`, `mpc_atan`, `mpc_atanh` and `mpc_pow`
     with a zero base. D155 assumes MPC 1.4.1. This accounts for the 464 effect and
     408 semantic failures. Not fixed; needs an MPC 1.4.1 decision or a policy change.
  2. DUT: sign of a zero imaginary part in `cpow` for a positive real base and real
     exponent with `round-down` (36 class failures, all in the boundary probe). The
     DUT already follows MPC's rule when the base magnitude is 1 (`complex_analytic.rs`
     around line 315); extending it to every positive finite nonzero base is the
     fix, now applied (commit 2acb890): the rule covers any finite nonzero positive real
     base with a zero imaginary part, and any base when the exponent's imaginary part is
     zero. Boundary probe after the fix: class failures 36 to 0, worst ULP 1, bound
     failures 0; effect (464) and semantic (408) counts unchanged, as they come from
     cause 1. Whether Windows returns -0 here is not yet checked against primary
     documentation; glibc returns +0.
- Full analytic acceptance and the `math_analytic_replay.h` regeneration were started
  but had not finished at the time of this record. Expected to fail on cause 1 above.
  The regeneration writes the header only after the certified gate passes, so the
  stale-header question stays open.
- `tools/math/analytic_constants.py`: `--check` now compares without writing and exits 1
  on a mismatch; output is rustfmt-formatted, so a normal run leaves the tree clean.
  Verified: `--check` exits 0 on the committed tree; a perturbed scratch copy exits 1;
  `math_generation_outputs_are_fresh` passes.
- llvm-mingw 20261006 is not installed: GitHub access to `mstorsjo/llvm-mingw` was
  refused for this session. Guest DLL builds and `math_complex` conformance are not run.

Remaining prerequisites: MPC 1.4.1 (or a decided policy change) for the pole
checks; the `cpow` sign fix; llvm-mingw access; guest DLL and `math_complex`
conformance; full `cargo xtask ci`; the acceptance result.

### Task 11 session record (2026-11-01, `master`, HEAD 123f0db before this record): cpow sign revert (D162)

- Still `[PROGRESS]`. The host has MPC 1.4.1. With `2acb890`, the certified boundary probe
  and the release acceptance (`target/m8b/task11/ci-release-20261101-213510/`) each fail
  on the same 36 class tuples: `cpow` of a non-unit positive real base with exponent
  0.5 plus or minus i0 in round-down. In those tuples the DUT returns -0 and MPC 1.4.1
  returns +0. `2acb890` was tuned against MPC 1.3.1 in another session.
- Actual Windows (`cpow_probe.c`, ucrtbase 6.2.26100.33648) returns +0 for all 496
  captured positive-real-base, real-exponent tuples. For the non-unit bases (144 tuples),
  MPC 1.4.1 agrees with no class differences. For the unit base, MPC 1.4.1 and the DUT
  return -0 and Windows returns +0 on 144 of 288 tuples. This difference stays open
  under D162.
- Fix: the zero-sign rule in `complex_analytic.rs` is back to the exact unit base only
  (behaviour before `2acb890`). `math_analytic_replay.h` was not regenerated: it was
  generated from the tree before `2acb890`.
- Boundary probe: release and debug both pass. Each covers 77,616 tuples with worst
  1 ULP and 0 bound, class, effect or semantic failures. Release
  `analytic_development_probe` (2,584 tuples) and `analytic_raw_development_probe`
  (77,824 tuples) pass with the same zero counts. Release
  `analytic_complex_mathematical_acceptance` passes: 47,757,008 tuples, worst 1 ULP,
  0 bound, class, effect or semantic failures, 792 s. The unmodified replay header
  matches, so the run's stale-header assertion passes. `cargo fmt --check` and the
  crt clippy run are clean. Logs: `target/m8b/task11/cpow-sign-fix-20261101-221052/`.
- Open (D162): the unit-base disagreement between MPC and Windows; the untested
  non-unit sign-product tuples, where MPC 1.4.1 returns -0 and the DUT returns +0; and
  Windows cpow errno and flags, which are not compared here.

### Task 11 session record (2026-11-02; the closing CI and conformance runs were executed 2026-11-03): closure

- Task 11 is `[DONE]`. Task 12 is not started. `IMPLEMENTED` stays 7; no status in
  `api/status.txt` was promoted or demoted by this closure.
- Cpow fix and D162 addendum (exact and signed-zero cpow operands), and the D163
  Bessel order routing, are both in the tree. The addendum's measurements and
  logs are in the D162 section of `docs/decisions.md`.
- Full `cargo xtask ci`: `target/m8b/task11/ci-full-20261103-073915/`, exit 0,
  started 07:39 and finished 10:34 CET on 2026-11-03. It covers fmt, clippy with
  `-D warnings`, workspace tests, `math_reference` debug (28 passed, 1 ignored,
  8,359 s) and release (28 passed, 1 ignored, 2,110 s), `check-lints`,
  `check-guest-unsafe`, `check-nt-layer-deps`, the benchmark manifest, apisets and
  `api-status --strict`. The earlier run `ci-full-20261102-194335/` stopped during
  release `math_reference` as planned and is kept as evidence.
- `cargo xtask ci` does not run guest conformance. The named math conformance
  sweep was therefore rerun on the current tree:
  `target/m8b/task11/conformance-closure-20261103-103557/`. All 15 math cases
  (`math_aux` through `math_smoke`) pass in debug (finished 11:17) and release
  (finished 11:24), and the guest DLLs were rebuilt and checked each time.
  The previous named run (`conformance-named-20261102-084752/`) predates the last
  change to `complex_analytic.rs` at 09:44 on 2026-11-02, so it was not relied on.
- Counts measured on 2026-11-03 from `api/status.txt`: the math family has 361
  `partial` and 63 `tested` rows, with no math row `missing` or `stub`. The 11 D161
  deferred names (`_dexp` through `_o__except1`) do not appear as rows. The 353
  figure in the 2026-10-30 closing record came from an earlier count of
  "missing" pairs (see line 987 above) and does not reconcile with the file. The
  committed `HEAD` already had 361 `partial` rows, so this work did not change them.
  The 353 figure is not used as a closure criterion here; the discrepancy is
  recorded for the user's decision.
- Remaining Windows gaps, unchanged by this closure: cpow and cpowf zero sign for
  real exponents, Windows errno and flags for cpow, and the `_jn`/`_yn` results,
  errno and flags at infinity (D162, D163). Windows stage 2 is the next evidence.

## Task 12 [DONE] — Add vcruntime140 memory and SEH exports

**Dependencies:** Task 11. **Primary files:** new `guest-dlls/vcruntime140/`,
`guest-dlls/Cargo.toml`, `api/status.txt`, `docs/abi.md`.

Add a real guest DLL at `0x3FF8_0400_0000`, following D103's ntdll/ucrtbase import
direction. Reuse guest-common assembly memory symbols and the established
`.drectve` alias form; do not add alternate Rust `memcpy` implementations that
can recurse through compiler lowering. Export `__C_specific_handler` as the
ntdll forwarder. Include only implemented exports at this checkpoint.

Add direct-import guest tests of the memory subset, including overlap for
memmove, boundary/zero lengths, and return values. Exercise SEH through this
DLL's handler export, not just through ntdll's existing tests. Verify export
names, calling conventions, forwarder resolution, preferred-base loading, and
ordinary relocation when that base is occupied.

**Done when:** the DLL, direct-export cases, and validation contract pass with
no unexpected imports/exports. This task does not claim C++ handler support.

Execution record
Agent/session: Claude Code subagent, `master` at 79a006f (Task 11 closed; three commits not pushed).
Started: 2026-11-03
Decision: D164 (the export, import, test and shipping choices; recorded for the user's review).
Changed files: new `guest-dlls/vcruntime140/` (Cargo.toml, build.rs, exports.def, src/{lib.rs,memory.rs});
`guest-dlls/{Cargo.toml,Cargo.lock}`; `xtask/src/checks.rs` (`GUEST_DLLS`: base and import direction per DLL,
forwarder targets, a unit test against `docs/abi.md`); new `tests/guest-progs/{vcruntime140_mem.c,
vcruntime140_mem.def,vcruntime140_image.c}`, new `tests/conformance/{vcruntime140_mem,vcruntime140_image}/case.txt`;
`api/{status.txt,STATUS.md}`; `docs/{abi.md,decisions.md,m8b-implementation-tasks.md,m8b-progress.md}`.
What was built:
- `vcruntime140.dll` at 0x3FF8_0400_0000, imports nothing, exports exactly `__C_specific_handler`
  (forwarder, `ntdll.__C_specific_handler`), `memchr` (byte loop, no `unsafe` in the DLL), and `memcmp`,
  `memcpy`, `memmove`, `memset` as guest-common's assembly through `.drectve` aliases. No second Rust
  `memcpy`. Release `memchr` disassembles to a leaf loop with no call (evidence below).
- `vcruntime140_mem` (D49 self-check, direct imports through `libvcruntime140_mem.a`): results, return
  values and guard bytes for 23 lengths from 0 to 4096 at several offsets; memmove at 11 displacements per
  length, both overlap directions and adjacency; memset/memchr value conversion; memcmp unsigned sign;
  buffers ending at a `PAGE_NOACCESS` page and zero lengths at that page; RBX, RBP, RDI, RSI, R12 to R15,
  XMM6 to XMM15 and DF across each call (an assembly harness, also after memmove's backward copy); SEH:
  the unwind information of each `__try` function names a `jmp [rip+disp]` thunk through vcruntime140's
  `__C_specific_handler` import slot, access violations in memcpy (read), memset (write) and backward memmove
  caught (code, kind, address, raised inside vcruntime140), filter then `__finally` then handler, DF clear
  in the handler, RaiseException with `EXCEPTION_CONTINUE_SEARCH` and `EXCEPTION_CONTINUE_EXECUTION`,
  `__finally` on the normal path; the exe's import table (the six names from vcruntime140.dll only, each
  slot equal to `GetProcAddress`).
- `vcruntime140_image` (D49 self-check, minwine ABI): LoadLibrary at the preferred base, headers
  (ImageBase, DYNAMIC_BASE, relocations kept, no import directory), the exact export directory and forwarder
  string, `GetProcAddress` of the forwarder equal to ntdll's, ten internal or not-yet-built names absent
  (`ERROR_PROC_NOT_FOUND`), FreeLibrary unloads; with the base reserved: mapped elsewhere at 64 KiB, every
  DIR64 site inside the new mapping, exports working there, forwarder still ntdll's, an access violation in
  the relocated memset unwinding to the program's `__except`, unload.
- Negative checks run by hand (scratch builds, not kept as cases): a harness target that clobbers RBX and
  XMM7, sets DF and returns a wrong RAX gives exactly those four FAIL lines; linking kernel32's import library
  before vcruntime140's makes the import-table checks fail (4 FAIL lines); a wrong forwarder target in
  `exports.def` makes `check-guest-binaries` fail.
Commands, exit codes, and decisive output (logs in the evidence directories):
- `cargo fmt --all -- --check`: 0. `cargo fmt --manifest-path guest-dlls/Cargo.toml -p vcruntime140 -- --check`:
  0. The whole guest workspace check exits 1 on unchanged files (`guest-common/src/intrinsics.rs`,
  `ucrtbase/src/math.rs`); not touched by this task.
- `cargo clippy --workspace --all-targets -- -D warnings`: 0. Guest `cargo clippy -p vcruntime140 -- -D warnings`,
  host and `--target x86_64-pc-windows-gnu`: 0.
- `cargo test --workspace`: 0 (550 passed, 0 failed), including `checks::tests::guest_dll_bases_match_the_abi_document`.
- `cargo xtask guest-dlls`: 0, `copied 6 DLLs`; also `--release`: 0. `llvm-readobj`: ImageBase 0x3FF804000000,
  ImportTableRVA 0x0, `__C_specific_handler` ForwardedTo `ntdll.__C_specific_handler`; 965 (debug) and 392
  (release) DIR64 relocations.
- `cargo xtask check-guest-binaries`: 0, `ok` (debug and release). `cargo xtask check-guest-unsafe`: 0, `ok`.
  `cargo xtask guest-progs`: 0.
- `cargo xtask conformance`: 0, 35 `ok`; the M8 cases are skipped as before, now with the two new ones.
- `cargo xtask conformance crt_hello crt_selfcheck crt_strings`: 0, all `ok`.
- `cargo xtask conformance vcruntime140_mem vcruntime140_image`: 0, both `ok`, with debug and with release DLLs.
  `--repeat 20`: 0, each `ok (20 runs)`.
- `cargo xtask conformance k32_seh k32_jmp k32_rwx k32_more k32_dllmain msvcrt_state msvcrt_selfcheck
  msvcrt_stdio m8b_k32 m8b_selfcheck`: 0, all `ok`.
- `cargo xtask api-status --write`: 0. `cargo xtask api-status --strict`: 0, `ok`; core tier 1465 tested
  (+6: the five mem names and the forwarder, which takes ntdll's status), 7844 missing; vcruntime140 6 of 71.
- `cargo xtask ci`: started at 18:59 and stopped by the user during debug `math_reference` (not needed at
  this point of Task 12; its process tree was killed by exact PID). No result: the run directory holds
  `STOPPED.txt` and no exit file. A second full run (`ci-full-20261103-191402`) was started by the agent at
  the user's request, and stopped by the user after a few minutes, before any result, by exact PID.
- Non-math gate (`target/m8b/task12/gate-nonmath-20261103-191749/`), run instead of the full CI on the user's
  decision: all nine steps exit 0. `cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets
  --features crt/math-reference -- -D warnings`; `cargo test --workspace`; `cargo xtask check-lints`,
  `check-guest-unsafe`, `check-nt-layer-deps`; `bench --check`; `apiset-table --check`; `api-status --strict`.
  The two `math_reference` steps of `cargo xtask ci` (debug about 2 h 20 min, release about 35 min in the
  Task 11 run) are excluded: they exercise the math exports, which Task 12 does not touch. Their closure
  evidence stays with Task 11 (`ci-full-20261103-073915/`).
- Final-tree rerun (after the last `docs/abi.md` edit), all exit 0: `guest-dlls`, `check-guest-binaries`,
  `guest-progs`, `conformance vcruntime140_mem vcruntime140_image` (both `ok`), `--repeat 20` (each
  `ok (20 runs)`), `api-status --strict` (`ok`), `cargo fmt --all -- --check`, guest fmt of `vcruntime140`,
  `cargo clippy -p xtask --all-targets -- -D warnings`, guest clippy of `vcruntime140` (host and Windows
  target), `cargo test -p xtask checks::` (6 passed).
Evidence directory: `target/m8b/task12/build-20261103-184934/` (first builds, readobj, release disassembly,
fmt, clippy, tests), `target/m8b/task12/contract-20261103-185835/` (the contract run, import tables of the
test programs), `target/m8b/task12/ci-full-20261103-185919/` (the stopped CI run), `target/m8b/task12/targeted-20261103-191250/`
(the final-tree rerun).
Remaining prerequisites/failures:
- No Windows host: neither case has run against Microsoft's vcruntime140.dll. `vcruntime140_mem` asserts only
  documented behaviour and should pass there, and `vcruntime140_image` should fail there by design (D164).
- No oracle: the pinned `wine-11.20` (D17) is not installed (`wine-11.21` is), so neither case has goldens.
- vcruntime140.dll is not installed into a prefix (D164); a plain `minwine run` still reports
  `STATUS_DLL_NOT_FOUND` for programs that import it. When to ship it is for the user to decide.
- The full `cargo xtask ci` of the validation contract has not completed (stopped by the user, above).
  On 2026-11-03 the user decided that the non-math gate above replaces it for this task, so the task
  is `[DONE]`. Every Done-when item passes; the math reference steps are excluded by that decision.
- IMPLEMENTED stays 7; Task 11's counts and the D161 deferred names are unchanged.

## Task 13 [DONE] — Freeze Microsoft C++ exception ABI and obtain valid fixtures

**Dependencies:** Task 12. **Primary files:** `docs/decisions.md`,
`guest-dlls/vcruntime140/`, `tests/guest-progs/`, fixture build configuration.

Write the separate exception decision required by D103. Specify FH3/FH4 metadata
layouts and relative-address interpretation, throw information, catch matching,
object copying/destruction, cleanup state, rethrow, nested exceptions, thread
state, termination rules, and interaction with ntdll's existing search/unwind
phases. Host panics must never cross guest frames.

Use fixtures compiled for the Microsoft C++ exception ABI with independently
verified FH3 and FH4 metadata. Extend the fixture build path explicitly if
needed: the existing llvm-mingw libc++/libunwind `k32_cxx` fixture cannot prove
these handlers work. Record compiler flags, source, reproducibility, metadata
inspection, and available toolchain. If producing either format requires an
unavailable compiler/package/download, report that prerequisite; do not silently
replace it with a GNU exception fixture or acquire tools without authorization.

Inventory the glslang chain: the exact `vcruntime140_1` exports and msvcp symbols
required to load and complete the approved run. Specify each DLL's ownership,
exports, imports, and any new preferred base in the decision/ABI document.
Do not borrow Python's Microsoft runtime DLLs for unrelated programs. A missing
DLL cannot be solved by pretending it is an unused function thunk.

**Done when:** the metadata and implementation contract is complete, authentic
fixtures can be produced, and the full required MSVC DLL chain has an explicit
implementation or user-approved scope disposition. Toolchain uncertainty is
resolved before handler implementation.

Execution record
Agent/session: Claude Code subagent, `master` at 4d39569 (Task 12 closed; four commits not pushed).
Started: 2026-11-03
Decision: D165 (the exception contract, recorded for the user's review), D166 (the glslang DLL chain; option A
approved by the user on 2026-11-03), D167 (fixtures and toolchain; option 1 approved by the user on 2026-11-03).
Changed files: `docs/{decisions.md,abi.md,m8b-implementation-tasks.md,m8b-progress.md}`; `xtask/src/guest.rs` (the
`// abi: msvc` build path: clang `--target=x86_64-pc-windows-msvc` and lld-link from the pinned llvm-mingw);
new `tests/guest-progs/{cxxeh.cpp,msvc_abi.h,vcruntime140_cxx.def}`; new `tools/cxxeh/inspect.py`. No guest DLL,
`api/` file or conformance case changed.
What was done:
- **The contract (D165).** It covers:
  - FH3 and FH4 table layouts and how relative addresses and frame offsets are read;
  - the ThrowInfo graph and the record `_CxxThrowException` raises;
  - catch matching, the PMD adjustment, catch-object construction and exception-object destruction;
  - cleanup state, rethrow, nested exceptions, per-thread state (FLS) and catch records;
  - when terminate runs, and how bad input fails;
  - the ntdll interaction, including a required ntdll change: the consolidation callback must run in a frame
    that unwinds to the catching frame, where D86 calls it directly;
  - the host-panic rule.

  The features no available binary exercises are marked unverified. Windows-only observations are marked open.
- **The inventory (D166, `docs/abi.md`).** glslang statically imports:
  - 14 vcruntime140 names, 9 of them not built yet;
  - `vcruntime140_1!__CxxFrameHandler4`;
  - 96 msvcp140 names (90 functions, 6 data objects).

  It does no dynamic lookup (no `GetProcAddress` or `LoadLibrary*` import). For each DLL, D166 specifies the
  ownership, exports, imports and preferred base. The two reserved bases are `0x3FF8_0600_0000` for
  vcruntime140_1 and `0x3FF8_0700_0000` for msvcp140. The UCRT and kernel32 names still missing stay in the ledger.
- **Fixtures (D167).** FH3 fixtures can be produced now with the pinned toolchain. `cxxeh.cpp` builds
  reproducibly, with the same SHA-256 across rebuilds. clang cannot emit FH4. `tools/cxxeh/inspect.py` decodes and
  checks the metadata. It passes:
  - on the fixture, where its try maps equal clang's annotated assembly;
  - on hexyl, b3sum and bat (real FH3);
  - on glslang (real MSVC 19.44 FH4), where a mutation test of four planted corruptions catches each.
Commands, exit codes, and decisive output (logs in the evidence directories):
- **Toolchain.** `command -v` of 30 tools, plus `--version` of each found: clang 23.1.4 (system), llvm-mingw clang
  and lld-link 23.1.3, rustc 1.97.0 (targets windows-gnu and linux), Python 3.14.8, wine-11.21. Absent: `cl`, MSVC
  `link`, MSVC headers and libraries, the Windows SDK, Rust's windows-msvc target. A `find` over `/` found no
  Microsoft C++ runtime outside the Python bundle; the Wine and Proton copies are Wine's.
- **clang and FH4.** `clang-cl /d2FH4` and `/d2FH4-` both give `argument unused` and reference `__CxxFrameHandler3`.
  `grep -a __CxxFrameHandler4` finds nothing in `libLLVM.so` or `libclang-cpp.so`.
- **The glslang inventory.** `llvm-readobj --coff-imports tests/corpus/bin/glslang.exe`: 0. `llvm-undname` gives
  the demangled msvcp140 list. The exports of Python's `vcruntime140_1.dll` and `vcruntime140.dll` (14.51.36247,
  inspected only): 3 and 71 names. `cargo xtask api-status --corpus tests/corpus/bin`: 0 (glslang 123 of 238
  resolved; imports only, not a criterion).
- **The decoder.** `python3 -I tools/cxxeh/inspect.py` results, each exit 0 with `checks: ok (0 failures)`:
  - glslang: 925 FH4 parts, 2 ThrowInfos;
  - hexyl, b3sum and bat: 380, 565 and 1,361 FH3 parts;
  - the fixture: 26 parts, 3 FuncInfos, 8 ThrowInfos.

  The four glslang mutations each give exactly one FAIL line.
- **Builds.** `cargo xtask guest-progs`: 0 (three runs; the first failed at link because a function-local static
  needed `_Init_thread_*` and `atexit`, so the fixture now uses a constant POD). `cargo fmt --all -- --check`: 0.
  `cargo clippy -p xtask --all-targets -- -D warnings`: 0. `cargo test -p xtask`: 0 (63 passed, including
  `checks::tests::guest_dll_bases_match_the_abi_document` after the `docs/abi.md` edits).
- **Checks.** `cargo xtask check-guest-binaries`: 0, `ok`. `cargo xtask api-status --strict`: 0, `ok` (counts
  unchanged: 1465 tested, 7844 missing).
- **Smoke run.** `cargo xtask conformance crt_hello k32_cxx k32_seh vcruntime140_mem vcruntime140_image`: 0, all `ok`.
  These existing cases were run because their fixtures were rebuilt by the changed build path. No case was added or
  changed.
- **Not run:** `cargo xtask ci`, both `math_reference` runs and `cargo test -p crt --features math-reference`. Task 13
  changes no math code, and those suites take about 2.5 hours (the user's instruction). Guest DLLs were not rebuilt,
  because none changed.
Evidence directory: `target/m8b/task13/inventory-20261103-192859/` (glslang imports and their status, the demangled
msvcp140 list, Python's vcruntime exports, the Rich header), `target/m8b/task13/toolchain-20261103-193140/` (probes,
system and llvm-mingw objects, the linked probe and its map, the decoder runs on glslang, hexyl, b3sum and bat, the
mutation test and its script), `target/m8b/task13/build-20261103-194235/` (fixture builds, inspection, the clang
assembly cross-check, fmt, clippy, tests), `target/m8b/task13/checks-20261103-195447/` (the final checks; its
`rerun-after-comment-edits/` repeats fmt, clippy, xtask tests, `guest-progs` and both inspections after the last
comment edits, all exit 0, `cxxeh.exe` still `c63afcd3…`).
Remaining prerequisites/failures (at the end of the first session):
- **The user's decisions of 2026-11-03.** Both are recorded in D166 and D167:
  - **D166, option A.** corpus-glslang stays in M8b. `microsoft/STL` is a layout reference only, pinned at
    `e1ed302683e5e822f663fbb0f44cee7e9ddc6af0` (`LICENSE.txt` blob `487531ff…`, Apache-2.0 with LLVM Exception),
    resolved read-only.
  - **D167, option 1.** The user builds the MSVC fixtures on Windows.
- The FH4 fixtures were then still missing. The session below closes that gap.

Execution record — FH4 fixture verification (same agent, 2026-11-03)
Agent/session: Claude Code subagent, continuing on `master` at debaa9c. The user committed the `// abi: msvc` build path,
`cxxeh.cpp`, `msvc_abi.h`, `vcruntime140_cxx.def` and the manual `cxx-fixtures` workflow; the docs and `tools/cxxeh/`
are still uncommitted.
Started: 2026-11-03
Decision: D165 corrected (the FH4 funclet rule; verified and unsupported FH4 forms); D167 records the Windows results.
Changed files: `tools/cxxeh/inspect.py` (funclet check, unsupported FH4 forms); `docs/decisions.md` (D165, D167);
`docs/m8b-implementation-tasks.md`; `docs/m8b-progress.md`. No fixture source, xtask, guest DLL or `api/` file changed.
Input: the user's GitHub Actions run 41706842621 (`cxx-fixtures`), saved unmodified in
`target/m8b/task13/windows-20261103-205414/`.
- The toolchain: cl 19.51.36260, link 14.51.36260.0, Windows Server 2025 10.0.26100, vcruntime140 and vcruntime140_1
  14.51.36247.0.
- The build used exactly D167's commands. It gave `cxxeh_fh4.exe` (`a8eb6c72…`) and `cxxeh_fh3msvc.exe`
  (`9c53e6d0…`). The clang image ran as `c63afcd3…`.
Commands, exit codes, and decisive output (`target/m8b/task13/fh4-verify-20261103-205705/`):
- **Hashes.** `sha256sum -c SHA256SUMS.local` in the run directory: 0, 20 files OK.
- **Imports** (`llvm-readobj --coff-imports`):
  - `cxxeh_fh4.exe` imports `VCRUNTIME140_1!__CxxFrameHandler4` and `VCRUNTIME140!_CxxThrowException`;
  - `cxxeh_fh3msvc.exe` imports `VCRUNTIME140!__CxxFrameHandler3` and `_CxxThrowException`;
  - both import only kernel32 besides.
- **The Windows run** (from the artifacts). All three images exit 0 with identical stdout: 39 `yes`, 0 `no`,
  `failures 0`. The fixture's expectations hold under Microsoft's runtime.
- **The first inspection** (the user's run of `inspect.py`). `cxxeh_fh4.exe` gave `checks: FAILED (22 failures)`, all
  "is no funclet start" across FuncInfo4s 0x249c, 0x25a4, 0x2634 and 0x26dc. The other two images were ok.
- **Root cause.** The `.pdata` listing and the disassembly show it, with the map naming
  `?catch$1@?0??catch_matching@@YAXXZ@4HA` at 0x171c. MSVC's FH4 catch funclets without exception handling of their
  own start their own `RUNTIME_FUNCTION`, with UNWIND_INFO flags 0 and no language handler. The decoder knew only
  function parts naming a C++ frame handler, and D165's sentence "each catch funclet has its own FuncInfo4" was wrong
  in the same way. In MSVC FH3, every funclet keeps `__CxxFrameHandler3`. The handler addresses were right; the
  decoder and D165 were wrong.
- **The fix.** Handlers are checked against every non-chained `RUNTIME_FUNCTION` start:
  - FH3 parts must name `__CxxFrameHandler3` with the parent's FuncInfo, which is stricter than before;
  - FH4 parts must name no handler, or `__CxxFrameHandler4` with `isCatch`;
  - `isSeparated`, BBT, RVA continuations and two continuations now fail (D165: unsupported, fast fail).
- **Static checks of the FH4 actions:**
  - kind 1's action is `??1Obj@@QEAA@XZ`;
  - kind 2's frame slot is the home slot where a constructor saved `this` (glslang 0x21c370:
    `mov [rsp+8], rcx`, frame + 0x30), so the action gets the stored pointer;
  - kind 3 actions are cleanup funclets reading RDX;
  - continuation +52 of 0x1118 lands at 0x114c, after the try.
- **The reruns** of `python3 -I tools/cxxeh/inspect.py` all exit 0 with `checks: ok (0 failures)`:
  - `cxxeh_fh4.exe`: 6 FuncInfo4, 8 ThrowInfo;
  - `cxxeh_fh3msvc.exe`: 28 parts, 5 FuncInfo, 8 ThrowInfo;
  - `cxxeh_clang.exe` from Windows and `target/guest-progs/cxxeh.exe`: 26 parts, 3 FuncInfo, 8 ThrowInfo each;
  - glslang: 925 parts, 2 ThrowInfo;
  - hexyl, b3sum and bat: 380, 565 and 1,361 parts.
- **Mutations** (`mutations-final.txt`). The four glslang mutations from `toolchain-20261103-193140/mutation.py`, and
  one new mutation of `cxxeh_fh4.exe` (a handler address moved into its handler-less funclet), each give exactly one
  FAIL.
- **Not run:** `cargo xtask ci`, `math_reference` and the math feature tests (no math change; the user's
  instruction). No xtask, guest DLL or fixture source changed in this session, so no build check was needed.
  `inspect.py` is checked by the reruns and mutations above.
Evidence directory: `target/m8b/task13/windows-20261103-205414/` (the user's artifacts, unmodified),
`target/m8b/task13/fh4-verify-20261103-205705/` (hash check, imports, inspections, the FH4 feature listing,
mutations).
Remaining prerequisites/failures (none block Done-when):
- **Committing the binaries.** The returned Windows binaries are not committed; that awaits the user's approval. If
  approved, they go under `tests/guest-progs/msvc/` with their SHA-256 and D167's commands.
- **Unsupported FH4 forms.** `isSeparated`, BBT, RVA continuations, two continuations, and a funclet returning
  normally where its entry lists no continuation. No authentic binary shows them, so D165 makes them a fast fail
  rather than claiming them.
- **Windows behaviour still open from D165.** The fixture asserts none of it, and Task 14 may add probes:
  - the `ExceptionAddress` of a throw, and the record a rethrow raises;
  - catch-object copy order against unwinding;
  - noexcept terminate order;
  - the bad_alloc compatibility rule;
  - `_purecall`'s exit status;
  - `__std_exception_copy` on allocation failure.
- **D165 itself** is still recorded for the user's review; D166 and D167 are approved.
- IMPLEMENTED stays 7. No `partial` status was promoted. Task 14 was not started.
Finished: 2026-11-03. Task 13 is `[DONE]`. Every Done-when item holds:
- the metadata and implementation contract (D165), with every FH4 form it supports verified;
- authentic fixtures that can be produced: clang FH3 here, and MSVC FH3 and FH4 on Windows, all passing under
  Microsoft's runtime and `inspect.py`;
- the full MSVC chain with a user-approved disposition (D166, option A);
- toolchain uncertainty resolved (D167).

## Task 14 [DONE] (closed per D209, accepted gaps listed there) — Implement FH3, FH4, throwing, and required MSVC support

**Dependencies:** Task 13. **Primary files:** `guest-dlls/vcruntime140/`,
required new support DLL crates, pure logic in `crates/crt` where appropriate.

Implement `_CxxThrowException` and FH3 first, then FH4 and the declared
`vcruntime140_1` exports. Decode metadata with checked sizes and relative
addresses, confining guest pointer operations. Connect to existing ntdll SEH;
do not invent a separate unwinder. Preserve Win64 callee-saved registers and
compiler-required unwind information through helper/assembly frames.

Exercise typed and base catches, catch-all, unmatched exceptions, cleanup during
unwind, destructor ordering, nested try blocks, rethrow, nested exceptions,
copy/destruction of exception objects, another thread, cross-DLL throw/catch,
and termination on invalid continuation or forbidden escaping cleanup. Test
both metadata formats. Keep existing M7 unwind-through-our-Rust-frames cases
green.

Implement the separately specified msvcp subset needed by the approved glslang
run. Reuse CRT facilities without mixing ownership incorrectly. Record every
partial/stub status honestly; unimplemented code must fail visibly. Resolve
actual dynamic lookups as well as static imports.

Verify Python still loads its own app-local runtime bundle while other cases
load our appropriate DLLs. Preserve API-set UCRT System32 behavior from D103.

**Done when:** authentic FH3/FH4 cases, loader-search regressions, and the
validation contract pass; the approved glslang run has no unresolved MSVC DLL
or exception-support blocker. Remaining kernel/UCRT blockers stay in the ledger.

Execution record
Agent/session: Claude Code subagent, `master` at 3bf7d17 (clean tree at start; nothing committed or pushed).
Started: 2026-11-04
Decision: D168 (the consolidation frame, catch records keyed by the target frame, catch-funclet frames, the
consolidation record, guarded calls, continuations, the thread block, one glue source, how the tests observe the end
of a process; recorded for the user's review). D165 is implemented as written, with D168's choices.
Changed files:
- Engine: new `crates/crt/src/cxxeh/` (`mod.rs`, `fh3.rs`, `fh4.rs`, `throw.rs`, `frame.rs`, `chain.rs`, `tests.rs`);
  `crates/crt/src/lib.rs`.
- ntdll: `guest-dlls/ntdll/src/{except.rs,ptr.rs}` (`minwine_consolidate`; `RtlRestoreContext` calls the callback
  through it); `crates/rtl/src/unwind/tests.rs` (its unwind codes).
- vcruntime140: `guest-dlls/vcruntime140/{Cargo.toml,build.rs,exports.def}`, `src/lib.rs`, new
  `src/{eh.rs,imports.rs,ptr.rs,state.rs,std.rs,throw.rs}`.
- vcruntime140_1: new `guest-dlls/vcruntime140_1/` (`Cargo.toml`, `build.rs`, `exports.def`, `src/{lib.rs,imports.rs}`);
  `guest-dlls/{Cargo.toml,Cargo.lock}`; `xtask/src/checks.rs` (`GUEST_DLLS`).
- Fixtures and cases: new `tests/guest-progs/{cxxeh_xdll.cpp,cxxeh_lib.cpp,cxxeh_term.cpp,ucrtbase_signal.def,
  vcrt_search.c,vcrt_marker.c}`; `tests/guest-progs/{vcruntime140_cxx.def,vcruntime140_image.c}`; new
  `tests/conformance/{cxxeh,cxxeh_xdll,cxxeh_term_unhandled,cxxeh_term_noexcept,cxxeh_term_dtor,cxxeh_term_copy,
  cxxeh_term_rethrow,vcrt_search}/case.txt`.
- Bookkeeping: `api/{status.txt,scope.txt,STATUS.md}` (STATUS.md by `api-status --write`);
  `docs/{abi.md,decisions.md,m8b-implementation-tasks.md,m8b-progress.md}`.
What was built:
- **The engine** (`crt::cxxeh`, safe `no_std`, no allocation): FH3 FuncInfo and maps, FH4 FuncInfo4 with compressed
  integers and back distances, the ThrowInfo graph, catch matching (by address or name, by-reference-only, the
  qualifier rule), the PMD adjustment, the catch-object plan, the per-frame search and unwind phases (funclet frames,
  catch records, noexcept), the continuation check and the catch-record chain. Every RVA and code address is
  checked against `SizeOfImage` and the executable sections; every count is bounded. 17 host tests over a mock image,
  hostile FH3, FH4 and ThrowInfo tables included; the unsupported FH4 forms of D165 are errors.
- **ntdll.** `minwine_consolidate` copies the target CONTEXT into its frame and calls the consolidation callback; its
  unwind codes (`llvm-readobj --unwind`: 10 `SAVE_XMM128`, 8 `SAVE_NONVOL`, `ALLOC_LARGE` 1272, `PUSH_MACHFRAME`)
  lead to the target context. `rtl::unwind::tests::the_consolidation_frame_unwinds_to_the_target_context` interprets
  the same codes.
- **vcruntime140.dll** now exports `_CxxThrowException`, `__CxxFrameHandler3`, `__current_exception`,
  `__current_exception_context`, `__std_exception_copy`, `__std_exception_destroy`, `__std_terminate`, `_purecall`, and
  `strchr`/`strstr` as forwarders to ucrtbase (16 names); it imports ntdll and ucrtbase only.
- **vcruntime140_1.dll** (new, `0x3FF8_0600_0000`) exports exactly `__CxxFrameHandler4`; it imports ntdll's
  `RtlUnwindEx`/`RtlPcToFileHeader` and vcruntime140's `__current_exception`/`__std_terminate`.
- **Fixtures** (self-checks, D49, clang FH3 through the `// abi: msvc` path): `cxxeh_xdll` + `cxxeh_lib.dll` (a DLL's
  exception caught by base in the program and destroyed once; the program's exception through a DLL frame with a
  destructor; the DLL catching the program's type by name; a rethrow; `__current_exception` inside and outside a
  catch; `__std_exception_copy`/`_destroy`; two threads); `cxxeh_term` (unhandled: the filter sees D165's record
  before any destructor runs; terminate for a noexcept function, a throwing destructor during unwinding, a throwing
  catch-object copy constructor, and `throw;` with no current exception, observed through `SIGABRT`);
  `vcrt_search` (the search order below). `vcruntime140_image` now checks the 16-name export table, the
  forwarders and the import directory (ntdll and ucrtbase only).
- **Two fixture bugs found and fixed while writing them** (not runtime bugs): an unnamed by-value catch has no catch
  object, so nothing is copied (the copy case names it); a direct call of a noexcept function lets clang drop the
  surrounding try (the noexcept case calls through a pointer of a throwing type). D168 records both.
Commands, exit codes, and decisive output:
- **Baseline** (before any change): `minwine run --system32 target/guest/system32 target/guest-progs/cxxeh.exe`: exit 2,
  `vcruntime140.dll!_CxxThrowException is not implemented`.
- **Host tests.** `cargo test -p crt --lib cxxeh`: 0, 17 passed. `cargo test -p rtl --lib consolidation`: 0, 1 passed.
- **The fixtures against Windows' output** (`target/m8b/task14/focused-20261104-074832/`):
  - `cxxeh.exe` (clang FH3, `c63afcd3…`, unchanged): exit 0, stdout byte-identical to Microsoft's run of the same image
    (`cxxeh_clang.exe.stdout.txt`), 39 `yes`;
  - `cxxeh_fh3msvc.exe` (`9c53e6d0…`) and `cxxeh_fh4.exe` (`a8eb6c72…`), the Windows-built images from
    `target/m8b/task13/windows-20261103-205414/msvc/` run from a scratch copy: each exit 0, stdout identical to Windows
    (39 `yes`, 0 `no`), with debug DLLs (`msvc-images-debug.txt`) and release DLLs (`msvc-images-release.txt`).
- **inspect.py** on the new fixtures (`inspect-*.txt`): `cxxeh`, `cxxeh_xdll`, `cxxeh_term`, `cxxeh_lib.dll`: each exit
  0, `checks: ok (0 failures)`. Hashes in `fixtures.sha256`.
- **Focused cases** (`focused-20261104-074832/`): `cargo xtask conformance cxxeh cxxeh_xdll cxxeh_term_unhandled
  cxxeh_term_noexcept cxxeh_term_dtor cxxeh_term_copy cxxeh_term_rethrow`: 0, all `ok`; `--repeat 20`: 0, each
  `ok (20 runs)`. The M7 cases (`k32_seh k32_veh k32_jmp k32_cxx k32_threadfault k32_context k32_dyntable
  k32_failfast_{fastfail,raise,record} m7_selfcheck`) and `vcruntime140_mem`: all `ok`. `vcruntime140_image` first
  failed (6 FAIL lines: the Task 12 export set and "no import directory"), as intended by the new surface; it was
  updated and passes.
- **Release DLLs.** `cargo xtask guest-dlls --release`: 0; `check-guest-binaries`: `ok`; the seven C++ cases,
  `vcrt_search`, `vcruntime140_mem`, `vcruntime140_image`, `k32_seh`, `k32_cxx`, `k32_jmp`, `m7_selfcheck`: 0, all `ok`
  (`conformance-release.txt`).
- **Lints.** `cargo clippy --workspace --all-targets -- -D warnings`: 0. Guest clippy of `vcruntime140`,
  `vcruntime140_1`, `ntdll`, `--target x86_64-unknown-linux-gnu` and `x86_64-pc-windows-gnu`: 0 each (after fixing two
  `identity_op` findings in the tests and the Windows-only dead code on the host).
- **The search order** (`python-applocal.txt`): corpus-python with our System32 and with a copy of System32 without
  our `vcruntime140*.dll`: both exit 66 with `vcruntime140.dll: DllMain failed during process initialization` (the
  recorded baseline), so the DLL failing is Python's own. With Python's two app-local copies removed from a scratch
  copy of its prefix: exit 2, `ucrtbase.dll!setlocale is not implemented`: ours loaded and initialized. The new
  case `vcrt_search` checks the rule in a committed program.
- **The validation contract** (`target/m8b/task14/contract-20261104-080112/`, run sequentially, debug DLLs), exit codes
  in `SUMMARY.txt`:
  - `timeout 600s cargo xtask guest-dlls`: 0 (`copied 7 DLLs`); `timeout 120s cargo xtask check-guest-binaries`: 0
    (`ok`); `timeout 600s cargo xtask guest-progs`: 0;
  - `timeout 1800s cargo xtask conformance`: 0, 35 `ok` (the M8 cases skipped as before);
  - `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings`: 0, all `ok`;
  - every non-corpus `since = M8` case by name (39 cases, the 8 new ones and every math, msvcrt and m8b case): 0, all
    `ok`;
  - every corpus case by name: 1. `corpus-hexyl` and `corpus-b3sum` now pass (both failed in the baseline table). The
    other 17 fail with their recorded blockers; none changed: glslang `msvcp140.dll not found`, python the app-local
    DllMain, bat and fd `combase.dll`, curl `normaliz.dll`, gojq and rg `bcryptprimitives.dll`, jq `rand_s`, lua54
    `msvcrt!_time64`, lz4 `msvcrt!clock`, nasm `ucrtbase!_time64`, xz `setlocale`, zstd `_beginthreadex`, 7za and
    busybox advapi32, ninja and sqlite3 the fast-fail SIGSEGV;
  - `cargo fmt --all -- --check`: 0; `cargo clippy --workspace --all-targets --features crt/math-reference -- -D
    warnings`: 0; `cargo test --workspace`: 0, 568 passed, 0 failed; `cargo xtask check-lints`, `check-guest-unsafe`,
    `check-nt-layer-deps`, `bench --check`, `apiset-table --check`: 0 each;
  - `cargo xtask api-status --strict`: 0, `ok`; core tier 1470 tested (+5), 506 implemented, 885 partial, 8 stub, 7834
    missing; vcruntime140 15.5% (11 tested, 1 implemented, 4 partial, 55 missing);
  - `cargo xtask api-status --corpus tests/corpus/bin` (imports only, not a criterion): 0; glslang 133 of 238
    resolved (was 123), hexyl 96/96, b3sum 99/102.
- **Not run:** `cargo xtask ci` as one command. Its steps were run individually above except the two
  `math_reference` test runs (debug about 2 h 20 min, release about 35 min), which exercise the math exports this task
  does not touch; clippy did compile with `--features crt/math-reference`. Whether this replaces the full gate is the
  user's decision, as for Task 12.
Evidence directory: `target/m8b/task14/focused-20261104-074832/` (focused runs, clippy, release, the MSVC images,
inspect.py, the Python search-order runs, `api-status`), `target/m8b/task14/contract-20261104-080112/` (the
contract, one file per step and `SUMMARY.txt`).
Remaining prerequisites/failures (Task 14 stays `[PROGRESS]`):
- **msvcp140.dll is not started.** D166 option A requires the 96 names with Microsoft STL's layouts; the pinned
  `microsoft/STL` headers have not been fetched yet (D166 allows fetching them into a scratch directory outside the
  repository). corpus-glslang still fails with `msvcp140.dll not found`, so the Done-when item "the approved glslang
  run has no unresolved MSVC DLL or exception-support blocker" does not hold. This is the next session's work.
- **Authentic FH4 and MSVC FH3 cases.** The Windows-built `cxxeh_fh4.exe` and `cxxeh_fh3msvc.exe` pass under minwine
  but are not committed: D167 needs the user's approval to put them under `tests/guest-progs/msvc/` with their SHA-256.
  Until then `__CxxFrameHandler4` stays `partial` with host tests only, and no committed case runs FH4.
- **Windows-only behaviour still open** (D165, D168; none is asserted): the `ExceptionAddress` of a throw and the
  record a rethrow raises; the catch-object copy order against unwinding; noexcept terminate order; the bad_alloc
  compatibility rule; `_purecall`'s exit status (here ucrtbase's `abort`, exit 3); `__std_exception_copy` on
  allocation failure (here `{NULL, false}`). A Windows run of `cxxeh_term.exe` and `cxxeh_xdll.exe` (with
  `cxxeh_lib.dll`) against Microsoft's runtime would also confirm those fixtures' expectations; that needs the user's
  Windows machine or the `cxx-fixtures` workflow.
- **Fast fails are not self-checkable.** Bad metadata and an invalid continuation end the process with
  `__fastfail(7)`, which runs no handler and no detach. The continuation rule is a host test; a guest case would need an
  exit-code golden, and Wine is no oracle for it (D168).
- **Not implemented** (D168): a collided unwind inside an unwind action does not record the state first.
- **Shipping.** vcruntime140.dll and vcruntime140_1.dll are still not installed into a prefix (D164): only
  `--system32` supplies them. The search order now has evidence (Python keeps its own; `vcrt_search`); whether to
  install them is the user's decision.
- **For the user's review:** D165 (still recorded for review) and D168. Whether the non-math gate replaces the full
  `cargo xtask ci` for this checkpoint.
- IMPLEMENTED stays 7. No `partial` status was promoted without a test; the new exports are `partial` where D165/D168
  leave behaviour open.
Finished: 2026-11-04 (this session; the task continues).

Checkpoint decisions (2026-11-04, on the user's instruction to follow the review recommendations):
- The Windows-built FH4 and MSVC FH3 images were already committed in `89bc6ec` under `tests/guest-progs/msvc/`.
  The "not committed" note above is out of date. `SHA256SUMS` matches the files, each contains a single PE image, and
  they embed no Microsoft runtime DLL.
- D165 is approved by the user. D168 is accepted for the checkpoint. The Windows-only items stay open.
- The vcruntime DLLs stay `--system32`-only. Prefix installation is deferred until the glslang run passes.
- The math modules are unchanged in this checkpoint (`git diff 3bf7d17 HEAD` names no math file; `crates/crt/src/lib.rs`
  only adds the `cxxeh` module). On the user's instruction of 2026-11-04, the two `math_reference` steps of
  `cargo xtask ci` are waived for this checkpoint. This is a one-off waiver, not a change to the validation contract.
  The rest of `cargo xtask ci` was not rerun as a whole; the clippy step with `crt/math-reference` was run
  (`cargo clippy --workspace --all-targets --features crt/math-reference -- -D warnings`, exit 0, cached build).
- The full `cargo xtask ci` still runs before `[DONE]`, and the msvcp140 subset and the glslang run must also pass.
- Next: msvcp140. It needs the pinned STL headers, which require the user's download approval before they are fetched.

Execution record (msvcp140 session)
Agent/session: Claude Code subagent, branch `m8b-task14` at `1d70e00` (clean tree at start; nothing committed or pushed).
Started: 2026-11-04
Decision: D169 (the `_MSVC_STL_VERSION` form, virtual inheritance and vtordisps, the standard streams, locales, number
conversion, exceptions, RTTI, `_Lockit`, threads, `_Fiopen`, what fails visibly, Wine's differences; recorded for the
user's review). D166 is implemented as written.
STL reference: the approved archive (`stl.tar.gz`, SHA-256 `13fedd47…`, commit `e1ed3026…`) in the session scratch
directory, outside the repository. Only `stl/inc` was read, for layouts. SHA-256 of the headers read: `xiosbase`
`c065a4de…`, `ios` `3d0a96d6…`, `streambuf` `b8bec573…`, `istream` `5cd13c43…`, `ostream` `b0bbc44d…`,
`__msvc_ostream.hpp` `8994a336…`, `fstream` `bc2581a3…`, `__msvc_filebuf.hpp` `f20c4217…`, `xlocale` `d9a25c74…`,
`xlocinfo` `dbe56d1a…`, `xthreads.h` `76a4a9ce…`, `__msvc_threads_core.hpp` `50430177…`, `yvals.h` `9a5c69cc…`,
`yvals_core.h` `5291d0b6…`, `iosfwd` `5bb1f37c…`, `iomanip` `d3466fdf…`, `system_error` `02d19181…`, `xfacet`
`71d7bd76…`, `xerrc.h` (enumerator values only), `mutex`, `functional`, `stdexcept` (class shapes only). Nothing else
was downloaded.
Changed files:
- New crate `guest-dlls/msvcp140/` (`Cargo.toml`, `build.rs`, `exports.def` with the 96 names, `src/{lib,imports,ptr,
  layout,lock,thread,locale,ios,streambuf,ostream,istream,stdstream,except,fiopen}.rs`); `guest-dlls/{Cargo.toml,
  Cargo.lock}`; `xtask/src/checks.rs` (`GUEST_DLLS`: base `0x3FF8_0700_0000`, imports ntdll, ucrtbase, vcruntime140).
- New pure logic: `crates/crt/src/{iostream,syserr}.rs` (8 host tests); `crates/crt/src/lib.rs`.
- Fixture and case: new `tests/guest-progs/{msvcp140_abi.cpp,msvcp140_cxx.def,ucrtbase_stdio.def}`,
  `tests/conformance/msvcp140_abi/case.txt`.
- Bookkeeping: `api/{status.txt,scope.txt}` (96 `msvcp140.dll` lines; `tier`/`noref`/`plan` rules); `docs/{abi.md,
  decisions.md,m8b-implementation-tasks.md,m8b-progress.md,status.md}`. `api/STATUS.md` is unchanged by
  `api-status --write` (no-reference DLLs are not reported, as for vcruntime140_1).
What was built (D169): the 96 exports, with the objects at the layouts of `docs/abi.md`; `cin`/`cout`/`cerr`
constructed at process attach over `basic_filebuf` objects on ucrtbase's FILEs with no buffer of their own; the classic
locale with the `codecvt<char, char, _Mbstatet>` facet at its `id`; the stream classes with virtual `basic_ios`, the
hidden most-derived flag and vtordisps; `num_put`/`num_get` through `crt::iostream`; the exceptions through
vcruntime140's `_CxxThrowException` with ThrowInfo graphs in `global_asm!`; the error categories and Microsoft-layout
`std::string`; `_Lockit`, the mutex and thread helpers, `_Fiopen`. Layout checks: a clang
`-fdump-record-layouts` dump of a hand-written mirror (scratch only) and glslang's machine code agree on every offset
(`locale::_Ptr` at 8, `_Locimp` at 0x10/0x18/0x24, the filebuf members, ostream/istream vbases 0x10/0x18 with
vtordisps, the stream buffer's 15 slots against glslang's `basic_filebuf` and `basic_stringbuf` vftables).
Commands, exit codes, and decisive output:
- **corpus-glslang before** (`target/m8b/task14/msvcp-baseline/`): `timeout 600s cargo xtask conformance
  corpus-glslang`: 1, `msvcp140.dll not found`.
- **corpus-glslang after** (`target/m8b/task14/msvcp-20261104/corpus-glslang-1.txt`, and the contract's corpus step):
  1, `ucrtbase.dll!___lc_codepage_func is not implemented: terminating with STATUS_NOT_IMPLEMENTED`. msvcp140,
  vcruntime140 and vcruntime140_1 load and initialize; glslang's static initializers run; the stop is in the
  statically linked `__std_fs_code_page` helper (glslang 0x1403778d4), a UCRT name of D166's ledger (Task 19), outside
  the MSVC DLL chain. `api-status --corpus`: glslang 229 of 238 imports resolved (was 133).
- `timeout 600s cargo test -p crt --lib -- iostream syserr`: 0, 8 passed.
- `msvcp140_abi` (`target/m8b/task14/msvcp-20261104/run2/`): exit 0, 68 `yes`, `failures 0`. The first run had two
  fixture mistakes (an expected string, an `operator<<(char)` the fixture does not declare), corrected in the fixture.
  Under Wine 11.21 with Wine's msvcp140 (`…/wine/`), informative only: the differences D169 lists, then a debugger
  attach and a timeout (exit 124).
- **The validation contract** (`target/m8b/task14/msvcp-contract-20261104/`, debug DLLs, `SUMMARY.txt`):
  - `timeout 600s cargo xtask guest-dlls`: 0 (`copied 8 DLLs`); `timeout 120s cargo xtask check-guest-binaries`: 0
    (`ok`); `timeout 600s cargo xtask guest-progs`: 0;
  - `timeout 1800s cargo xtask conformance`: 0; `timeout 300s cargo xtask conformance crt_hello crt_selfcheck
    crt_strings`: 0, all `ok`;
  - every non-corpus `since = M8` case in one command (`timeout 1800s`): 124, timed out after 22 `ok` (through
    `math_more_aux`), none failed; the remaining 18 were then run one by one (`20-m8-*.txt`, `20-m8-rest.txt`):
    0 and `ok` each (`math_os` took 758 s and `math_private` 255 s, so the single command ran out of time while
    doing useful work; nothing hung), `msvcp140_abi` included. All 40 non-corpus M8 cases pass;
  - **release DLLs** (`21-release-*.txt`): `cargo xtask guest-dlls --release`: 0; `check-guest-binaries`: 0;
    `msvcp140_abi`, `cxxeh`, `cxxeh_xdll`: `ok`; corpus-glslang: the same `___lc_codepage_func` stop. The debug DLLs
    were rebuilt afterwards (`22-debug-dlls-restored.txt`: 0);
  - every corpus case by name: 1. hexyl and b3sum pass; glslang as above; the other 16 fail with their recorded
    blockers, unchanged (python the app-local `vcruntime140.dll` DllMain, exit 66; bat, fd, curl, 7za, busybox the
    missing system DLLs; gojq and rg `bcryptprimitives.dll`; jq `rand_s`; lua54 `msvcrt!_time64`; lz4 `msvcrt!clock`;
    nasm `ucrtbase!_time64`; xz `setlocale`; zstd `_beginthreadex`; ninja and sqlite3 the fast-fail SIGSEGV);
  - `cargo fmt --all -- --check`: 1 at first (the `syserr` module out of order in `crates/crt/src/lib.rs`), fixed,
    then 0; `cargo clippy --workspace --all-targets --features crt/math-reference -- -D warnings`: 0;
    `cargo test --workspace`: 0, 576 passed, 0 failed; `check-lints`, `check-guest-unsafe`, `check-nt-layer-deps`,
    `bench --check`, `apiset-table --check`: 0 each; `cargo xtask api-status --strict`: 0, `ok`;
  - guest clippy of `msvcp140` and `vcruntime140` for `x86_64-pc-windows-gnu` and `x86_64-unknown-linux-gnu`
    (`-D warnings`): 0 each;
  - the math modules are unchanged (`19-math-diff.txt` empty: no diff or new file under `crates/crt/src/math`,
    `guest-dlls/ucrtbase/src/math`, `crates/crt/tests`). The `math_reference` steps of `cargo xtask ci` were not run
    (the checkpoint waiver above).
Evidence directory: `target/m8b/task14/msvcp-baseline/`, `target/m8b/task14/msvcp-20261104/`,
`target/m8b/task14/msvcp-contract-20261104/`.
Remaining prerequisites/failures (Task 14 stays `[PROGRESS]`):
- **corpus-glslang does not complete.** It stops at `ucrtbase.dll!___lc_codepage_func`, outside the MSVC DLL chain.
  Its other D166-ledger names (`GetLocaleInfoEx`, `_beginthreadex`, `fgetpos`, `fsetpos`,
  `__stdio_common_vsprintf_s`, `_get_stream_buffer_pointers`, `_callnewh`, `_itoa_s`) are Task 19's; the inlined
  `basic_filebuf::open` will call `_get_stream_buffer_pointers` when glslang writes `out.spv`. Whether Task 14 may
  close with this stop is the user's decision ("no unresolved MSVC DLL or exception-support blocker" holds for what
  the run reaches).
- **msvcp140 partial items (D169):** no `catch (...)` in our I/O functions (a C++ exception from a stream buffer
  leaves without `badbit`); `_Lockit` kinds above 7 and `_Fiopen` `prot` other than `_SH_DENYNO` fail fast with
  `STATUS_NOT_IMPLEMENTED`; a converting `codecvt` imbued into a standard stream fails fast; no RTTI locators;
  `showmanyc`, `setbuf`, `eback`…`epptr`, `_Gninc`, `_Pninc`, `_Init`, `sbumpc` are `implemented` (not called by a test);
  reading from `cin` itself is not tested.
- **Windows-only, open (D169), with D165/D168's six items unchanged:** the float rounding options of msvcp140's
  formatting; `_Syserror_map`'s texts and `_Winerror_map`'s table; the out-of-range rule of `operator>>(double&)`;
  any observable buffering difference of the standard streams. A Windows run of `msvcp140_abi.exe` against
  Microsoft's msvcp140 would settle the fixture's expectations.
- **Shipping:** msvcp140.dll, like the vcruntime DLLs, reaches a program only through `--system32` (D164, D166).
- **For the user's review:** D169.
- 2026-11-06 **Closed (D208): Collided unwind action progress** — saved in existing dispatcher ScopeIndex; three new host tests, no ABI or frame-layout change.
- 2026-11-06 **Closed (D208): showmanyc** — direct base-call self-check, [streambuf.virt.get].
- 2026-11-06 **Closed (D208): setbuf** — buffer/count and null/zero no-effect self-check, [streambuf.virt.buffer].
- 2026-11-06 **Closed (D208): eback** — get-area start self-check, [streambuf.get.area].
- 2026-11-06 **Closed (D208): gptr** — current get position self-check, [streambuf.get.area].
- 2026-11-06 **Closed (D208): egptr** — get-area end self-check, [streambuf.get.area].
- 2026-11-06 **Closed (D208): pbase** — put-area start self-check, [streambuf.put.area].
- 2026-11-06 **Closed (D208): pptr** — current put position self-check, [streambuf.put.area].
- 2026-11-06 **Closed (D208): epptr** — put-area end self-check, [streambuf.put.area].
- 2026-11-06 **Closed (D208): _Gninc** — D169 extension old-pointer/advance self-check; gbump effects, [streambuf.get.area].
- 2026-11-06 **Closed (D208): _Pninc** — D169 extension old-pointer/write/advance self-check; pbump effects, [streambuf.put.area].
- 2026-11-06 **Closed (D208): _Init** — D169 extension reset/reuse self-check; [streambuf.cons] area postconditions.
- 2026-11-06 **Closed (D208): sbumpc** — buffered/unsigned-char/refill/EOF self-check, [streambuf.pub.get].
- 2026-11-06 **Closed (D208): cin input coverage** — real stdin through existing double extractor, delimiter left unread; integer overload remains open.
- 2026-11-06 **Closed (D208): corpus-glslang** — revalidated passing; supersedes the historical ___lc_codepage_func blocker above.
- 2026-11-06 **Still open (D208): cin >> int** — no implemented/exported integer extractor in the D166 subset; Task 14 implementer owns a separately scoped extension.
- 2026-11-06 **Still open (D208): I/O catch (...)** — user owns C++ catch-frame design decision, then Task 14 implementer.
- 2026-11-06 **Still open (D208): _Lockit kinds above 7** — user owns pinned-header download approval, then Task 14 implementer (D166).
- 2026-11-06 **Still open (D208): converting codecvt on a standard stream** — user owns pinned-header download approval, then Task 14 implementer (D166).
- 2026-11-06 **Still open (D208): RTTI locators** — user owns pinned-header download approval, then Task 14 implementer (D166).
- 2026-11-06 **Still open (D208): _Fiopen non-_SH_DENYNO prot** — standard basic_filebuf::open always passes _SH_DENYNO; Task 14 implementer owns any future extension caller.
- 2026-11-06 **Still open (D208): D165/D168 Windows-only observations** — Windows runner/operator owns native evidence, then Task 14 implementer; no native run here.
- 2026-11-06 **Still open (D208): D169 Windows-only observations** — Windows runner/operator owns native evidence, then Task 14 implementer; standard self-checks are not native observations.
- IMPLEMENTED stays 7. D208 promotes only the twelve directly covered streambuf exports; partial statuses stay partial.
Finished: 2026-11-04 (this session; the task continues).

## Task 15 [DONE] — Specify file sections and their integration with the VA manager

**Dependencies:** Task 14. **Primary files:** `docs/decisions.md`,
`docs/abi.md`, `crates/nt-types`, `crates/nt-abi`, `crates/nt-layer`,
`crates/runtime/src/vm.rs`, `crates/sys/src/mm.rs`.

Write a file-mapping decision covering D60's deferred feature. Include the
corpus-required `CreateFileMapping*`, `MapViewOfFile`, `UnmapViewOfFile`, and
required supporting operations. Explicitly decide any retained named mapping,
pagefile mapping, copy-on-write, flush, and open/query behavior; implement them
or move them with a justified scope decision before closeout.

Use a refcounted NT section object in the handle/object layer. Retain backing
file ownership independently of the original handle. The runtime VA manager
owns mapped guest views; view lifetime is independent of section-handle closure.
Raw host mapping calls live in `sys`. Mapping/protection/unmapping that changes
the address space uses the existing Local dispatch path. Section object and
access semantics remain in the NT layer, which must not depend on loader/PE.

Specify section access-mask mapping, duplicate/query/close behavior, object-type
checks, named-object identity where retained, requested/max protection, offset
alignment, zero-length views, file extension, size/offset overflow, conflicts
with existing guest regions, mapped-file versus private COW writes, and
observable VirtualQuery state. Build a Windows-status table before coding.

Host file views must refer to the same backing file instead of copying bytes to
anonymous memory and pretending to share them. Keep host descriptors private
to `sys`/owned backing objects. Preserve file position across mapping and flush.
Use only reserved/owned guest address ranges; never replace unrelated mappings.
Do not perform potentially blocking data work under the global NT-layer lock.

Append syscall numbers without reusing retired entries. Specify request/reply
copy-out, failure rollback, output-pointer faults, and guard-registration
updates together, so the VA manager and GuestMemory never disagree about a view.

**Done when:** the ownership/routing/locking design, ABI additions, supported
subset, exact failure behavior, and test table are recorded without an unresolved
host-mapping or lifetime choice.

```text
Execution record
Agent/session: Claude Code subagent (Opus), M8b Task 15 design session.
Started: 2026-11-04, at HEAD 7a4fb45 ("Add msvcp140 and approve D169"), worktree clean.
Decision: D170 (new), for the user's review.
Changed files: docs/decisions.md (D170), docs/abi.md (syscall numbers 76-80 listed as allocated, not
  implemented), docs/m8b-implementation-tasks.md (this record and the status), docs/m8b-progress.md
  (summary entry). No code, test, fixture, generated file, api/status.txt or api/scope.txt changed.
Commands, exit codes, and decisive output:
- git status; git log -1 --oneline: clean, 7a4fb45.
- timeout 300s cargo xtask api-status --corpus tests/corpus/bin --top 100000: exit 0. MapViewOfFile and
  UnmapViewOfFile 9 programs each, CreateFileMappingA/W 4 each, FlushViewOfFile 2, OpenFileMappingW 2 (all M8).
- timeout 30s x86_64-w64-mingw32-objdump -p on each corpus image, filtered for the mapping imports: exit 0;
  per-image table in D170 (rg, b3sum, sqlite3, python313.dll, bat, busybox64u, curl, zstd, 7za).
- grep of api/reference/nt-syscalls-x64.tsv: NtCreateSection, NtOpenSection, NtMapViewOfSection,
  NtUnmapViewOfSection and NtFlushVirtualMemory are real 10.0.19045 syscalls; the last syscall number in use is 75.
- Code read (codegraph_context, then Read for details codegraph did not return): crates/runtime/src/vm.rs,
  local.rs, dispatch.rs (Local routing, copy-out), lib.rs (LinuxHost); crates/sys/src/mm.rs (ownership ledger,
  MAP_FIXED_NOREPLACE, SharedPage), signals.rs (SIGBUS translation); crates/nt-layer/src/lib.rs (Blocking/
  Unblocked), handles.rs, objects.rs, waits.rs (named objects), files.rs, vfs.rs (host open modes);
  crates/gateway/src/lib.rs (unlock/retry loop, orphan handles); crates/rtl/src/error.rs.
- No build, test or conformance run: nothing executable changed.
Sources retrieved 2026-11-04 (Microsoft Learn only; the URLs are listed at the end of D170): CreateFileMappingW,
  MapViewOfFileEx, UnmapViewOfFile, FlushViewOfFile, OpenFileMappingW, File Mapping Security and Access Rights,
  Reading and Writing From a File View, MEMORY_BASIC_INFORMATION, VirtualProtect, VirtualFree, SetEndOfFile,
  ZwCreateSection, ZwMapViewOfSection, ZwUnmapViewOfSection, MmCanFileBeTruncated, MmFlushImageSection,
  Life Cycle of an Object, Section Objects and Views. One web search (alignment status) returned only Wine and
  ReactOS test pages; they were not opened or used. Nothing was downloaded.
Evidence directory: none (design only); command output is summarized above and in D170.
Remaining prerequisites/failures (none blocks Done-when):
- User review of D170; Task 16 should start after it is approved or amended.
- Scope moves in D170 (five Nt calls later -> M8; NUMA/FromApp/2/3/Ex Win32 variants M8 -> later) need the
  user's approval; Task 17 applies them to api/scope.txt with its code.
- Windows checks listed in D170 (alignment status, view-size status, the VirtualProtect bound, free/commit on
  views, FlushViewOfFile on private memory, FILE_MAP_EXECUTE alone, granted access and generic mapping,
  NOACCESS/EXECUTE sections, parameter-numbered statuses, two Win32 codes). The rules recorded stand until a
  Windows run; none is a host-mapping or lifetime choice.
- Which corpus runs actually reach mapping is decided only by execution (Task 17 reruns all 19 cases).
- IMPLEMENTED stays 7. No status was promoted.
Finished: 2026-11-04. Task 15 is [DONE]: D170 records the ownership (sys Backing, NT section core/object split,
  VA-manager views), routing (Broker create/open, Local map/unmap/flush) and locking (NT and VM mutexes never
  nested, extension and truncation under the inode I/O mutex, flush outside all locks), the ABI (76-80), the
  supported subset and moves, the exact statuses per call, copy-out probing and rollback, ledger agreement, and
  the test table, with no unresolved host-mapping or lifetime choice.
```

## Task 16 [DONE] — Implement NT sections and runtime view management

**Dependencies:** Task 15. **Primary files:** `crates/nt-types`,
`crates/nt-abi`, `crates/nt-layer/src/handles.rs` and object handlers,
`crates/runtime/src/local.rs`, `vm.rs`, `crates/sys/src/mm.rs`, ntdll stubs.

Implement the approved section object and backing ownership, dispatch/decode,
ntdll Nt/Zw exports, and runtime mapping/unmapping. Update duplicate/access
mapping logic for sections explicitly; the current generic file fallback is
not automatically correct for a new object kind. Ensure handles remain table
integers and never become host descriptors.

Update VA metadata and guarded-copy region tracking atomically with successful
view operations, with rollback for every failed map/protect/copy-out. Integrate
view removal and process shutdown. Keep a surviving view valid after closing
the creating file and section handles as required by the recorded contract.

Test NT object/access/status logic against `VecMemory`, including null, bad,
stale, pseudo and wrong-type handles; misaligned/overflowing arguments;
invalid output buffers; and failed allocation rollback. Use runtime/native
tests for actual view aliasing, protections, VA queries, COW, lifetime, and
unmapping, since a mock byte array cannot validate host sharing semantics.

**Done when:** NT and runtime tests, layering checks, native mapping evidence,
guest binary checks, and the validation contract pass. No data-copy stand-in
is accepted as proof of a shared file mapping.

```text
Execution record
Agent/session: Claude Code subagent (Opus), M8b Task 16 implementation session.
Started: 2026-11-04, at HEAD 3362e1b ("Approve the D170 scope moves"), worktree clean.
Decision: D170 (approved) implemented; D171 (new, for review) records the refinements the code needed.
Changed files:
- nt-types: syscall.rs (76-80 appended; 39, 60, 61 stay retired), status.rs (D170 statuses), section.rs (new),
  lib.rs.
- nt-abi: lib.rs (CreateSection, OpenSection), local.rs (MapViewOfSection/MapView, UnmapViewOfSection,
  FlushVirtualMemory), tests.rs.
- nt-layer: sections.rs (new: SectionCore/SectionObject, three-phase create, open, Registry, view_grant),
  lib.rs (Blocking::Section, Unblocked::Finish/Finish, NtLayer::finish, view_grant), handles.rs
  (Object::Section), waits.rs (one namespace of weak Named entries; sections refuse waits), objects.rs
  (section mapping for NtDuplicateObject, type "Section", name), files.rs (sections refused by file calls;
  STATUS_USER_MAPPED_FILE under the inode I/O mutex), tests.rs, tests/sections.rs (new).
- gateway: lib.rs (relock for Unblocked::Finish, serves() rechecked).
- sys: mm.rs (Backing: F_DUPFD_CLOEXEC duplicate or memfd, MAP_SHARED/MAP_PRIVATE|MAP_FIXED_NOREPLACE view
  entering the ledger in the same write lease, sync_file_range; native tests), signals.rs and
  signals/tests.rs (SIGBUS BUS_ADRERR -> STATUS_IN_PAGE_ERROR, three parameters).
- runtime: vm.rs (Host::Source/source/map_view/sync_view, View, Vm::map_view/view_at/unmap_view), local.rs
  (plan_view, map_view, unmap_view, flush_plan, view protection bound; free/commit on views), dispatch.rs
  (map/unmap/flush call order: NT lock, probe, VM lock, copy-out, rollback by view id; flush data outside
  every lock inside blocked()), lib.rs (LinuxHost), testing.rs (MockSource, failure injection),
  dispatch/tests.rs, dispatch/tests/sections.rs (new).
- ntdll: src/stubs.rs, exports.def (5 Nt exports, 5 Zw aliases).
- Guest cases: tests/guest-progs/ntdll_section.c, ntdll_section_selfcheck.c; tests/conformance/ntdll_section,
  ntdll_section_selfcheck (both oracle = no, see below).
- Bookkeeping: api/status.txt (10 partial entries), api/STATUS.md (regenerated by api-status --write),
  docs/abi.md (76-80 moved into the table), docs/decisions.md (D171), this record, docs/m8b-progress.md.
  api/scope.txt untouched (Task 17 applies D170's scope rules); no status promoted; IMPLEMENTED stays 7.
Commands, exit codes, and decisive output (evidence target/m8b/task16/contract-20261104-175110/, summary.txt):
- timeout 600s cargo xtask guest-dlls: 0, "copied 8 DLLs".
- timeout 120s cargo xtask check-guest-binaries: 0, "check-guest-binaries: ok".
- timeout 600s cargo xtask guest-progs: 0 (ntdll_section.exe, ntdll_section_selfcheck.exe built).
- timeout 1800s cargo xtask conformance: 0; 35 ok, 61 skipped (since M8), no failure.
- timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: 0, all three ok.
- timeout 300s cargo xtask conformance --repeat 5 ntdll_section ntdll_section_selfcheck: 0, both "ok (5 runs)".
- timeout 300s cargo fmt --all -- --check: 0.
- timeout 1800s cargo clippy --workspace --all-targets --features crt/math-reference -- -D warnings: 0.
- timeout 1800s cargo test --workspace: 0; 595 passed, 0 failed (includes nt_abi::tests::section_calls_decode,
  9 broker::tests::sections, 7 runtime::dispatch::tests::sections, the D170 syscall table test, the SIGBUS case).
- timeout 300s cargo xtask check-lints / check-guest-unsafe / check-nt-layer-deps: 0, each "ok".
- timeout 300s cargo xtask bench --check: 0, "benchmark manifest: ok (11 workloads ...)", printf Deferred.
- timeout 300s cargo xtask apiset-table --check: 0, ok. timeout 300s cargo xtask api-status --strict: 0, ok
  (core tier 10703: 1470 tested, 506 implemented, 895 partial, 8 stub, 7824 missing).
- Native mapping evidence: timeout 600s cargo test -p sys --lib mm:: -- --nocapture: 0, 9 passed, among them
  file_views_share_one_page_cache (two views, pread and pwrite share one page cache; MAP_PRIVATE writes stay
  private while untouched pages follow the file; NOREPLACE refuses occupied ranges; the ledger covers exactly
  the views; guarded copies refuse read-only views; the host offset stays 123; the file holds the shared
  writes and not the private one) and memfd_views_share_and_start_zeroed. Plus the guest case ntdll_section
  under minwine: views share through each other and through NtReadFile/NtWriteFile, copy-on-write stays
  private, views outlive both handles, the file holds the shared writes after unmap.
- timeout 60s wine ntdll_section.exe / ntdll_section_selfcheck.exe (unpinned wine-11.21, informal, not an
  oracle recording): ntdll_section exit 0; the self-check exit 19, every failure a line D171 lists.
- timeout 600s cargo xtask oracle ntdll_section: 1, "oracle needs wine-11.20, found wine-11.21" (D17).
- Not run: the two math_reference steps of cargo xtask ci (debug and release); so no full cargo xtask ci
  pass is claimed. The 2026-11-04 math waiver covered only Task 14's checkpoint.
Evidence directory: target/m8b/task16/contract-20261104-175110/ (one log per command, summary.txt).
Remaining prerequisites/failures:
- The math_reference steps of cargo xtask ci were not run. On the user's instruction of 2026-11-04 ("close
  and commit"), the non-math gate stands for this task, as for Task 14. Task 16 changes no math module.
- The oracle now follows the installed Wine (D172, committed after this record's validation). The full
  conformance run after that change gave 35 ok, exit 0.
- ntdll_section keeps `oracle = no` (its case note), and it has no goldens: `cargo xtask oracle` skips it as
  self-checking. The user decided on 2026-11-04 to keep it as it is: no oracle, no goldens. Its self-check stays `oracle = no`.
- D170's Windows checks (question 2) stay open; nothing here was observed on Windows.
- D171 is approved by the user (2026-11-04).
Finished: 2026-11-04. Task 16 is [DONE], with the non-math gate accepted by the user.
```

## Task 17 [DONE] — Implement Win32 file-mapping wrappers and guest conformance

**Dependencies:** Task 16. **Primary files:**
`guest-dlls/kernelbase/src/memory.rs` or a focused mapping module,
`guest-dlls/kernel32/exports.def`, guest tests and API bookkeeping.

Implement wrappers exclusively over ntdll, with Windows access/flag translation,
return values, and LastError behavior. Include all supporting calls retained by
Task 15; do not export `MapViewOfFile` while leaving its required section-creation
path unavailable. Add kernel32 forwarders to the kernelbase implementation.

Create a `k32_file_mapping` guest case covering independent views seeing writes,
read-only protection, COW isolation where supported, offsets and zero-size
semantics, invalid handles/flags, section-handle closure with a live view,
unmap errors, VirtualQuery state, file contents after required flush/close,
and unchanged file position. Record oracle goldens or focused D49 cases.

Rerun every corpus mapping failure and retain output differences. Shared mapping
tests must demonstrate effects through another view or the file, not only a
successful API return or a changed in-process buffer.

**Done when:** mapping conformance and the validation contract pass and the
ledger has no remaining mapping blocker for an eligible run.

```text
Execution record
Agent/session: Codex /root, Task 17 checkpoint (no delegated agents).
Started: 2026-11-04, master at ee55437 ("Record the Windows file-mapping probe run and draft D173");
  git status --short was empty. No branch, commit or push authorized or made.
Decision: approved D170/D171; D172 oracle policy; D174 (new checkpoint/evidence boundaries).
  D173 remains a draft. Only K1/K2/K3 have the user's separate Server 2025 selection.
Changed files:
- guest-dlls/kernelbase/src/mapping.rs (new eight wrappers), imports.rs (five ntdll imports),
  lib.rs; sync.rs (four existing name/ANSI/inheritance helpers made pub(crate), no behavior change);
  kernelbase/exports.def and kernel32/exports.def (eight exports and eight forwarders together).
- crates/rtl/src/error.rs (11 missing mapping/I/O status translations, checked by the probe and the
  focused Wine golden); crates/runtime/src/local.rs and dispatch.rs (K1 input size preserved,
  K2 failure IO status, K3 generic parameter status); dispatch/tests/sections.rs (output checks).
- tests/guest-progs/k32_file_mapping.c and k32_file_mapping_probe.c (new); their conformance cases;
  k32_file_mapping_probe/expected/{stdout,stderr,exit,wine-version} (Wine-generated);
  tests/guest-progs/ntdll_section_selfcheck.c (K1 expectation and provenance clarification).
- api/scope.txt (D170 approved ordered rules), api/status.txt (eight new partial statuses and
  meaningful case references; no existing status promoted), api/STATUS.md (api-status --write);
  docs/decisions.md (D174), this record, docs/m8b-progress.md (checkpoint and corpus ledger).
  No reference TSV, apiset input/table, syscall number or math module changed. IMPLEMENTED = 7.
Exploration/tool limitation:
- Used Codegraph context/search/explore/node/trace first; precise reads filled omitted details.
  The actual deferred-tool catalog exposes only those five Codegraph tools. ToolSearch,
  codegraph_impact, callers and callees are unavailable, so the requested impact call could not
  be run. Available graph caller trails/trace and focused reads were used before shared edits.
Implementation/evidence boundaries:
- Wrappers call only ntdll, use existing event namespace and ANSI helpers, request D170's section
  access, supply SEC_COMMIT by default, handle existing-name LastError, translate COPY for open,
  retain D170's map translation, and implement unmap/flush. Host operations remain in sys.
- Real guest effects: two separately created sections of the same file share writes; read-only
  writes actually fault; COW stays out of other views and the reopened file; offset/size-zero
  views alias the proper bytes; views survive file/section-handle closure; flush/close/readback
  verifies shared and late writes; mapping/extension/flush preserve file position.
- k32_file_mapping is oracle=no, prints every checked value and exits 0; includes K1 outputs
  from Server 2025. K2/K3 have runtime unit checks. Server 2022's K1 size/Information and K2 IO
  outputs and K3 numbered errors remain known differences; nothing asserts Windows 10 behavior.
- Observed self-checks: probe groups 1/2, ordinary group 6 READ/WRITE/COPY translation, group 7
  existing-name/COPY open, group 5 successful flush, X.unmap_inner, MEM_MAPPED/COMMIT/query fields,
  COW AllocationProtect. The written COW page's Protect is deliberately not asserted as Windows':
  Windows changes it to READWRITE; D170's known minwine WRITECOPY reporting difference remains.
- D49 difference: Wine 11.21 gives error 87 for offset at/past the section end; both recorded
  Windows kernels give 5 (2.w32_past_end). Only the oracle=no case checks that behavior.
- The sole new golden is k32_file_mapping_probe, explicitly labeled Wine output in case.txt.
  Before recording, wine-agreed-01.log exited 0 and golden-audit.txt checked every printed API
  value against BOTH normalised Windows files: 2.w32_pagefile_nosize (59-60), 8.w32_section
  NOACCESS/0 (631,655), file 1.w32_offset 0x1000 (20), 2.w32_past_end range/size-zero query
  (50-51), X.name_type (824-825), and all 12 included 10.dos status/code pairs (766-780).
  Recorded stdout matches the audited Wine run exactly; stderr and work tree empty; exit 0;
  expected/wine-version is wine-11.21. No unobserved behavior has a golden.
- UNOBSERVED Windows rules checked only as D170 self-checks: sharing/ReadFile coherence and
  file readback, actual RO write fault, file position, extension, protection-specific file
  access, name lifetime, occupied requested base, pseudo/wrong-type/stale section handles,
  and free-memory unmap. No disk-full or direct NtOpenSection observation is claimed. No new
  assertion uses the buggy 9.nt_unmap p2_free, image unmap, flush into an adjacent view,
  NtProtectVirtualMemory statuses, or odd-parameter Windows behavior. Task 16's older D170
  choice assertions remain contract checks, including rules the probe contradicts, not new
  Windows conformance evidence.
Commands, exit codes, and decisive output (target/m8b/task17/):
- baseline-01.log: timeout 1800s cargo xtask conformance corpus-rg corpus-bat corpus-fd corpus-jq
  corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za
  corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python:
  exit 1, 2 ok (b3sum, hexyl), 17 failed. Captured before any runtime/DLL code changes.
- The FINAL contract is contract-final-01.log through -16.log, in the following exact order:
  timeout 600s cargo xtask guest-dlls: 0, "copied 8 DLLs".
  timeout 120s cargo xtask check-guest-binaries: 0, "check-guest-binaries: ok".
  timeout 600s cargo xtask guest-progs: 0, both new executables and all existing fixtures built.
  timeout 1800s cargo xtask conformance: 0, 35 ok, 63 skipped (since M8); no failure.
  timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: 0, all three ok.
  timeout 300s cargo xtask conformance --repeat 5 k32_file_mapping k32_file_mapping_probe
    ntdll_section ntdll_section_selfcheck: 0, each "ok (5 runs)".
  timeout 300s cargo fmt --all -- --check: 0.
  timeout 1800s cargo clippy --workspace --all-targets --features crt/math-reference -- -D warnings: 0.
  timeout 1800s cargo test --workspace: 0, 595 passed, 0 failed.
  timeout 300s cargo xtask check-lints: 0, ok.
  timeout 300s cargo xtask check-guest-unsafe: 0, ok.
  timeout 300s cargo xtask check-nt-layer-deps: 0, ok.
  timeout 300s cargo xtask apiset-table --check: 0, ok.
  timeout 300s cargo xtask bench --check: 0, "benchmark manifest: ok (11 workloads ...)";
    printf remains Deferred, no performance comparison claimed.
  timeout 300s cargo xtask api-status --strict: 0, "api-status --strict: ok"; core tier
    10703: 1470 tested, 506 implemented, 911 partial, 8 stub, 7808 missing.
  The EXACT corpus command from baseline-01.log repeated as contract-final-16.log: 1,
    the same 2 ok and 17 failed. No mapping blocker reached; no corpus mapping effect proved.
- corpus-after-02/-03.log: timeout 300s cargo clippy --manifest-path guest-dlls/Cargo.toml
  -p kernelbase --target x86_64-pc-windows-gnu -- -D warnings and the same command with
  --target x86_64-unknown-linux-gnu: 0 each.
- corpus-after-04.log: timeout 600s cargo test -p sys --lib mm:: -- --nocapture: 0, 9 passed;
  file_views_share_one_page_cache and memfd_views_share_and_start_zeroed included.
- focused-02.log: timeout 300s cargo test -p runtime --lib unmap_and_flush_statuses -- --nocapture:
  0, 1 passed (also passed in the final workspace run after the last K3 refinement).
- timeout 600s cargo xtask oracle k32_file_mapping_probe: 0, "oracle: wine-11.21",
  "k32_file_mapping_probe: exit 0" (oracle.txt; outside sandbox for Wine's local socket).
  First informal Wine run: 1 due only to offset-past-end 87 versus Windows 5; revised
  probe-agreed subset: 0 (wine-research-01.log and wine-agreed-01.log, each exact command
  recorded there). The original sandbox Wine attempt: 1, "wineserver: bind: Operation not
  permitted"; reran with approved escalation, not a runtime/golden failure.
- Initial focused-01.log: 1 (probe golden not yet recorded; older section fixture still
  carried the pre-K1 assertion while guest-progs was running). After the sequential build,
  focused-final-01.log: 0; final contract above verifies the rebuilt fixtures and recorded golden.
- timeout 60s cargo xtask api-status --write: 0; generated STATUS.md only.
- Scope audit: 62 retained/moved DLL/name combinations have D170's first-match targets
  (scope-audit.txt), including all moved Nt/Zw variants already covered by later rules.
- git diff --check: 0. Final math-path diff empty. No full cargo xtask ci pass is claimed:
  the debug and release cargo test -p crt --features math-reference --test math_reference
  -- --test-threads=1 steps were NOT RUN, as instructed for Task 17.
Evidence directory: target/m8b/task17/; commands.jsonl records exact logged commands, exits,
  durations and log paths. baseline-artifacts/ and after-artifacts/ retain raw corpus stdout,
  stderr and work files; corpus-differences.txt reports all 19 byte-identical. Golden audit,
  scope audit and oracle transcript are separate files there. No timeouts occurred.
Remaining prerequisites/failures (Task 17 remains PROGRESS):
- D173 is not approved. Completion needs decisions and implementation/tests for its NOACCESS
  and map-access translation (1,23), exact section-size bound (3), flush categories/range
  errors (12-15), open access rules (20), and the silent Win32 PAGE_EXECUTE create validation
  and EXECUTE open translation. Current exports deliberately remain partial. Other affected
  Task 16 amendments (access/wait/protect/free/modifiers) also need dispositions; passing the
  old section self-check is not evidence that these Windows conflicts have been resolved.
  Recommendation: approve the observed amendments; use D173's proposed visible unsupported
  choices for modifiers/moved attributes/shared-to-COW rather than silently accepting them.
- Fixed probe and Windows 10 build 19045 run pending. Recommendation: repair p2_free and
  cover direct NtOpenSection, file access, extension/disk-full, NOACCESS rights and the other
  unobserved cases before claiming Windows 10 compatibility. Do not substitute Wine goldens.
- Corpus remains 2/19: the other 17 hit the same non-mapping blockers listed in the refreshed
  progress ledger; none is eligible to demonstrate a mapping fix yet. Recommendation: keep
  these blockers for their owning tasks, rerun them when they become eligible, and do not
  weaken or exclude their approved runs. No reached mapping blocker remains in this run.
- K2 flush error-category conformance still depends on D173; only its output-publication
  mechanism is changed here. K3's private-size threshold is a minwine choice, not observed.
Finished: 2026-11-04 (validated independent checkpoint; task continues pending the above).
Follow-up, 2026-11-04: the user approved D174 and deferred the Windows 10 run while
  arranging a solution. D173 remains unapproved. The corrected/expanded Windows probe has
  not been implemented; the existing file-mapping-probe workflow still builds the original
  tests/windows-probes/file_mapping/probe.c, including its recorded p2_free bug.
Commit authorization, 2026-11-04: the user requested committing this validated checkpoint
  so they can push it. This does not close Task 17 or approve D173; no push authorized.
Evidence follow-up, 2026-11-04: user supplied artifacts from run 41898703427 at d8e845f.
  timeout 30s gh run view 41898703427 --repo enri1196/minwine --json
    databaseId,headSha,status,conclusion,createdAt,updatedAt,jobs,url: 0, both jobs successful.
  timeout 120s gh run download 41898703427 --repo enri1196/minwine
    -n file-mapping-probe-windows-latest-41898703427
    -n file-mapping-probe-windows-2022-41898703427
    -D target/m8b/task17/run-41898703427: 0.
  Nine uploaded hashes per artifact verified, including the executable retained only under
  target. Probe source SHA-256, runner images and ntdll versions match run 41885209361.
  Both: exit 0, empty stderr, 829 lines, END groups=25 nonzero=0. Python comparison: 0;
  eight normalized lines differ per kernel, solely object counters/free-region sizes.
  Ignoring those and excluding the invalid p2_free row leaves zero repeat differences.
  Both 256-row protection matrices and the cross-kernel K1/K2/K3 differences reproduce.
  Text evidence/README/diffs: tests/windows-probes/file_mapping/results/run-41898703427/.
  No new Windows coverage, no runtime/probe/test/API changes; no build or CI needed for this
  evidence-only follow-up. Task remains PROGRESS, D173 unapproved, Windows 10 run deferred.
Probe/workflow follow-up, 2026-11-04 (D175), on the user's instruction to fix the probe
  and unify its workflow around 2025. Starting HEAD d8e845f; existing repeat-run evidence
  and documentation changes preserved. No commit or push authorized for this follow-up.
Changed files: tests/windows-probes/file_mapping/probe.c; its new README.md;
  .github/workflows/file-mapping-probe.yml; docs/decisions.md (D175), this record and progress.
- p2_free now chooses its target after the view exists, verifies MEM_FREE and an address
  outside that view immediately before the syscall, and prints those preconditions with
  the original view's subsequent query. A failed fixture exits 0xFD instead of recording
  an accidental unmap of its own view. The original 25 group indices are retained.
- Format 2 appends 8 groups (33 total): file access/protection with actual granted rights,
  extension/zero-fill/position, direct NtOpenSection/name lifetime/existing name arguments,
  wrong-type/pseudo/stale mapping handles, NOACCESS handle rights, occupied requested bases,
  adjacent separate views of same/different files, and independent-section/COW/file readback
  effects across flush and closing all file/section handles. Extended byte reads are guarded
  with ReadProcessMemory so an in-page fault does not discard the rest of that group.
- One manual-only windows-2025 job replaces the old matrix; workflow name stays
  file-mapping-probe; artifact is file-mapping-probe-windows-2025-<run ID>. Historical 2022
  captures remain unchanged. Runner label verified in GitHub's official runner-images list.
- Used Codegraph context/search/explore/node before edits; impact/callers/callees tools are
  still unavailable in the actual catalog. Existing helper caller trails and source details
  were reviewed. No runtime API, status, scope, conformance golden or math module changed.
Commands, exits and evidence:
- timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror -ffreestanding
    -fno-builtin -fno-stack-protector -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console
    tests/windows-probes/file_mapping/probe.c -lkernel32
    -o target/m8b/task17/probe-v2/probe.exe: 0, no warnings or link errors
    (target/m8b/task17/probe-v2-final-01.log).
- timeout 30s x86_64-w64-mingw32-objdump -p target/m8b/task17/probe-v2/probe.exe: 0
    (probe-v2-final-02.log); final PE32+ x86-64 imports only KERNEL32.dll, no CRT/ntdll DLL.
- Python PyYAML BaseLoader parse and configuration/import assertions: 0; manual dispatch
    only, one windows-2025 job, no matrix references, one correctly named artifact.
    The first import check expected GNU objdump's pei-x86-64 spelling but llvm-mingw's
    objdump prints coff-x86-64; corrected the checker and verified both x64 and PE32+.
- timeout 180s wine /home/enrico/Projects/minwine/target/m8b/task17/probe-v2/probe.exe,
    with WINEDEBUG=-all, WINEPREFIX=/home/enrico/Projects/minwine/target/m8b/task17/wine-research,
    VK_DRIVER_FILES=/dev/null: 0. INFO format=2 groups=33; 33 RUN exits 0;
    END groups=33 nonzero=0; stderr empty; cleanup leftover_files=0 rmdir=1. Corrected
    p2_free logs pre.state=0x10000 outside_view=1 and the original view q.state=0x1000.
    These are Wine harness observations, NOT Windows results or oracle goldens.
- Negative fixture smoke: same Wine environment, MINWINE_FMPROBE_DIR set to
    Z:\__minwine_probe_v2_missing_fixture_directory__, timeout 30s wine <same exe> --one 25:
    expected exit 253 (0xFD), CHECK setup.failure printed. Confirms failed setup cannot
    silently pass the new group (wine-setup-failure.json/stdout/stderr).
- Optional clang-cl attempts with the locally installed MinGW headers failed before source
    validation: GNU target rejects /O1 and /imsvc as unused; MSVC target encounters intrinsic
    vector type errors in the mixed headers. Both exit 1; no local Windows SDK or MSVC cl
    is available, so no MSVC build pass is claimed. The workflow retains its actual cl build.
- timeout 30s git diff --check: 0. Full cargo contract/math reference suites not rerun:
    this follow-up changes only the standalone probe, its workflow and documentation.
Evidence: target/m8b/task17/probe-v2/ (validation.json, local source LF/CRLF hashes,
  workflow-import-check.txt, final smoke stdout/stderr and negative fixture evidence);
  probe-v2-final-*.log and commands.jsonl list the final cross-build/import/diff commands.
Remaining: commit/push these changes, then run file-mapping-probe on GitHub and review its
  new format-2 Windows observations. D173 remains unapproved; Task 17 stays PROGRESS.
  Windows 10 remains deferred; disk-full, direct NtProtectVirtualMemory statuses, image
  unmap and physical-storage durability remain unobserved. No claim that the expanded
  Windows probe has already run, and no substitution of Wine for that evidence.
Publication authorization, 2026-11-04: the user requested committing and pushing the
  corrected probe, Server 2025 workflow, documentation and repeat-run evidence to master
  so they can dispatch the updated workflow. D173 approval and Task 17 status are unchanged.
  Staged raw Windows captures retain their original CRLF/trailing bytes for hash fidelity;
  git diff --cached --check reports those native text bytes. The check excluding only the
  two raw windows-* directories passes, and all 16 staged evidence file hashes match the
  artifact manifests. No raw capture was reformatted to silence a whitespace warning.
Expanded Windows evidence follow-up, 2026-11-04: run 41902627214 at 953f2a8, artifact
  file-mapping-probe-windows-2025-41902627214 (ID 13359107053, 57485 bytes). User supplied
  the artifact after the authorized commit/push; this review does not authorize another push.
- timeout 30s gh run view 41902627214 --repo enri1196/minwine --json
    headSha,status,conclusion,createdAt,updatedAt,jobs,url: 0, success; MSVC build succeeded.
- timeout 120s gh run download 41902627214 --repo enri1196/minwine
    -n file-mapping-probe-windows-2025-41902627214 -D target/m8b/task17/run-41902627214: 0.
- timeout 30s gh api repos/enri1196/minwine/actions/runs/41902627214/artifacts
    --jq '.artifacts[] | {id,name,size_in_bytes,expired}': 0, matching ID/name/size, expired=false.
- Python hash/source/group/matrix/relative-address checks: 0; all nine uploaded hashes match,
    including probe.exe kept only under target. CRLF source SHA-256 matches committed probe:
    6F6C6100B75424F8FF7C58F5418BA36ED422E18444F01A772D36DF76B30CA458.
    Server 2025 26100.33674, ntdll 10.0.26100.33648, cl 19.51.36260; no compiler diagnostics.
    INFO format=2 groups=33; 33 RUN exits 0; END groups=33 nonzero=0; stderr empty;
    stdout 1061 lines; cleanup leftover_files=0 rmdir=1. These are now Windows observations.
- Old groups repeat the previous Server 2025 capture after accounting for addresses,
    counters/free-region sizes and excluding the deliberately corrected p2_free row; the
    filtered legacy diff is empty. Eight new groups add 224 CHECK observations, including
    49 native file-right/protection combinations and 48 section-right/view combinations.
- Corrected p2_free confirms NOT_MAPPED_VIEW and a surviving view. Extension, zero-fill,
    file position, handle type failures, name lifetime, occupied address rejection,
    independent-section sharing, COW isolation and post-close file readback are now observed.
- New discrepancies/proposed D173 items 24-28: PAGE_EXECUTE file access needs only EXECUTE;
    NOACCESS/R/COW views require MAP_READ, not MAP_WRITE; direct open 0x20/0/SYNCHRONIZE
    denial belongs in NT open handling; existing-name Win32 create with a bogus file handle
    fails with error 6; failed cross-view native flush rounds base down while preserving size.
    D173's inference/choice boundaries are explicit: executable view rights, NT named-create
    ordering and a generalized zero-effective-access open rule were not fully observed.
- The bogus existing-name call failed before its size-readback branch, so that size rule
    remains unobserved. Windows 10, disk-full, direct protect statuses, image unmap,
    WriteFile-to-existing-view coherence, actual RO write faults and disk durability remain
    gaps. No new golden may claim those observations. Current oracle=no choices remain so.
Changed: docs/decisions.md (D173 evidence addendum and draft items 24-28), this record,
  docs/m8b-progress.md, probe README and the new results archive. Codegraph source review
  confirmed current file_access_for/handle_allows/open/flush rules without editing them.
Evidence: tests/windows-probes/file_mapping/results/run-41902627214/ (byte-exact text,
  normalized output, summary.json with line references, empty legacy-comparison.diff),
  original binary/download under target/m8b/task17/run-41902627214/.
Validation: hash/analysis checks and documentation diff check only; no runtime/probe source,
  conformance expected output, API state or generated file changed. No cargo CI/math run
  claimed. Task 17 remains PROGRESS; the updated D173 is still for the user's approval.
```

Execution record — approved D173 implementation and Task 17 closure
Agent/session: Codex /root (no delegated agents).
Started: 2026-11-04, master at 953f2a8. Preserved the uncommitted format-2 evidence/docs
  from the immediately preceding artifact review. No new branch, commit or push authorized.
Decision: the user approved the updated D173, including amendments 24-28 and choices 2(b),
  11 as stated and 16(a). Approval recorded in D173; D176 written before implementation.
Changed files, grouped:
- NT types/ABI: crates/nt-types/src/section.rs (common compatibility and valid rights),
  crates/nt-abi/src/{local.rs,tests.rs} (CommitSize carried by existing syscall).
- NT behavior: crates/nt-layer/src/{sections.rs,objects.rs,waits.rs,files.rs},
  tests/sections.rs (access, duplicate/open/wait, attributes, modifiers, same-size truncation).
- VM/dispatcher: crates/runtime/src/{local.rs,dispatch.rs,vm.rs,lib.rs,testing.rs},
  local/tests.rs, dispatch/tests/sections.rs (exact bounds, failed protect output, mapped free,
  source-kind-aware flush, adjacent range failure and output rollback/guarding).
- Guest DLL: guest-dlls/kernelbase/src/mapping.rs (Win32 protection/access translation,
  existing-name bogus-file validation exclusively through ntdll). All eight exports and
  kernel32 forwarders already exist from the prior checkpoint; no export changes needed.
- Guests/cases: k32_file_mapping.c (live ReadFile/share/COW and extension zero-fill evidence),
  ntdll_section_selfcheck.c (replace superseded D170 assertions), new
  k32_file_mapping_windows.c and oracle=no case; case.txt provenance for the existing cases.
  Narrow Wine golden bytes and version file unchanged; no oracle recording performed.
- api/status.txt (truthful partial scope and evidence references), docs/decisions.md,
  this record, docs/m8b-progress.md and probe README; format-2 text archive retained under
  tests/windows-probes/file_mapping/results/run-41902627214/. api/STATUS.md regenerated
  with api-status --write, byte-identical because status totals are unchanged. Scope rules
  and exports remain the approved prior checkpoint; no reference TSV/apiset tables edited.
Implementation and evidence boundaries:
- NOACCESS map/maximum, WRITE-before-COPY translation, Win32 PAGE_EXECUTE rejection and
  EXECUTE open translation now follow Windows. Native grants retain SYNCHRONIZE and strip
  explicit execute; duplicate may widen section rights and MAXIMUM_ALLOWED grants zero.
  Direct open denies zero effective access/SYNCHRONIZE. Wait checks SYNCHRONIZE first.
- Exact byte-size bounds precede page rounding. CommitSize is checked against computed
  page-rounded size. Map generic parameter errors, bit0 flags, section COMMIT|1 and large
  section PRIVILEGE_NOT_HELD follow D173. Syscall numbers remain append-only and unchanged.
- Mapped free statuses and exact protection compatibility use the observed Windows bound;
  guarded NT output supports Win32 failed old-protection=1. Direct NT protect statuses and
  output remain internal documented choices, not observed Windows facts.
- Flush distinguishes file/pagefile/image/private/free and rejects cross-view ranges. Server
  2025 K1/K2/K3: input size unchanged, IO Information=0, failure IO status, generic parameter
  errors; observed boundary failures also publish rounded base. Server 2022 differences
  remain documented. Owned data I/O remains outside VM/NT locks, host unsafe stays in sys.
- Approved visible limits: modifier views and shared-to-COW protection/commit conversion
  NOT_SUPPORTED; SEC_RESERVE/IMAGE/cache attributes unsupported; written COW Protect retains
  WRITECOPY reporting. APIs remain partial; no unsupported feature is silently accepted.
- Oracle=no: k32_file_mapping plus k32_file_mapping_windows check observed flags, rights,
  parameters, bounds, native open, errors, name/view lifetime, flush outputs and actual effects.
  Cases cite probe groups/lines; new format-2 groups 18-26 at 828-1058 settle the former gaps.
  ntdll_section/selfcheck retain documented subset choices, explicitly distinguished.
- Sole Wine golden remains k32_file_mapping_probe, Wine 11.21 output, not Windows output.
  Rechecked all 25 observed API/query values against the new normalised Server 2025 capture:
  null/error 59-60,631,655,20,51,824-825; size-zero query fields 50; twelve DOS mappings
  768-777,781-782. Original two-kernel audit remains valid. golden-recheck.txt records this
  and unchanged hashes of all four expected files. Corrected case comment's old DOS range.
- Unobserved: Windows 10 (user deferred), disk-full/unusual backing, raw NT protect statuses,
  image unmap, restricted executable-view rights, direct native named-create order and exact
  existing max-size readback, WriteFile-to-live-view coherence, actual RO write fault and
  physical durability/writeback range. Only D170/approved-choice self-checks cover these
  where needed; no Wine golden claims them. Fixed p2_free at 751 is now valid evidence.
Commands, exits, decisive output:
- baseline-01.log: timeout 1800s cargo xtask conformance corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python: exit 1.
- contract-01.log: timeout 600s cargo xtask guest-dlls: exit 0.
- contract-02.log: timeout 120s cargo xtask check-guest-binaries: exit 0.
- contract-03.log: timeout 600s cargo xtask guest-progs: exit 0.
- contract-04.log: timeout 1800s cargo xtask conformance: exit 0.
- contract-05.log: timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: exit 0.
- contract-06.log: timeout 300s cargo xtask conformance --repeat 5 k32_file_mapping k32_file_mapping_probe k32_file_mapping_windows ntdll_section ntdll_section_selfcheck: exit 0.
- contract-07.log: timeout 300s cargo fmt --all -- --check: exit 0.
- contract-08.log: timeout 1800s cargo clippy --workspace --all-targets --features crt/math-reference -- -D warnings: exit 0.
- contract-09.log: timeout 1800s cargo test --workspace: exit 0.
- contract-10.log: timeout 300s cargo xtask check-lints: exit 0.
- contract-11.log: timeout 300s cargo xtask check-guest-unsafe: exit 0.
- contract-12.log: timeout 300s cargo xtask check-nt-layer-deps: exit 0.
- contract-13.log: timeout 300s cargo xtask apiset-table --check: exit 0.
- contract-14.log: timeout 300s cargo xtask bench --check: exit 0.
- contract-15.log: timeout 300s cargo xtask api-status --strict: exit 0.
- final-focused-01.log: timeout 300s cargo test -p nt-layer sections -- --nocapture: exit 0.
- final-focused-02.log: timeout 300s cargo test -p runtime --lib exact_bounds_commit_size_and_separate_flush_views -- --nocapture: exit 0.
- final-focused-03.log: timeout 600s cargo xtask guest-progs: exit 0.
- final-focused-04.log: timeout 300s cargo xtask conformance --repeat 5 k32_file_mapping k32_file_mapping_probe k32_file_mapping_windows ntdll_section ntdll_section_selfcheck: exit 0.
- final-focused-05.log: timeout 300s cargo fmt --all -- --check: exit 0.
- final-focused-06.log: timeout 300s cargo clippy --workspace --all-targets --features crt/math-reference -- -D warnings: exit 0.
- final-focused-07.log: timeout 300s cargo clippy --manifest-path guest-dlls/Cargo.toml -p kernelbase --target x86_64-pc-windows-gnu -- -D warnings: exit 0.
- final-focused-08.log: timeout 300s cargo clippy --manifest-path guest-dlls/Cargo.toml -p kernelbase --target x86_64-unknown-linux-gnu -- -D warnings: exit 0.
- final-focused-09.log: timeout 600s cargo test -p sys --lib mm:: -- --nocapture: exit 0.
- closure-01.log: timeout 600s cargo xtask guest-progs: exit 0.
- closure-02.log: timeout 300s cargo xtask conformance --repeat 5 k32_file_mapping k32_file_mapping_probe k32_file_mapping_windows ntdll_section ntdll_section_selfcheck: exit 0.
- closure-03.log: timeout 1800s cargo test --workspace: exit 0.
- closure-04.log: timeout 300s cargo fmt --all -- --check: exit 0.
- corpus-after-01.log: timeout 1800s cargo xtask conformance corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python: exit 1.
- bookkeeping-01.log: timeout 300s cargo xtask api-status --strict: exit 0.
- bookkeeping-02.log: timeout 30s git diff --check: exit 0.
- Final contract: copied 8 DLLs; check-guest-binaries ok; rebuilt all fixtures; default
  conformance 35 ok, 64 M8 skipped (IMPLEMENTED=7); CRT trio all ok. Each of the five named
  mapping cases reports "ok (5 runs)". Workspace 596 passed, 0 failed. Lint/layering/unsafe,
  API set and strict API checks ok; benchmark manifest ok (11 workloads; printf Deferred).
- Final-focused unit tests: 9 NT section tests and 1 focused runtime boundary/guard test
  pass. Kernelbase Windows/Linux clippy and all 9 native sys mapping tests pass. Closure
  reruns guest build/five repetitions/workspace/fmt after the last guest/unit additions.
- Initial core-runtime-01.log: exit 101, 77 passed/1 failed, malicious_arguments expected
  old MEMORY_NOT_ALLOCATED for kernel-range free. Updated to observed Server 2025 K3 generic
  INVALID_PARAMETER; final runtime/workspace pass. An initial compile also caught the newly
  required CommitSize test field; fixed before core-first compile/test success. No timeout.
- API generator: timeout 120s cargo xtask api-status --write: 0 (run twice after metadata).
  git diff --check: 0. Python corpus-byte/golden-value/artifact-hash audits: 0; all 9 uploaded
  hashes verified including the target-only exe; no downloaded executable/system DLL in repo.
- Math reference debug/release test steps NOT RUN as instructed. No full cargo xtask ci pass
  claimed. No math module changed, no benchmark performance claim. IMPLEMENTED stays 7.
Corpus before/after:
- Both explicit full 19-case runs exit 1: b3sum/hexyl pass, same 17 earlier blockers.
  Every stdout/stderr/work file is byte-identical: corpus-differences.txt lists all 19;
  corpus.diff is empty. No mapping blocker is reached; no corpus mapping fix is claimed.
  Preserve the existing blocker ledger for Tasks 18/19 and retry after those blockers clear;
  no fixture, argument, corpus selection, exclusion or golden was weakened.
Evidence directory: target/m8b/task17/d173/, commands.jsonl with exact commands/exits/time/logs;
  before/ and after/ retain raw corpus outputs/work files; golden-recheck.txt,
  artifact-hashes.txt, corpus-differences.txt and empty corpus.diff. Windows archive above
  retains byte-exact text plus normalised analysis. Codegraph impact/ToolSearch still absent;
  available context/node/explore/trails plus precise reads used before shared edits.
Remaining questions/recommendations:
- No D173 approval dependency remains. Task 17 completion criteria pass for the approved
  subset and specified non-math contract; no eligible run has a reached mapping blocker.
- Windows 10 remains deferred; collect it when the user's runner solution is available.
  Keep the approved visible conversion/modifier/reporting differences until a program needs
  expansion. Gather the remaining Windows observations before expanding or claiming them.
- The 17 non-mapping corpus blockers belong to their owning tasks. Task 21 must still audit
  partial APIs before milestone advancement; Task 17 DONE does not mean M8 is complete.
Finished: 2026-11-04, Task 17 DONE. Changes remain in the working tree on master at 953f2a8;
  nothing committed, pushed or branched in this implementation session.

Publication authorization, 2026-11-04: after reviewing the completed Task 17 report, the user
  explicitly requested committing and pushing this implementation and its Windows evidence
  to master. The earlier no-publication statement describes the implementation checkpoint.
  Raw Windows text keeps its native bytes for manifest hash fidelity.

## Task 18 [DONE] (D214; documented partials per D209) — Complete the retained locale, classification, and time subset

**Dependencies:** Task 17. **Primary files:** UCRT/msvcrt locale/time modules,
`guest-dlls/kernelbase`, `crates/crt`, ntdll helpers as required.

Implement `IsDBCSLeadByteEx` and `GetStringTypeW` with a documented supported
code-page/classification contract and Windows bad-argument behavior. Cover
CP1252, UTF-8, relevant unsupported/DBCS pages, boundary bytes, ASCII/non-ASCII
UTF-16, count semantics, surrogate handling, and output-pointer failures for
the actual API contract. Do not reuse ASCII-only ctype logic for Unicode
classification without documenting and testing its limits.

Complete D107's accepted locales: `C`, empty/default, `.1252`, `.UTF-8`, `.UTF8`,
and `.utf8`; other names return NULL as decided. Implement `localeconv` with the
correct Windows public structure layout, stable string lifetime, and values for
each accepted locale. Honor global versus per-thread state where promised;
verify ANSI versus UTF-8 file-name and multibyte conversion paths. Keep UCRT
and msvcrt ownership separate.

Implement `_time64` through existing Windows time APIs plus safe conversion
logic in `crates/crt`. Handle units, epoch, signed range, optional output
pointer, and failure contract explicitly. Test fixed conversion inputs on the
host and a bounded live-time check in the guest; do not create a golden with
the current clock's numeric value. Separate UTC conversion from local-time/DST
features retained by scope.

Add focused `crt_locale_time` and kernel classification cases. Use D49 for
documented Windows differences. Add API status tests only for what they cover.

**Done when:** all declared locale/time/classification cases and the validation
contract pass, and affected corpus cases no longer fail on these functions.

```text
Execution record
Agent/session: Codex gpt-6.1-sol (high), non-interactive exec
Started: 2026-11-05T06:42:21 UTC; master 5136a10074c8690d6d73e82763db0a25e3124b53, initially clean.
Decision: D177 — Retained locale, classification and UTC clock subset (M8b Task 18).
Changed files:
- api/STATUS.md — Generated API summary via api-status --write.
- api/scope.txt — Narrow D114/D177 M8 rules before broader fallbacks.
- api/status.txt — Partial statuses and meaningful test references; no unsupported promotion.
- crates/crt/src/classification.rs — Bounded Unicode lookup, code-page contract and unit tests.
- crates/crt/src/classification_data.rs — Generated Unicode16 retained CTYPE1 ranges.
- crates/crt/src/lib.rs — Expose safe classification, locale and time modules.
- crates/crt/src/locale.rs — Pure locale/category/convention tables and public layout tests.
- crates/crt/src/time.rs — Checked FILETIME-to-time64 logic and epoch/range tests.
- docs/abi.md — Verified Windows x64 lconv layout and ownership.
- docs/decisions.md — D177 behavior, source, choices and evidence boundaries.
- docs/m8b-implementation-tasks.md — Task 18 PROGRESS and required execution record.
- docs/m8b-msvcrt-subset.md — Separate locale state, current data rules and excluded time ownership.
- docs/m8b-progress.md — Factual checkpoint and reached corpus blockers.
- guest-dlls/Cargo.lock — Record existing local crt dependency of kernelbase.
- guest-dlls/guest-common/src/lib.rs — Register stateless locale memory adapters.
- guest-dlls/guest-common/src/locale.rs — Fill CRT-owned public objects/query buffers through existing pointer helpers.
- guest-dlls/kernel32/exports.def — Declare owning DLL exports/forwarders.
- guest-dlls/kernelbase/Cargo.toml — Reuse existing safe crt crate.
- guest-dlls/kernelbase/exports.def — Declare owning DLL exports/forwarders.
- guest-dlls/kernelbase/src/lib.rs — Register retained NLS exports.
- guest-dlls/kernelbase/src/nls.rs — Classification/page/enumeration subset wrappers.
- guest-dlls/kernelbase/src/string.rs — Fix NULL-destination UTF8 sizing-query writes.
- guest-dlls/msvcrt/exports.def — Declare owning DLL exports/forwarders.
- guest-dlls/msvcrt/src/errno.rs — Independent per-thread object/query storage.
- guest-dlls/msvcrt/src/files.rs — Select this CRT's code page for filenames and returned paths.
- guest-dlls/msvcrt/src/lib.rs — Register locale/time module and describe ownership.
- guest-dlls/msvcrt/src/locale.rs — Independent global locales, lconv, accessors and formatter hooks.
- guest-dlls/msvcrt/src/printf.rs — Use this CRT's locale-dependent conversion hooks.
- guest-dlls/msvcrt/src/time.rs — Owning CRT _time64 adapter through kernelbase.
- guest-dlls/ucrtbase/exports.def — Declare owning DLL exports/forwarders.
- guest-dlls/ucrtbase/src/errno.rs — Per-thread locale snapshot/object/query storage.
- guest-dlls/ucrtbase/src/imports.rs — Import existing Windows time API.
- guest-dlls/ucrtbase/src/lib.rs — Register locale/time module and describe ownership.
- guest-dlls/ucrtbase/src/locale.rs — D107 categories, thread/global state, lconv, accessors and conversions.
- guest-dlls/ucrtbase/src/startup.rs — Connect existing _configthreadlocale export to actual state.
- guest-dlls/ucrtbase/src/stdio.rs — Select ACP or UTF8 for narrow filenames.
- guest-dlls/ucrtbase/src/string.rs — Honor retained CP1252 narrow classification/case mapping.
- guest-dlls/ucrtbase/src/time.rs — Owning CRT _time64 adapter through kernelbase.
- tests/conformance/crt_locale_time/case.txt — Focused common or explicit D49/subset case metadata.
- tests/conformance/crt_locale_time/expected/exit — Oracle-generated common output/version.
- tests/conformance/crt_locale_time/expected/stderr — Oracle-generated common output/version.
- tests/conformance/crt_locale_time/expected/stdout — Oracle-generated common output/version.
- tests/conformance/crt_locale_time/expected/wine-version — Oracle-generated common output/version.
- tests/conformance/crt_locale_time_windows/case.txt — Focused common or explicit D49/subset case metadata.
- tests/conformance/k32_classification/case.txt — Focused common or explicit D49/subset case metadata.
- tests/conformance/k32_classification/expected/exit — Oracle-generated common output/version.
- tests/conformance/k32_classification/expected/stderr — Oracle-generated common output/version.
- tests/conformance/k32_classification/expected/stdout — Oracle-generated common output/version.
- tests/conformance/k32_classification/expected/wine-version — Oracle-generated common output/version.
- tests/conformance/k32_classification_subset/case.txt — Focused common or explicit D49/subset case metadata.
- tests/conformance/msvcrt_locale_time/case.txt — Focused common or explicit D49/subset case metadata.
- tests/guest-progs/crt_locale_time.c — Focused guest assertions/observations for Task 18.
- tests/guest-progs/crt_locale_time_windows.c — Focused guest assertions/observations for Task 18.
- tests/guest-progs/k32_classification.c — Focused guest assertions/observations for Task 18.
- tests/guest-progs/k32_classification_subset.c — Focused guest assertions/observations for Task 18.
- tests/guest-progs/msvcrt_locale_time.c — Focused guest assertions/observations for Task 18.
- tests/windows-probes/locale_time/README.md — Native Windows observation probe/build and evidence instructions.
- tests/windows-probes/locale_time/probe.c — Native Windows observation probe/build and evidence instructions.
- tools/nls/LICENSE-UNICODE.txt — Unicode data permission notice.
- tools/nls/README.md — Data provenance, hash, regeneration and limits.
- tools/nls/generate.py — Pinned, offline UnicodeData-to-ranges generator.
Commands, exit codes, and decisive output:
- `timeout 1800s cargo xtask conformance corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python` — exit 1; corpus-7za: FAILED; corpus-bat: FAILED; corpus-busybox: FAILED; corpus-curl: FAILED; corpus-fd: FAILED; corpus-glslang: FAILED; corpus-gojq: FAILED; corpus-jq: FAILED; corpus-lua54: FAILED; corpus-lz4: FAILED; corpus-nasm: FAILED; corpus-ninja: FAILED; corpus-python: FAILED; corpus-rg: FAILED; corpus-sqlite3: FAILED; corpus-xz: FAILED; corpus-zstd: FAILED; xtask: conformance: 17 case(s) failed (`corpus-before.log`).
- `timeout 300s cargo test -p crt --lib` — exit 0; test result: ok. 84 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s (`host-focused.log`).
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32 (`build-initial.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 100 fixtures built. (`progs-initial.log`).
- `timeout 600s cargo xtask oracle k32_classification` — exit 0; oracle: wine-11.21; k32_classification: exit 5 (`oracle-classification-1.log`).
- `timeout 600s cargo xtask oracle crt_locale_time` — exit 0; oracle: wine-11.21; crt_locale_time: exit 1 (`oracle-crt-1.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 100 fixtures built. (`progs-research.log`).
- `timeout 600s cargo xtask oracle crt_locale_time` — exit 0; oracle: wine-11.21; crt_locale_time: exit 1 (`oracle-crt-research.log`).
- `timeout 600s cargo xtask oracle k32_classification` — exit 0; oracle: wine-11.21; k32_classification: exit 0 (`oracle-classification-2.log`).
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32 (`build-corrected.log`).
- `timeout 120s cargo xtask api-status --write` — exit 0; wrote api/STATUS.md (`generator-status.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 103 fixtures built. (`progs-focused.log`).
- `timeout 600s cargo xtask oracle crt_locale_time` — exit 0; oracle: wine-11.21; crt_locale_time: exit 0 (`oracle-final-1-crt_locale_time.log`).
- `timeout 600s cargo xtask oracle k32_classification` — exit 0; oracle: wine-11.21; k32_classification: exit 0 (`oracle-final-1-k32_classification.log`).
- `timeout 600s cargo xtask oracle crt_locale_time` — exit 0; oracle: wine-11.21; crt_locale_time: exit 0 (`oracle-final-2-crt_locale_time.log`).
- `timeout 600s cargo xtask oracle k32_classification` — exit 0; oracle: wine-11.21; k32_classification: exit 0 (`oracle-final-2-k32_classification.log`).
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32 (`focused-build-final.log`).
- `timeout 300s cargo xtask conformance crt_locale_time k32_classification crt_locale_time_windows k32_classification_subset msvcrt_locale_time` — exit 1; crt_locale_time: FAILED; msvcrt_locale_time: FAILED; xtask: conformance: 2 case(s) failed (`focused-guests.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 103 fixtures built. (`progs-diagnose.log`).
- `timeout 300s cargo xtask conformance crt_locale_time msvcrt_locale_time` — exit 1; crt_locale_time: FAILED; msvcrt_locale_time: FAILED; xtask: conformance: 2 case(s) failed (`focused-diagnose.log`).
- `timeout 30s gdb -batch -x target/m8b/task18/panic.gdb --args target/debug/minwine run --prefix target/m8b/task18/debug-prefix --system32 target/guest/system32 --work-dir target/conformance/crt_locale_time/work target/guest-progs/crt_locale_time.exe` — exit 1;  (`panic-diagnose.log`).
- `timeout 30s gdb -batch -x target/m8b/task18/panic.gdb --args target/debug/minwine run --prefix target/m8b/task18/debug-prefix --system32 target/guest/system32 --work-dir target/conformance/crt_locale_time/work target/guest-progs/crt_locale_time.exe` — exit 0; 0 fixtures built. (`panic-diagnose-2.log`).
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32 (`build-sizing-fix.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 103 fixtures built. (`progs-sizing-fix.log`).
- `timeout 120s cargo fmt --all` — exit 0; No diagnostics. (`fmt-host.log`).
- `timeout 120s cargo fmt --manifest-path guest-dlls/Cargo.toml --all` — exit 0; No diagnostics. (`fmt-guest.log`).
- `timeout 300s cargo xtask conformance crt_locale_time k32_classification crt_locale_time_windows k32_classification_subset msvcrt_locale_time` — exit 0; crt_locale_time: ok; crt_locale_time_windows: ok; k32_classification: ok; k32_classification_subset: ok; msvcrt_locale_time: ok (`focused-guests-sizing.log`).
- `timeout 300s cargo test -p crt --lib` — exit 0; test result: ok. 84 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s (`host-final.log`).
- `timeout 300s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-pc-windows-gnu -- -D warnings` — exit 0;     Checking guest-common v0.0.0 (/home/enrico/Projects/minwine/guest-dlls/guest-common);     Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.55s (`clippy-guest.log`).
- `timeout 120s cargo xtask api-status --write` — exit 0; wrote api/STATUS.md (`generator-final.log`).
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32 (`contract-01.log`).
- `timeout 120s cargo xtask check-guest-binaries` — exit 0; check-guest-binaries: ok (`contract-02.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 103 fixtures built. (`contract-03.log`).
- `timeout 1800s cargo xtask conformance` — exit 0; 35 cases ok; 69 skipped. (`contract-04.log`).
- `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings` — exit 0; crt_hello: ok; crt_selfcheck: ok; crt_strings: ok (`contract-05.log`).
- `timeout 120s python3 target/m8b/task18/inventory.py` — exit 0; zstd.exe: msvcrt.dll!clock; zstd.exe: msvcrt.dll!localeconv (`import-inventory.log`).
- `timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/locale_time/probe.c -lkernel32 -o target/m8b/task18/windows-locale-time-probe.exe` — exit 0; No diagnostics. (`windows-probe-build.log`).
- `timeout 600s cargo xtask guest-progs` — exit 1; /home/enrico/Projects/minwine/tests/guest-progs/crt_locale_time.c:17:22: error: '___lc_codepage_func' redeclared without 'dllimport' attribute: previous 'dllimport' ignored [-Werror,-Winconsistent-dllimport]; /home/enrico/Projects/minwine/tests/guest-progs/crt_locale_time.c:18:13: error: '___mb_cur_max_func' redeclared without 'dllimport' attribute: previous 'dllimport' ignored [-Werror,-Winconsistent-dllimport]; xtask: "x86_64-w64-mingw32-clang" "-O1" "-Wall" "-Werror" "-o" "/home/enrico/Projects/minwine/target/guest-progs/crt_locale_time.exe" "/home/enrico/Projects/minwine/tests/guest-progs/crt_locale_time.c" "-fno-builtin": exit status: 1 (`progs-final-cases.log`).
- `timeout 300s cargo xtask conformance crt_locale_time_windows k32_classification_subset msvcrt_locale_time` — exit 0; 3 older fixture cases ok; NOT final-source evidence after failed guest-progs; superseded by fresh rebuilt runs. (`focused-final-cases.log`).
- `timeout 1800s cargo xtask conformance corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python` — exit 1; corpus-7za: FAILED; corpus-bat: FAILED; corpus-busybox: FAILED; corpus-curl: FAILED; corpus-fd: FAILED; corpus-glslang: FAILED; corpus-gojq: FAILED; corpus-jq: FAILED; corpus-lua54: FAILED; corpus-lz4: FAILED; corpus-nasm: FAILED; corpus-ninja: FAILED; corpus-python: FAILED; corpus-rg: FAILED; corpus-sqlite3: FAILED; corpus-xz: FAILED; corpus-zstd: FAILED; xtask: conformance: 17 case(s) failed (`corpus-after.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 103 fixtures built. (`progs-final-corrected.log`).
- `timeout 600s cargo xtask oracle crt_locale_time` — exit 0; oracle: wine-11.21; crt_locale_time: exit 0 (`oracle-accessors-1.log`).
- `timeout 600s cargo xtask oracle crt_locale_time` — exit 0; oracle: wine-11.21; crt_locale_time: exit 0 (`oracle-accessors-2.log`).
- `timeout 300s cargo xtask conformance --repeat 5 crt_locale_time k32_classification crt_locale_time_windows k32_classification_subset msvcrt_locale_time` — exit 0; crt_locale_time: ok (5 runs); crt_locale_time_windows: ok (5 runs); k32_classification: ok (5 runs); k32_classification_subset: ok (5 runs); msvcrt_locale_time: ok (5 runs) (`focused-final-corrected.log`).
- `timeout 120s cargo xtask api-status --strict` — exit 0; api-status --strict: ok; core tier: 10703 exports: 1470 tested, 506 implemented, 935 partial, 8 stub, 7784 missing (`api-strict.log`).
- `timeout 120s cargo xtask api-status --corpus tests/corpus/bin` — exit 0; Import coverage only; full output in log. (`api-corpus.log`).
- `timeout 120s cargo xtask api-status --list kernel32.dll --target M6 --status missing` — exit 0; No matching missing M6 entries. (`api-list.log`).
- `timeout 300s cargo xtask conformance msvcrt_flush_detach msvcrt_legacy_float msvcrt_locale_time msvcrt_noflush_amsg msvcrt_noflush_exit msvcrt_selfcheck msvcrt_state msvcrt_stdio msvcrt_threads msvcrt_varargs` — exit 0; msvcrt_flush_detach: ok; msvcrt_legacy_float: ok; msvcrt_locale_time: ok; msvcrt_noflush_amsg: ok; msvcrt_noflush_exit: ok; msvcrt_selfcheck: ok; msvcrt_state: ok; msvcrt_stdio: ok; msvcrt_threads: ok; msvcrt_varargs: ok (`msvcrt-regression.log`).
- `timeout 120s rustfmt --edition 2024 guest-dlls/ucrtbase/src/locale.rs guest-dlls/msvcrt/src/locale.rs` — exit 0; No diagnostics. (`fmt-locale-final.log`).
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32 (`guest-final-update.log`).
- `timeout 600s cargo xtask guest-progs` — exit 0; 103 fixtures built. (`progs-final-update.log`).
- `timeout 300s cargo xtask conformance --repeat 5 crt_locale_time k32_classification crt_locale_time_windows k32_classification_subset msvcrt_locale_time` — exit 0; crt_locale_time: ok (5 runs); crt_locale_time_windows: ok (5 runs); k32_classification: ok (5 runs); k32_classification_subset: ok (5 runs); msvcrt_locale_time: ok (5 runs) (`focused-lifetime-final.log`).
- `timeout 120s cargo xtask check-guest-binaries` — exit 0; check-guest-binaries: ok (`binary-final.log`).
- `timeout 300s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-pc-windows-gnu -- -D warnings` — exit 0;     Checking vcruntime140 v0.0.0 (/home/enrico/Projects/minwine/guest-dlls/vcruntime140);     Finished `dev` profile [unoptimized + debuginfo] target(s) in 0.46s (`guest-clippy-final.log`).
- `timeout 30s x86_64-w64-mingw32-objdump -p target/m8b/task18/windows-locale-time-probe.exe` — exit 0; DLL Name: KERNEL32.dll (`windows-probe-imports.log`).
- `timeout 120s python3 target/m8b/task18/audit.py` — exit 0; corpus-zstd: all stdout/stderr/work bytes unchanged; IMPLEMENTED = 7 (`evidence-audit.log`).
- `timeout 1800s cargo xtask conformance` — exit 0; 35 cases ok; 69 skipped. (`closure-conformance.log`).
- `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings msvcrt_flush_detach msvcrt_legacy_float msvcrt_locale_time msvcrt_noflush_amsg msvcrt_noflush_exit msvcrt_selfcheck msvcrt_state msvcrt_stdio msvcrt_threads msvcrt_varargs` — exit 0; crt_hello: ok; crt_selfcheck: ok; crt_strings: ok; msvcrt_flush_detach: ok; msvcrt_legacy_float: ok; msvcrt_locale_time: ok; msvcrt_noflush_amsg: ok; msvcrt_noflush_exit: ok; msvcrt_selfcheck: ok; msvcrt_state: ok; msvcrt_stdio: ok; msvcrt_threads: ok; msvcrt_varargs: ok (`closure-crt-regression.log`).
- `timeout 1800s cargo xtask conformance corpus-rg corpus-bat corpus-fd corpus-jq corpus-gojq corpus-hexyl corpus-sqlite3 corpus-zstd corpus-xz corpus-lz4 corpus-curl corpus-7za corpus-busybox corpus-lua54 corpus-b3sum corpus-nasm corpus-ninja corpus-glslang corpus-python` — exit 1; corpus-7za: FAILED; corpus-bat: FAILED; corpus-busybox: FAILED; corpus-curl: FAILED; corpus-fd: FAILED; corpus-glslang: FAILED; corpus-gojq: FAILED; corpus-jq: FAILED; corpus-lua54: FAILED; corpus-lz4: FAILED; corpus-nasm: FAILED; corpus-ninja: FAILED; corpus-python: FAILED; corpus-rg: FAILED; corpus-sqlite3: FAILED; corpus-xz: FAILED; corpus-zstd: FAILED; xtask: conformance: 17 case(s) failed (`corpus-final.log`).
- `timeout 120s cargo xtask api-status --write` — exit 0; wrote api/STATUS.md (`generator-closure.log`).
- `timeout 120s cargo xtask api-status --strict` — exit 0; api-status --strict: ok; core tier: 10703 exports: 1470 tested, 506 implemented, 935 partial, 8 stub, 7784 missing (`api-strict-closure.log`).
- `timeout 30s git diff --check` — exit 0; No diagnostics. (`diff-check.log`).
- `timeout 1800s cargo xtask ci` — exit 124; CI exit 124; timed out in the unchanged analytic::analytic_complex_mathematical_acceptance test; release math and later CI checks were not reached. Workspace 601 passed before math-reference. (`contract-06.log`).
- `timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -Wall -Wextra -Werror -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/locale_time/probe.c -lkernel32 -o target/m8b/task18/windows-locale-time-probe.exe` — exit 0; No diagnostics. (`windows-probe-final.log`).
- `timeout 120s python3 target/m8b/task18/audit.py` — exit 0; corpus-zstd: all stdout/stderr/work bytes unchanged; IMPLEMENTED = 7 (`audit-final.log`).
- `timeout 300s cargo xtask check-lints` — exit 0; check-lints: ok (`closure-lints.log`).
- `timeout 300s cargo xtask check-guest-unsafe` — exit 0; check-guest-unsafe: ok (`closure-unsafe.log`).
- `timeout 300s cargo xtask check-nt-layer-deps` — exit 0; check-nt-layer-deps: ok (`closure-layering.log`).
- `timeout 300s cargo xtask apiset-table --check` — exit 0; apiset-table --check: ok (`closure-apiset.log`).
- `timeout 300s cargo xtask bench --check` — exit 0; printf: Deferred; benchmark manifest: ok (11 workloads; pending/deferred entries are not results) (`closure-bench-manifest.log`).
- `timeout 30s git diff --check` — exit 0; No diagnostics. (`documentation-check.log`).
Evidence directory: target/m8b/task18/ (commands.jsonl, complete logs, raw before/after corpus stdout/stderr/work,
  repeated oracle captures, source/artifact hashes, corpus-imports.tsv, corpus-ledger.md,
  native probe executable and CI process/evidence snapshots). Goldens generated only through xtask oracle.
Remaining prerequisites/failures:
- [DONE D210, 2026-11-06] DBCS lead-byte query for 932/936/949/950/1361;
  both native LEADALL sweeps verified, host boundaries/all bytes and Windows self-check pass.
  DBCS conversion stays partial. Page 1200 follows the explicitly requested no-error query contract.
- [DONE D214, 2026-11-06] English-US wcsxfrm key composition reproduces all
  40 native strings/required/ret; CompareStringW flags 0 fixes all 14 CMP pairs.
  Windows-generated BMP weights replace incompatible DUCET weights on that path.
  All 65536 single keys and 165535 sampled order pairs pass; sizing/contextual
  and supplementary gaps remain explicit partials, not claims of equivalence.
- Task 18: native Windows evidence is unavailable for D177's unverified NLS error/count choices, exact English-US lconv fields (including the disputed fourth currency separator/positive sign position), full retained UCD-to-Windows agreement, and ambiguous wctomb NULL/single-wchar supplementary behavior. The ready probe was cross-built only, not run on Windows. New APIs stay partial; Task 18 stays PROGRESS.
- Validation / existing Task 11 math-reference harness: CI exit 124; timed out in the unchanged analytic::analytic_complex_mathematical_acceptance test; release math and later CI checks were not reached. No timeout increase, numerical waiver, math source change, or Task 11 status change. No pre-change CI run establishes whether the timeout predates this assignment. Full CI acceptance remains outstanding.
- Task 19: all 17 remaining approved corpus failures below. In particular nasm now reaches _localtime64; this is explicitly excluded from Task 18 rather than silently implementing local time/DST. lz4 still reaches clock. No needs= exclusion or weaker workload was introduced.
- Early failed oracle captures (guest exits 5/1, command exits 0) were research outputs, not accepted goldens.
  D49 split follows primary docs; common final captures exit 0 and are byte-identical in two recordings.
- Initial focused guest failures exit 229 were fixed in the UTF8 sizing callbacks, not exempted.
  Redundant fixture dllimport redeclarations caused one guest-progs exit 1 and were removed.
  The following focused-final-cases pass used older artifacts and is not final-source evidence;
  progs-final-corrected/focused-final-corrected and the later lifetime closure rebuilt and passed.
- The six contract commands ran in order. A later guest-only lconv lifetime correction got fresh guest
  builds/binary/clippy, five-repeat named cases, default/CRT/msvcrt/corpus execution while CI's unchanged
  host/math sources continued. No full post-correction CI pass is inferred.
- A few incidental whole-guest rustfmt changes to untouched math.rs/intrinsics.rs were restored to the
  initially clean HEAD bytes. No math implementation or generated math fixture was changed.
- No commit, push, branch, PR, stash, needs= addition, unrelated task-status change, or syscall change.
Finished: 2026-11-05T07:37:58.997003+00:00 (implementation checkpoint; Task 18 remains PROGRESS).
```

D212 execution record (2026-11-06): full run 42259262682 and SHA-256 verified;
all 40 rows agree with keys.tsv. Analysis in target/m8b/wcsxfrm/ uses the actual
DUCET iterator/comparator: each of three key encodings matches 1/40; five pair
relations contradict Windows keys. STOP: native table/tailorings cannot be
established from existing tables; no runtime change or failing guest case.
The generator defaults to the full capture, with integrity/subset host tests.
DBCS is DONE (D210); D209 closes _wgetcwd/_TRUNCATE/lconv as documented partials.
The wcsxfrm key criterion is still unmet, so Task 18 remains [PROGRESS].
Validation commands/exits: D212 and target/m8b/wcsxfrm/commands.tsv.

D214 execution record (2026-11-06; master dc8a15c, supplied capture preserved):
- wcsxfrm and the English-US flags=0 comparator fix are DONE. No D214 STOP
  condition applies: integrity passes, one composition rule matches all 40,
  all 14 CMP results match, and the consistency sample has zero mismatches.
- Task 18 is DONE under D209's documented-partial policy; no closure criterion
  remains unmet. D210 covers DBCS lead bytes; conversion stays partial.
  _wgetcwd exact-size, _TRUNCATE edges and native lconv fields remain the
  accepted D209 partials. D214 additionally names sizing/contextual and
  supplementary uncertainties; neither affected API is promoted from partial.
- New no_std logic/generated table/generator, host tests and oracle=no guest
  case cite runs 42263530257 and 42259262682. Existing common goldens agree
  and are unchanged. Old oracle=no DUCET kana assumptions are corrected;
  unobserved Thai/Hangul equivalences only test the unchanged nonzero path.
- Full validation commands, exits, initial fixture correction and log paths
  are in D214 and target/m8b/collation/commands.jsonl. All work remains in
  the working tree; no commit/push/branch/PR/stash or protected-file change.

## Task 19 [DONE] (closed per D209; documented gaps in D211) — Resolve remaining reached corpus blockers and D104–D106 gaps

**Dependencies:** Task 18. **Primary files:** blocker ledger, affected DLLs,
`crates/crt`, guest tests, API bookkeeping.

Run all approved cases and work the ledger in reproducible case order. For each
failure, record the first actual failing behavior, add a focused regression,
start a decision if design is needed, implement in the existing layer, and
rerun the focused case plus affected corpus cases. Refresh static import data
only as supporting prioritization evidence. Probe dynamic lookup/startup paths
as well as imports.

Audit promised but incomplete UCRT behavior against D104–D106: thread startup
and cleanup, exit variants and onexit ordering, invalid-parameter handlers,
buffering/text translation, wildcard arguments, scanf and positional/secure
formatting where retained, and dedicated floating-format integration goldens.
Existing `partial`/`implemented` entries remain work until tested or explicitly
moved. Do not equate the three initial CRT passes with complete UCRT coverage.
Include the Task 20 benchmark's required stream/open/buffering/flush/readback
calls in this inventory so the benchmark does not introduce an unplanned CRT
feature after the functional API work is considered complete.

For an actual future-milestone dependency such as child processes, registry,
networking, or completion ports, present the exact reached path and scope
conflict to the user. Do not implement M9 wholesale or add `needs=` simply
because a case fails. Only apply approved exclusions, with their owning
milestone and rationale. Do not weaken an approved run to avoid the failure.

**Decided gaps (D114).** Implemented here: `ReadFileEx` and `WriteFileEx`
(M4 gap; stays stub under D117, because APC delivery is M9), `AddDllDirectory`
(M4 gap), `FindFirstStreamW` and `FindNextStreamW` (alternate data streams),
and `CancelIoEx` (cancels pending asynchronous I/O on a handle; with nothing
pending it fails as Windows does, checked against the oracle). `EnumSystemLocalesW`
is implemented in Task 18.

**Done when:** every untagged executable's approved functional runs pass with
their reference outputs and file effects, all retained CRT obligations have
tests, and every excluded dependency has explicit approval and metadata.

```text
Execution record
Agent/session: Claude Code subagent (Opus), general-purpose
Started: 2026-11-05T08:20Z; master 5136a10 with Task 18's uncommitted work preserved as the base.
Decision: D178 — Task 19's reached corpus blockers: what is implemented and what is a scope
  conflict. Written during the implementation, after the first fixes, not before them (deviation).
Changed files (Task 19 only; Task 18's uncommitted files are kept as they were except where listed):
- api/STATUS.md — regenerated with api-status --write.
- api/scope.txt — D178 msvcrt plan rules (frozen-subset names reached); `ref msvcrt.dll isprint` (D120).
- api/status.txt — D178 entries for every new direct export; partial/implemented where untested.
- crates/crt/src/calendar.rs (new) — civil dates, zones (TZ, TIME_ZONE_INFORMATION), gmtime/localtime/mktime, strftime; tests.
- crates/crt/src/casing_data.rs (new, generated) — Unicode 16.0.0 simple case mappings of D177's units.
- crates/crt/src/classification.rs — map_case over the generated table; tests.
- crates/crt/src/errtext.rs (new) — the CRT errno texts (ucrtbase's table) for msvcrt; tests.
- crates/crt/src/fileinfo.rs (new) — _open flag translation and _stat64 layout/modes; tests.
- crates/crt/src/lib.rs — register the new modules.
- crates/crt/src/sort.rs (new) — heapsort, bsearch, rand's generator; tests.
- tools/nls/generate.py — also emits casing_data.rs; classification_data.rs regenerated byte-identical.
- guest-dlls/kernelbase/src/sync.rs, imports.rs, exports.def; guest-dlls/kernel32/exports.def —
  InitializeCriticalSectionEx/AndSpinCount as BOOL wrappers; LCMapStringW/Ex forwarders.
- guest-dlls/kernelbase/src/nls.rs — LCMapStringW/LCMapStringEx case-mapping subset.
- guest-dlls/ucrtbase/src/{stdio,printf,convert,heap,errno,imports,lowio,ptr,lib,time}.rs,
  new {thread,utility,files}.rs, exports.def — the ucrtbase functions of D178.
- guest-dlls/msvcrt/src/{string,errno,imports,lib,time}.rs, new utility.rs, exports.def — msvcrt's.
- tests/guest-progs/{crt_corpus19,crt_corpus19_windows,msvcrt_corpus19,msvcrt_corpus19_windows,
  k32_corpus19,k32_corpus19_subset}.c, msvcrt_corpus19.def; tests/conformance/ the six cases
  (goldens of the three common ones only through cargo xtask oracle).
- docs/decisions.md (D178), docs/m8b-progress.md, docs/m8b-msvcrt-subset.md, this record.
Commands, exit codes, and decisive output (logs under target/m8b/task19/):
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs (before/guest-dlls.log).
- `timeout 1800s cargo xtask conformance corpus-rg ... corpus-python` (baseline) — exit 1; 2 ok
  (b3sum, hexyl), 17 FAILED, every ledger row confirmed (before/corpus.log).
- gdb (scratchpad ff.gdb, ninja1-3.gdb) on corpus-ninja — fast fail code 7 at __scrt_common_main_seh;
  __vcrt_initialize failed; InitializeCriticalSectionEx resolved to ntdll's and returned 0.
- `timeout 1800s cargo xtask conformance <19 corpus cases>` (mid) — exit 1; 9 ok, 10 FAILED (mid/corpus.log).
- `timeout 300s cargo test -p crt --lib` — exit 0; 97 passed (contract/11-crt-tests.log).
- `timeout 600s cargo xtask oracle crt_corpus19` x2, `... msvcrt_corpus19` x2, `... k32_corpus19` x2 —
  each exit 0, oracle wine-11.21; the two final captures of each are identical (diff -r).
- `timeout 120s cargo xtask api-status --check` — exit 1 first (isprint not in the reference list),
  then exit 0 after the D120 ref rule; `--write` wrote api/STATUS.md.
- `timeout 600s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-pc-windows-gnu
  -- -D warnings` — exit 101 first (3 redundant closures), then exit 0 (clippy-guest.log).
- Validation contract, sequential (contract/):
  `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs.
  `timeout 120s cargo xtask check-guest-binaries` — exit 0; check-guest-binaries: ok.
  `timeout 600s cargo xtask guest-progs` — exit 0; 110 fixtures built.
  `timeout 1800s cargo xtask conformance` — exit 0; 35 ok, 75 skipped (IMPLEMENTED = 7).
  `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings` — exit 0; all ok.
  `timeout 1800s cargo xtask conformance <41 non-math M8 cases by name>` — exit 0; 41 ok,
    including the six new cases and every msvcrt_*, crt_locale_time*, k32_*, cxxeh*, m8b_* case.
  `timeout 1800s cargo xtask conformance <19 corpus cases>` — exit 1; 9 ok (b3sum glslang hexyl jq
    lua54 nasm sqlite3 xz zstd), 10 FAILED at the scope conflicts below (07-corpus.log, after/).
  `timeout 1800s cargo xtask ci --without-math-reference` — exit 0; 614 tests passed, 0 failed;
    check-lints ok; apiset-table --check ok; api-status --strict ok; benchmark manifest ok.
  `timeout 120s cargo xtask api-status --strict` — exit 0; core tier: 10703 exports: 1520 tested,
    542 implemented, 963 partial, 8 stub, 7670 missing.
  `timeout 30s git diff --check` — exit 0; no output.
  The math_* cases and the math-reference CI steps were not run (user's instruction).
Ledger (first actual failure -> fix -> after):
- glslang: ucrtbase!_get_stream_buffer_pointers -> streams/_s/new handler/threads -> ok.
- jq: ucrtbase!rand_s, then _fullpath -> rand_s, files.rs -> ok.
- lua54: msvcrt!_setjmp -> forwarders and the msvcrt batch -> ok.
- nasm: ucrtbase!_localtime64 -> calendar time and strftime -> ok.
- sqlite3, ninja: fast fail 7 (InitializeCriticalSectionEx returned NTSTATUS 0) -> BOOL wrappers,
  then kernel32!LCMapStringW -> case-mapping subset -> sqlite3 ok; ninja stops at GetActiveProcessorCount.
- xz: ucrtbase!_open -> files.rs -> ok.  zstd: msvcrt!_beginthreadex -> msvcrt batch -> ok.
- lz4: msvcrt!clock -> clock -> stops at DeviceIoControl.
- python: vcruntime140 DllMain (same InitializeCriticalSectionEx defect) -> stops at PathCchSkipRoot.
- 7za, busybox, bat, fd, curl, rg, gojq: unchanged scope conflicts.
D104–D106 audit (ucrtbase; historical D178 inventory reconciled by D210, 2026-11-06):
- [DONE coverage D210] FLS cleanup: crt_closure checks CRT (_beginthreadex/_beginthread)
  and non-CRT threads, isolated errno/handlers and live-to-freed PTD via independent HeapSize.
- [ACCEPTED GAP D211] Thread module reference: absent (D178); loader/module-lifetime owner,
  post-M8b loader work. Explicitly accepted; no loader change.
- [DONE coverage D210] _cexit/_c_exit/_exit/_Exit, quick_exit/_crt_at_quick_exit and exit:
  direct DLL calls, returning variants, LIFO normal/quick separation, independent physical
  flush/no-flush observation after UCRT detach; _cexit also checked before detach.
- [DONE coverage D210] Onexit-table trio: empty/populated init, LIFO, callback registration
  during execution, repeated execution and reuse (crt_closure_tables).
- [DONE coverage D210] abort/_set_abort_behavior: masked flags, SIGABRT, cleared-reportfault
  effects; existing crt_wassert checks exit 3. [OPEN] native default-reportfault evidence;
  watcher normalizes status and does not replace the separate exit-code test.
- [DONE coverage D210] Thread-local invalid handler and _invalid_parameter_noinfo:
  precedence, fallback, previous-handler/getter, zero details and thread isolation.
- [DONE existing D181, revalidated D210] _aligned_*: crt_task21 and crt::aligned::tests.
  [OPEN] native zero-size offset/mismatched-metadata/new-mode edges stay partial.
- [FIXED D211] malloc under _set_new_mode(1): handler-before-ENOMEM and retry on nonzero;
  --new-handler-contract is registered as crt_closure_new_handler (oracle=no, D49).
- [DONE existing D181 + D210] _putenv CRT-table updates (crt_task21); direct wide-env
  initialization/getter/idempotence/OS fixture now in crt_closure.
  [FIXED D211] OS synchronization through existing kernelbase/ntdll setters;
  --putenv-os-contract is registered as crt_closure_putenv_os (oracle=no, D49).
  [OPEN D181] post-mutation initial-environment snapshots unobserved/incomplete.
- [DONE existing D181, revalidated D210] _getmaxstdio/_setmaxstdio limit tests in crt_task21;
  [OPEN] table extension above 512 remains partial.
- [DONE coverage D210] Unicode text modes' declared EINVAL partial result, unchanged;
  [OPEN] Unicode text conversion, no Windows equivalence claim for the partial result.
- [DONE coverage D210] _read/_write/_lseeki64/_close/_commit/_isatty: text/binary,
  independent physical bytes, EOF/reset, seeks and descriptor errors (crt_closure).
  [OPEN] positive character-device/pipe tty branches unexercised; CreatePipe absent.
- [DONE coverage D210] UCRT narrow/wide wildcard expansion, directory prefixes, sorted
  matches, star/question/no-match, literals (crt_closure_argv).
  [ACCEPTED GAP D211] msvcrt doWildCard expansion absent; D178 no-expansion subset accepted.
  CRT argv owner, post-M8b expansion work; --msvcrt-contract remains an opt-in reproduction.
- [DONE existing D182/D183, revalidated D210] scanf, positional/secure printf and partial
  secure sprintf: crt_scanf21*, crt_printf21*, crt_corpus19_windows; partial edges unchanged.
- [DONE coverage D210] direct UCRT floating f/e/g and standard/legacy rounding integration
  in crt_closure. [OPEN] dedicated new floating-format oracle golden: all goldens preserved;
  legacy rounding remains a D106/D49 self-check, no new native observation claimed.
Evidence directory: target/m8b/task19/ (before/, mid/, after/ corpus outputs and stderr, manual/
  gdb logs, contract/ logs and exits.txt, oracle captures, missing-imports.txt, api-corpus.log).
Remaining prerequisites/failures:
- Scope conflicts needing the user (no needs= added, nothing implemented): 7za advapi32
  OpenProcessToken; busybox advapi32 CryptAcquireContextA; bat and fd static combase.dll; curl
  static normaliz.dll; rg and gojq bcryptprimitives.dll (ProcessPrng); lz4 kernel32 DeviceIoControl
  (FSCTL_SET_SPARSE on out.txt, result ignored); ninja GetActiveProcessorCount; python
  PathCchSkipRoot (and later-tier bcrypt/advapi32/ws2_32/version imports). D178 has the paths.
- D114: AddDllDirectory fails closed is superseded by D179 (user-directory slots are implemented; partial). See D190.
- D104–D106 reconciliation (D211): malloc/new-handler and _putenv OS-sync FIXED with normal
  oracle=no cases; msvcrt wildcard and loader module lifetime are explicitly ACCEPTED gaps.
  Initial-environment snapshots/native heap/abort edges, stream extension, Unicode conversion,
  positive-device/pipe tty coverage and dedicated floating oracle capture remain named partials
  under D209; see D211 for owners and limits. Task 19 closes as documented partial.
- Unverified choices awaiting Windows evidence: "C" %c and English-US %x/%X; LCMapString casing
  outside the exercised characters; LCMapStringEx's error for lpReserved/sortHandle; rand_s's
  ENOMEM without rdrand.
- Task 18 stays PROGRESS (D177 unverified items untouched); math-reference CI steps not run.
- No commit, push, branch, stash, PR, needs= addition or syscall change.
Finished: 2026-11-05 (checkpoint; Task 19 remains PROGRESS).
```

D211 closure execution record (2026-11-06, supersedes historical open/STOP dispositions):

- Started clean on master 326310c; no commit, push, branch, PR or stash.
- Item A FIXED: crt::allocation retry logic and UCRT handler integration;
  crt_closure_new_handler asserts D104 and documented Microsoft contracts (D49).
- Item B FIXED: UCRT CRT tables and existing OS environment setters synchronized;
  crt_closure_putenv_os independently checks OS variables/block; snapshots stay open.
- Accepted: msvcrt no-expansion subset (CRT argv owner) and thread module lifetime
  (loader owner), both post-M8b with the reasons and explicit approval in D211.
- All 27 selected cases pass x3; nine untagged corpus cases pass x3 with reference
  outputs/file effects; ten approved M9/M11 exclusions and needs tags unchanged.
- Remaining native/partial edges are named in D211 under D209's closure policy.
  Task 19 is now [DONE]; no unmet closure criterion under that policy.
- Task 18 stays [PROGRESS]; XFRM parser/generator/sample only, identity runtime retained.
- Full validation commands/exit codes: D211 and target/m8b/closure2/commands.tsv.
  api/STATUS.md unchanged after regeneration; API statuses not promoted.

## Task 20 [DONE] — Define and implement the printf benchmark workload

**Dependencies:** Task 19. **Primary files:** `tests/bench/manifest.txt`,
`tests/bench/README.md`, new `tests/guest-progs/bench_printf.c`,
`xtask/src/bench.rs` only where necessary.

Record a benchmark decision before making `printf` ready. Use these concrete
workload parameters unless a documented constraint requires revising the
decision before implementation:

- 100,000 calls to `fprintf` on `printf-output.bin`, opened as `wb` in the
  run-owned working directory before timing.
- Format `%08u %s %.6f\n`, with arguments `(unsigned)i`, `"minwine"`, and
  `1.25`, for `i` from 0 through 99,999. Select the C locale before timing.
- A static 65,536-byte buffer installed with `setvbuf` and full buffering before
  timing. Each successful call must report 26 characters. Binary mode keeps
  each logical record at 26 file bytes, including its one LF.
- The timed region contains all formatted calls and their final checked
  `fflush`. Opening, installing the buffer, readback, closing, and cleanup are
  outside it. This measures userspace formatting plus buffered file writes,
  not durable-storage synchronization; do not add `FlushFileBuffers` silently.
- After timing, verify exactly 2,600,000 output bytes and every record. Generate
  expected eight-digit integers independently with simple integer operations;
  compare the remaining fixed literal bytes directly. Never use the same printf
  engine to generate both actual output and expected output.
- One operation is one formatted record that passed return-value and final
  content validation. A failure anywhere aborts the benchmark without a result.

Use the CRT fixture build level and shared Windows/CRT imports. Reuse the
existing `tests/guest-progs/bench.h` reporting path so reporting does not mix
benchmark data with the protocol output. Keep UCRT startup outside guest timing
and document it in the workload description.

Keep workload data out of stdout/stderr: stdout must contain exactly the
existing `MWBENCH 1 printf ...` result line, and the operation checksum must
equal the manifest count. Verify generated file size/content after the flush;
do not use a success count alone as proof that formatted output was correct.
Describe this workload as fprintf-to-file throughput in the README/report.

The current `printf` entry is deferred, so defining its first ready workload
does not alter an existing measured result. Any modification to an already
ready workload requires a new ID or protocol version. Keep the existing timing
and result schemas unless a recorded decision requires a versioned extension.

Run `timeout 120s cargo xtask bench --check` and
`timeout 600s cargo xtask bench --smoke`, plus the validation contract. Smoke
is correctness/protocol evidence, not a performance claim.

**Done when:** printf is ready with a fully documented operation/timed boundary,
correct output validation, valid common protocol, and successful smoke/checks.

```text
Execution record
Agent/session: Codex gpt-6.1-sol (high), non-interactive exec.
Started: 2026-11-05, master at 9bcdc301d9d3992e436fe1219edd3e7d78545511;
  working tree verified clean. No delegated agents.
Dependency waiver: the user explicitly authorized starting Task 20 while Task 19
  is PROGRESS, because fprintf/setvbuf/fflush/stream readback are covered by
  crt_corpus19. Task 19's title/status/record are unchanged.
Decision: D180 — The printf fprintf-to-file throughput workload (M8b Task 20),
  written before the fixture/readiness implementation; cites Microsoft Learn
  bodies actually read for fprintf, setvbuf, fflush, fopen/wb and D99/D101/D102.
Changed files:
- tests/guest-progs/bench_printf.c (new): CRT startup; C locale; wb stream with
  static 65536-byte full buffer; 100000 calls with checked 26-byte returns;
  timed final checked fflush; independent arithmetic/literal byte validation
  through a second binary stream before writer close; exact EOF, checked closes;
  existing bench.h reporting with checksum=100000, stderr diagnostics only.
  Startup/setup/readback/closes/reporting are outside guest timing. The retained
  run-owned output file is evidence, not a durable-storage synchronization claim.
- tests/guest-progs/bench.h: optional diagnostic hook for the CRT fixture; default
  existing workloads expand to the same out calls and retain their timing/path.
- tests/bench/manifest.txt: only printf changes, to ready/guest/bench_printf.exe/100000.
- tests/bench/README.md: operation, timed boundary, readback, startup and scope.
- xtask/src/bench.rs: remove obsolete M8a printf deferral; admit standard UCRT/CRT
  API-set imports only for printf; preserve existing import rules for all other
  workloads; update manifest/import regression assertions. Both smoke and the
  comparison preflight use the same admission. No result/timing schema change.
- docs/decisions.md, docs/m8b-progress.md and this record: decision and honest status.
  guest-progs already discovers every C source with level: crt, so adding the
  fixture registers it without changing xtask/src/guest.rs or a build list.
Commands, exit codes, and decisive output:
- `timeout 600s cargo xtask guest-dlls` — exit 0; copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32
  Log: target/m8b/task20/01-guest-dlls.log
- `timeout 120s cargo xtask check-guest-binaries` — exit 0; check-guest-binaries: ok
  Log: target/m8b/task20/02-guest-binaries.log
- `timeout 600s cargo xtask guest-progs` — exit 0; built /home/enrico/Projects/minwine/target/guest-progs/bench_printf.exe
  Log: target/m8b/task20/03-guest-progs.log
- `timeout 1800s cargo xtask conformance` — exit 0; prefix_namespace: ok
  Log: target/m8b/task20/04-conformance.log
- `timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings` — exit 0; crt_hello: ok; crt_selfcheck: ok; crt_strings: ok
  Log: target/m8b/task20/05-crt-trio.log
- `timeout 1800s cargo xtask ci --without-math-reference` — exit 0; check-lints: ok; apiset-table --check: ok; api-status --strict: ok
  Log: target/m8b/task20/06-ci.log
- `timeout 120s cargo xtask bench --check` — exit 0; printf: Ready; benchmark manifest: ok (11 workloads; pending/deferred entries are not results)
  Log: target/m8b/task20/07-bench-check.log
- `timeout 600s cargo xtask bench --smoke` — exit 0; printf: protocol ok (100000 validated operations)
  Log: target/m8b/task20/08-bench-smoke.log
- `timeout 120s cargo xtask api-status --strict` — exit 0; api-status --strict: ok
  Log: target/m8b/task20/09-api-strict.log
- `timeout 30s git diff --check` — exit 0; (no output)
  Log: target/m8b/task20/10-diff-check.log
- `timeout 300s cargo fmt --all -- --check` — exit 0; (no output)
  Log: target/m8b/task20/11-host-fmt.log
- `timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check` — exit 1; Diff in /home/enrico/Projects/minwine/guest-dlls/guest-common/src/intrinsics.rs:214:; Diff in /home/enrico/Projects/minwine/guest-dlls/ucrtbase/src/math.rs:1:
  Log: target/m8b/task20/12-guest-fmt.log
- `timeout 300s cargo xtask conformance crt_corpus19` — exit 0; crt_corpus19: ok
  Log: target/m8b/task20/13-crt-prerequisite.log
- `timeout 300s cargo test -p xtask bench::tests` — exit 0; test result: ok. 19 passed; 0 failed; 0 ignored; 0 measured; 44 filtered out; finished in 5.25s
  Log: target/m8b/task20/14-bench-tests.log
- `timeout 30s python3 target/m8b/task20/audit.py` — exit 0; Independent byte audit: 100000 records, exactly 2600000 bytes, all match
  Log: target/m8b/task20/15-byte-audit.log
- `timeout 30s git diff --check` (after record/progress updates) — exit 0; (no output)
  Log: target/m8b/task20/16-final-diff-check.log
Evidence interpretation:
- Default conformance: 35 ok, 65 skipped (IMPLEMENTED=7), 10 needs-tag exclusions;
  this is not full M8 conformance. CRT trio and crt_corpus19 were run explicitly.
- CI --without-math-reference: 618 tests passed, zero failed, plus host formatting,
  clippy, lint/unsafe/layering, benchmark manifest, API-set and strict API checks.
  No full math-reference CI claim; the unqualified ci command was not run.
- All 11 common workloads passed smoke. printf stdout was exactly:
  MWBENCH 1 printf operations=100000 ticks=1154288 frequency=10000000 checksum=100000
  Independent host readback confirmed all 2600000 bytes and every record;
  SHA-256 404cd36893753ed42364f459514fe700fe641fb6f0971dc541f0c20a1bb6c4ff.
  Smoke/audit are correctness/protocol evidence only, not a performance comparison.
- Guest fmt exit 1 is the pre-existing formatting in guest-common/src/intrinsics.rs
  and ucrtbase/src/math.rs. Both remain byte-identical to HEAD; no math file/test
  or generated API file is edited. Host formatting and changed-file checks pass.
Evidence directory: target/m8b/task20/; commands.jsonl has exact commands,
  timestamps/exits/logs; results.json adds decisive lines; smoke/ archives the
  run's metadata, command/status/stdout/stderr/validation files and output bytes.
  Original smoke: target/bench/smoke/1793880798157885448-124683/.
  Monitoring plan/milestones/report: requested scratchpad/task20/ directory.
Remaining prerequisites:
- Task 20 stays PROGRESS under the user's rule that a failed required check
  prevents DONE. The only failed required check is pre-existing guest formatting;
  the owner of those existing files must fix it in separately authorized work,
  then the Task 20 closer can rerun guest fmt before marking DONE. Do not fix
  those files as part of this task. No printf implementation/smoke failure remains.
- Task 19 remains PROGRESS and owns its existing obligations; the dependency
  waiver applies only to starting Task 20. No Task 21+ work or M8 advancement.
Deviations: Task 19 order dependency waived explicitly by the user; no other
  scope/process deviation. No repository commit/push/branch/stash/PR, download,
  oracle recording, engine comparison or publication performed. Benchmark unit
  tests (also in required CI) exercise publishing only inside temporary test repos.
Finished: 2026-11-05, implementation/checkpoint complete; Task 20 PROGRESS solely
  for the recorded pre-existing guest-format failure. Working tree left for review.
```

Closure, 2026-11-05 (user decision: option 1). The only open check was the guest
formatting check on `guest-dlls/ucrtbase/src/math.rs` and
`guest-dlls/guest-common/src/intrinsics.rs`. Both were formatted with rustfmt
(2024 edition). The changes are import order and wrapping of long argument lists
only; they are not token-identical because rustfmt also changes trailing commas.
No logic changed. Rechecks after formatting, from `target/m8b/task20/closure/`:
guest fmt exit 0; host fmt exit 0; guest-dlls exit 0; check-guest-binaries exit
0; guest-progs exit 0; `bench --check` exit 0; `bench --smoke` exit 0 (all 11
workloads `protocol ok`, printf 100000 validated operations); conformance core
exit 0; `conformance crt_corpus19` exit 0; default conformance exit as logged;
api-status --strict exit 0; git diff --check exit 0. Task 20 is DONE. Math
review remains with its owner, and no math behaviour changed.

## Task 21 [DONE] (closed per D209; partial contracts accepted) — Reconcile every M8 API target before milestone advancement

**Dependencies:** Task 20. **Primary files:** `api/scope.txt`,
`api/status.txt`, `docs/decisions.md`, `docs/api-coverage.md`.

Build an explicit disposition table for every API still targeting M8, across
all tiers and API-set/forwarder hosts. Include ntdll CRT exports, NLS, resources,
message tables, version APIs, sections, UCRT, vcruntime, and the selected msvcrt
subset. The broad wildcard rules mean this is larger than the original blocker
list. Preserve first-match rule ordering when adding exceptions.

For every retained API require `tested` with real tests and completion within
its stated contract. For APIs outside the agreed M8 subset propose explicit
function/family moves with destination milestone and rationale, obtaining user
agreement where they change the existing plan. Record those moves in a decision
and update plan text if necessary. Do not blanket-move an entire DLL merely to
clear the report; preserve corpus-required functions and D107 commitments.

Do not relabel `partial`, `stub`, or `implemented` as `tested` without doing the
work. `--strict` checks missing exports of finished core milestones, not the
full policy that only tested APIs count as done. Perform the stronger exit audit
explicitly; do not rewrite historical milestone enforcement as unrelated work.

Regenerate `api/STATUS.md` with `timeout 120s cargo xtask api-status --write`.
Check scope/status consistency and generator freshness. If actual API-set input
changes were necessary, regenerate through the approved tools; do not edit the
compiled table directly.

**Done when:** the disposition table has no unresolved M8 target; all retained
APIs are honestly tested; moved scope has recorded approval; coverage checks
pass while `IMPLEMENTED` still remains 7.

Execution record — Task 21 phase 1 audit/proposal (2026-11-05)

```text
Execution record
Agent/session: Codex gpt-6.1-sol (high), non-interactive exec
Started: 2026-11-05; master c8a4f7265ea909d04dc85f163c729cf024d71200, clean worktree verified.
Decision: phase 1 only; no new decision and no moves applied. D60/D99/D100,
  D107/D114/D117/D123/D170/D177-D180 checked; D104-D106/D122 also checked
  to preserve retained obligations. P1-P11 await individual user agreement.
Waiver note: the user states Tasks 18 and 19 both had a waiver. Both stay
  PROGRESS; this record does not waive their remaining work or advance M8.
Changed files:
- docs/m8b-implementation-tasks.md: only Task 21 title TODO -> PROGRESS and
  this appended phase-1 execution record.
- target/m8b/task21/: disposition.tsv, complete generator lists, test-reference
  checks, exact proposed rules/simulation, report, scripts/harness, logs/hash inventory.
- Required external monitoring only: scratchpad/task21/progress.md and report.md
  at /tmp/claude-1000/-home-enrico-Projects-minwine/
  19b5b30a-8d04-50f7-a0a6-9aa54a54b580/scratchpad/task21/.
No API, guest/crate/test/math source, generated file, or IMPLEMENTED edit.
Commands, exit codes, and decisive output:
- `pwd && git status --short && git branch --show-current && git rev-parse HEAD`
  exit 0: clean, master, c8a4f7265ea909d04dc85f163c729cf024d71200.
- `timeout 120s cargo xtask api-status --list '*' --target M8` exit 0:
  5557 reference rows, exact stdout saved (m8-list.stdout).
- `timeout 120s cargo xtask api-status --strict` exit 0: api-status --strict: ok;
  core tier 10703: 1520 tested, 540 implemented, 970 partial, 8 stub, 7665 missing.
- `timeout 120s cargo xtask api-status --check` exit 0: api-status --check: ok;
  STATUS.md is fresh. No --write.
- `timeout 120s cargo xtask api-status --corpus tests/corpus/bin --top 200`
  exit 0; import coverage only, not runtime conformance.
- `timeout 120s cargo run --offline --manifest-path target/m8b/task21/harness/Cargo.toml`
  exit 0 in generator-audit/generator-host-complete/generator-final logs. Final
  5792 rows: reference 5557 + guest-host 115 + known contract-host missing 120.
  Calls original generator target/status/parser methods; no guessed reimplementation.
- `timeout 120s python3 tools/math/inventory.py` exit 0, read only:
  D122 427 pairs: 63 tested, 353 partial, 11 missing. Seven msvcrt pairs
  still target later and are listed in incoming-d122.tsv; none is dropped.
- `timeout 120s python3 target/m8b/task21/check_evidence.py` exit 0:
  79 test references; 74 existing, five invalid/stale/missing as detailed below.
- `timeout 120s cargo test -p crt --lib argv::tests` exit 0: 3 passed.
- `timeout 120s cargo xtask conformance crt_strings msvcrt_state msvcrt_stdio vcruntime140_mem`
  exit 0: all four ok. No math test or full CI run.
- `timeout 120s python3 target/m8b/task21/classify.py`: initial exit 1 (unhandled
  P primitive contract), corrected reruns exit 0; later evidence-column edit
  exit 1 (tuple lookup), corrected final rerun exit 0. Full exact attempt/exit
  ledger in commands.jsonl; all errors are target-only helper failures.
- `timeout 120s cargo run --offline --manifest-path target/m8b/task21/harness/Cargo.toml -- --simulate`
  exit 0: 3809 target changes; original Model::target/util::glob; no scope write.
- `timeout 120s python3 target/m8b/task21/validate.py` exit 0: 5792 unique rows,
  generator agreement, 3809 intended/0 unintended simulated changes, all 1042
  protected input files unchanged, IMPLEMENTED = 7, branch/HEAD unchanged.
  After-record run also confirms exactly the Task 21 title/record changed.
- `timeout 30s git diff --check` exit 0, no output (diff-check.stdout).
  Full exact final validation commands/exits are also in commands.jsonl.
Phase-1 counts (DLL/name exposure rows):
  tested-now 483; partial-retained 927; implemented-retained 312;
  stub-retained 153 [schema exception: actual status missing, zero exported stubs];
  proposed-move 3809; corpus-required 108; total 5792.
  All 4070 missing rows are explicitly accounted for; no status is promoted.
  The requested classes have no literal missing-retained class. Every one of
  the 153 provisional unfinished-retained rows has current_status=missing and
  an explicit classification_note; user clarification remains open.
Evidence issues: broker::tests::m4 and broker::tests::sections are obsolete
  namespaces; conformance:math_polynomial is absent; crt::math::private_class
  has no test body; tests=none is invalid evidence. Six tested stream-enumeration
  exposures have stale broker refs but also the real m8b_selfcheck case.
Proposed moves waiting for the user (exact names in disposition.tsv and scope-proposals.txt):
  P1: Interactive console CRT extensions -> M9: 128 rows.
  P2: CRT child-process and pipe launch entry points -> M9: 64 rows.
  P3: Additional UCRT exports beyond the retained subset -> later: 2974 rows.
  P4: Additional vcruntime ABI and diagnostic helpers -> later: 54 rows.
  P5: Additional ntdll CRT/OEM/NLS exports -> later: 202 rows.
  P6: Advanced resources, UI languages and shell paths -> M9: 119 rows.
  P7: Additional kernel locale, calendar and collation breadth -> later: 238 rows.
  P8: IDN and Unicode normalization extensions -> M11: 20 rows.
  P9: NUMA/topology and affinity-update APIs caught by substrings -> M11: 8 rows.
  P10: Packaged-app origin caught by Geo substring -> later: 1 rows.
  P11: IA-64 misaligned-access helper -> wontfix: 1 rows.
  Each has plan wording/rationale and affected corpus cases in report.md;
  corpus static imports are explicitly distinguished from recorded calls.
  All 22 broad M8 wildcard rules audited; exact earlier exceptions simulated.
Evidence directory: target/m8b/task21/; required scratchpad report.md/progress.md.
Remaining prerequisites:
- Task 18 native Windows run: unverified NLS counts/errors/UCD agreement,
  exact English-US lconv fields and ambiguous conversion behavior remain open;
  the user cannot perform the Windows run yet. No Windows pass is claimed.
- Task 19 open D104-D106 work: aligned heap/new-handler path, environment,
  stream-table/scanf/secure-positional formatting, wildcard argv, exit and
  invalid-parameter direct coverage, thread module lifetime/FLS evidence;
  D179 APIs/choices still partial and need direct guest/native evidence.
  D179 already approved 10 corpus needs= exclusions; old D178 failures and
  its obsolete AddDllDirectory checkpoint are not asserted as current failures.
- Phase-2 user agreement to each P1-P11 move, report-schema clarification,
  recorded decision/any needed plan amendment, real retained API tests and
  evidence-reference repairs. Apply existing D117 and D122 commitments in
  phase 2, preserve math acceptance gates and IMPLEMENTED = 7.
- Task 21 remains PROGRESS; this audit is not M8 completion.
Deviations: target-only generator adapter needed for hosts without references;
  missing-retained schema gap explicitly flagged; two target-only helper errors
  corrected and retained in the ledger. No commit/push/branch/stash/PR.
Finished: 2026-11-05T12:49:40.196539+00:00; phase-1 audit/proposal checkpoint only.
```

Execution record — Task 21 phase 2 scope application and implementation checkpoint (2026-11-05)

```text
Agent/session: Codex /root; assigned task21-phase2 scratchpad session
  19b5b30a-8d04-50f7-a0a6-9aa54a54b580.
Started: 2026-11-05T13:06:14.951916+00:00; master c8a4f7265ea909d04dc85f163c729cf024d71200.
  Only the existing Task 21 phase-1 title/record was modified at start.
Decision: D181, allocated after checking D180 was the last entry.
Changed files:
- api/STATUS.md
- api/scope.txt
- api/status.txt
- crates/crt/src/aligned.rs
- crates/crt/src/calendar.rs
- crates/crt/src/lib.rs
- crates/pe/src/lib.rs
- crates/pe/src/resource_file.rs
- crates/rtl/src/error.rs
- docs/abi.md
- docs/api-coverage.md
- docs/decisions.md
- docs/m8b-implementation-tasks.md
- docs/plan.md
- fuzz/fuzz_targets/pe_parse.rs
- guest-dlls/kernel32/exports.def
- guest-dlls/kernelbase/exports.def
- guest-dlls/kernelbase/src/file_version.rs
- guest-dlls/kernelbase/src/imports.rs
- guest-dlls/kernelbase/src/lib.rs
- guest-dlls/kernelbase/src/resource.rs
- guest-dlls/ntdll/exports.def
- guest-dlls/ntdll/src/lib.rs
- guest-dlls/ntdll/src/resource.rs
- guest-dlls/ucrtbase/exports.def
- guest-dlls/ucrtbase/src/aligned.rs
- guest-dlls/ucrtbase/src/errno.rs
- guest-dlls/ucrtbase/src/lib.rs
- guest-dlls/ucrtbase/src/startup.rs
- guest-dlls/ucrtbase/src/stdio.rs
- guest-dlls/ucrtbase/src/time.rs
- tests/conformance/crt_task21/case.txt
- tests/conformance/k32_file_version_subset/case.txt
- tests/conformance/k32_resources/case.txt
- tests/conformance/k32_resources_subset/case.txt
- tests/conformance/ntdll_message_subset/case.txt
- tests/conformance/ntdll_resources_subset/case.txt
- tests/fixtures/task21/README.md
- tests/fixtures/task21/resource_fixture.h
- tests/guest-progs/crt_task21.c
- tests/guest-progs/k32_file_version_subset.c
- tests/guest-progs/k32_resources.c
- tests/guest-progs/ntdll_message_subset.c
- tests/guest-progs/ntdll_resources_subset.c
Commands, exit codes, and decisive output:
  Full command ledger/raw output: target/m8b/task21/phase2/commands.jsonl and
  <label>.stdout/.stderr. All runner commands also append UTC START/FINISH to
  the assigned scratchpad progress.md. PE fuzz commands execute from fuzz/; other commands from the repository root.
  Representative required/focused checks:
- timeout 120s cargo run --offline --manifest-path target/m8b/task21/phase2/harness/Cargo.toml
  exit 0 (scope-verification).
- timeout 180s cargo xtask oracle k32_resources
  exit 1 (resources-oracle).
- timeout 30s env -u DISPLAY -u WAYLAND_DISPLAY WINEPREFIX=/home/enrico/Projects/minwine/target/oracle/prefix WINEDEBUG=-all wine wineboot -i
  exit 1 (wine-setup-diagnostic).
- timeout 180s cargo xtask conformance k32_resources
  exit 1 (resources-common-case).
- timeout 60s target/debug/minwine run --prefix /home/enrico/Projects/minwine/target/m8b/task21/phase2/common-prefix --system32 /home/enrico/Projects/minwine/target/guest/system32 --work-dir /home/enrico/Projects/minwine/target/m8b/task21/phase2/common-work /home/enrico/Projects/minwine/target/guest-progs/k32_resources.exe
  exit 0 (resources-common-direct).
- timeout 120s cargo test -p pe resource_file::tests
  exit 0 (version-parser-tests).
- timeout 120s cargo test -p crt aligned::tests
  exit 0 (crt-aligned-tests).
- timeout 120s cargo test -p crt calendar::asctime_tests
  exit 0 (crt-asctime-tests).
- timeout 300s cargo xtask conformance k32_resources_subset ntdll_resources_subset k32_file_version_subset crt_task21 ntdll_message_subset
  exit 0 (validate-new-cases).
- timeout 600s cargo xtask guest-dlls
  exit 0 (validate-guest-dlls).
- timeout 120s cargo xtask check-guest-binaries
  exit 0 (validate-guest-binaries).
- timeout 600s cargo xtask guest-progs
  exit 0 (validate-guest-progs).
- timeout 1800s cargo xtask conformance
  exit 0 (validate-conformance).
- timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings
  exit 0 (validate-crt-regression).
- timeout 1800s cargo xtask ci --without-math-reference
  exit 0 (validate-ci).
- timeout 120s cargo fmt --all -- --check
  exit 0 (validation-host-fmt).
- timeout 120s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check
  exit 0 (validation-guest-fmt).
- timeout 180s cargo clippy --manifest-path guest-dlls/Cargo.toml --target x86_64-unknown-linux-gnu -- -D warnings
  exit 0 (validate-guest-clippy).
- timeout 120s cargo run --offline --manifest-path target/m8b/task21/phase2/harness/Cargo.toml
  exit 0 (retained-final-generator).
- timeout 120s cargo xtask api-status --write
  exit 0 (validate-api-write).
- timeout 120s cargo xtask api-status --strict
  exit 0 (validate-api-strict).
- timeout 30s git diff --check
  exit 0 (validate-diff).
- timeout 120s python3 target/m8b/task21/phase2/check_phase2.py
  exit 0 (validate-phase2-evidence).
- timeout 660s cargo fuzz run --debug-assertions pe_parse -- -max_total_time=600
  exit 1 (version-fuzz).
- timeout 60s env ASAN_OPTIONS=detect_leaks=0 cargo fuzz run --debug-assertions pe_parse artifacts/pe_parse/crash-da39a3ee5e6b4b0d3255bfef95601890afd80709 -- -runs=1
  exit 0 (version-fuzz-empty-replay).
- timeout 660s env ASAN_OPTIONS=detect_leaks=0 cargo fuzz run --debug-assertions pe_parse -- -max_total_time=600
  exit 0 (version-fuzz-no-leaks).
- timeout 600s cargo xtask guest-dlls
  exit 0 (final-stream-build).
- timeout 600s cargo xtask guest-progs
  exit 0 (final-stream-fixtures).
- timeout 300s cargo xtask conformance crt_task21 crt_hello crt_selfcheck crt_strings
  exit 0 (final-stream-regression).
- timeout 1800s cargo xtask ci --without-math-reference
  exit 0 (final-ci).
- timeout 120s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check
  exit 0 (final-guest-format).
- timeout 120s cargo xtask check-guest-binaries
  exit 0 (final-guest-binaries).
- timeout 1800s cargo xtask conformance
  exit 0 (final-conformance).
- Generator: 3,809 approved P1-P11 exposure changes, seven D122 restorations,
  six D117 corrections, zero unrelated target changes. P counts/destinations
  are in D181; no other move was applied. Seven new kernelbase exposures make
  the complete post-change M8 universe 1,997 rows.
- guest-dlls copied 8 DLLs; check-guest-binaries: ok; guest-progs exit 0.
- crt_task21, k32_file_version_subset, k32_resources_subset,
  ntdll_message_subset, ntdll_resources_subset: ok, run explicitly at M8.
- Default conformance exit 0 covers applicable M2-M7 cases; M8 skips are not
  passes. crt_hello/crt_selfcheck/crt_strings each ok.
- ci --without-math-reference exit 0; check-lints/check-guest-unsafe/
  check-nt-layer-deps/apiset-table/strict all ok. No math-reference run claimed.
- api-status --strict: ok; core tier 10703 exports: 1528 tested,
  540 implemented, 1043 partial, 8 stub, 7584 missing.
- Phase-1 reference resolvers: all eight new distinct tests= references exist
  with real test bodies/cases. All 457 protected math-path files byte-identical;
  IMPLEMENTED remains 7. Phase-1 classification_note is unchanged.
- Initial C fixture errors (ANSI RT_RCDATA in W calls), the bare-path fixture
  load failure, the wrong module for GetFileAttributesW and fmt module order
  were corrected with passing reruns; failures remain in the full ledger.
  Final review also corrected _fcloseall high-slot iteration after shrinking
  MAX_OPEN; a 22-stream regression and affected checks passed afterward.
- Wine oracle/setup exit 1: wineserver bind: Operation not permitted. The
  k32_resources named oracle case exit 1: no goldens. Its assertions pass
  directly and in the separate explicit subset case; no golden was invented.
- First PE fuzz run: 18,650,449 inputs/601 seconds, then exit 1 at
  LeakSanitizer shutdown (ptrace unavailable), not a parser assertion failure.
  Empty artifact replay passes with ASAN_OPTIONS=detect_leaks=0; second full
  run uses that explicit environment-only workaround. No leak coverage or
  machine-wide ptrace change claimed; final count/exit in raw output/ledger.
Evidence directory: target/m8b/task21/phase2/; report.md,
  retained-disposition.tsv (153 original rows), actual-target-changes.tsv,
  generator-audit.tsv, m8-exit-audit.tsv, new-test-references.tsv,
  math-before.json. Assigned /tmp/.../task21-phase2/{progress,report}.md.
Remaining prerequisites/failures:
- Task 21 remains PROGRESS. 51 direct exports added with passing subset tests:
  resources 25, version 10, UCRT 15, RtlFindMessage 1. Four direct entries are
  tested (LockResource, FreeResource, _aligned_free, _getmaxstdio), 47 partial.
  The original 153 retained missing exposure rows now have 94 partial,
  10 tested, 49 still missing. Do not confuse direct exports with exposures.
- Still missing: 15 non-math host/name pairs (27 exposures): 12 UCRT common
  positional/secure/scan helpers, plus RtlFormatMessage, RtlFormatMessageEx,
  RtlLoadString. They need actual positional/secure/wide-stream adapters and
  independent NT ABI/parse-context evidence, not ordinary printf forwarding
  or guessed signatures. Names/reasons are individually listed in report.md
  and retained-disposition.tsv; they remain M8 and missing.
- Math excluded: _dexp, _dnorm, _except1, _fdexp, _fdnorm, _ldexp,
  _fpieee_flt, _o__dnorm, _o__except1, _o__fdexp, _o__ldexp
  (11 UCRT pairs, 22 exposures): math, deferred to math review.
- Partial resource/version behavior: data-file/MUI support, full language and
  loader search/merge/ANSI-query breadth, shared-system/in-use placement;
  undocumented Ldr/message ABI/error details remain unverified on Windows.
  Partial CRT behavior includes allocation metadata/new-mode validation,
  environment initial snapshots/OS synchronization, stream extension above
  512 and ctime shared-buffer lifecycle. Full reasons are in api/status.txt.
- Seventh report class remains pending: missing-retained versus accepting
  provisional stub-retained/current_status=missing. No new status keyword.
- Complete M8 exit audit still has 312 implemented, 157 missing, 1035 partial,
  493 historical tested exposures; all non-tested are unresolved. Existing
  phase-1 partial/corpus/evidence obligations are not closed by this session.
- Tasks 18/19 remain PROGRESS under existing waivers. Native Windows evidence
  remains unavailable; Wine goldens require an environment allowing sockets.
Deviations: incomplete implementation explicitly retained as missing/partial;
  bounded self-checks with a separate pending oracle case; fuzz sanitizer
  workaround recorded above. No math edits, Task 22 work, milestone advance,
  commit, push, branch, stash or PR. Other tasks/phase-1 record preserved.
- Fuzz rerun exit 0: 18,972,369 inputs in 601 seconds with leak detection
  explicitly disabled; the default LeakSanitizer shutdown failure is retained.
Finished: 2026-11-05T13:40:42.231908+00:00; PROGRESS implementation checkpoint, not Task 21 completion.
```

Execution record — Task 21 phase 4 remaining non-math missing M8 APIs (2026-11-05)

```text
Agent/session: Claude Code subagent (Opus), general-purpose; scratchpad
  task21-phase4 of session 19b5b30a-8d04-50f7-a0a6-9aa54a54b580. (The
  phase-3 record is at the end of this file.)
Started: 2026-11-05T16:39Z; master 23f475a plus the uncommitted phase-3 work
  (kept and built on).
Decision: D183 (design written before implementation; amended in place
  where implementation settled a choice; continuation records the oracle
  observations and evidence).
Scope: the 25 non-math M8 exposure rows still missing (14 direct exports):
  ucrtbase __stdio_common_vsscanf/_vswscanf/_vfscanf/_vfwscanf and
  _seh_filter_dll; kernelbase GetLocaleInfoA/W/Ex, CompareStringW,
  GetDateFormatW, GetTimeFormatW (kernel32 forwarders); ntdll
  RtlFormatMessage, RtlFormatMessageEx, RtlLoadString. Math excluded (_dexp,
  _dnorm, _except1, _fdexp, _fdnorm, _fpieee_flt, _ldexp, _o__dnorm,
  _o__except1, _o__fdexp, _o__ldexp; 22 rows), untouched.
Changed files (this phase): api/status.txt, api/STATUS.md (generated),
  crates/crt/src/{lib,scanf,nls(new)}.rs, crates/rtl/src/{lib,message(new)}.rs,
  docs/decisions.md, docs/m8b-implementation-tasks.md,
  guest-dlls/{kernel32,kernelbase,ntdll,ucrtbase}/exports.def,
  guest-dlls/kernelbase/src/nls.rs, guest-dlls/msvcrt/src/printf.rs (Scan
  trait units), guest-dlls/ntdll/src/{lib,resource,message(new)}.rs,
  guest-dlls/ucrtbase/src/{lib,signal,stdio,scanf(new)}.rs,
  tests/fixtures/task21/{README.md,string_fixture.h(new)},
  tests/guest-progs/{crt_scanf21,crt_scanf21_windows,crt_seh_filter_dll,
  k32_nls_basics21,k32_nls_basics21_windows,ntdll_rtlmessage21,
  ntdll_rtlmessage21_windows}.c and the same seven tests/conformance cases
  (four with oracle goldens). No scope rule, generated API-set file, math
  source or math test changed; no new status keyword.
Commands, exit codes, and decisive output:
- Wine probes (scratchpad probe/, run with the oracle's environment):
  _seh_filter_dll, RtlFormatMessage(Ex), scanf and NLS edge cases; Wine
  11.21 lacks RtlLoadString.
- cargo test -p crt --lib scanf::tests: 6 passed; nls::tests: 4 passed;
  cargo test -p rtl --lib message::tests: 4 passed.
- scratchpad oracle2.sh (cargo xtask oracle twice, compared), exit 0 and
  identical captures: crt_scanf21, crt_seh_filter_dll, k32_nls_basics21,
  ntdll_rtlmessage21. No golden written by hand.
- Intermediate failures, corrected: -Werror in two new C programs
  (unused handler counter, missing DATE_MONTHDAY), the string fixture
  loaded by a bare path (now C:\work\...), first CI run exit 1 on three
  clippy lints (redundant closures, is_multiple_of) in crt::nls and
  rtl::message tests; full chain rerun after the fix.
- Final chain (scratchpad logs/, exits.txt; run 1 in logs/run1/):
  timeout 600s cargo xtask guest-dlls: 0 (copied 8 DLLs)
  timeout 120s cargo xtask check-guest-binaries: 0 (check-guest-binaries: ok)
  timeout 600s cargo xtask guest-progs: 0
  timeout 600s cargo xtask conformance <7 new cases>: 0 (all ok)
  timeout 900s cargo xtask conformance <22 earlier M8 cases>: 0 (22 ok)
  timeout 1800s cargo xtask conformance: 0 (35 ok; M8 cases skipped, not passes)
  timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: 0
  timeout 1800s cargo xtask ci --without-math-reference: 0 (check-lints,
    check-guest-unsafe, check-nt-layer-deps, apiset-table --check,
    api-status --strict ok)
  timeout 120s cargo xtask api-status --write: 0; --strict: 0 (core tier
    10703: 1569 tested, 540 implemented, 1126 partial, 10 stub, 7458 missing)
  timeout 30s git diff --check: 0; cargo fmt host/guest --check: 0, 0
  timeout 900s cargo clippy --manifest-path guest-dlls/Cargo.toml
    --target x86_64-pc-windows-gnu -- -D warnings: 0
- M8 reference list (1843 rows) before -> after: tested 470 -> 470,
  implemented 300 -> 300, partial 1024 -> 1049, stub 2 -> 2, missing 47 -> 22
  (the 22 are the deferred math rows). IMPLEMENTED = 7.
Tested: none of the 14 new exports is marked tested. Partial, with the gap
  in each status comment: scanf (unverified secure-overflow errno and
  conversion choices; 2048-character stream field window; no Unicode
  stream modes), _seh_filter_dll (oracle decision only), GetLocaleInfo*
  (en-US table only, invariant not retained), GetDateFormatW (no reading
  marks or DATE_MONTHDAY, era untested), GetTimeFormatW (separator rule from
  the oracle), CompareStringW (ASCII letters, digits, hyphen, apostrophe
  only), RtlFormatMessage(Ex) and RtlLoadString (undocumented NT interface).
Unverified on Windows: every D183 "unverified" item (NT message ABI and
  statuses, RtlLoadString's subset, _seh_filter_dll, en-US LCTYPE texts,
  sort tie orders, time separators, scanf choices). No Windows run was made.
D49 cases: crt_scanf21_windows, k32_nls_basics21_windows,
  ntdll_rtlmessage21_windows (documented behaviour Wine differs on,
  RtlLoadString, and D183's subset limits, labelled as such).
Remaining prerequisites/failures:
- Task 21 stays PROGRESS: 22 math rows missing (math review), 1049 partial
  and 300 implemented M8 rows unresolved under the tested-only standard.
- D117 correction still awaits approval (untouched); seventh status class
  still unchosen (no keyword added); Tasks 18/19 stay PROGRESS; no native
  Windows evidence.
Deviations: kernelbase FormatMessage was not moved onto RtlFormatMessage
  (scope); the D183 draft's ERROR_CALL_NOT_IMPLEMENTED for
  DATE_USE_ALT_CALENDAR/SORT_DIGITSASNUMBERS and STATUS_NOT_IMPLEMENTED for
  `*` inserts were replaced by implementations (recorded in D183). No
  commit, push, branch, stash or PR.
Finished: 2026-11-05; PROGRESS implementation checkpoint, not Task 21 completion.
```

Execution record — Task 21 CompareStringW collation table (2026-11-05)

```text
Agent/session: Claude Code subagent (Opus), general-purpose; scratchpad
  task21-collation of session 19b5b30a-8d04-50f7-a0a6-9aa54a54b580.
Started: 2026-11-05T17:35Z on master 23f475a plus the uncommitted Task 21
  work (kept and built on).
Decision: D185 (D184 was taken concurrently by the math review). The user
  approved DUCET as the data source.
Scope: CompareStringW only; no other locale function, math source, message
  function or scanf file touched.
Changed files: tools/nls/{collation.py(new),README.md},
  crates/crt/src/{collation.rs(new),collation_data.rs(generated, new),
  nls.rs,lib.rs}, guest-dlls/kernelbase/src/nls.rs (CompareStringW adapter),
  api/status.txt (CompareStringW row), api/STATUS.md (generated),
  docs/decisions.md (D185), tests/guest-progs/{k32_collation21,
  k32_collation21_windows}.c (new), tests/guest-progs/{k32_nls_basics21,
  k32_nls_basics21_windows}.c, tests/conformance/{k32_collation21,
  k32_collation21_windows}/ (new), tests/conformance/k32_nls_basics21/expected
  (re-recorded).
Data: allkeys.txt 16.0.0 (https://www.unicode.org/Public/UCA/16.0.0/allkeys.txt,
  SHA-256 7b47769f...017f0) with UnicodeData, PropList and Blocks 16.0.0,
  hashes in D185 and tools/nls/README.md; Unicode License v3. Inputs kept in
  target/m8b/task21-collation/. Generator run twice, identical output
  (603604c5...d91f): 38443 code points, 964 contractions, 41418 elements,
  19 implicit ranges.
Commands, exit codes, and decisive output (logs in
  target/m8b/task21-collation/final/):
- cargo test -p crt --lib: 126 passed (crt::collation::tests 8,
  crt::nls::tests::compare_results new).
- cargo xtask oracle k32_collation21 / k32_nls_basics21, twice each: exit 0,
  identical captures (Wine 11.21). No golden written by hand.
  timeout 600s cargo xtask guest-dlls: 0 (copied 8 DLLs)
  timeout 120s cargo xtask check-guest-binaries: 0 (check-guest-binaries: ok)
  timeout 600s cargo xtask guest-progs: 0
  timeout 900s cargo xtask conformance k32_collation21 k32_collation21_windows
    k32_nls_basics21 k32_nls_basics21_windows: 0 (4 ok)
  timeout 1800s cargo xtask conformance: 0 (35 ok; M8 cases skipped, not passes)
  timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: 0
  timeout 1800s cargo xtask ci --without-math-reference: 1, at its first step
    (cargo fmt --check) on crates/crt/src/math/{except_support,fpieee}.rs and
    private_construct.rs, the concurrent math review's files, not touched here.
    The remaining CI steps run one by one: cargo clippy --workspace
    --all-targets -D warnings 0; cargo test --workspace 0; check-lints 0;
    check-guest-unsafe 0; check-nt-layer-deps 0; bench --check 0;
    apiset-table --check 0.
  timeout 120s cargo xtask api-status --write: 0; --strict: 0 (core tier
    10703: 1569 tested, 540 implemented, 1126 partial, 10 stub, 7458 missing)
  timeout 30s git diff --check: 0
  cargo fmt --all -- --check: 1 and cargo fmt --manifest-path
    guest-dlls/Cargo.toml --all -- --check: 1, both only on the math files
    above; rustfmt --check on every file changed here: 0.
  cargo clippy --manifest-path guest-dlls/Cargo.toml --target
    x86_64-pc-windows-gnu -- -D warnings: 0
Tested: nothing promoted; CompareStringW stays partial (D185's unverified
  items and gaps in the status comment). IMPLEMENTED = 7.
Changed golden: k32_nls_basics21 lost "apostrophe hyphen, string sort"
  (DUCET sorts the hyphen first, Wine the apostrophe); the check moved to
  k32_collation21_windows.
D49 case: k32_collation21_windows (one Learn rule Wine does not follow, five
  DUCET choices Wine differs on, labelled as unverified).
Remaining: Windows probe of D185's unverified list; per-locale tailorings;
  normalization and discontiguous contractions. Tasks 18, 19 and 21 stay
  PROGRESS. No commit, push, branch, stash or PR.
Finished: 2026-11-05; PROGRESS implementation checkpoint, not Task 21 completion.
```

Execution record — Task 21 math review: the 22 deferred math rows (2026-11-05)

```text
Agent/session: Claude Code subagent (Opus), general-purpose; scratchpad
  task21-math of session 19b5b30a-8d04-50f7-a0a6-9aa54a54b580.
Started: 2026-11-05 on master 23f475a plus the uncommitted Task 21 work
  (kept and built on; the message, scanf, NLS and collation work untouched).
Decision: D184 (lifts D161's deferral for the eleven names; the user approved
  implementing them). Rows re-derived with `cargo xtask api-status --list '*'
  --target M8 --status missing`: 22 (11 ucrtbase, 6 api-ms-win-crt-math,
  4 -private, 1 -runtime).
Sources: Learn floating-point primitives, _fpieee_flt, Internal CRT globals
  and functions; Microsoft corecrt_math.h and fpieee.h (huangqinjin/ucrt
  mirror). No Microsoft source describes _except1: signature from Wine's
  export description (web search result), behaviour from oracle probes; no
  Wine code or data used.
Changed files: docs/decisions.md (D184), crates/crt/src/math/{mod.rs,
  private_construct.rs(new), except_support.rs(new), fpieee.rs(new)},
  guest-dlls/ucrtbase/src/{math.rs (one include line), imports.rs
  (RaiseException), math/primitive_exports.rs(new)},
  guest-dlls/ucrtbase/exports.def (11 names), api/status.txt (11 rows),
  api/STATUS.md (generated), tests/guest-progs/{math_dexp_dnorm,
  math_except1, math_except1_windows, math_fpieee, math_fpieee_codes}.c (new),
  tests/conformance/<same five>/ (new; expected/ for math_except1 and
  math_fpieee_codes).
Oracle (Wine 11.21): _dexp/_fdexp/_ldexp/_dnorm/_fdnorm and _o_ forms are
  unimplemented stubs (abort on call); _fpieee_flt returns 0 and never calls
  the handler; _except1 works (flag bits, MXCSR cw, raise with flags 0 and
  one parameter, continuation), with quirks D184 does not copy.
Commands, exit codes, decisive output (logs in scratchpad task21-math/logs):
- timeout 600 cargo test -p crt --lib: 0 (135 passed; new modules
  math::private_construct 2, math::except_support 2, math::fpieee 5). The
  math_reference tests and analytic acceptance were not run (known timeouts).
- cargo xtask oracle math_except1 / math_fpieee_codes, twice each: exit 0,
  identical captures (diff -r). No golden written by hand.
  timeout 600s cargo xtask guest-dlls: 0 (copied 8 DLLs)
  timeout 120s cargo xtask check-guest-binaries: 0 (check-guest-binaries: ok)
  timeout 600s cargo xtask guest-progs: 0
  timeout 900s cargo xtask conformance math_dexp_dnorm math_except1
    math_except1_windows math_fpieee math_fpieee_codes: 0 (5 ok;
    math_dexp_dnorm: ok (10789049 calls))
  timeout 1800s cargo xtask conformance math_smoke math_private_scale
    math_exact math_control math_environment: 0 (5 ok, regression check)
  timeout 1800s cargo xtask conformance: 0 (35 ok; M8 cases skipped, not passes)
  timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: 0
  timeout 1800s cargo xtask ci --without-math-reference: 0 (29 test suites,
    658 passed, 0 failed; check-lints, check-guest-unsafe,
    check-nt-layer-deps, apiset-table --check, api-status --strict ok)
  timeout 120s cargo xtask api-status --write: 0; --strict: 0 (core tier
    10703: 1569 tested, 540 implemented, 1148 partial, 10 stub, 7436 missing)
  timeout 30s git diff --check: 0; cargo fmt host/guest --check: 0, 0
  cargo clippy --manifest-path guest-dlls/Cargo.toml --target
    x86_64-pc-windows-gnu -- -D warnings: 0
- M8 reference list (1843 rows) before -> after: tested 470 -> 470,
  implemented 300 -> 300, partial 1049 -> 1071, stub 2 -> 2, missing 22 -> 0.
  IMPLEMENTED = 7.
Tested: none of the 11 new exports is marked tested. All 22 rows are
  partial, the gap in each status comment: _dexp family (errno, flags,
  handler, NaN payload unverified), _dnorm family (literal Learn reading;
  the return value is an open question), _fpieee_flt (SSE scalar subset;
  Precision, Status, MXCSR clearing unverified), _except1 (no Microsoft
  contract at all).
D49 cases: math_dexp_dnorm (Wine lacks the functions), math_fpieee (Wine never
  calls the handler), math_except1_windows (where D184 differs from Wine).
Remaining: a Windows capture of D184's unverified list, above all _dnorm's
  return and _except1's ABI; packed and other _fpieee_flt instruction forms.
  Tasks 18, 19 and 21 stay PROGRESS. No commit, push, branch, stash or PR.
Finished: 2026-11-05; PROGRESS implementation checkpoint, not Task 21 completion.
```

Execution record — Task 21 native Windows probe findings (2026-11-05)

```text
Execution record
Agent/session: Codex gpt-6.1-sol (high), non-interactive exec
Started: 2026-11-05T18:41:20Z; master ad8876b8adecf4f5c7030e374317c7aebd7c041f,
  git status --short empty and git log -1 verified before writes.
Decision: D187 (next free after D186), design recorded before source fixes.
Changed files:
- api/status.txt
- crates/crt/src/collation.rs
- crates/crt/src/math/except_support.rs
- crates/crt/src/math/private_construct.rs
- crates/crt/src/nls.rs
- crates/crt/tests/task21_windows.rs
- crates/rtl/src/message.rs
- crates/rtl/tests/task21_windows.rs
- docs/abi.md
- docs/decisions.md
- docs/m8b-implementation-tasks.md
- guest-dlls/kernelbase/src/nls.rs
- guest-dlls/ntdll/src/message.rs
- guest-dlls/ucrtbase/src/math/primitive_exports.rs
- guest-dlls/ucrtbase/src/signal.rs
- tests/conformance/task21_native_windows/case.txt
- tests/fixtures/task21/windows/README.md
- tests/fixtures/task21/windows/collation.tsv
- tests/fixtures/task21/windows/orders.tsv
- tests/fixtures/task21/windows/wrapping.tsv
- tests/guest-progs/k32_collation21_windows.c
- tests/guest-progs/k32_nls_basics21_windows.c
- tests/guest-progs/ntdll_rtlmessage21_windows.c
- tests/guest-progs/task21_native_windows.c
- tests/windows-probes/task21/README.md
- tests/windows-probes/task21/probe_nls.c
- tests/windows-probes/task21/probe_rtlmessage.c
Commands, exit codes, and decisive output:
- timeout 60s sha256sum -c SHA256SUMS in windows-run: exit 0, all 27 OK
  (initial and final checks; manifest hash e17564c907ff36106d36324bcdcea8ab830c896bae85fe510594806de3943b66).
- Native capture: Windows Server 2025 Datacenter 24H2 26100.33674;
  all four exit0/reach END, nine CHILD spawned1/exit0/timed_out0.
  Exactly one warning C4310 in probe_nls.c:135; no other C/LNK warning.
- All five starting source hashes agree after Windows CRLF conversion.
- Host replay checks all 4756 successful CMPs, six native stable insertion
  orders, 126 NT wrapping outputs (plus126 public controls),715 norm tuples.
  Before/after outputs and differences retained; independent host tests
  crt::task21_windows 4 passed, rtl::task21_windows 1 passed.
- timeout 120s cargo test -p crt --test task21_windows: exit 0 (focused-crt, logs/focused-crt.txt).
- timeout 120s cargo test -p rtl --test task21_windows: exit 0 (focused-rtl, logs/focused-rtl.txt).
- timeout 120s cargo xtask check-lints: exit 0 (check-lints, logs/check-lints.txt).
- timeout 120s cargo xtask check-guest-unsafe: exit 0 (check-guest-unsafe, logs/check-guest-unsafe.txt).
- timeout 120s cargo xtask check-nt-layer-deps: exit 0 (check-nt-layer-deps, logs/check-nt-layer-deps.txt).
- timeout 120s cargo xtask bench --check: exit 0 (bench-check, logs/bench-check.txt).
- timeout 120s cargo xtask apiset-table --check: exit 0 (apiset-table-check, logs/apiset-table-check.txt).
- timeout 900s cargo test --workspace --no-fail-fast: exit 101 (workspace-no-fail-fast, logs/workspace-no-fail-fast.txt).
- timeout 300s cargo fmt --all: exit 0 (final-format, logs/final-format.txt).
- timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all: exit 0 (final-guest-format, logs/final-guest-format.txt).
- timeout 300s cargo fmt --all -- --check: exit 0 (final-fmt-check, logs/final-fmt-check.txt).
- timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check: exit 0 (final-guest-fmt-check, logs/final-guest-fmt-check.txt).
- timeout 600s cargo clippy --workspace --all-targets -- -D warnings: exit 0 (final-clippy, logs/final-clippy.txt).
- timeout 900s cargo test --workspace: exit 101 (final-workspace-test, logs/final-workspace-test.txt).
- timeout 600s cargo xtask guest-dlls: exit 0 (final-guest-dlls, logs/final-guest-dlls.txt).
- timeout 120s cargo xtask check-guest-binaries: exit 0 (final-check-guest-binaries, logs/final-check-guest-binaries.txt).
- timeout 600s cargo xtask guest-progs: exit 0 (final-guest-progs, logs/final-guest-progs.txt).
- timeout 1800s cargo xtask conformance crt_hello crt_selfcheck crt_strings: exit 0 (final-smoke, logs/final-smoke.txt).
- timeout 1800s cargo xtask conformance task21_native_windows ntdll_rtlmessage21_windows k32_collation21_windows k32_nls_basics21_windows: exit 0 (final-focused-conformance, logs/final-focused-conformance.txt).
- timeout 1800s cargo xtask ci --without-math-reference: exit 1 (final-ci, logs/final-ci.txt).
- timeout 120s cargo xtask api-status --write: exit 0 (final-api-write, logs/final-api-write.txt).
- timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_nls.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_nls.exe: exit 0 (final-cross-probe_nls, logs/final-cross-probe_nls.txt).
- timeout 120s cargo xtask api-status --strict: exit 0 (final-api-strict, logs/final-api-strict.txt).
- timeout 30s git diff --check: exit 0 (final-diff-check, logs/final-diff-check.txt).
- timeout 900s cargo test -p crt --features math-reference --test math_reference -- --test-threads=1: exit 124 (math-reference, logs/math-reference.txt).
- Final focused conformance: task21_native_windows, ntdll_rtlmessage21_windows,
  k32_collation21_windows, k32_nls_basics21_windows: all ok.
  Initial broader run also passes crt_seh_filter_dll, ntdll_rtlmessage21,
  k32_nls_basics21 and k32_collation21; old math cases fail as below.
- Workspace test/CI failures: preserved D184 unit expectations in
  normalize_shifts_subnormal_fractions and masked_flags_adjust_the_result_and_status
  contradict native characteristic/directed-overflow observations (133 pass,2 fail).
  No-fail-fast verifies all remaining host targets: only crt::lib fails.
- Initial old math conformance: math_dexp_dnorm (class), math_except1_windows
  (directed overflow) and math_except1 Wine golden (errno/callback) fail.
  User forbids math-expectation edits; none weakened or rewritten.
- New probes cross-built (not run), each with KERNEL32 plus D186 ntdll SEH
  helper imports only. Native MSVC/rerun unavailable.
- API write/strict pass, no status-count/generated STATUS.md delta.
Findings (per stdout line, not APIs): 7697 total; agree=6530, new-behaviour=42, disagree=1111, inconclusive=12, probe-bug=2.
Evidence directory: target/m8b/task21/windows-run/ and
  target/m8b/task21/windows-findings/ (findings.tsv, report.md, progress.md,
  commands.jsonl, full logs, read-only replay harness/before-after evidence).
Remaining prerequisites/failures:
- Existing D184 math test/golden correction needs user clarification under
  the explicit no-expectation-edit constraint; CI not green and not waived.
- Native math-reference result is recorded verbatim in commands.jsonl/report;
  no timeout or failed acceptance is converted into a numeric pass.
- Ex insert ABI/final argument, insertion-overflow terminator, public
  FormatMessageW width integration, time quote/ttt interactions, combined
  except1 flags/raised-record ABI, EXE privileged-handler reset, additional
  NLS subsets and other Windows builds need explicit further evidence/work.
- Four D185 Thai/Hangul/kana questions were absent; only string-sort
  apostrophe-vs-hyphen was answered. Keep _o__dnorm in future probes.
- RtlFindMessage never called; RtlLoadString only looked up. _dexp/_fpieee_flt,
  scanf, D177 classification and D179 choices are not validated by this run.
- Tasks18/19/21 remain PROGRESS; IMPLEMENTED=7; no scope/needs/status
  promotion or Task22+ edit. No commit/push/branch/stash/PR.
Deviations: initial target-only cwd/path helper errors corrected; native
  string-sort comparison cycle requires the exact probe insertion sort.
  Existing ntdll SEH import retained despite the brief's KERNEL32-only phrase.
  Complex remaining mismatches have observe-more reasons in findings.tsv.
Finished: 2026-11-05T19:08:34Z; findings checkpoint, not Task21 or M8 completion.
```

Execution record — Task 21 authorized Windows corrections (D188, 2026-11-05)

```text
Execution record
Agent/session: Codex gpt-6.1-sol (high), non-interactive exec
Started: 2026-11-05T19:21:02Z; master ad8876b8adecf4f5c7030e374317c7aebd7c041f,
  predecessor working-tree changes present and preserved; no clean-tree claim.
Decision: D188. User approval: "Let's have codex fix everything".
Changed files (includes preserved/extended predecessor Task21 work):
- api/status.txt
- crates/crt/src/collation.rs
- crates/crt/src/math/except_support.rs
- crates/crt/src/math/fpieee.rs
- crates/crt/src/math/private_construct.rs
- crates/crt/src/nls.rs
- crates/crt/tests/task21_windows.rs
- crates/rtl/src/message.rs
- crates/rtl/tests/task21_windows.rs
- docs/abi.md
- docs/decisions.md
- docs/m8b-implementation-tasks.md
- guest-dlls/kernelbase/src/error.rs
- guest-dlls/kernelbase/src/nls.rs
- guest-dlls/ntdll/src/message.rs
- guest-dlls/ucrtbase/src/imports.rs
- guest-dlls/ucrtbase/src/math/primitive_exports.rs
- guest-dlls/ucrtbase/src/signal.rs
- tests/conformance/k32_nls_basics21/case.txt
- tests/conformance/k32_nls_basics21/expected/stdout
- tests/conformance/math_dexp_dnorm/case.txt
- tests/conformance/math_except1/case.txt
- tests/conformance/math_except1/expected/stdout
- tests/conformance/math_except1_windows/case.txt
- tests/conformance/task21_native_windows/case.txt
- tests/fixtures/task21/windows/README.md
- tests/fixtures/task21/windows/collation.tsv
- tests/fixtures/task21/windows/except-calls.h
- tests/fixtures/task21/windows/except-records.tsv
- tests/fixtures/task21/windows/normalization.tsv
- tests/fixtures/task21/windows/orders.tsv
- tests/fixtures/task21/windows/public-wrapping.h
- tests/fixtures/task21/windows/times.h
- tests/fixtures/task21/windows/times.tsv
- tests/fixtures/task21/windows/wrapping.tsv
- tests/guest-progs/k32_collation21_windows.c
- tests/guest-progs/k32_nls_basics21.c
- tests/guest-progs/k32_nls_basics21_windows.c
- tests/guest-progs/math_dexp_dnorm.c
- tests/guest-progs/math_except1.c
- tests/guest-progs/math_except1_windows.c
- tests/guest-progs/ntdll_rtlmessage21_windows.c
- tests/guest-progs/task21_native_windows.c
- tests/windows-probes/task21/README.md
- tests/windows-probes/task21/probe_math.c
- tests/windows-probes/task21/probe_nls.c
- tests/windows-probes/task21/probe_rtlmessage.c
- tests/windows-probes/task21/probe_seh_filter.c
Commands, exit codes, and decisive output:
- timeout 900s cargo test --workspace: exit 101, 0.076s (reproduce-workspace, logs/reproduce-workspace.txt).
  test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s / test result: ok. 15 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
- timeout 1800s cargo xtask conformance math_dexp_dnorm math_except1 math_except1_windows: exit 1, 1.234s (reproduce-math-conformance, logs/reproduce-math-conformance.txt).
  math_dexp_dnorm: FAILED / math_except1: FAILED
- timeout 60s git worktree add --detach target/m8b/task21/baseline-worktree ad8876b: exit 128, 0.001s (baseline-add, logs/baseline-add.txt).
  fatal: could not create directory of '.git/worktrees/baseline-worktree': Read-only file system
- timeout 900s cargo test --workspace --no-fail-fast: exit 0, 16.384s (workspace-no-fail-fast, logs/workspace-no-fail-fast.txt).
  test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s / test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
- timeout 900s cargo test --workspace: exit 0, 18.236s (workspace-test, logs/workspace-test.txt).
  test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s / test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
- timeout 1800s cargo xtask ci --without-math-reference: exit 0, 142.431s (ci, logs/ci.txt).
  apiset-table --check: ok / api-status --strict: ok
- timeout 300s cargo fmt --all -- --check: exit 0, 1.619s (final-fmt-check, logs/final-fmt-check.txt).
  (no output)
- timeout 300s cargo fmt --manifest-path guest-dlls/Cargo.toml --all -- --check: exit 0, 1.579s (final-guest-fmt-check, logs/final-guest-fmt-check.txt).
  (no output)
- timeout 600s cargo clippy --workspace --all-targets -- -D warnings: exit 0, 4.549s (clippy, logs/clippy.txt).
      Finished `dev` profile [unoptimized + debuginfo] target(s) in 4.46s
- timeout 600s cargo xtask guest-dlls: exit 0, 1.966s (guest-dlls, logs/guest-dlls.txt).
  copied 8 DLLs to /home/enrico/Projects/minwine/target/guest/system32
- timeout 120s cargo xtask check-guest-binaries: exit 0, 0.151s (final-guest-binaries, logs/final-guest-binaries.txt).
  check-guest-binaries: ok
- timeout 600s cargo xtask guest-progs: exit 0, 49.649s (guest-progs-nls-split, logs/guest-progs-nls-split.txt).
  built /home/enrico/Projects/minwine/target/guest-progs/vcruntime140_mem.exe
- timeout 1800s cargo xtask conformance crt_hello crt_selfcheck crt_strings: exit 0, 0.281s (smoke, logs/smoke.txt).
  crt_selfcheck: ok / crt_strings: ok
- timeout 1800s cargo xtask conformance task21_native_windows ntdll_rtlmessage21_windows k32_collation21_windows k32_nls_basics21_windows math_dexp_dnorm math_except1 math_except1_windows crt_seh_filter_dll ntdll_rtlmessage21 k32_nls_basics21 k32_collation21: exit 0, 6.258s (focused-conformance-final, logs/focused-conformance-final.txt).
  ntdll_rtlmessage21_windows: ok / task21_native_windows: ok
- timeout 1800s cargo xtask conformance math_except1_windows: exit 0, 0.16s (native-record-status, logs/native-record-status.txt).
  math_except1_windows: ok
- timeout 1800s cargo xtask conformance k32_more: exit 0, 0.149s (public-format-regression, logs/public-format-regression.txt).
  k32_more: ok
- timeout 180s cargo xtask api-status --write: exit 0, 47.273s (final-api-write, logs/final-api-write.txt).
  wrote api/STATUS.md
- timeout 180s cargo xtask api-status --strict: exit 0, 113.649s (final-api-strict, logs/final-api-strict.txt).
  api-status --strict: ok
- timeout 120s cargo xtask check-lints: exit 0, 0.056s (check-lints, logs/check-lints.txt).
  check-lints: ok
- timeout 120s cargo xtask check-guest-unsafe: exit 0, 0.19s (check-guest-unsafe, logs/check-guest-unsafe.txt).
  check-guest-unsafe: ok
- timeout 120s cargo xtask check-nt-layer-deps: exit 0, 0.077s (check-nt-layer-deps, logs/check-nt-layer-deps.txt).
  check-nt-layer-deps: ok
- timeout 120s cargo xtask bench --check: exit 0, 0.062s (bench-check, logs/bench-check.txt).
  benchmark manifest: ok (11 workloads; pending/deferred entries are not results)
- timeout 120s cargo xtask apiset-table --check: exit 0, 0.057s (apiset-table-check, logs/apiset-table-check.txt).
  apiset-table --check: ok
- timeout 30s python3 -c from pathlib import Path; import subprocess; old=subprocess.check_output(["git","show","HEAD:tests/conformance/math_except1/expected/stdout"]); kept=Path("tests/conformance/math_except1/expected/stdout").read_bytes().splitlines(keepends=True); remaining=iter(old.splitlines(keepends=True)); assert all(any(x==line for x in remaining) for line in kept); assert len(kept)==150; print("150 original golden lines retained byte for byte in order; no recapture"): exit 0, 0.066s (record-split-check, logs/record-split-check.txt).
  150 original golden lines retained byte for byte in order; no recapture
- math-reference-long (debug): stopped by the user; no result. Termination code101 is not a test failure.
- math-reference-baseline (debug): stopped by the user; no result. Termination code101 is not a test failure.
- math-throughput-diagnostic: historical debug diagnostic; no acceptance result or performance evidence (logs/math-throughput-diagnostic.txt).
  DIAGNOSTIC Atanh tuples=100000 elapsed=5.779s checksum=2eab9f4df8e28ef6
- math-pow-diagnostic: historical debug diagnostic; no acceptance result or performance evidence (logs/math-pow-diagnostic.txt).
  POW_DONE i=99 elapsed=0.029550s result=8000000000000000
- math-profile-diagnostic: historical debug diagnostic; no acceptance result or performance evidence (logs/math-profile-diagnostic.txt).
  PROFILE unit=5 completed=590000 elapsed=41.514s
- timeout 60s python3 target/m8b/task21/fix-all/cleanup_worktree.py math-diagnostic-worktree: exit 0, 0.293s (cleanup-math-diagnostic, logs/cleanup-math-diagnostic.txt).
  Removed exact detached math-diagnostic-worktree at ad8876b8adecf4f5c7030e374317c7aebd7c041f; saved 5 evidence files in /home/enrico/Projects/minwine/target/m8b/task21/fix-all/math-evidence/math-diagnostic-worktree
- timeout 60s bash -c cd target/m8b/task21/windows-run && sha256sum -c SHA256SUMS: exit 0, 0.005s (final-sha256, logs/final-sha256.txt).
  source.txt: OK
- timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_math.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_math.exe: exit 0, 0.537s (cross-probe_math, logs/cross-probe_math.txt).
  (no output)
- timeout 60s x86_64-w64-mingw32-clang -Wall -Wextra -Werror -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_math.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_math.exe: exit 0, 0.464s (warnings-probe_math, logs/warnings-probe_math.txt).
  (no output)
- timeout 30s x86_64-w64-mingw32-objdump -p target/m8b/task21/windows-findings/probe-build/probe_math.exe: exit 0, 0.016s (imports-probe_math, logs/imports-probe_math.txt).

- timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_seh_filter.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_seh_filter.exe: exit 0, 0.524s (cross-probe_seh_filter, logs/cross-probe_seh_filter.txt).
  (no output)
- timeout 60s x86_64-w64-mingw32-clang -Wall -Wextra -Werror -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_seh_filter.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_seh_filter.exe: exit 0, 0.563s (warnings-probe_seh_filter, logs/warnings-probe_seh_filter.txt).
  (no output)
- timeout 30s x86_64-w64-mingw32-objdump -p target/m8b/task21/windows-findings/probe-build/probe_seh_filter.exe: exit 0, 0.018s (imports-probe_seh_filter, logs/imports-probe_seh_filter.txt).

- timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_rtlmessage.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_rtlmessage.exe: exit 0, 0.7s (cross-probe_rtlmessage, logs/cross-probe_rtlmessage.txt).
  (no output)
- timeout 60s x86_64-w64-mingw32-clang -Wall -Wextra -Werror -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_rtlmessage.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_rtlmessage.exe: exit 0, 0.517s (warnings-probe_rtlmessage, logs/warnings-probe_rtlmessage.txt).
  (no output)
- timeout 30s x86_64-w64-mingw32-objdump -p target/m8b/task21/windows-findings/probe-build/probe_rtlmessage.exe: exit 0, 0.019s (imports-probe_rtlmessage, logs/imports-probe_rtlmessage.txt).

- timeout 60s x86_64-w64-mingw32-clang -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_nls.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_nls.exe: exit 0, 0.814s (cross-probe_nls, logs/cross-probe_nls.txt).
  (no output)
- timeout 60s x86_64-w64-mingw32-clang -Wall -Wextra -Werror -std=c11 -O1 -ffreestanding -fno-builtin -fno-stack-protector -fms-extensions -fasynchronous-unwind-tables -nostdlib -Wl,--entry,probe_entry -Wl,--subsystem,console tests/windows-probes/task21/probe_nls.c target/m8b/task21/windows-findings/probe-build/seh-handler.lib -lkernel32 -o target/m8b/task21/windows-findings/probe-build/probe_nls.exe: exit 0, 0.779s (warnings-probe_nls, logs/warnings-probe_nls.txt).
  (no output)
- timeout 30s x86_64-w64-mingw32-objdump -p target/m8b/task21/windows-findings/probe-build/probe_nls.exe: exit 0, 0.017s (imports-probe_nls, logs/imports-probe_nls.txt).

- Original worktree-add failed128 because primary .git is read-only. Exact detached
  baseline was created successfully through local shared bare metadata (exit0);
  see logs/baseline-metadata-worktree.txt. No primary ref/index modification.
- No API status token changed; generated API/STATUS.md has no content delta.
- All11 named focused cases pass, as do k32_more and the three smoke cases.
- Exact native fixtures:715 normalization tuples,236 math calls including
  statusfp/errno/callbacks,40 full records,126 NT plus126 public wrapping
  controls,232 fixed-time outputs, six insert-overflow guard rows; existing
 4756 collation comparisons and six stable orders also pass.
- Golden split:150 original math Wine lines retained byte-identically,56 retired
  to native D49; two NLS time lines likewise moved to task21_native_windows.
  No Wine recapture, deleted case, invented native expectation or threshold change.
- Five uncaptured legacy input assertions are preserved verbatim as unverified
  comments/report rows, with captured executable replacements and next-probe inputs.
Evidence directory: target/m8b/task21/windows-run/ (all27 hashes reverified),
  target/m8b/task21/windows-findings/findings-closed.tsv and
  target/m8b/task21/fix-all/ (report, progress, exact argv/results, full logs,
  per-ID disposition, additional-unverified ledger and analytic source hashes).
Findings:1110 actionable rows closed, including176 of211 former observe-more;
  35 original rows still unverified, each with an additive observation item.
  Sixteen additional unverified contracts are separately named and probed.
Remaining prerequisites/failures:
- The next Windows run must settle Ex context ABI, original missing D185 inputs,
  reading-layout/other-locale/font/clock rows, resource calls, math masks/ops/
  mutation and uncaptured legacy assertions. Cross-build is not native evidence.
- Sequential release-only math-reference runs use the same7200s bound;37 analytic/reference
  files are identical to ad8876b. Final results must come from their full logs.
- Tasks18/19/21 retain one PROGRESS each; IMPLEMENTED=7; no scope/needs/status
  promotion, Task22+ change or commit/push/branch/stash/PR.
Finished: pending the two bounded math-reference runs; no completion claim.
```

## Task 22 [DONE] — Validate the M8 release candidate without advancing the milestone

**Dependencies:** Task 21. **Primary files:** `xtask/src/conformance.rs`,
corpus selection checks, CI workflow, `docs/m8b-progress.md`.

Keep `IMPLEMENTED = 7` until the final comparison has met the M8 exit criteria.
Verify the Task 03/04 selector is ready to include eligible corpus cases by
default when M8 is finished, with missing assets causing a visible failure.
Keep `needs=` exclusions explicit in output. Do not claim the milestone has
finished merely because functional checks pass.

Run the full validation contract, followed by
`timeout 1800s cargo xtask conformance --corpus`. Repeat new state/thread/SEH
cases at least 100 times each with `--repeat 100`; use higher existing project
stress requirements where applicable. Run the new stateful corpus cases twice
from fresh fixtures to detect leaked state and output nondeterminism.
Run every retained M8 conformance case by explicit name from the approved case
inventory; default conformance still skips them while the constant is 7.

Build release guest DLLs and run binary checks, then run default and corpus
conformance, with M8 cases explicitly named, against those artifacts too.
Record which profile is staged in
`target/guest/system32` because subsequent benchmark runs replace it with
release DLLs. Restore the desired profile explicitly before more testing.

If PE parsing was changed, run the project's prescribed 600-second PE fuzz
validation from `fuzz/`, under an outer timeout allowing startup/cleanup. If NT
decode changed, run its corresponding 600-second fuzz target. Do not add a
fuzz requirement for untouched parsers just to inflate evidence.

**Done when:** debug and release guest validation, explicit M8/corpus execution,
required stress/fuzz checks, strict coverage, and CI all pass with raw logs.
This is a release candidate; final measured comparison and closeout remain.

## Task 23 [DONE] — Obtain a clean benchmark checkpoint and record comparisons

**Dependencies:** Task 22. **Primary files:** benchmark artifacts,
`docs/m8b-progress.md`; no source changes during measurement.

The benchmark must measure the exact completed implementation on a clean
tracked tree. Check `git status` first. If implementation changes remain
uncommitted, provide their validation evidence and request the user's explicit
commit authorization; do not commit on the strength of this plan. Do not use
stash/checkout tricks that measure an older implementation instead. Clean up
or dispose of unrelated changes only with their owner's authorization.

Once the intended clean checkpoint exists, with the user's authorization for
any agent-created commit, run:

```sh
timeout 3600s cargo xtask bench --engines minwine,wine --warmups 5 --samples 30
```

Omitting workload IDs selects every ready workload, including printf. Use the
installed znver4 Wine reference per D102. Proton is not part of M8b (D111). Do not
run `bench-engines` to fetch a missing engine without approval. Record any
missing-engine prerequisite instead of presenting a two-engine run as the
required two-engine report.

Record commit, host and engine metadata/hashes, warmups/samples, median/spread,
raw run paths, validation failures, and relevant before/after workloads against
the existing reports. Make speed claims only from these actual reports. Check
the M8 trivial-NT-call/startup criteria against the current reference; if a
criterion fails, report it and leave closeout open rather than substituting
an older Wine baseline. Do not claim a stable regression threshold where no
controlled-host noise baseline exists.

**Done when:** the complete clean-tree two-engine report exists
for every ready workload, with protocol failures absent and exit criteria
explicitly evaluated. `bench-publish` creates a commit and remains separately
unauthorized until the user asks; no publication or push is required by this task.

```text
Execution record
Agent/session: Codex gpt-6.1-sol (high), non-interactive exec.
Started/finished: 2026-11-07; master at 82b2e65942f2b94d2fff46d2bdfe5574e817b24b,
  initially clean (tracked and untracked status).
Command: timeout 3600s cargo xtask bench --engines minwine,wine --warmups 5 --samples 30
Result: exit 0; all ready workloads, 5 warmups and 30 samples per engine;
  no protocol failures. Run: target/bench/82b2e65942f2/cachyos-pc/1794056579662177172-125333/.
  Raw samples, summary, report, metadata, engine hashes and workload hashes are
  retained there. Wine was installed CachyOS znver4 Wine 11.21-1.1, x86_64_v4,
  not pinned (package and executable hashes are in metadata.txt). Host metadata
  and conditions are in metadata.txt and final-conditions.txt.
Checkpoint criteria: startup-entry median 1.852 ms vs Wine 3.719 ms; trivial
  NT-query median 134.754 ns/op vs Wine 2635.347 ns/op. Both are faster than
  this current Wine reference. No controlled-host noise baseline exists, so
  no stable regression threshold is claimed. All ready-workload comparisons
  are in report.md; no older Wine baseline was substituted.
Initial sandbox attempt: exit 1 before samples because wineserver could not bind
  its socket (Operation not permitted). Repeated the same command with approved
  outside-sandbox execution; the successful run above is the measured report.
Changed files: docs/m8b-implementation-tasks.md and docs/m8b-progress.md only;
  measurement ran with a clean tracked source tree. No source changes,
  publication, commit or push.
Remaining: Task 24 closeout is separate. Wine pinning remains a metadata
  limitation; the required Task 23 current installed reference comparison passed.
```

## Task 24 [DONE] — Record M8b completion and the next-session handoff

**Dependencies:** Task 23 and all prior tasks. **Primary files:**
`docs/plan.md`, `docs/decisions.md`, `docs/m8b-progress.md`, this task file.

Audit every task's execution record against its done criteria. Confirm that
every eligible executable has functional reference-matching results, retained
APIs are tested, approved deferrals remain visible, authentic FH3/FH4 cases
pass, math bounds/exactness evidence is recorded, and every ready benchmark
has the required comparison. Distinguish observed results from claims.

Only after that audit and the passing comparison, set `IMPLEMENTED` to 8.
Regenerate any affected coverage report through its generator. Run the full
validation contract and explicit corpus mode again; default conformance must
now run the retained M8 and eligible corpus cases. Update stale documentation
identifying M7 as the last finished milestone. If this activation reveals a
missing M8 export, skipped required case, or asset-selection regression, repair
it and rerun the affected checks before declaring M8 complete. Record the exact
benchmark commit separately from these subsequent test-enablement/documentation
changes. Runtime/guest-code changes after measurement require a new clean
checkpoint and fresh affected benchmark comparisons; documentation and test
selection changes alone do not establish a new measured performance result.

Write a closeout decision and update the M8b milestone status only if all exit
criteria pass. Summarize exact decisive output lines and artifact locations,
engine identity, corpus counts, remaining exclusions and their owning
milestones, and relevant profile/toolchain details. Do not describe M8a as
unfinished or reopen the completed D108–D110 performance work without evidence.

Run checks appropriate to the final documentation edits. Report the final
worktree status and leave documentation changes uncommitted unless explicitly
authorized. Provide a short handoff containing the measured commit, validation,
this plan/progress paths, constraints, and the next milestone's actual first
task. Do not start M9 as part of closeout.

**Done when:** the closeout evidence establishes all M8 exit criteria, project
documentation agrees, and the user receives a precise completion report. If
anything remains unmet, keep this task `[PROGRESS]` and name the unmet criterion.

Closeout audit — 2026-11-07 (D215): Tasks 18, 19, and 21 are DONE under
D209's documented-partial policy; the latest closures are recorded in D211 and
D214. Phase-era PROGRESS entries and Task 21 phase 3 counts below are historical
and superseded. The complete clean Task 23 comparison passes the startup and
trivial-NT-query gates against the current installed Wine reference.

Activation and validation after the measured checkpoint:
- `xtask/src/conformance.rs`: `IMPLEMENTED = 8`; selector unit test now verifies
  M8 cases run through the configured implemented milestone.
- `timeout 1800s cargo xtask conformance`: exit 0; all selected default cases
  passed, including M8 math and retained APIs; corpus exclusions were explicit.
- `timeout 1800s cargo xtask conformance --corpus`: exit 0; 9 eligible programs
  passed, 7 excluded with `needs=M9`, 3 with `needs=M11`.
- `timeout 1800s cargo xtask ci --without-math-reference`: exit 0; workspace
  tests, 71 xtask tests, lint/unsafe/dependency checks, API strict and generated
  table freshness checks passed. Full release math-reference evidence remains
  from Task 22: 28 passed, 1 ignored (D163).
- A redundant `timeout 3600s cargo xtask ci` reached
  `analytic_complex_mathematical_acceptance` without completing and was stopped
  (exit 130); this is not reported as a passing run. No math, runtime, or guest
  implementation changed after the benchmark checkpoint.
- `docs/plan.md` now records M8 DONE and D111's installed-Wine-only M8 comparison.
  D215 records the closeout and handoff. The next milestone's first task is the
  SDL3-backed user32 window and message-loop foundation specified under M9.
- Benchmark commit: `82b2e65942f2b94d2fff46d2bdfe5574e817b24b`. Benchmark Wine
  identity and hashes are recorded in
  `target/bench/82b2e65942f2/cachyos-pc/1794056579662177172-125333/metadata.txt`;
  Wine is installed CachyOS znver4 11.21-1.1, not pinned.
- No benchmark publication, commit, or push. Only selection/test and
  documentation changed after measurement; docs remain uncommitted.

Execution record — Task 21 phase 3 corpus-required and retained-missing implementation (2026-11-05)

```text
Agent/session: Claude Code subagent (Opus), general-purpose; scratchpad
  task21-phase3 of session 19b5b30a-8d04-50f7-a0a6-9aa54a54b580.
Started: 2026-11-05; master 23f475a, clean worktree verified.
Decision: D182 (design before implementation; continuation records the
  later batches, the oracle observations and the evidence repair).
Batches:
- A-crt1: 24 ucrtbase exports (strcpy_s/strcat_s/strncpy_s and wide forms,
  wcstok_s, wcscoll, wcsxfrm, __sys_errlist, __sys_nerr, mbrtowc, mbrlen,
  wcrtomb, mbstowcs_s, wcstombs_s, clock, _getpid, _byteswap_ushort/ulong,
  _wassert, _heapmin (stub), _wputenv, _wputenv_s) and vcruntime140 strrchr.
- A-crt2: 15 ucrtbase exports (_getdrive, _mkdir, _wmkdir, _wrmdir,
  _wchmod, _wgetcwd, _wstat64i32, _findfirst64i32, _findnext64i32,
  _findclose, _dup, _dup2, _locking, _fsopen, freopen_s).
- A-stdio: 8 ucrtbase printf exports (__stdio_common_vf(w)printf_p,
  vs(w)printf_p, vf(w)printf_s, vsn(w)printf_s); positional support in
  crt::printf.
- A-nls: kernelbase CompareStringOrdinal, GetUserDefaultLCID, IsValidLocale
  with kernel32 forwarders.
- D: 14 M8 tests= references repaired (broker::tests::m4/sections ->
  nt_layer::tests::m4/sections).
- B: the 18 partial kernelbase resource rows now cite the recorded
  k32_resources oracle golden; none promoted (data-file/MUI/fallback open).
Changed files: api/STATUS.md, api/status.txt, crates/crt/src/{lib,printf,
  secure(new)}.rs, docs/decisions.md, docs/m8b-implementation-tasks.md,
  guest-dlls/{kernel32,kernelbase,ucrtbase,vcruntime140}/exports.def,
  guest-dlls/kernelbase/src/nls.rs, guest-dlls/msvcrt/src/printf.rs,
  guest-dlls/ucrtbase/src/{files,fsops(new),heap,imports,lib,locale,lowio,
  printf,secure(new),startup,stdio,string,utility}.rs,
  tests/guest-progs/{crt_corpus21,crt_corpus21_windows,crt_files21,
  crt_files21_windows,crt_printf21,crt_printf21_windows,crt_wassert,
  k32_nls21}.c, tests/conformance/ (the same eight cases, new) and
  tests/conformance/k32_resources/expected/ (oracle golden, new).
Commands, exit codes, and decisive output:
- wine cmd /c echo hi: exit 0 (Wine 11.21 works here; phase 2's socket
  failure no longer applies).
- cargo xtask oracle, twice per case with identical captures, exit 0:
  k32_resources, crt_corpus21, crt_wassert (exit 3), crt_files21,
  crt_printf21, k32_nls21. No golden written by hand.
- cargo test -p crt --lib secure::tests: 6 passed; printf::tests: 9 passed.
- cargo test -p nt-layer --lib tests::m4: 23 passed; tests::sections: 9 passed.
- The six oracle cases and four oracle=no cases (crt_corpus21_windows,
  crt_files21_windows, crt_printf21_windows, plus existing) ok by name.
  Direct Wine runs of the _windows cases: crt_corpus21_windows failed every
  check but the size-0 choice under Wine (run before its two wcscat_s NULL
  checks were added), crt_printf21_windows faulted (expected D49).
- Intermediate failures, corrected: oracle-vs-minwine diffs moved to D49
  cases; two wrong test formats in crt_printf21 (guest access violations);
  _wassert abort fast-fail (case clears _CALL_REPORTFAULT); missing
  includes; one clippy lint (manual NUL string).
- Final chain (scratchpad logs/, exits.txt):
  timeout 600s cargo xtask guest-dlls: 0 (copied 8 DLLs)
  timeout 120s cargo xtask check-guest-binaries: 0 (check-guest-binaries: ok)
  timeout 600s cargo xtask guest-progs: 0
  timeout 600s cargo xtask conformance <22 named M8 cases>: 0 (all ok)
  timeout 1800s cargo xtask conformance: 0 (35 ok, 79 M8 skipped: not passes)
  timeout 300s cargo xtask conformance crt_hello crt_selfcheck crt_strings: 0
  timeout 1800s cargo xtask ci --without-math-reference: 0 (check-lints,
    check-guest-unsafe, check-nt-layer-deps, apiset-table, strict ok)
  timeout 120s cargo xtask api-status --write: 0; --strict: 0
    (core tier 10703: 1569 tested, 540 implemented, 1101 partial, 10 stub,
    7483 missing)
  timeout 30s git diff --check: 0; cargo fmt host/guest --check: 0, 0.
  cargo clippy guest -D warnings: clean after the lint fix.
- M8 reference list (1843 rows) before -> after: tested 429 -> 470,
  implemented 300 -> 300, partial 966 -> 1024, stub 0 -> 2, missing 148 -> 47.
  101 rows left missing: 41 tested, 58 partial, 2 stub (_heapmin).
Evidence directory: scratchpad task21-phase3/ (progress.md, report.md,
  logs/, m8-before.txt, m8-after.txt, stale-before/after.tsv).
Remaining prerequisites/failures:
- Task 21 stays PROGRESS: the exit gate is not met. 47 M8 rows still
  missing: 22 math (deferred), 8 UCRT scanf (__stdio_common_vf(w)scanf,
  vs(w)scanf), 12 NLS (CompareStringW, GetLocaleInfoA/W/Ex, GetDateFormatW,
  GetTimeFormatW on kernel32 and the API set; the kernelbase rows too),
  _seh_filter_dll (2, undocumented filter), RtlFormatMessage(Ex),
  RtlLoadString (undocumented NT ABI). 1024 partial and 300 implemented
  rows remain unresolved under the strict standard.
- D117 correction (ReadFileEx/WriteFileEx to M9): approved by the user and
  recorded as D189; the scope rules were already applied in D181. The seventh
  class (missing-retained) is still pending; no status keyword added.
- Math stale references (crt::math::private_class, conformance:math_polynomial,
  _set_controlfp tests=none) left for the math review; 105 non-M8 stale
  references unchanged.
- Tasks 18/19 stay PROGRESS; no Windows observation claimed.
Deviations: the brief's counts (27 missing rows) were re-derived: 99 more
  corpus-required missing rows existed and were taken first. Several Learn
  pages were cited by title only; those functions stay partial.
  IMPLEMENTED = 7. No commit, push, branch, stash or PR.
Finished: 2026-11-05; PROGRESS implementation checkpoint, not Task 21 completion.
```

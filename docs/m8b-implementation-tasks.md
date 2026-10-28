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
  `.github/workflows/ci.yml`, `docs/{decisions.md,m8b-math.md,m8b-progress.md,m8b-task10-plan.md}` and this record.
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

## Task 11 [TODO] — Implement remaining math and reproducible coefficient tooling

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

Enforce at most 1 ulp against the host glibc reference over the full test design.
An unmet bound remains a failure. Any exceptional bound, including Bessel
behavior near zeros, needs its own decision and explicit tests; do not weaken
the common threshold to accommodate a failing implementation.

Use guest math goldens rounded as D107 specifies only as integration checks.
Keep full-bit host error evidence and failing input reproductions separately.

**Done when:** every retained math export has an implementation, provenance,
edge tests, seeded accuracy results and honest API bookkeeping; exact functions
remain exact; focused guest cases and the validation contract pass.

## Task 12 [TODO] — Add vcruntime140 memory and SEH exports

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

## Task 13 [TODO] — Freeze Microsoft C++ exception ABI and obtain valid fixtures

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

## Task 14 [TODO] — Implement FH3, FH4, throwing, and required MSVC support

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

## Task 15 [TODO] — Specify file sections and their integration with the VA manager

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

## Task 16 [TODO] — Implement NT sections and runtime view management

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

## Task 17 [TODO] — Implement Win32 file-mapping wrappers and guest conformance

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

## Task 18 [TODO] — Complete the retained locale, classification, and time subset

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

## Task 19 [TODO] — Resolve remaining reached corpus blockers and D104–D106 gaps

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

## Task 20 [TODO] — Define and implement the printf benchmark workload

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

## Task 21 [TODO] — Reconcile every M8 API target before milestone advancement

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

## Task 22 [TODO] — Validate the M8 release candidate without advancing the milestone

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

## Task 23 [TODO] — Obtain a clean benchmark checkpoint and record comparisons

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

## Task 24 [TODO] — Record M8b completion and the next-session handoff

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

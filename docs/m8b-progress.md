# M8b progress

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

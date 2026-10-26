# M8a progress: baseline and mechanical checkpoint

M8a is **in progress, not complete**. This records the first reviewable
checkpoint of `M8A_IMPLEMENTATION_PLAN.md`, not the single-process pivot's
acceptance report. No CRT work is included.

## Starting state (2026-10-26)

- Revision: `760cf3ab5fb05ae2200d4d507d1f049b8c7cb377`.
- Initial dirty state: `.codegraph/daemon.pid` modified and the user's
  untracked `M8A_IMPLEMENTATION_PLAN.md`. Neither was reset or overwritten.
- Rust: 1.97.0 (`2d8144b78`), Cargo 1.97.0, Rust LLVM 22.1.6.
- llvm-mingw: pinned directory `llvm-mingw-20261006-ucrt-ubuntu-22.04-x86_64`;
  clang 23.1.3 (`0d261d1ca552c95a8f007e061c787ac7132fbcbc`).
- Host: Linux `7.3.0-5-cachyos`, AMD Ryzen 7 9800X3D, 8 cores / 16 threads.
- Installed Wine reports `wine-11.20`; it has **not** been selected or hashed
  as the benchmark pin. Proton is not on `PATH`; no conclusion about other
  installed copies or approved pins is implied. `/dev/ntsync` exists.

Full local metadata: `target/m8a/baseline/metadata.json`.
Command statuses/times: `target/m8a/baseline/results.json`; each entry links
its full log in the same directory.

### Validation before edits

All seven commands passed:

```sh
cargo xtask ci
cargo clippy --manifest-path guest-dlls/Cargo.toml --workspace --target x86_64-pc-windows-gnu -- -D warnings
cargo xtask guest-dlls --release
cargo xtask check-guest-binaries
cargo xtask guest-progs
cargo xtask conformance --gateway both
cargo xtask bench
```

- Host CI: 423 tests passed, no reported failures or ignored tests.
- Conformance: 32 cases, each under inproc and ring, release guest DLLs.
- Four cases are deliberately self-checking rather than Wine-golden tests:
  `ntdll_selfcheck`, `k32_selfcheck`, `m6_selfcheck`, `m7_selfcheck` (D49,
  D87). No exceptions were added and no goldens were rewritten.
- Existing full-status diagnostics and Unix low-byte process exit behavior
  remain unchanged; a direct 32-bit terminal-status protocol is still part
  of the later startup/transport decisions, not solved by this rename.

### Historical microbenchmark

Single historical D68 sample, release CLI and release guest DLLs:

| Workload | inproc, ns/call | ring, ns/call |
|---|---:|---:|
| `NtClose(invalid)` | 217 | 352 |
| `NtWriteFile(NUL, 256 bytes)` | 579 | 787 |

Raw output: `target/m8a/baseline/historical-bench.log`. These are **not**
Wine/Proton comparisons, statistical baselines, regression thresholds or
evidence of a speedup. No machine-wide governor/affinity changes were made.

## Changes in this checkpoint

- User-approved `crates/nt-layer`, Cargo `nt-layer`, Rust `nt_layer`,
  `NtLayer`; gateway access and runtime factory renamed consistently (D90).
- `check-nt-layer-deps` retains the loader/PE layering check, with tests for
  direct/transitive dependencies, missing root manifests, cycles, external
  leaves and dev/build-only dependencies. It is not a security boundary.
- Existing NT handler/mock-memory tests and transport behavior retained.
  Legacy policy removal is deferred to avoid a semantic change in the rename.
- Benchmark code extracted to `xtask/src/bench.rs`; common workload manifest,
  CRT-less standard-NT query workload, strict protocol validation and bounded
  release-CLI smoke runner added (D91). Host CI validates the manifest; guest
  CI runs protocol smoke, not a performance gate.
- `tests/bench/README.md` documents the scaffold and its limitations.

## Checkpoint validation

Full logs and command statuses: `target/m8a/checkpoint-1/results.json` and
the corresponding `.log` files. All twelve commands passed:

- `cargo xtask ci`: 433 host tests, fmt, clippy, unsafe/lint enforcement,
  NT-layer dependency check, benchmark manifest validation, API-set freshness
  and strict API status/freshness checks.
- Guest clippy, guest-program build, debug and release guest-DLL builds, and
  import/export checks for each DLL profile.
- All 32 conformance cases under both gateways, once with each DLL profile
  (128 individual case/gateway/profile executions). No goldens changed.
- Common-workload protocol smoke under both gateways with each DLL profile:
  100,000 validated queries per run. The CLI is release-built in both cases.
- The extracted historical microbenchmark still runs; its single follow-up
  sample is in `target/m8a/checkpoint-1/historical-bench.log`. No statistical
  or comparative performance claim is made.

Smoke artifacts (local, not the required durable comparison store):

- Release DLLs: `target/bench/smoke/1793040102566337668-20950/`.
- Debug DLLs: `target/bench/smoke/1793040107010062755-21848/`.
- Final logging check, debug DLLs:
  `target/bench/smoke/1793040262561253940-66490/`.

Each includes the workload/CLI/DLL hashes, metadata, commands, statuses and
raw stdout/stderr. These runs do not exercise Wine or Proton.
Final host CI and smoke were rerun after adding persisted launch-failure and
output-validation diagnostics; both passed. See
`target/m8a/checkpoint-1/final-results.json`. Command parsing/help checks are
in `target/m8a/checkpoint-1/command-smoke.log`.

### Thread/TLS/shutdown stress and ntsync

The additional checks also passed; command statuses/times are in
`target/m8a/checkpoint-1/stress-results.json`:

```sh
cargo test -p nt-layer differential_ -- --nocapture
cargo xtask conformance --gateway both --repeat 1000 k32_prodcons k32_tlsthreads k32_exitthreads
```

- Both ntsync differential tests ran successfully against `/dev/ntsync`,
  with no unavailable-device skip message (`ntsync-differential.log`).
- Producer/consumer, TLS/thread notifications and exit-with-running-threads
  each passed 1,000 repetitions under both gateways: 6,000 individual guest
  executions, with debug guest DLLs (`thread-tls-stress.log`).
- This is legacy-path checkpoint stress, not evidence for the yet-unbuilt
  slot-free/direct-memory path. Ten-minute fuzz runs were not performed in
  this checkpoint; they remain required for milestone closeout.

## Still required

Direct-memory ownership/soundness and exact signal-fixup decisions/tests;
typed startup, slot-free threads, shutdown/full-status contract; then deletion
of ring/child/bootstrap and legacy options. Persistent prefixes/C:/Z:, RWX
and instruction-cache semantics, remaining benchmark workloads, real pinned
Wine/Proton launch adapters and statistical/durable comparison reports,
user-approved target-set v1, M10/M11 API target parsing, stress/fuzzing and the
final documentation/CI audit also remain open.

Local files under `target/` are evidence for this development checkpoint,
not the durable per-commit benchmark results store required for M8a closeout.

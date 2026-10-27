# M8a progress: baseline and reviewable checkpoints

M8a is **in progress, not complete**. This records the reviewable
checkpoints of `M8A_IMPLEMENTATION_PLAN.md`, not the single-process pivot's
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

## Guarded-memory checkpoint (D92)

The first checkpoint is commit `320f2ec`. The second checkpoint implements
plan step 2 independently of startup/transport deletion:

- `sys::guest_copy::GuestAccess` can only use the immutable, collision-checked
  guest interval and lease the mappings actually owned by `sys::mm`. Unmap
  cannot expose host reuse while a copy holds that lease; permissions can
  still race. A host allocation in an unmapped hole is refused, even inside
  the numeric interval. Copies reject host slices intersecting it. No
  guest-storage references or new unsafe/lint exception in `guest-mem` are
  introduced.
- One `rep movsb` instruction, an exact recovery PC and per-thread active
  descriptors handle actual guest-side SIGSEGV/SIGBUS. Errors include partial
  copies, without rollback. The handler checks guest/host cursors and remaining
  length, and never recovers a host-buffer fault. Unprepared and reentrant
  copies fail without touching memory or replacing active state.
- Copy fixup precedes parking and unarmed/host-code rejection, but never
  nested SEH delivery. This permits startup copies and returning from a fault
  under a VM lock before the usual lock-free park point. Fault-handler fetch
  and exception-frame writes remain separate, fatal-on-nested-fault operations.
- `DirectMemory` replaces the local remote-copy adapters. `LinuxHost` uses
  the same primitive without acquiring a VM mutex. The main thread installs
  its alternate stack before loading, and workers retain theirs through
  module/TLS teardown. `AltStack` is thread-affine and duplicate installation
  is refused; dropping it makes subsequent copies fail safely.
- Mapping, entry and gate tests now use direct guest copies. The host-stack
  test writes only its owned mapping and checks the guard in `/proc/self/maps`.
  The remaining `process_vm` calls are the ring remote adapter and its own
  tests; they are not a hidden fallback for local faults.
- Bounded subprocess tests exercise null/out-of-range/overflow/empty access,
  absent setup, unmapped/PROT_NONE/read-only memory, exact page endpoints and
  cross-page partial reads/writes, truncated-file SIGBUS, simultaneous copying,
  protect/unmap races, host reuse of a hole and unmap exclusion by a lease,
  exact/thread-local recovery, reentrancy, DF and register
  preservation, and copy faults under a pending park request and a held lock.
  Negative subprocesses require fatal host faults, host-operand faults,
  unguarded copy-site faults, another thread's active descriptor and nested
  SEH-delivery faults to remain fatal. Adapter/gateway subprocesses verify
  NT error conversion, bad input and undeliverable-handle cleanup.

Validation for this checkpoint is recorded separately under
`target/m8a/checkpoint-2/`; it is not Wine/Proton comparison evidence.

### Guarded-memory validation

The final ownership-lease version is distinguished from earlier review runs
by `ownership-final` log names and `ownership-final-results.json`:

- Host CI passed **453 tests**, including the new real-memory adapter and
  gateway subprocess tests, plus fmt, clippy, unsafe/lint checks, NT-layer
  layering, manifest validation and API/STATUS freshness checks.
- All 14 guarded-copy subprocess scenarios passed in debug and release host
  builds. The debug suite also passed **100 repetitions** (1,400 fresh child
  scenarios), recorded in `copy-repeat-results.json` / `copy-repeat-100.log`.
- All **32 conformance cases** passed under both gateways with both debug
  and release DLLs, including SEH, VEH, C++, contexts, dynamic tables and
  thread faults. No goldens changed.
- Common NT-query smoke passed under both gateways with each DLL profile
  (release CLI; 100,000 checked operations per execution). Artifacts:
  `target/bench/smoke/1793044095628659314-386134/` (release DLLs) and
  `target/bench/smoke/1793044099039123525-387041/` (debug DLLs).
- Guest clippy, program builds and both DLL import/export checks passed;
  those artifacts are unchanged by the host-only ownership refinement. The
  extracted historical benchmark ran again, without statistical/performance
  claims (`historical-bench-ownership-final.log`).
- Both ntsync differential tests passed without a device-unavailable skip
  (`ntsync-differential.log`); NT-layer synchronization code is unchanged.
- `copy-disassembly.txt`, `copy-test-sha256.txt`,
  `fault-handler-disassembly.txt` and `copy-tls-disassembly.txt` preserve the
  audited primitive and release handler/TLS access. The copy TLS accessor is
  direct FS-relative addressing, with no lazy TLS resolver.

The final ownership-lease version also passed 1,000 repetitions each of
`k32_prodcons`, `k32_tlsthreads` and `k32_exitthreads` under both gateways:
**6,000 guest executions**, with debug guest DLLs, in
`thread-tls-stress-ownership-final.log`. Earlier review runs are retained but
not substituted for this final-version evidence. All ten final validation
commands passed; no jobs remain running. Ten-minute PE/NT-decode fuzzing
remains a milestone-closeout item; these parser/decoder implementations were
not changed in this checkpoint.

## Typed startup and slot-free direct threads (D93; checkpoint 3a)

This is the startup/registration portion of step 3, independently of transport
deletion and of the terminal-status/shutdown follow-up:

- The NT layer supplies typed process/main-thread identity, processor count
  and the standard handles it actually allocated. In-process startup does not
  serialize/parse `Bootstrap`; only the temporary ring entry uses the wire
  format. The runtime and gateway share the same direct-memory `Arc`.
- PEB publication, worker registration, rollback and suspended start gates use
  typed host methods on the direct path. Runtime thread records and NT thread
  objects have no slots. The old ring allocator is explicitly enabled only by
  the legacy server (and transport-specific unit tests); the direct path has
  no ring-derived 256-thread ceiling. Public syscall numbers are unchanged.
- Creation rollback no longer depends on `THREAD_TERMINATE` access in a guest
  handle. It cleans identity/handles and guest mappings on stack-size,
  copy-out and injected host-spawn failures. If another thread has closed and
  reused an output handle before rollback, the replacement is left alone.
  Alternate-stack setup failure also frees the worker's pending resources.
- Main/worker host bodies catch panics outside the gate, waking the process
  waiter with full-width `STATUS_INTERNAL_ERROR` without reacquiring a gateway
  lock. `ProcessEnd` now retains errors as well as successful statuses for all
  waiters; consuming an error can no longer allow a later exit to replace it.
- Added tests cover typed identity/handles and once-only PEB publication,
  registration beyond the old slot ceiling, monotonic IDs, bad flags and
  rollback ownership, shared memory, failed creation, suspended start/resume
  and cancellation without the NT lock, panics under a held gateway lock,
  multiple waiters and full-width statuses. Existing legacy slot tests remain.

The one-run-per-host-process contract is explicit in D93. Process-wide mappings
on startup failure are reclaimed by CLI process exit, not by a reusable
multi-run reset API. The `guest-main` host thread remains intentionally.

### Status and shutdown follow-up

The user approved a dedicated optional inherited status descriptor,
`--status-fd N` (D94). It is **not implemented in this checkpoint**; framing,
descriptor ownership, signal-safe/bounded publication and the common terminal
winner still need implementation and tests. Unix exits still retain only the
low eight bits, with the existing fatal diagnostics and legacy ring record.

The lock audit confirms engine waits and typed suspended starts run outside
the NT-layer mutex. However, synchronous standard-stream and file operations
in `nt-layer/src/files.rs` still run under that mutex. Blocking stdin or a full
output pipe can therefore delay other dispatch, including shutdown. This is
an explicit follow-up before transport deletion, not covered by nominal
conformance or the existing producer/consumer stress. Direct diagnostics and
terminal selection must not depend on reacquiring that blocked lock.

### Typed-startup validation

All **14 commands passed**, recorded in
`target/m8a/checkpoint-3-startup/results.json`, with individual logs,
revision/dirty-state metadata and the tested implementation patch:

- `cargo xtask ci`: **461 host tests**, no failures or ignored tests, plus
  fmt, clippy, unsafe/lint checks, NT-layer dependency layering, benchmark
  manifest validation and strict API/STATUS/API-set freshness checks.
- Guest clippy and guest-program builds passed. Both debug and release
  guest-DLL builds and their import/export checks passed.
- All **32 conformance cases** passed under both gateways with each DLL
  profile: **128 case/gateway/profile executions**, including exceptions,
  contexts, C++, TLS, suspended threads and process shutdown. No goldens changed.
- `k32_prodcons`, `k32_tlsthreads` and `k32_exitthreads` each passed **1,000
  repetitions under both gateways**, with debug DLLs: **6,000 guest
  executions**. This includes the new typed direct path, not only the old
  bootstrap/slot path. It does not test the blocked-I/O shutdown issue above.
- Both ntsync differential tests ran and passed without a device-unavailable
  skip. The historical microbenchmark still runs; its single sample is in
  `historical-bench.log`, with no statistical or speedup claim.
- Common NT-query protocol smoke passed under both gateways with each DLL
  profile (release CLI, 100,000 validated operations per execution). Artifacts:
  `target/bench/smoke/1793045110114483658-516177/` (release DLLs) and
  `target/bench/smoke/1793045113480107946-517053/` (debug DLLs).

These are checkpoint correctness/protocol results, not Wine/Proton comparisons
or M8a closeout. Ten-minute PE/NT-decode fuzz runs remain a closeout item; their
parsers/decoders are unchanged by this checkpoint. No jobs remain running.

## Full-status descriptor and data-I/O shutdown (D94/D95; checkpoint 3b)

The validated typed-startup checkpoint was committed as `fa43442` before this
work. The user's implementation plan and Codegraph daemon PID were excluded.
This follow-up implements the approved status interface and the known
blocked-I/O shutdown repair; transport deletion remains a separate change.

- `--status-fd N` reports one 16-byte `MWST` v1 record containing terminal kind
  and full NTSTATUS. It currently requires `--gateway=inproc` and an inherited
  writable nonblocking pipe/FIFO, fd >= 3. D94 and `docs/abi.md` define framing,
  descriptor ownership, invalid/absent records and host signal death.
- NT process termination, last-thread exit, runtime errors, fatal faults and
  host panics share one atomic terminal decision. Publication attempts one
  atomic-sized nonblocking write, without the NT layer, stream locks,
  allocation or retries. Full/closed channels preserve the Unix exit behavior.
  The CLI panic hook terminates immediately with STATUS_INTERNAL_ERROR; fatal
  diagnostics use a separate nonblocking stderr description.
- Read/write/flush and file position/size changes now execute outside the
  NT-layer mutex, including acquisition of stream/file I/O locks. Independent
  opens of one inode share I/O serialization, preserving concurrent appends;
  duplicated handles retain their shared position. Guest diagnostic writes
  also execute outside the NT lock.
- Pending operations retain their resolved objects across numeric handle
  reuse. Last-handle close releases range locks despite pending I/O references.
  The common gateway suppresses replies from operations that finish after
  their thread stops being served. Shutdown exits the host process without
  joining blocked host I/O. Namespace/metadata operations still have their
  ordinary synchronous filesystem behavior; D95 states this limit explicitly.

### Validation

Evidence is in `target/m8a/checkpoint-3-status-io/`, with command logs,
`results.json`, metadata, source snapshot and an implementation patch.

- Host CI passed **474 tests**, including new status framing/validation,
  full/closed channels, fatal faults, host panic and terminal races; blocked
  stdin/stdout/stderr/flush/diagnostic dispatch and shutdown; concurrent file
  positions/appends; and pending I/O across close/handle reuse. Both ntsync
  differential tests also ran explicitly with `--nocapture`, without a skip.
- All **32 conformance cases** passed under both gateways with debug and
  release DLLs: **128 case/gateway/profile executions**. No goldens changed.
- `k32_prodcons`, `k32_tlsthreads` and `k32_exitthreads` each passed **1,000
  repetitions under both gateways**, with debug DLLs: **6,000 executions**.
- Common NT-query benchmark protocol smoke passed under both gateways with
  each DLL profile, 100,000 validated operations per execution. These remain
  protocol checks, not Wine/Proton comparisons or performance claims.
- CLI status-channel integration tests passed in debug and release. Final
  clippy and focused terminal tests passed after strengthening fatal/panic
  cases to use a full blocking stderr pipe.
- A native guest probe started workers reading empty stdin and writing to
  unread stdout/stderr pipes, then called ExitProcess. **Twenty final runs**
  (ten per debug/release CLI, with debug DLLs) exited promptly with Unix code
  239 and one full `0xDEADBEEF` record, without draining the pipes first. The
  probe source, reproduction script, per-run results and log are retained.
- Release terminal disassembly shows atomic operations and a direct `write`
  call, with no TLS lookup, allocation or mutex acquisition. ELF dynamic flags
  include BIND_NOW/NOW, avoiding lazy symbol resolution in the signal path.

The initial sandboxed host-CI attempt could not access the legacy child with
`process_vm_readv`; the successful checkpoint validation ran outside that
restriction. This did not require changing host ptrace policy.

These are checkpoint results. **M8a remains incomplete**. The transport and
all legacy options remain for their separate deletion checkpoint.

## Transport deletion (D96; checkpoint 4)

Base commit: `9d92d25` (full-status descriptor and data-I/O shutdown).
This checkpoint is implemented and validated. The implementation plan and
Codegraph daemon PID are excluded from the commit.

- `minwine run app.exe` now uses the sole in-process path, with one host
  process and host threads for guest threads. Removed CLI/ring orchestration,
  ring mappings/workers/bootstrap/counters, pidfd/parent-death machinery,
  remote `ProcessVmMemory`/`process_vm_*`, transport slots and gateway factories.
  Generic futex, signal, park and thread support remain.
- `__guest`, `--gateway` and `--unsandboxed` are rejected; post-executable
  arguments remain guest arguments. Ordinary runs no longer emit the sandbox
  warning. `--status-fd` uses the default path with unchanged D94 framing.
  Private setup numbers 39, 60 and 61 are reserved and return
  STATUS_NOT_IMPLEMENTED; public NT syscall numbers are unchanged.
- Conformance, CI, CLI tests and benchmark smoke use the default runtime.
  Removed only transport-specific corruption/orphan/broker-death coverage;
  retained generic crash, signal, argument, terminal, TLS and shutdown checks.
  The historical D68 benchmark runner/workload are removed. Plain `bench`
  now runs common protocol smoke, like `bench --smoke`.
- Removed the pool's ring-derived 128-worker clamp. Minimum-worker creation
  now returns a resource error if spawning fails, instead of retrying forever.
- The initial stress run hung on repetition 8 of `k32_exitthreads`. Debugger
  reproduction showed a parked heap worker left an address-wait bucket locked;
  the exiting thread then spun in heap-unlock wakeup before DLL detach.
  After stopping the other threads, RtlExitUserProcess now discards their
  abandoned waiter nodes/locks before releasing the heap/PEB locks. The initial
  failed run and debugger traces are retained alongside the successful reruns.
- The generated API report now counts actual Nt* entries, excluding loader
  and private calls. Retiring three setup calls does not reduce Windows API
  support. README, ABI, roadmap, decisions and working commands are updated.

### Validation

Evidence: `target/m8a/checkpoint-4-transport/`, including final `results.json`,
command logs, metadata, source snapshot, SHA-256 manifest, implementation patch,
conformance outputs, native probe sources and debugger captures.

- Host CI passed **440 tests** with fmt, clippy, lint/layering checks and strict
  API-status freshness. Release CLI tests and final clippy also passed. The
  lower test count reflects transport-only test deletion. Both ntsync
  differential tests ran explicitly outside the sandbox, without a skip.
- All **32 conformance cases** passed with release and debug DLLs:
  **64 case/profile executions** through the sole runtime path. Guest lint,
  both DLL builds and import/export checks passed. **No goldens changed.**
- Final debug-DLL stress passed **1,000 repetitions each** of `k32_prodcons`,
  `k32_tlsthreads` and `k32_exitthreads`: **3,000 executions**. The repaired
  shutdown case also passed a separate 1,000-run regression check.
- Benchmark protocol smoke passed with both DLL profiles: 100,000 validated
  NT queries per execution. These are protocol checks, not engine comparisons
  or performance claims.
- The blocked-stream native probe passed **20 runs** (ten per debug/release
  CLI): workers blocked on empty stdin and unread stdout/stderr while
  ExitProcess selected one full 0xDEADBEEF status record and Unix code 239.
- A native pool probe observed **129 workers / 132 host threads**, beyond the
  deleted cap, and exited cleanly. It also forced worker-creation failure with
  an oversized stack and verified the minimum-worker request returns promptly.
- Source/symbol audits found no production transport/remote-memory machinery;
  retired option names remain only in rejection tests, and historical decision
  text remains history. No validation jobs remain running.

Abrupt faults, signals and panics can leave the current temporary C:\work
behind because host process exit runs no cleanup; D96 records this change
from the old supervising broker. Given work directories remain untouched.
Persistent prefixes are the next separate namespace checkpoint.

**M8a remains incomplete.**

## Persistent prefixes and C:/Z: (D97; checkpoint 5)

Base commit: `5430a4a` (transport deletion). This is a separate implemented
and validated namespace checkpoint. The implementation plan and daemon PID
remain excluded; no CRT or RWX/cache work is included.

- Added `--prefix DIR` and the persistent default
  `$HOME/.local/share/minwine/prefix`. Missing/invalid HOME has a clear error
  unless a prefix is explicit. Initialization creates the Windows, user,
  ProgramData, Program Files and temp directories idempotently, reusing case
  variants. Runtime exit never deletes a prefix.
- Missing built DLL names enter System32 through complete temporary copies
  and atomic no-replace publication. Existing names and user files survive;
  installed DLLs are not automatically refreshed. `--system32` remains a
  development overlay, `--work-dir` retains its C:\work overlay/cwd, and
  `--keep` is a documented deprecated no-op.
- C: maps to drive_c, Z: to `/`; ordinary openat follows host symlinks,
  including outside the prefix and creation through dangling links. Removed
  the containment-only policy hook and read-only root restrictions. Retained
  NT handle access, argument validation, directory-relative paths, device
  names and stream rejection. Case lookup prefers exact spelling, otherwise
  the smallest bytewise folded match; directory-name caches track inode and
  nanosecond mtime/ctime and refresh after mutations/external changes.
- Drive discovery, volume-root helpers and final-path formatting now accept
  C: and Z:. Native object names use HarddiskVolume1/2 and can be reopened.
  Existing synthetic volume data remains; final paths still report logical
  names rather than resolving host symlink targets to a different DOS name.
- The initial guest cwd is the exe's real directory by default. C:/Z:
  translation now feeds executable reads, command line, current-directory
  handles/parameters, application DLL search and PEB/LDR names together.
  Prefix user/profile/temp defaults and --env overrides agree; host library
  variables remain host-side. Existing directory/LDR storage bounds remain,
  with long module names rejected instead of truncating their names.
- Found and repaired a baseline gap: ShareAccess bits were validated but
  conflicts were never enforced. Checks now use live opens and inode/device
  identity across C:/Z:/symlink aliases, retain original sharing through
  narrowed duplicates, exempt attribute-only opens, and reject conflicting
  truncate/delete/replacement-rename operations without destroying data.
  Sharing and byte-range locks remain per minwine process; independent
  invocations/native opens do not yet share NT coordination (D97).
- Conformance, benchmark and CLI fixtures own explicit disposable prefixes.
  Existing cases keep logical C:\app/C:\work paths and explicit historical
  environment overrides. Added `prefix_namespace` plus an application DLL;
  only this new case's golden was generated under Wine 11.20. Volume checks
  compare drive roots/name suffixes because Wine exposes this checkout's
  Btrfs mount boundary; no machine-specific mount paths enter goldens.

### Validation

Evidence: `target/m8a/checkpoint-5-prefix/`: phase results/command logs,
namespace and concurrent-invocation probes, Wine/ntsync output, metadata,
implementation patch, source snapshot and SHA-256 manifest.

- Host CI passed **445 tests**, fmt, clippy, lint/layering, strict API status
  and freshness checks. Release CLI tests passed **28 tests**, including
  full-status/fault checks and default/explicit prefix persistence.
- Guest lint, release/debug DLL builds and import/export checks passed.
  All **33 conformance cases passed with both DLL profiles** (**66 case/profile
  executions**). All **32 preexisting goldens are unchanged**. The new
  namespace golden is Wine-generated and passes under minwine.
- Passed **1,000 repetitions each** of producer/consumer, TLS/thread
  notifications and exit-with-running-threads (**3,000 executions**), plus
  **100 namespace-case repetitions**, with debug DLLs.
- Both live ntsync differential tests passed outside the filesystem sandbox,
  without an unavailable-device skip.
- Namespace probes passed four launches per DLL profile: an explicit prefix
  with a C: app in a directory containing spaces, and a default HOME prefix
  with an external Z: app, each run twice. They check persisted guest writes,
  installed DLL/user-file retention, exact translated PEB/LDR/image/cwd names,
  application DLL selection, drive enumeration/final-path formatting,
  environment defaults/overrides, host-variable
  exclusion, Z: reads, outside-prefix symlinks and alias sharing.
- **Eight simultaneous independent invocations** initialized the same fresh
  disposable prefix. All exited correctly; the three built DLLs matched the
  build byte for byte, the user marker survived, and no temporary copies
  remained. Unit tests also exercise concurrent initialization, existing case
  variants, invalid host names, cache refresh and sharing failure semantics.
- Benchmark protocol smoke passed with each DLL profile: **100,000 validated
  queries per run**, using runner-owned prefixes. These are protocol checks,
  not Wine/Proton comparisons or speed claims. API corpus reporting passed.

**M8a remains incomplete.** No CRT work has begun.

## RWX memory, W+X images and flushing (D98; checkpoint 6)

Base commit: `ce91565` (persistent prefixes). The implementation plan and
daemon PID remain excluded; no CRT or benchmark-comparison work is included.

- `Protect` gains `ExecuteReadWrite` and `ExecuteWriteCopy`; `VmError::WriteExecute`
  is gone. Private memory takes `PAGE_EXECUTE_READWRITE` in allocate, commit and
  protect. Both write-copy values remain refused for private memory and
  accepted for images. `sys::mm` maps RWX; ownership, alignment, range and
  `MAP_FIXED_NOREPLACE` checks are unchanged.
- `pe::parse` no longer rejects W+X sections (`PeError::WriteExecuteSection`
  removed); every other validation is unchanged. W+X sections map as
  `PAGE_EXECUTE_WRITECOPY`, host RWX. Runtime-owned thunks, PEB, LDR and TLS
  memory remain non-W+X, and their tests still assert it.
- `HEAP_CREATE_ENABLE_EXECUTE` heaps commit all memory RWX; `IsBadWritePtr`
  and `IsBadCodePtr` count `PAGE_EXECUTE_READWRITE`.
- `NtFlushInstructionCache` behaviour is unchanged (current-process pseudo
  handle only; range ignored). D98 now documents the x86-64 coherence basis
  and the cross-thread publication contract, and rejects a membarrier-based
  flush.
- Deferred, recorded in D98: write-copy pages keep reporting write-copy
  after a write; `PAGE_GUARD`/`NOCACHE`/`WRITECOMBINE` stay refused; real
  handles to the current process are not yet accepted by `Local` memory calls.

### Validation

Evidence: `target/m8a/checkpoint-6-rwx/` (command logs).

- Host CI passed **448 tests** with fmt, clippy, lint/layering, benchmark
  manifest validation and strict API status/freshness checks. New tests
  cover the protection matrix, RWX allocate/protect/query with old-protection
  output, private write-copy refusal, image `PAGE_EXECUTE_WRITECOPY`, W+X
  section mapping, executable heap commits, host `rwxp` mappings and
  accepted W+X PE sections.
- Guest lint, guest-program build, release/debug DLL builds and import/export
  checks passed. All **34 conformance cases passed with both DLL profiles**
  (68 case/profile executions). The 33 earlier goldens are unchanged.
- New case `k32_rwx` (Wine 11.20 golden), plus a W+X DLL that is always
  relocated: generated code in RWX `VirtualAlloc` memory rewritten 1,000 times
  in place; RW→RWX→RX→RW protection changes with old values and queries;
  write-copy refusals (`ERROR_INVALID_PARAMETER`); executable heap blocks
  (small and large); 200 code versions published to a second thread; W+X
  sections in the exe and the DLL, with a base-relocated pointer, an import
  called from W+X code and in-place patching; flush with NULL and a range.
  Negative checks show that pages without the access still fault as under
  DEP: executing read-write, read-only and no-longer-executable memory
  raises an access violation of kind 8 at the page; writing read-only,
  read-execute and the exe's code section raises kind 1 and leaves the byte
  unchanged. It passed **1,000 repetitions** with debug DLLs, including the
  fault checks.
- Benchmark protocol smoke passed (100,000 validated queries). This is a
  protocol check, not a Wine/Proton comparison.
- The 10-minute `pe_parse` fuzz run with debug assertions completed
  **19,232,750 runs in 601 s** without a crash (`fuzz-pe_parse.log`).

## Benchmark workloads and the comparison runner (D99; checkpoint 7)

Base commit: `4c90df0` (RWX). Decided with the user: games are chosen when
minwine can run them, so target-set v1 leaves M8a closeout (D99).

- Eight new CRT-less workloads complete the pre-CRT set: `startup-entry`
  (host-timed), `file-open-read-close`, `heap-alloc-free`,
  `critical-section`, `critical-section-contention`, `srw-contention`,
  `event-ping-pong`, `qpc` and `seh-throw-catch`, beside `nt-query`. Each
  validates every operation; `printf` stays deferred to M8b. The manifest
  moves to schema 2 with a `timing` column.
- `cargo xtask bench` is now the sampled comparison: engines minwine, Wine
  and Proton (adapter command-line tested only, no Proton installed),
  rotating engine order, 5 warmups and 30 samples by default, thread-stamped
  entry and exit times without polling, strict output validation, and
  `metadata.txt`, `samples.tsv`, `summary.tsv` and `report.md` per run.
  `bench --smoke` remains CI's protocol check and covers all ten workloads.

### Validation and first comparison

- Host CI passed **456 tests**, including manifest schema 2, both result
  protocols, metric normalization, statistics, missing-sample refusal,
  ratios, engine order, engine command lines, fixtures, and timed launches
  (entry/exit stamps, failure, timeout, a descendant holding stdout open).
- Protocol smoke passed for all ten workloads under minwine.
- First full comparison, 5 warmups + 30 samples, minwine against the
  installed, **unpinned** Wine 11.20 with a warm persistent wineserver, on
  the Ryzen 7 9800X3D (log `target/m8a/checkpoint-7-bench/bench-full.log`;
  run directory listed there). Medians of `ns-per-op` (startup: `entry-ms`);
  ratio = Wine / minwine, above 1 means minwine is faster:

  | workload | minwine | Wine | ratio |
  |---|---:|---:|---:|
  | startup-entry (ms) | 2.18 | 3.84 | 1.76 |
  | nt-query | 148.6 | 2740.4 | 18.44 |
  | file-open-read-close | 4070.7 | 19886.5 | 4.89 |
  | heap-alloc-free | 40.0 | 42.2 | 1.05 |
  | critical-section | 8.57 | 8.22 | 0.96 |
  | critical-section-contention | 152.8 | 76.1 | 0.50 |
  | srw-contention | 34.9 | 99.4 | 2.85 |
  | event-ping-pong | 2787.1 | 2357.2 | 0.85 |
  | qpc | 83.95 | 56.34 | 0.67 |
  | seh-throw-catch | 1871.9 | 3201.1 | 1.71 |

  minwine loses `critical-section-contention` (2x), `qpc` (1.5x) and
  `event-ping-pong` (1.2x); `critical-section` is within 4%. These are
  open performance items, reported rather than relabelled. The engines are
  unpinned, so this is not yet the M8a comparison of record.

## API targets M10/M11 and the finished-milestone check (D100; checkpoint 8)

- `Target::parse` accepts `M0`..`M11` and refuses `M12`+, leading zeros and
  `M8a`/`M8b`. The core per-milestone table lists M0..M11, and the later
  tier has its own per-target table.
- `api-status --strict` refuses missing core-tier functions targeting a
  finished milestone. It found 20 left behind by M4, which are now moved
  explicitly (10 to M8, 10 to later); M4 has 0 missing. `api/STATUS.md`
  is regenerated; the M4/M8/later totals change by exactly those 20.
- New xtask tests cover target parsing over the ladder and the
  finished-milestone check (missing, moved, and stub cases).

## Closeout audit (plan §13 checklist)

Evidence: `target/m8a/closeout/` (command logs). Run on the working tree after
checkpoints 7 and 8.

- Host CI passed **458 tests** (fmt, clippy, lints/layering, manifest,
  API-set freshness, strict API status). Release CLI tests passed **28**.
- Guest lint, guest-program build, debug and release DLL builds and
  import/export checks passed. All **34 conformance cases** passed with
  both DLL profiles; no earlier golden changed in M8a except where a new
  case added its own.
- Stress: **1,000 repetitions each** of `k32_prodcons`, `k32_tlsthreads`
  and `k32_exitthreads` (3,000 executions, debug DLLs) passed. `k32_rwx`
  passed 1,000 repetitions in checkpoint 6. Both live ntsync differential
  tests ran without a skip.
- Fuzzing: `pe_parse` ran 10 minutes in checkpoint 6 without a crash; the
  parser has not changed since. `nt_decode` no longer compiled: the
  transport deletion (`5430a4a`) removed `NtRequest::CreateThread` but not
  the fuzz target's arm for it, and the hosted CI fuzz job is the only one
  that builds `fuzz/`. The stale arm is removed; the local `NtCreateThreadEx`
  decode it also covered is still fuzzed. Its 10-minute run with debug
  assertions then completed **105,711,196 runs in 601 s** without a crash
  (`fuzz-nt_decode.log`).
- Docs: README status, `docs/api-coverage.md` (logging thunks, M0..M11,
  the finished-milestone check), the bench README, CLAUDE.md commands and
  the plan reflect what landed. Source audit: the retired `--gateway`,
  `--unsandboxed` and `__guest` names appear only in rejection tests; no
  `ProcessVmMemory`, `process_vm_*` or Yama dependency remains. `Broker` in
  `docs/abi.md` is the `nt_types::Class` name, not the removed process.

| §13 item | state |
|---|---|
| D entries for architecture, memory/signals, prefix, RWX/flush | done: D90–D98 |
| D entries for benchmark protocol | done: D91, D99 |
| D entries for benchmark pins | done: D101 (wine-11.20, GE-Proton11-7) |
| target-set v1 | moved out of M8a by the user (D99) |
| one host process, no transport, options removed, NT layer renamed | done: D90, D93, D96 |
| guarded direct memory, fault recovery, negative tests | done: D92 |
| M2–M7 cases, thread/TLS/shutdown stress | done (this audit) |
| prefix, C:/Z:, symlinks, cwd, DLL search, fixtures | done: D97 |
| RWX allocation/protection, W+X images, flush | done: D98 |
| pre-CRT workloads with validated three-engine results, raw samples | done for minwine, Wine and pinned Proton (checkpoint 9) |
| pinned provenance and durable per-commit reports | done: D101 pins, comparison of record on `bench-results` |
| entry vs `main` and deferred `printf` labelled | done: D99 |
| M10/M11 API targets, current coverage reports | done: D100 |
| CI, help, README, ABI and plan docs current | done (this audit) |
| no CRT/GUI/graphics/child-process work in M8a | done |

## Engine pins and the bench-results branch (D101; checkpoint 9)

Decided with the user: Proton is GE-Proton, Wine a pinned 11.20 tarball;
results go to `bench-results`.

- `tests/bench/engines.txt` pins GE-Proton11-7 by URL, top-level directory
  and published SHA-512. `cargo xtask bench-engines` downloaded the 564 MB
  archive, verified it and its `version` file, and unpacked it; a second
  run reuses the verified directory.
- It also pins Kron4ek's vanilla `wine-11.20-amd64.tar.xz`, the oracle's
  version. Its SHA-256 matched the release's published digest, and the
  pinned SHA-512 was computed from that archive. `bench-engines` checks that
  `bin/wine --version` prints `wine-11.20`, and the run checks it again.
- `proton run` waited headless until the 10-minute timeout because its
  `steam.exe` bridge expects a Steam client. The adapter uses
  `proton runinprefix`, which ran every workload. Proton's prefix is created
  untimed, and a persistent wineserver keeps it warm, as for Wine.
- `bench` defaults to all three engines and to the pinned Wine and Proton; each
  engine's `pinned=` line and the report header say what is pinned.
- `cargo xtask bench-publish` commits clean, complete runs to the orphan
  `bench-results` branch (results, `index.tsv`, README), refusing dirty or
  incomplete runs and duplicates.
- New xtask tests (41 in total) cover pin parsing and refusal, unpacked
  identity checks, the Proton verb and server environment, run identity,
  and publishing twice into a scratch repository's orphan branch. A
  short 1 + 2 three-engine run passed; Proton's startup includes its
  Python launcher and protonfixes, about 300 ms here.

## Comparison of record (D101)

Commit `65028791038a`, host `cachyos-pc` (Ryzen 7 9800X3D), 5 warmups + 30
samples, minwine against the pinned wine-11.20 and GE-Proton11-7, both
with a warm persistent wineserver. Published to `bench-results` as run
`1793104541998157728-203753` (`index.tsv`); log
`target/m8a/bench-record.log`. Medians of `ns-per-op` (startup:
`entry-ms`); a ratio above 1 means minwine is faster:

| workload | minwine | Wine | Proton | Wine/minwine | Proton/minwine |
|---|---:|---:|---:|---:|---:|
| startup-entry (ms) | 2.30 | 44.11 | 286.31 | 19.22 | 124.77 |
| nt-query | 148.5 | 2629.4 | 2624.6 | 17.70 | 17.67 |
| file-open-read-close | 4062.8 | 19409.4 | 24995.2 | 4.78 | 6.15 |
| srw-contention | 34.5 | 99.5 | 101.8 | 2.88 | 2.95 |
| critical-section | 8.56 | 8.23 | 8.58 | 0.96 | 1.00 |
| heap-alloc-free | 40.0 | 33.5 | 39.9 | 0.84 | 1.00 |
| event-ping-pong | 2799.1 | 2381.5 | 2477.9 | 0.85 | 0.89 |
| qpc | 84.0 | 56.3 | 65.1 | 0.67 | 0.78 |
| critical-section-contention | 151.9 | 76.3 | 87.5 | 0.50 | 0.58 |
| seh-throw-catch | 1868.9 | 693.8 | 3218.9 | 0.37 | 1.72 |

- minwine is faster at process start, the trivial NT call, file
  open/read/close and SRW contention against both engines, the M8b exit's
  two required wins included.
- It loses `critical-section-contention` (about 2x), `qpc` (1.2 to 1.5x),
  `event-ping-pong`, `heap-alloc-free` against Wine, and `seh-throw-catch`
  against vanilla Wine (2.7x). These are open performance items, reported
  as measured.
- **The Wine build matters.** The installed CachyOS `wine 11.20-1.1`
  (checkpoint 7) and the pinned vanilla 11.20 differ well beyond noise:
  startup 3.84 vs 44.11 ms, SEH 3201 vs 694 ns, heap 42.2 vs 33.5 ns. The
  vanilla build's SEH matches neither the distribution build nor Proton,
  and its startup is 11x the distribution build's. The cause is not
  investigated yet. Only the pinned numbers count as results.

## Still required

Nothing for M8a. Target-set v1 is no longer an M8a item (D99); the losing
workloads above are performance work for later checkpoints.

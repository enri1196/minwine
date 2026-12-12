# D99. Common benchmark workloads, the comparison runner, and target-set timing (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** D811, D819, D821, D827, D829, D830
- **Superseded by:** —

Extends D91. Decided with the user on 2026-10-27: finish M8a on Windows
APIs, conformance and performance; choose games only when minwine can run
them.

- **Workloads** (`tests/bench/manifest.txt`, schema 2). Each is a CRT-less
  guest program importing only standard ntdll/kernel32 exports. The same
  byte-identical exe runs under every engine. A new `timing` column says
  who measures:
  - `guest`: the program times a fixed batch with `QueryPerformanceCounter`,
    validates every operation's result and prints the protocol 1 line,
    whose checksum must equal the operation count. Batches include loop and
    validation overhead. `nt-query` (100,000 `NtQueryInformationProcess`
    calls), `file-open-read-close` (20,000 cycles on a 4096-byte fixture
    the runner writes, every read compared with the pattern),
    `heap-alloc-free` (200,000 alloc/free pairs on the process heap in
    batches of 64 over six size classes), `critical-section` (2,000,000
    uncontended enter/leave), `critical-section-contention` and
    `srw-contention` (four threads, parked before timing, 1,000,000
    exclusive acquisitions in total), `event-ping-pong` (20,000 round trips
    through two auto-reset events), `qpc` (1,000,000 calls, checked
    monotonic) and `seh-throw-catch` (20,000 `RaiseException` caught by
    `__except` one frame up).
  - `host`: `startup-entry` writes `MWBENCH 1 startup-entry entry` at its
    CRT-less entry point and exits. The runner measures launch to the first
    stdout byte (`entry-ms`) and launch to exit (`lifetime-ms`). It is
    labelled entry, not CRT `main`; `printf` stays deferred to M8b.
- **Runner.** `cargo xtask bench [--engines minwine,wine,proton] [--wine
  PATH] [--proton PATH] [--warmups N] [--samples N] [workload...]` builds
  the release CLI, release guest DLLs and the guest programs, then runs
  `warmups + samples` rounds (default 5 + 30). Each round launches every
  workload once per engine, in an engine order rotated per round. Launches
  are fresh processes. stdout goes to a pipe drained by a thread that
  timestamps the first byte; another thread blocks in `wait` and
  timestamps the exit, so nothing is polled. Every launch has a timeout
  (60 s, 600 s for an engine's first launch). A descendant that keeps
  stdout open after the exit is an error. stdout is validated strictly
  for every engine; stderr only for minwine (Wine and Proton write their
  own diagnostics there). Any failed launch or invalid output ends the run
  with its logs and no summary: a failure is never a fast result.
- **Engines.** minwine: `minwine run` with a run-owned prefix, the build's
  `--system32` and a `--work-dir` holding the fixtures. Wine: a run-owned
  `WINEPREFIX`, the oracle's environment (no display, `WINEDEBUG=-all`, no
  Gecko/Mono, `C.UTF-8`, UTC). A persistent `wineserver -p` is started
  before `wineboot -i` and before timing, so every Wine sample sees a warm
  server; it is stopped at the end. Proton: its `proton run` script with
  run-owned `STEAM_COMPAT_DATA_PATH` and a stand-in
  `STEAM_COMPAT_CLIENT_INSTALL_PATH`, no Steam; its first (warmup) launch
  creates the prefix. The Proton adapter is tested only as a command line
  until a Proton build is pinned.
- **Statistics and output.** Metrics: `ns-per-op` (guest batch), `entry-ms`
  and `lifetime-ms`. Per workload, metric and engine over the measured
  samples: median, quartiles (linear interpolation), IQR, unscaled MAD,
  p95, min, max, and the engine's median over minwine's (above 1, minwine
  is faster). A run writes `target/bench/<commit>[-dirty]/<host>/<run>/`:
  `metadata.txt` (revision and dirty state, host, CPU, toolchain, CLI,
  DLL, workload and fixture hashes, each engine's resolved program, hash,
  version, environment and server mode, governor/EPP/boost, load,
  `/dev/ntsync`, warmups, samples, order and timeouts), `samples.tsv` (every
  value, warmups marked), `summary.tsv`, `report.md`, and every launch's
  command, stdout, stderr and status. Nothing machine-wide is changed.
- **Not decided yet.** The Wine and Proton pins (until then reports say
  `pinned=no`), the durable per-commit results store, and regression
  thresholds. There is no performance gate until a noise baseline exists
  on a controlled host. CI keeps running `bench --smoke`, a protocol check
  of every ready workload under minwine.
- **Target set.** The list is chosen with the user tier by tier, once
  minwine can run that tier: `console` from the M8b corpus, `win32` before
  M9's exit, `d3d11`/`d3d12`/`vulkan` in M10. `tests/targets/manifest.txt`,
  its runner and the Proton baselines are created with the first tier that
  needs them. M8a no longer requires target-set v1. This replaces the
  "chosen before M8a ends" rule of plan §5.2 and plan step 8 of D89's
  M8a work.

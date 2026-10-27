# Common benchmark workloads (M8a, D91, D99, D101)

These are the Windows workloads every engine runs, byte-identical: minwine,
Wine and Proton. They are not the application target set (plan §5.2, D99).

```sh
cargo xtask bench --check       # manifest validation, no guest toolchain needed
cargo xtask bench --smoke       # every ready workload once under minwine (CI)
cargo xtask bench-engines       # download and verify the pinned GE-Proton (once)
cargo xtask bench               # minwine, Wine and Proton, 5 warmups + 30 samples
cargo xtask bench --engines minwine,wine --samples 10 nt-query qpc   # a subset
cargo xtask bench-publish       # commit HEAD's newest clean run to bench-results
```

`bench` builds the release CLI, release guest DLLs and the guest programs
itself, so `target/guest/system32` holds release DLLs afterwards.

- **Proton** is the pinned GE-Proton from `engines.txt`, unpacked by
  `bench-engines` into `target/bench/engines/`. It runs through
  `proton runinprefix`, without Steam or its `steam.exe` bridge (D101).
  `--proton` (or `$PROTON`) picks another `proton` script, reported as
  unpinned unless it is the pinned one.
- **Wine** is the installed `wine` on PATH (D102): the CachyOS znver4 build.
  It is not pinned. `--wine` (or `$WINE`) picks another `wine`. The run
  records the owning pacman package (name, version, repository,
  architecture) and the hashes of its main files in `metadata.txt`, and the
  report labels it a znver4 build.

Both get a run-owned prefix and a warm persistent `wineserver`.

## Manifest schema 2

Five whitespace-separated columns, with blank lines and `#` comments allowed:

```text
id state timing exe operations
```

- `id`: unique lower-case ASCII letters, digits and single internal hyphens.
- `state`: `ready`, `pending` or `deferred`.
- `timing`: `guest` (the program times its own batch) or `host` (the runner
  times the launch); `-` unless ready.
- `exe`: a base `.exe` filename for `ready`; `-` otherwise.
- `operations`: the batch size for `guest`, `1` for `host`, `0` otherwise.
  Zero is a placeholder for **no result**, never a zero timing.

`printf` stays `deferred` through M8a. Before changing a ready workload,
version its id or protocol so comparisons stay like-for-like.

## Result protocol 1

A `guest` workload exits 0 and writes exactly one ASCII line:

```text
MWBENCH 1 nt-query operations=100000 ticks=N frequency=F checksum=100000
```

The checksum counts operations whose result the program checked and must
equal the operation count. Ticks and frequency come from the engine's
`QueryPerformanceCounter`. A `host` workload writes exactly
`MWBENCH 1 <id> entry` at its entry point. Unsupported imports, a guest
failure or any other output fail the run instead of producing a timing.
Imports must be standard Windows exports, never `Minwine*`.

| workload | what one operation is |
|---|---|
| `startup-entry` | a launch: `entry-ms` to the entry point's first output, `lifetime-ms` to exit |
| `nt-query` | `NtQueryInformationProcess(ProcessBasicInformation)`, checked |
| `file-open-read-close` | open, read and close a 4096-byte fixture, contents checked |
| `heap-alloc-free` | one `HeapAlloc`/`HeapFree` pair, batches of 64 over six sizes |
| `critical-section` | uncontended enter/leave around a counter |
| `critical-section-contention` | one acquisition among four contending threads |
| `srw-contention` | one exclusive SRW acquisition among four threads |
| `event-ping-pong` | one round trip between two threads through two events |
| `qpc` | one `QueryPerformanceCounter`, checked monotonic |
| `seh-throw-catch` | `RaiseException` caught by `__except` one frame up |

## Runs and reports

Each round launches every workload once per engine, in an order rotated per
round; warmup rounds are recorded but excluded from statistics. Wine and
Proton get a persistent `wineserver` started before timing (a warm server,
recorded). Any failed launch or invalid output ends the run without a
summary.

A run directory `target/bench/<commit>[-dirty]/<host>/<run>/` holds
`metadata.txt`, `samples.tsv` (every value), `summary.tsv` (median,
quartiles, IQR, MAD, p95, min, max and the ratio to minwine; above 1, minwine
is faster), `report.md` and every launch's command, stdout, stderr and
status.

## The results store

`cargo xtask bench-publish [RUN]` copies a complete run of a clean commit
(default: HEAD's newest on this host), without its launch logs, to
`results/<commit>/<host>/<run>/` on the orphan branch `bench-results`, adds
a line to its `index.tsv` and commits it there through a worktree at
`target/bench-results`. A run of a tree with tracked changes is refused;
untracked files do not count (nor appear in `metadata.txt`). Pushing the
branch is a separate, manual step. There are no regression gates until a
noise baseline exists on a controlled host (D99, D101).

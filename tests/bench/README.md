# Common benchmark workloads (M8a, D91, D99)

These are the Windows workloads every engine runs, byte-identical: minwine,
Wine and Proton. They are not the application target set (plan §5.2, D99).

```sh
cargo xtask bench --check       # manifest validation, no guest toolchain needed
cargo xtask bench --smoke       # every ready workload once under minwine (CI)
cargo xtask bench               # minwine and Wine, 5 warmups + 30 samples
cargo xtask bench --engines minwine,wine,proton --proton ~/proton/proton
cargo xtask bench --samples 10 nt-query qpc   # a subset
```

`bench` builds the release CLI, release guest DLLs and the guest programs
itself, so `target/guest/system32` holds release DLLs afterwards. `--wine`
(or `$WINE`) selects the `wine` binary, default `wine` on PATH; `--proton`
(or `$PROTON`) the `proton` script. The engines are **not pinned yet**:
reports say `pinned=no` and record each engine's resolved path, hash and
version instead.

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
round; warmup rounds are recorded but excluded from statistics. Wine gets a
persistent `wineserver` started before timing (a warm server, recorded).
Any failed launch or invalid output ends the run without a summary.

A run directory `target/bench/<commit>[-dirty]/<host>/<run>/` holds
`metadata.txt`, `samples.tsv` (every value), `summary.tsv` (median,
quartiles, IQR, MAD, p95, min, max and the ratio to minwine; above 1, minwine
is faster), `report.md` and every launch's command, stdout, stderr and
status. Local runs are not yet the durable per-commit store, and there are
no regression gates until a noise baseline exists on a controlled host
(D99).

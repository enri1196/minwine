# Common benchmark scaffold (M8a, D91)

This manifest is not the application target set and is not a completed
Wine/Proton comparison. Pin/launcher decisions, the remaining workloads,
statistical reporting and durable per-commit comparisons are still required.

```sh
cargo xtask bench --check       # manifest validation, no guest toolchain needed
cargo xtask guest-progs         # builds the common PE workloads too
cargo xtask bench --smoke       # release CLI, ready workloads, both legacy gateways
cargo xtask bench               # historical D68 ring/inproc microbenchmark only
```

The transitional `--gateway inproc|ring|both` flag applies to historical runs
and smoke only. It disappears with the ring; it is not a new runtime mode.
Wine/Proton engines are not implemented or silently substituted by smoke.

## Manifest schema 1

Four whitespace-separated columns, with blank lines and `#` comments allowed:

```text
id state exe operations
```

- `id`: unique lower-case ASCII letters, digits and single internal hyphens.
- `state`: `ready`, `pending` or `deferred`.
- `exe`: a base `.exe` filename for `ready`; `-` otherwise. No directory
  components, shell text or launch arguments are allowed.
- `operations`: positive integer for `ready`; `0` otherwise. Zero is a
  placeholder for **no result**, never a zero timing or passing workload.

`printf` stays `deferred` through M8a. `startup-entry` measures CRT-less entry;
true CRT `main` startup is separate M8b work. Before changing a ready workload,
version its id/protocol when necessary to keep comparisons like-for-like.

## Result protocol 1

A ready guest exits 0 and writes exactly one ASCII line:

```text
MWBENCH 1 nt-query operations=100000 ticks=N frequency=F checksum=100000
```

The runner requires the declared id, operation count and completed-work
checksum, positive integer ticks/frequency, no additional stdout, and no guest
stderr. Host diagnostics are retained separately and are not guest stderr.
Unsupported imports, guest failure or bad output fail smoke, not produce a
timing. Imported APIs must be standard Windows exports, never `Minwine*`.

`nt-query` checks status, returned length, PEB and process id on every query.
Its batch duration includes validation and loop overhead, not just dispatch.
Its QPC frequency comes from the engine, not an assumed 10 MHz value.

## Smoke artifacts

Each invocation creates a unique `target/bench/smoke/<time>-<pid>/` directory.
It keeps revision/dirty state, host/toolchain information, launch commands,
SHA-256 hashes, stdout, stderr and statuses. Sample launches have a 60-second
timeout and file-backed output, avoiding pipe backpressure. Only freshly
created runner directories are used; no user prefix is initialized or cleaned.

These are local protocol-smoke artifacts. They are **not** the durable
per-commit benchmark results store required for M8a closeout. There are no
warmup/repetition statistics, performance gates or engine ratios yet.

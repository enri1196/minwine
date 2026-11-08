# D91. M8a benchmark scaffold and common-workload protocol (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

Benchmark orchestration moves to `xtask/src/bench.rs`. Until the transport
checkpoint, plain `cargo xtask bench` retains the D68 historical benchmark,
explicitly labelled as such; it is not a Wine/Proton comparison.

`tests/bench/manifest.txt` declares stable workload ids and separates `ready`,
`pending` and `deferred` workloads. A ready workload has a guest executable
and a positive operation count. `printf` is deferred until M8b, not a zero
timing. `bench --check` validates the manifest without requiring guest tools.
`bench --smoke` runs ready workloads under minwine, validates their standard
Windows imports, exit status and strict `MWBENCH 1` result records, and keeps
stdout/stderr, commands, binary hashes and host/revision metadata. It uses
release CLI builds and runner-owned directories, with a bounded launch.
Smoke results are protocol/correctness evidence, not statistical comparisons.

The first common workload batches `NtQueryInformationProcess` for the current
process's basic information, checking the returned PEB and process id against
the TEB on every iteration. Timings include these checks. It uses only Windows
NT exports, not minwine-private calls; the same immutable PE artifact can run
under all three engines. The record carries operation count, elapsed QPC
ticks, frequency and a completed-work checksum. Zero/invalid durations,
wrong work counts, extra output and malformed records fail validation.

This does not select or approve Wine/Proton pins, launch/server lifecycle,
statistical defaults or regression thresholds. Those decisions and real
three-engine results remain M8a requirements. Target-set approval is separate
and also remains open; no target results are inferred from benchmark smoke.

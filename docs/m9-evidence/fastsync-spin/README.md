# D422 evidence: a guest spin before blocking waits on fast objects

Recorded 2026-11-23 on the same 4-vCPU cloud VM as D421's evidence (KVM,
Intel Xeon @ 2.10GHz, kernel 6.18.44); noisy, not the reference PC.

## Benchmarks: ns per operation, medians (IQR) of 25 interleaved rounds

Every sample is in `bench-interleaved-25.json`. `D421` is the base of this
branch; `item1` is D421's host with this branch's guest DLLs (the spin
only); `item3` is a host with alerts found by sharded lookup and D421's guest
DLLs (the lookup only); `both` is the spin and the lookup. The lookup was
dropped (D422), so the change as merged is `item1`. All guest DLLs are release builds.

| workload | master | D421 | item1 | item3 | both |
|---|---:|---:|---:|---:|---:|
| event-ping-pong | 12033.7 (4820.0) | 7636.5 (2237.0) | 756.1 (176.4) | 6313.0 (3323.7) | 879.6 (155.8) |
| threadpool-work | 703.5 (1052.2) | 731.5 (611.8) | 879.2 (855.6) | 639.2 (601.7) | 1038.5 (954.3) |
| wait-multiple | 637.4 (102.8) | 62.9 (13.4) | 64.2 (14.4) | 70.7 (15.0) | 63.9 (12.8) |
| critical-section-contention | 282.1 (45.9) | 280.6 (49.3) | 273.9 (40.7) | 284.4 (35.4) | 266.2 (53.5) |
| srw-contention | 143.3 (42.5) | 133.2 (26.0) | 119.7 (25.8) | 121.2 (29.5) | 130.4 (38.3) |
| nt-query | 302.6 (95.5) | 305.2 (114.6) | 300.8 (126.5) | 291.9 (100.0) | 292.4 (83.8) |


`threadpool-work` does not reach kernelbase's waits (its pool waits through
`RtlWaitOnAddress`), so its row is the VM's spread.

## The model checker

`model-spinning.txt`: `cargo test --release -p nt-layer --lib model_spinning
-- --nocapture`; every interleaving of a blocking wait that scans its words
again before the gateway, against sets, releases, polls, timeouts, a
wait-all and a second spinning waiter: all linearizable, no lost wake-up.

## Conformance

`cargo xtask conformance --repeat 20 m9_fastsync_races m9_wait_races
k32_prodcons ntdll_sync k32_locks k32_pool k32_threads`: all ok (20 runs
each).

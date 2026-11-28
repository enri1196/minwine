# D421 evidence: the guest-side fast path for events and semaphores

Recorded 2026-11-23 on a 4-vCPU cloud VM (KVM, Intel Xeon @ 2.10GHz, kernel
6.18.44, no `/dev/ntsync`). Not the reference PC: the timings are noisy (the
`nt-query` control moves by up to 30% between identical configurations) and
only differences far outside the IQR mean anything here. Base: master
7a1d8e2. SDL3 3.4.20 was built from the upstream release tarball
(`SDL3-3.4.20.tar.gz`), not the pinned GitHub archive, which this
environment could not fetch; SDL plays no part in these workloads.

## Benchmarks: ns per operation, medians (IQR) of 25 interleaved rounds

Each round runs every configuration once, in rotated order
(`bench-interleaved-25.json` has every sample). `step2` is the new host with
master's guest DLLs: the engine on the word, no guest CAS (the design's step
2, measured alone as the review asked). `off` is `MINWINE_FAST_SYNC=0`.

| workload | master median (IQR) | step2 median (IQR) | off median (IQR) | on median (IQR) |
|---|---:|---:|---:|---:|
| wait-multiple | 690.4 (148.9) | 819.8 (134.4) | 701.6 (227.4) | 64.3 (13.0) |
| event-ping-pong | 12750.9 (2605.2) | 12453.4 (2802.8) | 11619.5 (4297.7) | 7875.0 (1635.7) |
| threadpool-work | 944.6 (1079.6) | 686.8 (258.0) | 748.6 (658.5) | 636.5 (338.6) |
| critical-section-contention | 288.0 (38.3) | 299.6 (32.4) | 284.4 (43.6) | 279.0 (44.7) |
| srw-contention | 123.8 (40.1) | 131.1 (26.8) | 135.0 (33.4) | 133.0 (28.0) |
| nt-query | 299.0 (108.5) | 288.3 (79.2) | 394.0 (133.5) | 302.0 (118.1) |

The release-store experiment (`bench-release-store-experiment-20.json`, 20
rounds): writing the word back with a release store instead of a sequentially
consistent one.

| workload | step2-seqcst median (IQR) | step2-release median (IQR) | on-seqcst median (IQR) | on-release median (IQR) |
|---|---:|---:|---:|---:|
| wait-multiple | 916.6 (221.5) | 790.0 (303.6) | 69.8 (16.7) | 74.3 (18.7) |
| event-ping-pong | 13350.8 (3620.4) | 13067.5 (4630.3) | 8110.3 (3273.0) | 8423.4 (2545.1) |
| nt-query | 362.4 (108.5) | 376.3 (135.9) | 334.6 (126.3) | 386.0 (130.9) |

Within the spread: left out (D421).

## Race validation

| what | file | result |
|---|---|---|
| exhaustive interleavings, 18 scenarios (the CI set) | `validation-20x.txt` | 787,041 interleavings, all linearizable, no lost wake-up; 68 needed the relaxed wait-any index (the two scenarios built to show it) |
| exhaustive interleavings, 3 larger scenarios (`--include-ignored`) | `model-larger.txt` | 116,475,767 interleavings, all linearizable; 17,879 needed the relaxed wait-any index |
| differential against the engine without the fast path | `validation-20x.txt`, `stress-200x.txt` | 40,000 seeds of 120 random operations: every result, state and queued waiter equal |
| stress, real threads on the real engine and arena (200x) | `stress-200x.txt` | 4,000,000 ping-pong round trips, 12,000,000 semaphore units, 4,000,000 event tokens, 2,000,000 wait-all event tokens and 4,000,000 wait-any sets: no lost wake-up, every token taken once |
| the NT layer's 442 unit tests with every event and semaphore on the arena | (`cargo test -p nt-layer`) | all pass, with the debug check that no fast object is read unpinned |
| `cargo test --workspace` | | 1,490 passed, 0 failed |
| `m9_fastsync_races` and `m9_wait_races` under minwine | `conformance.txt` | 50 runs each, all ok; `m9_fastsync_races` also passes on master and with the fast path off |

The relaxed wait-any index: a wait-any scans its objects in order, so when one
thread's set of an earlier object completes before another set of a later
object, both during the scan, the scan may take the later one. The strict
check (the lowest signalled index at some linearization point) finds exactly
those interleavings; the relaxed check (the index is a signalled object the
wait took) holds in all of them (D421).

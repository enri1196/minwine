# Address-wait wakers and the arena alert words (D425)

Reference PC: AMD Ryzen 7 9800X3D (8 cores, 16 threads), bare metal,
`performance` governor, 2026-11-23. Each file is the unedited output of an
interleaved run: every round runs each workload once per build, the builds
in rotated order, three warm-up rounds first. `ns` is nanoseconds per
operation from the program's own `MWBENCH` line.

| file | builds | rounds |
|---|---|---:|
| `bench-before-after-d423-50.json` | `before12` = 8ab33c5 (master before #12), `after12` = 04e5c48 (after #12), `master` = 32b4f80 (after #13) | 50 |
| `bench-d423-halves-40.json` | 32b4f80's tree with ntdll built four ways: `m0` as merged, `nowaker` without the waker's attempt, `nowaiter` without `take_alert`, `neither` | 40 |
| `bench-cas-first-40.json` | `m0`, `nowaker`, and `casfirst`: the waker's attempt starting with a CAS on the guessed word | 40 |
| `bench-d425-40.json` | `before12` = 8ab33c5, `master` = 32b4f80, `d425` = this change on 32b4f80 | 40 |

Medians (IQR), `threadpool-work`:

| run | | | | |
|---|---:|---:|---:|---:|
| before/after D423 | before12 509 (10) | after12 531 (11) | master 519 (6) | |
| halves | m0 519 (7) | nowaker 505 (10) | nowaiter 523 (13) | neither 510 (19) |
| CAS first | m0 518 (12) | casfirst 518 (10) | nowaker 502 (11) | |
| D425 | before12 507 (14) | master 520 (9) | d425 507 (10) | |

`srw-contention` (27–28) and `critical-section-contention` (32–34) stayed
within their spread in every run; `event-ping-pong` 126–128 in the last.

Alert counts: a temporary counter in the runtime's `ThreadInfo::alert`
(not committed), five runs of `bench_threadpool.exe` per build, printed
every 5,000 alerts. With the waker's attempt (`m0`): 35,000 alerts reached
the runtime, all for a sleeping thread. Without it (`nowaker`): 35,000, of
which 34,539–34,661 for a sleeping thread.

`perf stat -e cycles:u,instructions:u` of one `bench_threadpool.exe` run,
three runs each: before #12 431–445 M cycles and 166–175 M instructions;
after #12 463–471 M cycles and 180–189 M instructions.

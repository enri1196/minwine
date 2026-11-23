# D423 evidence: thread alerts on arena words (and the pool queue left out)

Recorded 2026-11-23 on the 4-vCPU cloud VM of D421's evidence (KVM, Intel
Xeon @ 2.10GHz, kernel 6.18.44); noisy, not the reference PC.

## Interleaved: ns per operation, medians (IQR) of 25 rounds

`bench-interleaved-25.json` has every sample. `D422` is PR #11's build;
`item4` adds the alert words (D423); `items45` adds the lock-free pool
queue, measured and left out (D423). Release guest DLLs throughout.

| workload | D422 | item4 | items45 |
|---|---:|---:|---:|
| threadpool-work | 869.6 (783.0) | 778.9 (451.1) | 819.5 (472.3) |
| srw-contention | 127.0 (22.8) | 129.3 (25.3) | 123.4 (16.8) |
| critical-section-contention | 273.9 (61.1) | 292.6 (41.4) | 280.2 (64.1) |
| event-ping-pong | 828.4 (216.5) | 792.7 (239.9) | 872.7 (302.4) |
| wait-multiple | 69.2 (16.7) | 67.6 (13.8) | 64.6 (16.1) |
| nt-query | 288.4 (94.7) | 289.9 (96.3) | 299.5 (104.4) |

Nothing moved beyond its spread.

## threadpool-work: host threads at the peak / ns per operation, one run each

- D422's pool: 10/676, 15/465, 17/1122, 20/1018, 25/739, 27/552, 38/1077,
  42/1068.
- The lock-free queue: 13/318, 17/928, 36/1071, 44/1716, 49/889, 59/1347,
  61/2461, 192/3202: posts that find no idle worker start one each, and
  without the pool's lock they find none more often.
- The lock-free queue with workers capped at the processor count (a
  throwaway experiment): 7 host threads every run, 628 to 1133. The thread
  count is not what costs: the time goes to putting to sleep and waking the
  workers that drain the queue faster than one thread fills it.

## Tests

- `cargo test -p nt-types`, `-p nt-layer`, `-p runtime`: 18, 478 and 198
  passed. The runtime's include waits and alerts on the word (pending,
  sleeping, timed out, an index another thread holds) and a 20,000-round
  alert ping-pong that mixes the guest and host paths.
- `cargo xtask conformance --repeat 20` of `k32_pool`, `m6_selfcheck`,
  `m9_actctx`, `m9_timer`, `m9_timerqueue`, `m9_tpio`, `m9_tpio_callbacks`,
  `m9_tpio_teardown`, `m9_fastsync_races`, `m9_wait_races` and `k32_locks`:
  all ok.
- `m9_pool_races` (new): ok on 20 runs with the alert words, 3 on the pool
  before them, and 100 with the queue that was left out.

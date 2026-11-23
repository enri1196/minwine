# D424 evidence: idle pool workers sleep; the linger is measured in time

Recorded 2026-11-23 on the 4-vCPU cloud VM of D421's evidence (KVM, Intel
Xeon @ 2.10GHz, kernel 6.18.44); noisy, not the reference PC. Base: PR
#12's build (D423), whose pool is master's.

## The bug

A program that posts one work item and then sleeps two seconds: CPU time
of the process (`time`'s `user`), one run each.

| build | user |
|---|---:|
| master 7a1d8e2 | 1.991 s |
| PR #12 | 2.002 s |
| this change, linger 20 µs / 100 µs / 500 µs / 2 ms | 0.014 / 0.009 / 0.008 / 0.008 s |

`m9_pool_races`' new `idle` family (CPU time over an idle half second, at
most 250 ms): master 457 ms (fail), PR #12 496 ms (fail), this change ok
(20 runs).

## Linger lengths before the fix

`bench-linger-before-fix-20.json` (20 interleaved rounds, ns per operation,
median (IQR)): the 256-spin linger and time-based 20 µs, 100 µs, 500 µs and
2 ms, still re-polling for good. `threadpool-work` 693.1 (574.0), 771.3
(634.9), 811.8 (812.9), 783.0 (638.3), 840.3 (935.0): no length helps.

## After the fix

`bench-fix-linger-20.json`: the worker sleeps after one poll, whatever
ended it. `threadpool-work`: PR #12 862.2 (778.6); 20 µs 1644.9 (590.0),
100 µs 1615.8 (410.0), 500 µs 1548.0 (471.4), 2 ms 1913.0 (584.4).

`bench-fix-refined-20.json`: only a poll that ran out (saw no work) counts,
so a worker that saw work another took may poll again. `threadpool-work`:
PR #12 869.5 (804.9); first fix at 20 µs 1746.2 (472.3); refined 20 µs
1635.6 (701.8); refined 500 µs **1432.2 (699.1)** (kept).

In every table `srw-contention`, `critical-section-contention`,
`event-ping-pong` and `nt-query` stay within their spread.

## Conformance

`cargo xtask conformance --repeat 20` of `m9_pool_races` (with `idle`),
`k32_pool`, `m9_tpio`, `m9_tpio_callbacks`, `m9_tpio_teardown`,
`m9_timerqueue`, `m9_timer` and `m6_selfcheck`: all ok.

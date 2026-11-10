# D248. M9 Task 07: NtTestAlert returns STATUS_SUCCESS after delivering APCs (amends D246)

- **Status:** active
- **Recorded:** 2026-11-10
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

`NtTestAlert` that finds no alert pending runs the calling thread's queued
user APCs, as before, and then returns `STATUS_SUCCESS` (0), not
`STATUS_USER_APC` (`0xC0`). This replaces the second step of D246's
`NtTestAlert` order and its first "choice where the documentation is silent".
Everything else in D246 stays: a pending alert is taken and the call returns
`STATUS_ALERTED` (`0x101`) with the APCs still queued for the next call, and
with neither pending the call returns `STATUS_SUCCESS`.

**The reason: a native Windows run.** The `m9_apc` fixture, built from the
clean tree at `f611cd0`, ran on Windows 10 Enterprise Evaluation 26H2, build
10.0.26300.9457, on 2026-11-10 (the r2 run,
`docs/m9-evidence/task07-r2-windows/m9_apc-stdout.txt`). Two checks failed, and
only those two:

- `alert apcs`: with one APC queued by `QueueUserAPC` and no alert pending,
  `NtTestAlert` ran the APC (`runs=1 seen_data=9`) and returned 0.
- `alert then the apc`: after the call that consumed the alert, `NtTestAlert`
  ran the APC still pending (`runs=2 seen_data=10`) and returned 0.

The same run passed `alert nothing pending` (0), `alert test` (`0x101`),
`alert consumed` (0) and `alert both` (`0x101` with the APC not yet run), so
the alert-first order of D246 is confirmed natively. D246 had taken
`STATUS_USER_APC` as a choice, said NtDoc gave `STATUS_SUCCESS`, and said a
later entry would change it if Windows returned `STATUS_SUCCESS`. A native
observation wins over our own contract (D244).

**Consequences.** `Runtime::test_alert` (`crates/runtime/src/apc.rs`) returns
`STATUS_SUCCESS` whether or not it ran APCs; an APC that ends the thread or the
process still ends the call. The `m9_apc` fixture now expects 0 for `alert
apcs` and `alert then the apc`, with the same `runs` and `seen_data` checks.
`docs/abi.md` call 86 says so.

**Not changed.** Alertable waits and the alertable `NtDelayExecution` still
return `STATUS_USER_APC` after delivering APCs, which kernelbase reports as
`WAIT_IO_COMPLETION` (D245, D247); Microsoft documents that status for a wait
a user APC ended. Only `NtTestAlert` changes.

**Rules out.** Returning `STATUS_USER_APC` from `NtTestAlert`; giving
`NtTestAlert` and alertable waits one shared delivery status.

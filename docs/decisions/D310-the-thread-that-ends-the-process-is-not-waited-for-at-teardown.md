# D310. The thread that ends the process is not waited for at teardown

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The guest main thread leaves the runtime's thread table as soon
as its run ends, before it records the process end. Spawned threads already
did this in `thread_main`. The owner's `WorkersDetached` step (D232) therefore
parks only threads that can still run guest code. It no longer waits for the
host thread that ended the process. That thread is past its last guest call
and only returns.

## Why

`run_prepared` ends the platform owner's loop and then calls
`ThreadTable::park_others(0)`. This waits up to `PARK_WAIT` (100 ms, D72,
D75) until every thread in the table is parked or in a broker call. The
main thread was still in the table, in state `RUNNING`, because it runs host
Rust code in `process_exit`. The park signal only flags host code, so the
thread never parks. Every process whose main thread ended it waited the full
100 ms. That is almost every process: `ExitProcess` from the entry point, or
the entry point returning. In `cargo xtask bench`, `startup-entry` measured
`entry-ms` 2.2 and `lifetime-ms` 103.3, where Wine measured 3.6 and 3.7. Every
other workload's lifetime had the same 100 ms floor. Launchers and games that
start helper processes paid it once per process.

## Consequences

- Teardown guarantees are unchanged. The thread that leaves the table has left
  guest code through the gate's `Exit` path, or never reached it. After that it
  only records the end and drops host state. It writes no guest memory, so the
  rule that no guest write follows a committed shutdown (D67, D72) still holds.
  Pending requests still retire as D255 says: the reactor and the broker are
  not touched.
- Threads that may still run guest code are parked as before, with the same
  100 ms bound. A thread that is really running guest code at exit still pays
  that bound. That is the D72 behaviour.
- A host panic on the main thread (`host_thread`) still leaves it in the table,
  so that path may take up to 100 ms. It is an error path, and a panic must not
  be hidden or rushed.

## Rules out

Shortening `PARK_WAIT` or polling faster to hide the wait. The delay came from
waiting for a thread that could never park, not from how long a real park
takes.

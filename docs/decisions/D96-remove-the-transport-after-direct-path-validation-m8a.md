# D96. Remove the transport after direct-path validation (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

D93–D95's validated startup, terminal-status and blocked-I/O checkpoints allow
removing the migration path. `minwine run app.exe` now runs directly in one
host process, with host threads for guest threads and one shared NT gateway.
Remove ring mappings/workers/counters, fork/exec bootstrap, pidfd/parent-death
orchestration, remote `ProcessVmMemory`/`process_vm_*`, slot allocation and the
slot gateway factory. Generic futex, park, signal and thread support stay.

`__guest`, `--gateway` and `--unsandboxed` are removed. Before the executable,
retired options produce clear usage errors; arguments after it remain guest
arguments. Ordinary runs have no sandbox warning. `--status-fd` applies to the
sole run path with D94's framing and ownership unchanged. The launcher must
use host wait status for external signal deaths; there is no broker to turn a
SIGTERM into a synthetic Unix code. Abrupt faults/signals/panics can leave the
current temporary work directory behind because process exit runs no cleanup;
persistent prefixes are the next separate namespace checkpoint.

Private setup syscall numbers 39, 60 and 61 are retired, never reused; raw
calls return STATUS_NOT_IMPLEMENTED. PEB publication, thread registration,
rollback and suspended start gates use only typed host APIs. `MinwineLog` and
fail-visible import thunks remain useful runtime facilities. Public NT syscall
numbers, decoding, guarded copies and output/orphan handling are preserved.

Conformance/CI and benchmark smoke use the default runtime without a transport
selector. Plain `cargo xtask bench` now runs common protocol smoke, as does
`--smoke`; the D68 transport runner/workload are removed. D68's recorded
measurements remain history, not new Wine/Proton comparisons. Delete only
transport-specific corruption/orphan/broker-death tests; retain generic crash,
argument, full-status, thread, TLS, cancellation and shutdown coverage.
M8a remains incomplete after this checkpoint.

The final source audit also removes the pool's ring-derived 128-worker clamp.
Pools honor their configured maximum; minimum-worker startup returns
STATUS_INSUFFICIENT_RESOURCES if host spawning fails instead of retrying
forever. The default maximum remains 500.

Deletion stress exposed an existing shutdown race: a heap worker can be
parked inside an address-wait bucket while waking a waiter, leaving that
bucket locked. The exiting thread holds the heap lock before stopping the
other threads, then hangs when unlocking it tries to wake through that
abandoned bucket. After NtTerminateProcess(NULL) stops the other threads,
RtlExitUserProcess now discards their wait-table nodes and locks before
releasing the heap/PEB locks and running process detach. It never acquires
abandoned bucket locks. This is only valid after stopping the other threads;
normal address waits and wakeups retain their synchronization.

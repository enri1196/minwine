# D65. Thread identity, setup data and guest memory across the split (decided before M5)

- **Status:** superseded
- **Recorded:** —
- **Milestone:** —
- **Amended by:** —
- **Superseded by:** D89

**Slots and threads.**
- The main thread is slot 0. From M6 the broker assigns slots, in `NtCreateThreadEx`, which is a broker call already: the lowest free slot, whose worker it starts, returned to the runtime with the thread handle. The child never picks one.
- `CallCtx` comes from the slot: process 8 and the thread id the broker gave the slot (12, 16, ...), under both gateways. Host pids and tids no longer reach the broker.
- The slot identifies a thread for bookkeeping (mutex ownership, waits); it is not a permission. Guest code can write into another thread's slot, since the whole child is guest-controlled, but every thread belongs to the same untrusted process with one handle table, so nothing is gained. The broker never makes access decisions per thread.
- A thread's last broker call retires its slot; before reuse both counters are reset to a common fresh value.
- Nested guest calls (D52) use the thread's own slot. That is safe as long as the runtime never runs guest code while a broker request of its own is outstanding (`LdrLoadDll` reads the file, gets the reply, then calls `DllMain`). The child-side `RingGateway` asserts it with a busy flag; a violation is an internal error, not a hang.

**Setup data.** `runtime::run` no longer reaches into the broker (`gw.setup`):
- Broker to child: a bounded, length-prefixed bootstrap area in the ring header, written before the fork, with the exe's file name, the arguments, the environment and the processor count. No host paths: the child needs none.
- Child to broker: one broker call, `MinwineProcessStarted(peb)`, accepted once (again: `STATUS_ACCESS_DENIED`). The broker makes the process cookie itself before the fork. Guest code can call it too, but all it can do is make `NtQueryInformationProcess` report a false PEB back to itself.
- The in-process gateway takes the same path, so the two cannot drift. `Minwine*` names may now be `Broker` calls as well, and `api-status --check` accepts that (D54's rule extended).

**Guest memory.**
- Phase 2 uses `ProcessVmMemory` on the child restricted to the fixed guest range. An address phase 1 refuses inside the range is unmapped in the child anyway, so both give `STATUS_ACCESS_VIOLATION`, and a pointer into the runtime's heap fails under both gateways.
- `process_vm_readv`/`writev` take a pid, not a pidfd. If the broker reaped a child that died mid-request, the pid could be reused and the broker would write into an unrelated process. So the broker reaps the child only after every worker has stopped (an unreaped zombie keeps its pid), and never sets `SIGCHLD` to `SIG_IGN`.
- The broker checks Yama `ptrace_scope` at startup (0 or 1 work, since it is the child's parent) and keeps the child dumpable. M9's user namespaces still allow it: the broker owns the namespace it creates.

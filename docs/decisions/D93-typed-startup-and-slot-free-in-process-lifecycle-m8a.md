# D93. Typed startup and slot-free in-process lifecycle (M8a)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** —
- **Superseded by:** —

The NT layer owns synthetic client IDs, the main-thread object, standard
handles, namespace, thread objects and start gates. It returns typed startup
identity and thread registrations. The runtime owns the VM, images, process
parameters, PEB/TEBs, guest and host stacks, host threads, TLS, clock and
teardown. A shared gateway owns the NT layer; gateway and runtime share the
same `Arc<dyn GuestMemory>`. The runtime's self-reference remains weak.

In-process setup does not encode/decode a bootstrap or publish its PEB through
a private guest call. Thread registration and rollback use typed host methods,
not scratch-buffer replies or transport slots. Synthetic IDs remain monotonic
and independent of transport numbering. There is no inherited 256-thread ring
limit on this path; actual allocation/host-thread failures remain errors.
Suspended start gates, wait cancellation, TLS/DLL notifications, loader-lock
reentrancy, last-thread exit and explicit versus abrupt process detach retain
D69 and D71–D88's behavior. Blocking start gates run outside the NT-layer lock.
Rollback of a registration is a host operation, independent of the access
rights requested for the guest's handle.

The old ring path remains a temporary comparison path until full conformance
passes. Its wire setup, slot allocator and release markers are legacy-only;
they are not used by in-process startup or registration. They are deleted in
the next transport checkpoint, not preserved as an alternative architecture.

Each host guest-thread body catches Rust panics outside the gate as well as
inside it. A panic wakes the process waiter with `STATUS_INTERNAL_ERROR`,
without calling back through a possibly locked gateway. No unwind crosses
guest frames. This is a one-run-per-host-process CLI runtime: global guest VA
and signal state are not a reusable embedding API. On startup failure,
process-wide guest mappings are reclaimed by process exit; thread creation
failures must roll back their registration, handles and guest allocations.

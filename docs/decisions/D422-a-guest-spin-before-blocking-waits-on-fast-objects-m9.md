# D422. A guest spin before blocking waits on fast objects (M9)

- **Status:** active
- **Recorded:** 2026-11-23
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

A non-alertable `WaitForSingleObject(Ex)` or wait-any
`WaitForMultipleObjects(Ex)` with a timeout that is not zero, whose fast
objects (D421) are all unsignalled and unpinned, watches their words for
about 2 µs in kernelbase before it calls `NtWaitFor*`: plain reads, and the
same CAS as D421 once one is signalled. It is item 1 of the follow-up the
user asked to prototype on 2026-11-23; item 3, below, was measured and
dropped on the user's direction the same day.

**Why the spin.** Under D421 a waiter that finds its event unset goes to the
engine and queues, which pins the word, so the signaller's `SetEvent` has to
take the gateway too: one slow waiter takes both threads off the fast path.
Spinning in the guest first queues nothing, so a signaller on another
processor sets the word with its CAS and the waiter takes it with its own;
neither thread enters the host. The spin changes no protocol: it repeats
D421's scan, and a word that gets pinned meanwhile (another waiter queued in
the engine) ends it at once.

- About 2 µs (`SPIN_TICKS`, 20 performance-counter units, measured with the
  TSC through `KUSER_SHARED_DATA`'s mapping, D109), the engine's own spin
  before it sleeps (D110). Windows does not spin on dispatcher objects; this
  is a bounded timing difference only, as D110's is.
- Not on one processor (`PEB.NumberOfProcessors`), not without the TSC
  mapping, not for zero timeouts (D421 already answers those), alertable
  waits or wait-alls.
- A wait that the spin does not finish then spins again in the engine (D110)
  before it sleeps: up to about 4 µs of spinning in all. Not changed here.

**Measurements** (`docs/m9-evidence/fastsync-spin/`; the same
noisy VM as D421; medians of 25 interleaved rounds, ns per operation;
D421 / the spin only / the lookup only / both):
- `event-ping-pong`: 7637 / **756** / 6313 / 880 (master 12034);
- `wait-multiple` 63 / 64 / 71 / 64, `critical-section-contention`
  281 / 274 / 284 / 266, `srw-contention` 133 / 120 / 121 / 130 and the
  `nt-query` control: within their spread;
- `threadpool-work` 732 / 879 / 639 / 1039, with IQRs of 600 to 950: the
  VM's spread (its pool does not wait through kernelbase).

**Measured and left out: alerts found by sharded lookup** (item 3). The
runtime's thread table looked up the target of `NtAlertThreadByThreadId` in
one of 64 shards by thread id instead of under the table's lock with a scan
of every thread. With two to five threads the scan was already short and no
workload moved beyond its spread (the "lookup only" column above), so the
user dropped it on 2026-11-23. Worth measuring again only with a workload
that alerts among many threads.

**Validation.** The model checker (D421) runs the spin's own code
(`nt_types::fastsync::wait_any_spinning`) in every interleaving of six more
scenarios (spinning waits against sets, a second spinning waiter, timeouts,
a wait-all and releases, wait-any), and the stress tests' waits spin as
kernelbase's do. `m9_fastsync_races`, `m9_wait_races`, `k32_prodcons`,
`ntdll_sync`, `k32_locks`, `k32_pool` and `k32_threads` pass 20 runs each.

**Rules out:** spinning before alertable waits (queued APCs come first,
D247), spinning on one processor, and an unbounded spin.

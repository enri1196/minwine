# D421. A guest-side fast path for process-local events and semaphores (amends D69) (M9)

- **Status:** active
- **Recorded:** 2026-11-23
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

Process-local events and semaphores keep their state in a 64-bit word that
guest code and the sync engine share. kernelbase's `SetEvent`, `ResetEvent`,
`ReleaseSemaphore` (with no previous-count pointer), and the non-alertable
`WaitForSingleObject(Ex)` and wait-any `WaitForMultipleObjects(Ex)` change it
with one `lock cmpxchg` when no engine waiter is queued on the object and the
wait does not have to block. Everything else (wait-all, alertable waits,
waits that block, mutexes, timers, threads, processes, ports, queries,
`PulseEvent`, family objects, a refused handle or right) takes the gateway,
as before. This is the fast path D323 deferred, which the user agreed on
2026-11-16 may amend D69 ("no shared object state"). Its design is the draft
PR #8 (`docs/m9-evidence/event-guest-fast-path-design/design.md`) with the
owner's review of 2026-11-21. Implemented and validated without
`/dev/ntsync` on the user's direction of 2026-11-23; the user validates it on
the reference PC next.

**The arena** (`docs/abi.md`, "M9 guest-side fast path"). A memfd of
`0x6_0000` bytes is mapped read-write at the fixed guest address
`0x7FF0_0000` and at a host address of its own (`sys::mm::SharedRegion`). It
holds 16384 handle entries (one per handle index, written by the NT layer's
handle table under its lock) and 4096 slots of one cache line each (a word
and a semaphore's maximum). It is its own region, not the fixed shared page,
as the review preferred: it grows with handles and needs generations. The
host only touches its own mapping, so a guest that unmaps, protects or
scribbles on its view breaks only itself (the user's 2026-11-16 condition).

**The word.** Bit 63 `SLOW`, bit 62 `WAITERS`, bits 32..61 a tag, bits 0..31
the state. Two changes from the design's 32-bit word:
- 32 state bits, because `CreateSemaphore(.., MAXLONG, ..)` is common and its
  count needs 31;
- a tag (the slot's generation, also in every entry): a handle used while
  another thread closes it, whose slot went to a new object, fails its CAS
  instead of changing the new object.

**The protocol.** The guest changes a word only with a CAS that requires
`SLOW` and `WAITERS` clear and the entry's tag. The engine *pins* an object
for every operation on it, not only while a waiter is queued: an atomic OR
of `WAITERS`, then the state is read from the word into the object's `Kind`;
the operation runs on `Kind` as before; the state is written back with
`WAITERS` clear unless a waiter is still queued on it. So the engine's logic
(wake order, wait-all, pulses, queries, abandonment, ports) is unchanged and
the guest can never change a state the engine is deciding on, and the
queries and `PulseEvent` read and update the word under the engine lock, as
the review asked. A guest signal never wakes anybody: it succeeds only when
no waiter is queued, and a waiter pins the word before it evaluates it.
`SetEvent` on a set event still makes its CAS, so it orders the caller's
writes before the next consumer as the dispatcher lock does.

**Where the guest code is.** In kernelbase's exports, through
`guest-common::fastsync`; the `Nt*` exports stay plain gate calls, so a
program that calls or patches them gets the engine's exact behaviour (the
review's second note). This also keeps every pointer the kernel would probe
out of the fast path: kernelbase reads the handle array itself (as Windows'
does), the timeout is a value, and a previous-count pointer takes the
gateway.

**Taking objects back.** Promotion to a family object (an inherited handle,
a duplicate into another process, a named object of a process family, D272,
D273) pins the word, moves the state into the arena of the family and sets
`SLOW` for good. Objects created when all 4096 slots are taken, timers'
events and every engine-internal event are ordinary engine objects.
`MINWINE_FAST_SYNC=0` (or `off`) publishes no entries, so every operation
takes the gateway.

**Semantics.** For one object every fast operation is linearizable. A
wait-any over several objects scans them in order and takes the first one it
finds signalled: the index it returns is that of an object it took, but an
earlier object signalled by another thread during the scan, after a later
one, can be passed over (the review accepted this). A zero-timeout wait-any
that finds nothing returns `WAIT_TIMEOUT` only if a second read of every word
finds it unchanged, which is linearizable unless a word changes and changes
back between the reads.

**Validation without ntsync.** D239 removed the ntsync differential oracle
the design counted on. In its place (`crates/nt-layer/src/fastsync/`, the
evidence in `docs/m9-evidence/event-guest-fast-path/`):
- an exhaustive interleaving checker (`model.rs`) that runs the guest's own
  algorithms (`nt_types::fastsync`) one atomic access per step against a
  model of the engine's pin protocol, over every interleaving of 18
  scenarios (and 3 larger ones, about 116 million interleavings) (set against queued waiters, timeouts, polls, semaphores at
  their limit, wait-all, wait-any, promotion, a stale entry against a
  recycled slot), and checks each history for linearizability against a
  sequential specification, lost wake-ups and the word's invariants;
- a differential test: random sequences of sets, resets, pulses, releases,
  polls, wait-alls, blocked waiters on their own threads and recycled
  handles, run on an engine with the fast path and one without (the engine
  before this entry), which must agree on every result, state and waiter;
- stress tests with real threads on the real engine and arena, and the guest
  program `m9_fastsync_races` under minwine;
- the NT layer's own tests run with every event and semaphore on the arena.

**Measurements** (`docs/m9-evidence/event-guest-fast-path/README.md`: a
noisy 4-vCPU VM, not the reference PC; ns per operation, medians of 25
interleaved rounds; master / step 2 alone (the engine on the word, master's
guest DLLs) / fast path off / on):
- `wait-multiple`: 690 / 820 / 702 / **64**;
- `event-ping-pong`: 12751 / 12453 / 11620 / 7875 (IQR 1.6 to 4.3 µs:
  not slower, perhaps faster);
- `threadpool-work` 945 / 687 / 749 / 637, `critical-section-contention`
  288 / 300 / 284 / 279, `srw-contention` 124 / 131 / 135 / 133 and the
  `nt-query` control 299 / 288 / 394 / 302: within their spread.

Step 2 alone costs a gateway wait about 130 ns over eight fast objects: each
engine operation now makes a locked OR and a sequentially consistent store
per fast object. Only waits the guest cannot finish pay it. *Measured and
left out:* writing the word back with a release store (one locked operation
per object instead of two): step 2's `wait-multiple` 917 → 790 with an IQR
of 220 to 300, the fast path unchanged; within the spread here, to be tried
again on the reference PC.

**Rules out:** a fast path in the `Nt*` exports; a fast path for mutexes
(owner and abandonment need the engine), wait-all (cannot be atomic without
the engine lock) and alertable waits (queued APCs are the engine's, D247);
fast objects shared between processes.

**Amends** D69 (its "no shared object state" clause: process-local events
and semaphores now share a word with guest code). D69's body is unchanged.

# D871. Guest writes inside a remembered run skip the ownership lease (amends D92, D312, D868)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A guarded copy into guest memory (`GuestAccess::write`, `write_parts`) whose every part lies in an owned run the thread remembers under the current ownership version (D312) no longer takes the ownership lease. It marks itself in flight in a per-thread slot with one locked add, reads the version, copies, and clears the mark. An ownership change (`owned_write`: map, unmap) still takes the map's write lock and raises the version. It then waits until every slot is clear before it changes anything, so a write never lands in memory that stopped being the guest's: the rule of D92 and D312 holds, enforced by the slots instead of the lock. The two statics a copy touches, the ownership lock and its version, each sit on cache lines of their own. The user chose this variant over a `membarrier` one on 2026-12-14.

**Mechanism.** In `crates/sys/src/mm.rs`, each thread takes a `Slot` (a count, aligned to 128 bytes) from a process-wide list at its first unleased copy, and frees it when the thread exits; a freed slot is reused, so the list is as long as the most threads that copied at once. `InFlight::enter` does `fetch_add` on the slot (`SeqCst`), then loads the version (`SeqCst`). `owned_write` does `fetch_add` on the version (`SeqCst`), then loads each slot (`SeqCst`) until it reads zero. In the single total order of these operations, either the copy's add comes before the change's load of its slot, and the change waits, or the copy's load of the version comes after the change's add, and the copy finds no remembered run under the new version and takes the lease, which the change holds. Only the owning thread writes its slot's count, so clearing it is a plain `Release` store. An in-flight copy takes no lock and does not block. A copy outside a remembered run, every read that falls back to the lease (D312), `read_fd_cached` (D827), protection changes, decommits and write watches take the lease as before.

**Context.** Item 4 of the code review asked whether one desktop lock limits UI programs with several threads. A probe, `tests/guest-progs/probe_desktop_lock_scaling.c`, gives each thread its own message-only window and queue. On base (b999634d) adding threads made the total slower: post, peek and dispatch went from 2.0 M/s at 1 thread to 1.33 M/s at 16. A profile put about half the samples on the ownership lease, not the desktop lock. Every guest write took `OWNED.read()`, one `PeekMessageW` took it at least three times, and 16 threads bounced the lock's word between cores (`read_contended` 19%, `mm::lease` 15%). Loads of the version, which shared a line with that word, took another 15% in `read_unleased`. The desktop lock came second, at about 12%. Raw numbers and profiles are in `docs/perf-evidence/unleased-writes-2026-12-14/`.

**Measured** (same host, release builds, interleaved):

- The probe, totals in M ops/s, base → this change. Post at 1, 4 and 16 threads: 2.01 → 2.15, 1.82 → 2.42, 1.32 → 1.30. Peek: 5.40 → 5.96, 4.71 → 6.39, 3.22 → 3.29. Global atom find at 4 threads: 7.2 → 11.7. At 16 threads the lease no longer shows in the profile; contended mutexes take 41%, most of it the desktop lock.
- Workloads, medians of 16 ABBA rounds: post-message −10.2%, nt-query −2.7%, file-read-4k −2.0%, with the ranges apart. virtual-alloc-free +1.1% and heap-contention +2.5%, with the ranges overlapping.
- Padding the two statics alone gave +18% on post at 4 threads and nothing at 16.

**Rejected: the membarrier variant.** A copy marks its slot with a plain store, and an ownership change runs `membarrier(MEMBARRIER_CMD_PRIVATE_EXPEDITED)` before it waits, so that the store and the version load are ordered for it (the asymmetric barrier D868 named). It was faster on writes: post-message −12.9% against −6.0% for the locked add in the same rotation. But virtual-alloc-free got 9.1% slower, every map change interrupted every CPU running a thread of the process (render and audio threads in a game included), and it needed the private expedited command from the kernel, with a fallback to the lease without it.

**Consequences.**

- An ownership change also waits for the copies in flight. Each is one short `rep movsb`, and a fault in it is recovered as before, so the wait is bounded by the copies already started. The change holds the slot list's mutex while it waits; a thread taking its first slot waits for that, never while it has a copy in flight.
- A thread whose TLS is being torn down cannot reach its slot, and copies under the lease. A thread that exits without running TLS destructors keeps its slot taken; the slot is clear, so changes only scan it.
- New tests in `crates/sys/src/mm.rs`: `writes_without_a_lease_never_outlive_an_ownership_change`, for a remembered run that goes stale after an unmap, alone and in batches; `an_ownership_change_waits_for_unleased_copies_in_flight`, which fails if `owned_write` skips the wait; and `a_racing_unleased_write_never_lands_in_a_host_mapping`, where four threads write while a page is swapped for host memory a thousand times.
- D868's statement that every output takes the lease is replaced for outputs inside a remembered run. Its one-batch rule for replies stands.

**Rules out.** Writing guest memory with neither the lease nor an in-flight mark the ownership change waits for (D92, D312). A `membarrier` on every ownership change. The desktop lock, the other half of review item 4, is not decided here.

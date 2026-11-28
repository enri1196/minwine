# D424. Idle thread-pool workers sleep after one poll, and the poll is timed (amends D324) (M9)

- **Status:** active
- **Recorded:** 2026-11-23
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

An idle thread-pool worker polls the empty queue at most once, for 500 µs
by the performance counter, and then sleeps until it is woken. A poll that
saw work counts only when it ran out, so a worker that saw a callback
another worker then took may poll again. Before this, D324's polling worker
began a new poll as soon as one ended, so it never slept: a process that had
used the thread pool once kept one processor busy for good (1.99 s of CPU in
two idle seconds on master). Found while trying, on the user's request of
2026-11-23, a longer gateway-free wait before workers sleep.

**Why time, not spins.** D324's 256 `pause` rounds last about 17 µs on this
VM's processor and one or two on older ones, where `pause` is short. The
poll is now `LINGER_TICKS` of the performance counter (D109's TSC mapping;
the gate call on a host without it), read every 32 rounds.

**Measurements** (`docs/m9-evidence/pool-idle-sleep/`; the 4-vCPU VM, not
the reference PC; ns per operation, medians of 20 interleaved rounds):
- Before the fix, no poll length helped `threadpool-work` (693 with 256
  spins; 771 to 840 timed, 20 µs to 2 ms): the polling worker never
  stopped anyway.
- The fix costs `threadpool-work`: PR #12's 870 becomes 1432 with the
  refined poll at 500 µs, 1636 at 20 µs, and 1548 to 1913 when any poll
  counts (20 µs to 2 ms). The other common workloads stay within their
  spread. A plausible cause, not verified: on this KVM guest a vCPU that
  goes idle halts, and waking it is expensive, which a thread that never
  sleeps avoids. The reference PC should settle the poll's length; 500 µs
  was the best measured here.
- Kept on the trade: a core spent forever is worse for games (power,
  thermals, a processor the game does not get) than the throughput of a
  burst of empty callbacks.

**Validation.** `m9_pool_races` gains `idle` (an idle half second must cost
the process at most 250 ms of CPU): it fails on master (457 ms) and on PR
#12 (496 ms) and passes here. It and the other pool and timer cases pass
20 runs each.

**Amends** D324 (its idle worker that polls before it sleeps: it now sleeps
after one poll, and the poll is timed). D324's body is unchanged.

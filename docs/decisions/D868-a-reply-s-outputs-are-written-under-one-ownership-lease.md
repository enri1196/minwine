# D868. A reply's outputs are written under one ownership lease (amends D312)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D871
- **Superseded by:** —

`nt_abi::complete` writes an `NtReply::Out` reply's outputs with one `GuestMemory::write_parts` batch, so the reply takes one ownership lease instead of one per output. The batch makes the same copies, in the same order, and stops at the first fault with the earlier outputs kept, so statuses and written bytes are unchanged. `Created` replies keep separate writes, because the orphan rule depends on which write failed. `Handle` replies are not changed.

**Context.** On nt-query, each `NtQueryInformationProcess` call writes two outputs: the data and `ReturnLength`. Each output took its own lease, a locked acquire and release that cost about 6 ns per copy on the measurement host (Ryzen 7 9800X3D). A profile of the frame-pointer build showed the cost sitting in the lease and in the instruction after it, because the locked release waits for the copy's stores to drain. The check (`check` plus `leased`) and `ActiveGuard` cost under 0.5 ns each. The copy instruction itself, a short `rep movsb`, costs about 2.4 ns in isolation.

**Measured.** nt-query, 30 interleaved runs in both orders, against the PR-state binary: median 169,850 ticks before and 161,219 after, −5.1%, with the ranges not overlapping. Raw lines are in `docs/perf-evidence/` under the same folder as D867; the other benchmarks (file-open-close, iocp-read, startup) did not get slower.

**Consequences.**
- A new test, `complete_stops_a_multi_output_reply_at_the_first_fault` (`crates/nt-abi/src/tests.rs`), covers 2, 3, 4 and 6 outputs, a fault at each position, a wrapping address, and empty outputs at null and `u64::MAX`.
- The lease, the range checks, `ActiveGuard`, and `minwine_guest_copy` with its fault and recover labels are unchanged. Fault recovery is what D89 and invariant 2 require.

**Rules out.** Writing guest memory without the ownership lease (D312, D92). Removing the fault recovery (D89, D92). A cheaper lease, such as per-thread in-flight flags with `membarrier` on the unmap side, is not decided here: it would change the memory-safety rule in D92 and D312, so it needs its own decision.

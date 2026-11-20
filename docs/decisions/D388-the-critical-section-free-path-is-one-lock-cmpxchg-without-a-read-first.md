# D388. The critical-section free path is one lock cmpxchg, without a read first

- **Status:** active
- **Recorded:** 2026-11-20
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

`RtlEnterCriticalSection` tries to take a section with one `lock cmpxchg`
of `LockCount` from -1 to 0, without reading `LockCount` first. A failed
exchange (held, or taken meanwhile) goes to the out-of-line path, which is
unchanged: recursion, then D108's spin, which still polls with a read and
exchanges only when it sees -1, then counting in and waiting for a token.
This amends D108's "the free path stays short", which made the free path
one read and one `lock cmpxchg`. The user asked for the change on
2026-11-20.

**Context.** A full `cargo xtask bench --engines minwine,wine` run on a
4-vCPU cloud VM (Arch container, Wine 11.22-1 from `extra`, revision
cca01cc) put uncontended `critical-section` at 24.2 ns for minwine against
Wine's 20.4 (ratio 0.84), the largest loss in the run. Sampling
(`perf record -e cpu-clock`; the VM has no hardware PMU) put 11.9% of
the samples on the read of `LockCount` before the exchange, 20.6% after
the exchange and 27.1% after `Leave`'s locked decrement. The read comes
right after the previous `Leave`'s locked decrement of the same word, so
it waits for that operation just as the exchange would, and buys nothing
on a free section. Wine 11.22's free path (`dlls/ntdll/sync.c`,
`RtlEnterCriticalSection` with `SpinCount` 0) is a single `lock add`.

**Measured** (20 rounds, variants rotated per round, master 3224324
against this change on the same host build; evidence in
`docs/m9-evidence/critsec-free-path-arch-vm/`):

| workload | before: median (p10) | after: median (p10) | Wine 11.22 |
|---|---:|---:|---:|
| `critical-section`, pinned to one CPU | 23.50 (21.38) | 20.51 (19.25) | 19.93 (18.43) |
| `critical-section-contention` | 195.6 (182.3) | 170.3 (134.0) | 186.7 (160.9) |

An earlier round on the same VM gave 23.6 to 19.8 ns uncontended and 184
to 171 ns contended. A Wine-style `lock xadd` free path measured the same
as this one uncontended (20.3 ns), but counts a contending thread in at
once, which undoes D108's spin, so it is not taken.

**Consequences.** On a held section, `Enter` now starts with one failed
`lock cmpxchg` instead of a read, so it takes the cache line exclusively
once before spinning. The contended runs above did not get slower; on
this VM they got faster, inside the noise. The numbers come from a noisy
4-vCPU VM, not from the reference PC (Ryzen 7 9800X3D), where the
contended case measured 33 ns against Wine's 76 with D108; a run there
should confirm that the contended case holds. Nothing a program can
observe changes: ownership, recursion, `LockCount`, `RecursionCount`,
`OwningThread` and `SpinCount` behave as before, so no conformance case
is added; `k32_locks` covers contended sections with and without a spin
count.

# D108. Contended critical sections spin before counting in, and wake only sleepers (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D1425
- **Superseded by:** —

`critical-section-contention` (four threads, `InitializeCriticalSection`,
`SpinCount` 0) took 155.2 ns per enter/leave pair at 27a683f against Wine's
74.0. Counting the work per pair (a temporary counter, removed): 0.7 to
0.96 acquisitions went through `RtlpWaitForCriticalSection`, 0.14 to 0.22
slept (`NtWaitForAlertByThreadId`, each paired with an
`NtAlertThreadByThreadId` gate call) and 0.57 to 0.75 `Leave`s took the
wait table's bucket lock to wake nobody. The wake itself was not a gate
call; the cost was the convoy: once one waiter is counted in `LockCount`,
it never returns to -1, so every later `Enter` counts itself in and waits
for a token, and the bucket lock is fought over on every pair.

- **Spin before counting in.** `Enter` on a held section, on a
  multiprocessor and not by the owner, polls `LockCount` (a read, then the
  exchange only when it is -1) up to `SpinCount` times, or 256 times when
  `SpinCount` is 0. A thread that gets the section during the spin never
  touches `LockCount`'s waiter count, the token or the wait table. Windows
  spins only when `SpinCount` is non-zero (`InitializeCriticalSectionAndSpinCount`);
  with 0 it counts in at once. The default spin is a timing difference
  only, bounded (about a few microseconds), and does not exist on
  uniprocessors. Ownership, recursion, `TryEnterCriticalSection`, the
  `SpinCount` APIs and the `LockCount`/`RecursionCount`/`OwningThread`
  values of an owned or free section are unchanged. A thread that is
  still spinning is not yet in `LockCount`, exactly as with a non-zero
  `SpinCount` on Windows. Windows guarantees no order among waiters
  (`EnterCriticalSection`); counted-in waiters are still woken first in,
  first out, and spinners cannot pass them, because `LockCount` stays
  above -1 while anyone is counted in.
- **Wake only sleepers.** The high half of `LockSemaphore` counts the
  waiters asleep on the token word (its low half). A waiter adds itself
  with one atomic add on the whole word and sleeps only if that add saw no
  token; `Leave` adds its token the same way and calls
  `RtlWakeAddressSingle` only if the add saw a sleeper. Both are
  read-modify-writes of one word, so either the waiter sees the token or
  `Leave` sees the waiter: no wake is lost. `LockSemaphore` was never a
  handle here (it holds the token count since M6), so its high half being
  non-zero while threads sleep changes nothing a program could rely on.
- **The free path stays short.** `Enter` on a free section is one read and
  one `lock cmpxchg`, with the held case out of line; `compare_exchange_i32`
  and `load_u32` in `guest_common::ptr` are `#[inline]` so they reach ntdll
  inlined.

After the change, per million pairs: about 20 to 30 acquisitions counted
in and 10 to 15 sleep and alert gate pairs. Quick runs (`--warmups 2
--samples 10`, minwine only): contention 156.0 ns (IQR 13.4) before,
32 to 34 ns (IQR about 4) after; uncontended `critical-section` 8.58 ns
before, 8.14 to 8.18 ns after. Without the sleeper count the contended case
measured 41 to 42 ns, and a further spin on the token after counting in
gained nothing, so it was not kept. No conformance case is added:
results a program can observe do not change; `k32_locks` already covers
contended sections with and without a spin count.

# D717. The reactor's timer path costs less: one io_uring_enter per pass, timers first, no wake for a later deadline, a wake with no read (amends D257, D716)

- **Status:** active
- **Recorded:** 2026-12-05
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Four changes to the reactor (D257) and its timers (D716), made
at the user's direction on 2026-12-05, so that the reactor's timer path
matches the timerfd thread it replaced in lateness and costs less than it:

1. **One `io_uring_enter` per loop pass.** The loop's separate submit
   goes. The wait submits what is queued: `submit_and_wait`, or
   `submit_with_args` with a timeout.
   - A refused submission (`EBUSY`, `EAGAIN`: the kernel wants completions
     reaped first) is handled as the old submit handled it: reap, then
     retry, bounded.
   - Entries the kernel did not take stay queued for the next pass.
   - The overflow check and the test fault injection stay.
   - This settles Task 44 row 4 for every pass, not only for timers.
2. **Timers first.**
   - After a reap, a current-generation timer expiry is handled before the
     batch's other completions. Its pass runs before them, and before the
     queued commands.
   - While the reactor publishes a batch, it checks the completion queue
     between completions. This is a read of the ring's shared memory, with
     no system call. It runs the pass as soon as an expiry appears.
   - So an expiry waits behind at most one publication, not a whole batch.
3. **No wake for a later deadline.** The reactor publishes each clock's
   armed deadline in an atomic, which holds "none" when nothing is armed.
   - It stores "none" when it takes an expiry, before the pass takes the
     NT-layer lock. It publishes the new deadline after arming.
   - A set of a timer that is not a family timer first changes the NT
     layer, then compares its new deadline with the published one for its
     clock.
     - At or after the published deadline: no wake. The armed timeout fires
       first, and its pass sees the new deadline.
     - Earlier, or nothing armed: it asks for a pass, as D716 says.
   - Family timers (D277) and host timer sinks (D254) always ask.
   - Why no wake is lost:
     - If the set changed the NT layer before the pass took the lock, the
       pass sees the new deadline.
     - Otherwise the set took the lock after the pass released it. So its
       load sees the "none" stored before the pass, or a later value. "None"
       makes it wake.
     - A deadline published after the pass is armed in the kernel, so a new
       deadline at or after it is seen by that timeout's pass. A re-arm only
       moves the armed deadline earlier.
     - An expiry that the kernel delivered but the reactor has not taken yet
       still shows its deadline, which is in the past. A later deadline is
       seen by the pass that expiry runs.
4. **A wake costs no read.** The reactor waits on its eventfd with an
   8-byte `IORING_OP_READ` in place of `POLL_ADD` plus a `read` system call.
   - The read empties the counter in the kernel and completes once per burst
     of writes. It is pushed again with the next submission. READ is already
     required.
   - If the kernel answers it with `-EAGAIN` instead of waiting, for example
     because the eventfd is nonblocking, then either:
     - the eventfd is created blocking for this use (its writers add 1, so
       they can never fill the counter); or
     - the reactor uses a multishot `POLL_ADD` (`IORING_POLL_ADD_MULTI`)
       instead, re-armed when a completion lacks `IORING_CQE_F_MORE`, and
       keeps the drain.
   - Task 44 row 5 named multishot poll. The read was preferred because it
     removes a system call, where multishot only removes the re-arm.

**Expected cost** on the thread that fires the timers, before measurement:
- an expiry: one `io_uring_enter`, against four or five calls for the
  timerfd thread (read, two `timerfd_settime`, `poll`);
- a set that needs a pass: one call, against four;
- a cancel, or a set with a later deadline: none.

Both designs also make the futex wake of the guest. The evidence below
replaces these estimates with counts.

**Evidence.** `docs/m9-evidence/d717-reactor-timer-cost/`.

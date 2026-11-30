# D110. Engine waiters poll their outcome before they sleep (M8b)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8b
- **Amended by:** D579
- **Superseded by:** —

`event-ping-pong` (two threads, two auto-reset events, one `SetEvent` and
one `WaitForSingleObject` on each side per round trip) took 2783.6 ns per
round trip (IQR 189.6) against Wine's 2144.2. Counting per round trip
(rusage of the run and a temporary counter, removed): 4 gate calls (two
`NtSetEvent`, two `NtWaitForSingleObject`), 2 sleeps (40,004 voluntary
context switches for 20,000 trips) and so at least 4 futex calls (each
waiter's condvar wait, each signaller's `notify_one`). Timing points on
the critical path of one hand-over (temporary, removed; about 1.4 µs with
their own overhead):

- **Wake-up, 0.86 to 1.09 µs:** from the signaller's `notify_one` to the
  waiter's return from the condvar with the engine lock held again.
- **Waiter to gate exit, 0.13 µs:** dequeue, the reply, the NT-layer lock
  for the shutdown check, copy-out.
- **Gate and guest, 0.12 to 0.15 µs:** gate return, `WaitForSingleObject`'s
  return, `SetEvent`, gate entry.
- **Signal, 0.19 µs:** decode, the NT-layer lock, handle lookup, the engine
  lock, `set_event` and `wake` up to the notify.

The signaller's `notify_one` itself (the `FUTEX_WAKE`) took 0.26 to 0.30
µs. About 70% of the hand-over was the host waking a sleeping thread; the
gate is not the problem, and leaner bookkeeping could save at most a
fraction of the 0.3 µs it costs.

- **Poll before sleeping.** On a multiprocessor
  (`available_parallelism` above 1), a waiter that is queued and not yet
  satisfied releases the engine lock and polls an outcome word for up to
  2 µs, about what a sleep and wake-up cost, before it takes the lock
  again and sleeps on its condvar as before. Windows does not spin on
  dispatcher objects (the waiter enters the wait state and the signaller
  readies it); this is a timing difference only, bounded, and absent on a
  single processor.
- **The signaller hands over the outcome.** Satisfying a waiter now
  dequeues it at once and publishes `index` and `abandoned` in the word
  (release store, under the engine lock); the waiter reads it with no
  lock. Only a waiter marked as sleeping (set and cleared under the
  engine lock around its condvar wait) gets a `notify_one`, so a polling
  waiter costs its signaller no system call.
- **Semantics are unchanged.** Which waiter is satisfied, with which
  index, and the state change (auto-reset, semaphore count, mutex owner
  and abandonment) are still decided by the signaller under the engine
  lock, as before. A polling waiter is queued exactly like a sleeping one:
  it is satisfied in FIFO order, a `PulseEvent` releases it, a wait-all
  stays atomic. Cancellation (D72) reaches a polling waiter when the poll
  ends, at most 2 µs later; a timeout can be overrun by as much, far below
  Windows' wait granularity of a timer tick.

After the change a run makes 15 to 40 voluntary context switches instead
of 40,004, and its system time drops from about 23 ms to about 2 ms. Quick
runs (`--warmups 2 --samples 10`, minwine only): 2722.1 ns (IQR 116.9)
before, 967.1 ns (IQR 16.3) after. Budgets from one 32-poll round to 8 µs
measured 960 to 1000 ns, so 2 µs leaves margin for a slower partner
without burning more; restricted to one CPU (no poll) the run measured
2163 ns. No conformance case is added: nothing a program can observe
changes. `ntdll_sync`, `k32_threads` and `k32_locks` pass (five runs
each), the ntsync differential tests still match, and two engine tests
are new: a satisfied waiter is dequeued by its signaller, and a
20,000-trip ping-pong with finite timeouts, sometimes slower than the poll,
loses no wake.

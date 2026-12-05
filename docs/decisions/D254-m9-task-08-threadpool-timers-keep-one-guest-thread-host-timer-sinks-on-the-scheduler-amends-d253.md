# D254. M9 Task 08: threadpool timers keep their one guest thread; host timer sinks share the scheduler (amends D253)

- **Status:** active
- **Recorded:** 2026-11-11
- **Milestone:** M9
- **Amended by:** D502, D716
- **Superseded by:** —

**Scope.** Task 08's second slice: instruction 4 (one scheduler for window
timers, winmm callbacks and threadpool timers; per-timer sleeping threads
replaced where measured appropriate; `timeBeginPeriod` never claims to change
the host's clock resolution) and completion item 3. D253 listed "moving the
threadpool's timers onto the scheduler" as remaining work; this entry decides
against that move, on a measurement, and records what the scheduler offers its
other users instead.

**Threadpool timers stay on ntdll's guest timer thread.** `TpSetTimer`/
`TpSetTimerEx` (`guest-dlls/ntdll/src/pool.rs`) keep one guest timer thread
per process, started at the first set, which sleeps in `RtlWaitOnAddress`
until the earliest pool deadline or a change and queues each due callback to
the pool's queue, where the pool's worker threads run it. Measured under
minwine (host thread count of the process, `/proc/<pid>/task`, a guest
program that sets N pool timers 60 s out and sleeps): no timer 3 threads;
1 pool timer 4; 64 pool timers 4; 1 waitable timer 4 (`minwine-timers`);
64 pool timers and 1 waitable timer 5. Over 2 s idle the guest timer thread
and the scheduler thread each made 0 context switches. So the pool has no
per-timer thread to replace: one thread serves every pool timer, and it costs
nothing idle. Moving the deadlines to the runtime scheduler cannot remove that
thread: a pool callback is queued by guest code (the pool's queue and its
worker start live in guest memory), and the runtime enters guest code only on
a guest thread, at an alertable wait (D245). The move would keep one guest
thread waiting for the runtime, add an NT timer handle and a system call per
set, and start the `minwine-timers` host thread in a process that uses only
pool timers (4 threads would become 5). No private system call is added.

**One callback per expiry for pool timers.** An overdue periodic pool timer
queued two callbacks (at its due time, then again at once, its next due time
being "now"); measured with `m9_timer`'s `pool` family before the change
(`FAIL pool overdue calls 2`). It now queues one callback per expiry and its
next due time is the first period boundary after now, the rule D253 took for
NT timers. Unverified natively; the native `m9_timer` run covers it.
Unchanged: pool due times stay NT system times (a relative due time is
converted at the set), so a clock step moves a pending relative pool timer;
Windows' behaviour for that is not observed. Checked by `m9_timer` and kept
as they were: a NULL due time stops new callbacks while callbacks already
queued still run, and a set cancels the earlier one (both documented for
`SetThreadpoolTimer`); a callback runs on a pool worker thread, never on the
thread that set the timer (the pool's model; not observed natively).

**Host timer sinks (the interface for window timers and winmm).** The NT
layer's deadline heaps also hold host timers: `NtLayer::set_sink_timer(due,
period, now, sink)` arms a `Sink` (`FnMut(&mut NtLayer, Expiry) + Send`)
under a `SinkKey` drawn from the set-generation counter, so never reused;
`cancel_sink_timer(key)` drops it. Due times follow `NtSetTimer` (negative is
relative on the monotonic clock, else an absolute system time on the realtime
clock); periods are milliseconds, later expiries monotonic, and an overdue
periodic timer runs its sink once (D253's rules). The same scheduler thread
and timerfds fire them: at each expiry the sink runs once, on the scheduler
thread, under the NT-layer lock, with the NT layer, so it posts (a window
timer's message, a winmm event, a user APC to the thread that will run guest
code); it never runs guest code itself. A cancelled key's heap entries are
stale and never deliver; a periodic sink may cancel itself while it runs.
`Runtime::set_sink_timer` and `cancel_sink_timer` start and wake the
scheduler. No user exists yet: user32 `SetTimer` is a POST row and winmm's
`timeSetEvent` and `timeBeginPeriod` are Task 33 rows, all `missing`.

**`timeBeginPeriod`.** Not implemented here (Task 33). The scheduler's
timerfds are already armed to the 100 ns deadline with no tick, so a later
`timeBeginPeriod` has nothing host-wide to change and must not change any
host setting or claim to.

**Rules out.** A host thread per timer (D253); a private system call or an
NT timer per pool timer without a measured gain; running guest code on the
scheduler thread; a host-wide clock-resolution change for `timeBeginPeriod`.

**Evidence required later.** The native `m9_timer` run (D253) also runs the
`pool` family: one callback for an overdue periodic pool timer and the
callback thread are compared there.

# D391. A timer resolution request of 1 ms or finer gives the guest's threads 1 ns timer slack

- **Status:** active
- **Recorded:** 2026-11-20
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

While the process holds an `NtSetTimerResolution` request of 1 ms
(10,000 × 100 ns) or finer, every guest thread runs with a timer slack of
1 ns (`prctl(PR_SET_TIMERSLACK, 1)`). Without a request, or with a coarser
one, they run with the host's default slack (each thread's default, 50 µs
unless the host changed it). Releasing the request restores the default.
This amends D345's "the resolution changes no timer": the request still
changes no timer's due time, period or the resolutions reported, but it
now decides how late the host may wake a sleeping guest thread. The user
asked for the change on 2026-11-20.

**How.** `sys::thread` keeps the wanted slack in one process-wide atomic,
and each thread remembers the slack it last applied (unknown at first).
`sys::thread::apply_timer_slack` compares the two and calls `prctl` only
when they differ. It runs where a guest thread may block with a
deadline: on every gateway call (`Runtime::gw_call`) and in
`dispatch::blocked` (non-alertable `NtDelayExecution`, alert waits and
the other blocking host calls). The cost when nothing changed is a relaxed
load and a thread-local compare. The thread that makes the request applies
it at once; the others at their next call. A new thread applies the
process's slack on its first call, whatever it inherited from its creator.

**Context.** Linux lets the kernel fire a sleeping thread's timer up to its
timer slack late, to batch wake-ups; the default is 50 µs. Every engine on
the reference PC sleeps 1.0502 ms for `Sleep(1)` (`bench-results`,
rev 58093736ac58): 1 ms plus that slack. Frame limiters sleep for most of a
frame and spin the rest, or sleep alone. 50 µs late per sleep costs either
CPU in the spin or pacing accuracy. On Windows a game asks for precise timers
with `timeBeginPeriod(1)` (winmm), which calls `NtSetTimerResolution`; that
is the request this entry follows. minwine has no winmm yet (`docs/plan.md`
lists its timers for later); once its `timeBeginPeriod` calls
`NtSetTimerResolution`, as Windows' does, it inherits this.

**Measured** (4-vCPU cloud VM, Arch container, Wine 11.22-1; 10 rounds,
variants rotated per round; master 3224324 against this change; 500
operations each; `docs/m9-evidence/timer-slack-arch-vm/`):

| program | master | this change | Wine 11.22 |
|---|---:|---:|---:|
| `Sleep(1)`, no request | 1,118.5 µs | 1,111.5 µs | 1,112.8 µs |
| `Sleep(1)` after `NtSetTimerResolution(1 ms)` | 1,111.1 µs | **1,069.0 µs** | 1,116.7 µs |
| 1 ms `WaitForSingleObject` timeout, no request | 1,120.2 µs | 1,113.9 µs | 1,187.6 µs |
| 1 ms `WaitForSingleObject` timeout after the request | 1,121.7 µs | **1,065.2 µs** | 1,189.7 µs |

The host's own floor in that container is 1,053 to 1,056 µs per 1 ms
`clock_nanosleep` with 1 ns slack, against 1,101 to 1,103 µs with the
default: this VM wakes about 50 µs late even without slack. A bare-metal
host should land near 1.00 ms. The per-call check showed no cost on the
cheapest NT call (`nt-query` p10 293.8 ns before, 295.0 after, pinned,
15 rounds).

**Consequences.**

- Programs that ask for precise timers get them: sleeps and timed waits
  end closer to their deadline, by up to the default slack.
- The cost is the one Windows documents for `timeBeginPeriod`: the host
  can batch fewer timer wake-ups while the request is held, so a waiting
  process may use a little more power. Programs that make no request are
  unchanged.
- Only guest threads change. The host's own threads (the timer scheduler,
  the reactor, the clock) keep their slack; waitable timers fire from
  timerfds, which have no slack.
- One process's request does not change another's, as on Windows 10 2004
  and later, where the resolution is per process.

**Rules out.** Setting 1 ns slack for every process unconditionally: it
gives up the host's batching for programs that never asked, which Windows
does not do either. Writing other threads' slack through
`/proc/self/task/*/timerslack_ns`: it needs `CAP_SYS_NICE` for threads
other than the caller on current kernels, and each thread can apply its
own at its next call.

Rests on D75, D245, D345.

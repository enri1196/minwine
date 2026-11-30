# D579. Message waits poll while a partner answers, inbox doorbells, and fewer gate calls and locks per message

- **Status:** active
- **Recorded:** 2026-11-30
- **Milestone:** M10
- **Amended by:** D580
- **Superseded by:** —

**Decision.** Window messages, within a process and across processes,
change in four ways. Nothing a program can observe changes, except how
long things take and how much CPU a waiting thread burns.

1. **A message wait polls as long as its partner answers.** A
   `GetMessage` wait and a sender's wait for its reply poll for up to
   200 µs (`PARTNER_SPIN`) before they sleep, when the thread's previous
   message wait ended within 200 µs; otherwise they poll the engine's
   2 µs (D110). Each process's inbox thread follows the same rule. Family
   waits, which polled not at all, poll as local waits do (2 µs, or the
   budget their caller passes through `Engine::wait_spinning`). A waiter
   announces its sleep with bit 31 of its family word, and a poke makes
   the `FUTEX_WAKE` system call only for an announced sleeper.
2. **Each inbox has a doorbell.** The family event of each member's inbox
   (D539) is replaced by a word in its inbox entry (offset 20, the entry's
   free slot). Every record that joins a member's list rings it: a post, a
   send, a notify, a reply and a withdrawal mark. The inbox thread reads the
   doorbell, takes its list, and waits for the doorbell to change, polling
   first by rule 1 and sleeping with the same announce bit. A proxy-queue
   completion (a WM_COPYDATA copy to free, D540, D548) rings the process's
   own doorbell, so the inbox thread waits on that one word only. A sleep
   still ends after 250 ms to sweep dead members (D272), and the thread
   still stops delivering once `NtTerminateProcess(NULL)` has cancelled the
   process's waits (D72). The region's layout version changes from 5 to 6
   (`MWFAMLY6`; D537 recreates a region of another layout once nothing uses
   it).
3. **Two gate calls fewer per delivered message.**
   - The bridge flags a procedure it hands out (`DISPATCH`'s and a
     same-thread send's procedure record, sent work) with
     `FLAG_SAME_DPI` (bit 4) when the thread is in the window's DPI
     context already. user32 then calls the procedure without the `DPI
     ENTER` call, which would change nothing (D339). It still enters the
     context when a WH_CALLWNDPROC hook ran in between, since the hook may
     have changed the thread's context.
   - user32 no longer answers sent work with a `RECEIVED` call of its own:
     the id and the result go in the next `PeekMessage`/`GetMessage` step
     or sender's wait (slots 7 and 8, or 4 and 5), which applies them
     first, before anything it checks can fail. Every path that serves
     sent work makes that call next. `RECEIVED` stays for any other caller.
4. **Less work per bridge call.**
   - `Sysno::from_raw` and `desc` read a table built at compile time
     instead of searching the syscall table: every gate call looks its
     number up twice.
   - The calling thread's id is read in place (`threads::current_tid`),
     without cloning its context's `Arc`, and the message clock is read
     without cloning its two clocks.
   - Output probes use stack buffers instead of heap allocations.
   - A thread remembers that its queue exists (keyed by runtime and
     thread, forgotten when the thread's windows end), so `ensure_queue`
     takes no lock after the first call.
   - The text input and pointer plans of a retrieval are computed under
     one lock, and the pointer plan looks up the toplevel's surface only
     when a clip can use it.
   - A retrieval or reply wait takes its queue's source in the step that
     arms it, and disarms in its next step, not in steps of their own; the
     low-level hook check moves into the same step.
   - A pending clipboard offer (D403) and queued platform window events
     are announced by atomic flags, so a retrieval looks at neither under
     a lock when there is nothing.
   - The region lock records its holder's host pid and thread id (D537)
     from per-process and per-thread caches, not two system calls per
     acquisition; a message pipe's writer identity (D286) uses the cached
     pid too.

## Why

The window-message workloads (D547) took microseconds where the
operations themselves take hundreds of nanoseconds. Measured in an Arch
Linux container on a 4-vCPU KVM guest (Xeon, 2.1 GHz), with the pinned
llvm-mingw, SDL3 and FAudio builds and Wine 11.23 (no `ntsync` device),
interleaved runs of the old and new builds:

- **Sleeping hands-overs, a stable equilibrium.** `perf stat` counted 4
  context switches per cross-process round trip and 2 per same-process
  send: every hand-over slept and woke. The engine's 2 µs poll (D110) is
  sized for a partner that answers within it, as `event-ping-pong`'s does.
  A message's partner does more work (several gate calls, the queue, the
  procedure), so it misses the poll at times; once one side sleeps, the
  other waits a wake-up longer than any 2 µs poll and sleeps as well, and
  both stay there. On this guest a wake-up costs about 13 µs: a
  same-process send took 26.2 µs; on the 9800X3D of the published runs
  it took 1.93 µs, two wake-ups. Polling only after short waits breaks the
  equilibrium in one round and costs nothing to a thread whose messages
  come rarely (an idle GUI thread waits milliseconds and keeps the 2 µs
  poll). With a 50 µs bound the cross-process exchange stayed asleep on
  this guest, where four sleeping hands-overs make each wait about 60 µs
  (3.2 context switches per round trip, 66 µs); with 200 µs it polls
  (0.13 per round trip, 16.9 µs before rules 2 to 4).
- **The inbox thread's family wait.** Each round of it took the region
  lock and the engine lock, registered and unregistered a waiter slot and
  watched the event, contending with the other process's sends and
  replies for the region lock; a WM_COPYDATA also woke it once more for
  its copy. The doorbell is one word.
- **Gate and lock overhead.** A profile of `post-message` (one thread,
  `perf record -e cycles:u` with frame pointers) put 14 % of all cycles in
  the syscall table searches, about 12 % in cloning and dropping the
  thread context's `Arc` for its id, and most of the rest in guest copies,
  locks and allocations around the operations themselves. Each delivered
  message also made a `DPI ENTER` gate call that changed nothing, and each
  served send a `RECEIVED` call of its own.

**Result.** Medians of interleaved runs on the guest above, ns per
operation:

| workload | before | after | after/before |
|---|---:|---:|---:|
| `send-message-process` | 77,289 | 9,209 | 0.12 |
| `copydata-process` | 79,114 | 10,771 | 0.14 |
| `send-message-thread` | 26,054 | 6,814 | 0.26 |
| `post-message` | 1,741 | 885 | 0.51 |
| `named-object-open` | 2,262 | 1,413 | 0.62 |
| `named-object-open-local` | 782 | 636 | 0.81 |
| `nt-query` | 282 | 262 | 0.93 |
| `threadpool-work` | 1,528 | 1,362 | 0.89 |
| `critical-section-contention` | 295 | 268 | 0.91 |
| `wait-multiple` | 68.3 | 65.2 | 0.95 |
| `iocp-read` | 1,570 | 1,627 | 1.04 |
| `create-process` | 13,046,977 | 13,086,114 | 1.00 |

Nine rounds each. `event-ping-pong` and `srw-contention` moved
both ways between runs on this guest (event: from −12 % with both builds
pinned to the same two CPUs to +30 %; `qpc`, whose path did not change,
moved by 4 % in the same runs), and are not counted as a change. The
steps in the order they were built, with their medians in µs for
`send-message-process`, `copydata-process`, `send-message-thread` and
`post-message` (other runs, so only roughly comparable):
- rule 1 with a 50 µs bound, the syscall table, the thread id, the clock,
  the probes and the lazy surface: 18.8, 31.3, 8.5 and 1.11 (the
  cross-process exchanges still fell asleep in some runs);
- the 200 µs bound, the DPI flag, the queue cache, the clipboard flag and
  the folded source, disarm and hook check: 17.7, 36.9, 7.5 and 0.90;
- the doorbell: 11.4, 13.2, 7.6 and 0.91;
- the folded `RECEIVED`, the platform flag, one lock for both plans and
  the cached ids: the figures above.

The guest exaggerates what a wake-up and a contended cache line cost; on
bare metal the old numbers are smaller and so is the gain, but the same
sleeps are removed.

## Not done, and why

- **Fewer hops across processes.** A round trip still makes four
  hands-overs (sender, receiver's inbox thread, window thread, sender's
  inbox thread, sender). A sender that drained its own inbox while it
  polls, and a receiver's window thread that drained its inbox while it
  polls, would make it two. D539 and D548 rule out a message wait that
  drains the ring, and both would need the engine's poll to watch a family
  word beside its own outcome. Left for a decision of its own.
- **Guest writes without the ownership lease.** Every guest write takes
  the process-wide ownership `RwLock` for reading (D92, D312), whose
  counter bounces between threads that exchange messages. Writes cannot
  use D312's check-afterwards scheme; a per-thread epoch that unmapping
  waits for would, and is a change to `sys` of its own.
- **One lock for all window state.** Both ends of a same-process send take
  the process's single window-state mutex several times per message, and
  its maps allocate and free envelopes across threads. Per-queue locking
  would remove most of the remaining same-process cost; it is a
  restructuring of `nt-layer`'s queues.
- **Synchronous pipes.** `pipe-ping-pong` waits for each request's
  completion on a condition variable with no poll (D361), through the
  request executor's thread; it did not change here.

## Consequences

- A thread in a message exchange with a fast partner keeps a CPU busy
  for up to 200 µs per wait, and an inbox thread likewise; a process
  whose message waits are longer than that polls 2 µs, as before. Windows
  does not poll; this is a timing difference only, absent on a single
  processor.
- A family waiter (D272) polls 2 µs before it sleeps, as a local waiter
  does (D110).

It amends:
- **D110:** the poll's budget is the caller's (2 µs by default), and family
  waits poll too;
- **D539:** the inbox's family event is a doorbell word;
- **D540:** a proxy-queue completion rings the process's doorbell;
- **D548:** its rule-out of "spinning in the inbox threads to hide wake-up
  latency": they poll by rule 1.

## Rules out

- A fixed long poll for every wait: only a thread whose last message wait
  was short polls long.
- Skipping the DPI context entry when a hook ran between the bridge's
  answer and the procedure.

# D1218. M11: the nodes of the wait table outlive their threads (amends D1106, D1190)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1425
- **Superseded by:** —

The node that links a thread into ntdll's table of address waits is no longer on
the thread's stack. Each thread that ever waits gets one from memory of ntdll's
that is never freed, and keeps it. The host marks it (`ended`) once the thread has
left guest code for good; from then on no wake-up goes to it, and another thread
may have it. `no_kill` is a mark, not a count, and nothing breaks if a thread ends
without having given it up.

## Why

D1106 had the node on the waiter's stack, and `no_kill` to keep the thread alive
while others could reach it. D1190 let a thread that another one sends out of the
wait drop that count, since nothing says that it ever comes back. An independent
review showed three programs that this breaks, all confirmed on the release build:

- The new code ends in a jump to the old address, as injected stubs do. The end
  of the wait took 1 from 0, and `TerminateThread` never ended the thread again
  (both widths).
- The thread is sent away and then ended, before it leaves its call. In a 32-bit
  program the change was made and the end was forgotten: the thread ran the new
  code for good.
- The thread is ended where it was sent. Its node was still linked, in a freed
  stack, and the next wait on that address faulted in ntdll with the lock of the
  list held (both widths).

## The rules

- **A node belongs to a thread, not to a wait.** The TEB block's `wait_node` (0x1940;
  0x1080 of the TEB32) has its address. A wait that begins while the node is still
  linked, by a wait the thread was sent away from, takes it out first.
- **A wait inside a wait** (code the thread was sent to waits, then comes back)
  takes the node over. Each wait counts the node's `seq` up; the outer wait sees
  another number and ends early, which `WaitOnAddress` may do by its documentation.
- **The end.** `Runtime::finish_killed_thread` runs for every thread whose guest
  code is over, before its object is signalled, and marks the node. Wakers drop marked nodes as they meet them; a
  thread that needs a node takes a marked one, out of its list first.
- **An end waits for the end of a wait, as before**, so that the thread hands on a
  wake-up it does not use: `no_kill`. While the end is put off for that, a change
  that waits for the same call is dropped. The thread is to end at the end of its wait,
  and the new code does not run. (Windows ends the thread before it returns to user mode, so that the new
  code does not run there either: inferred, probe `m11_wow64_context_probe`,
  section `wait`.)
- A change of RIP or RSP takes `no_kill` off wherever the thread is, now also in
  the last instructions of the wait, in guest code.

A process starts with 64 nodes in ntdll's image; more come in blocks of 255.

## What stays inexact

- A thread that was sent away, lives, and does not wait again is still in the list
  of the old address. One `WakeByAddressSingle` there may go to it and be lost.
  On Windows the waiter's block is in the same list, on its stack; what becomes of
  it there is not documented (inferred to be the same, same probe).
- A thread that was woken, sent away before it returned and then ended does not
  hand the wake-up on.

## Cost

Medians of 21 interleaved runs, release builds, with D1219's change in the same
build, load average 5 to 6:

| workload | before | after |
|---|---|---|
| critical-section-contention | 41.6 ns | 39.3 ns |
| the same in a 32-bit program | 51.1 ns | 51.4 ns |
| srw-contention | 29.9 ns | 30.4 ns |
| the same in a 32-bit program | 41.2 ns | 43.0 ns |
| heap-contention | 47.7 ns | 46.2 ns |
| the same in a 32-bit program | 53.3 ns | 53.4 ns |

The quartiles overlap in every row but heap-contention's. An uncontended lock does
not wait and does not touch any of this.

**Rejected:** the node on the stack, taken out by whoever ends the thread. The host would have to
take ntdll's list lock, or walk its lists while other threads change them, and a
thread that lives on where it was sent would still have a node in stack that is used again.

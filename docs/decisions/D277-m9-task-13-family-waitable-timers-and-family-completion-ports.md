# D277. M9 Task 13: family waitable timers and family completion ports

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Following D276, an inherited waitable timer and an inherited
completion port become family objects in the arena (D272), as events, mutexes
and semaphores did: one authoritative state for every member, changed only
under the arena lock, with waiters woken by pokes. No process runs another's
timer callbacks or I/O, and no member proxies another's calls. The engine and
the timer scheduler (Task 08, D253) stay per process; this entry gives them a
family path. Records 8 (timer) and 11 (I/O completion) of D271's handle table
are defined below and transfer from now on; process and thread records stay
Task 14's.

## The arena, layout version 2

The member limit is 1,024 (D276). Every bitmap is 1,024 bits. An object slot
is 512 bytes: generation, kind, four state words and the name entry (as in
version 1); 32 kind-specific bytes (below); the reference bitmap (one bit per
member holding a proxy); the waiter bitmap (one bit per registered waiter
slot); the handle bitmap (ports only: one bit per member holding a handle).
Waiter slots gain a port, a registration sequence and a maximum count. New
tables: a packet pool (65,536 packets of 32 bytes: key, context, information,
status, next) and an association table (4,096 entries: port slot and
generation, member, count). A version-1 arena is refused.

## Timers

- **State.** A timer is its event (kind event, D253) plus, in the
  kind-specific bytes: the set generation (64 bits), the due time (64 bits,
  100 ns units), the period (ms), flags (armed, realtime clock, has an APC),
  the *driver* member and the APC's thread id. The APC routine and context
  stay in the driver's local `TimerState`: only the driver queues it.
- **Set and cancel.** `NtSetTimer` in any member resets the event, takes a new
  generation from a family counter (above every process's local counter), and
  writes the state with itself as driver; its scheduler pushes the deadline
  in its own heap. `NtCancelTimer` takes a new generation and disarms. A
  member that is not the driver keeps no deadline: a stale one is dropped
  when it no longer matches the arena (lazy deletion, as D253).
- **Expiry.** The driver's scheduler fires under the NT-layer lock, then the
  arena lock: only if the arena still holds that generation, due time and
  clock, and the driver is itself. It queues the APC locally (D253 rules), sets
  the event (poking waiters in every member) and, for a periodic timer, writes
  the next due time and pushes it. So exactly one member fires each expiry.
- **Takeover.** When the sweep reaps a dead driver: a timer armed with an APC is
  disarmed (its setting thread is gone: Windows cancels such a timer, D253);
  any other armed timer becomes orphaned (driver: none). Every member that
  holds a family timer and does not drive it lets its scheduler wake at least
  every 250 ms; at each pass it runs the family sweep (at most every 100 ms)
  and adopts every orphaned timer it holds (driver: itself, deadline pushed),
  under the arena lock, so one member adopts it. An overdue adopted timer fires
  once, as D253's overdue rule.
- **Scheduler dependency (Task 08).** The scheduler starts at a process's first
  `NtSetTimer` (D253). A child that inherits an armed timer and never sets one
  has no scheduler: the NT layer reports that it holds family timers
  (`NtLayer::has_family_timers`), and Task 14's child entry starts the
  scheduler then. Task 13 tests drive `fire_due` directly.

## Ports

- **State.** Kind port: the concurrency value, the active count (a shared
  atomic), the closed flag; in the kind-specific bytes, the packet list (head,
  tail, count) in the pool.
- **Post.** Under the arena lock: a closed port refuses (`Abandoned`); a full
  pool refuses (user packets: `STATUS_INSUFFICIENT_RESOURCES`; I/O packets:
  the request's port status reports it); the packet is appended, the most
  recent registered remover is poked if the active count is below the
  concurrency value, and the port's plain waiters are poked (a wait observes a
  port, never takes a packet, D267).
- **Remove.** The thread associates with the port (leaving any other) and
  loops under the arena lock, then its engine lock: queued user APCs and
  alerts as D267; if the port has packets and active < concurrency, it takes
  up to its maximum FIFO and counts as active; else it registers a remover
  slot with the next sequence number and sleeps on its poke word (at most
  250 ms, sweeping on time-out). A remover that leaves without a packet while
  packets remain pokes the next most recent remover, so a release is never
  lost; only the most recent remover is poked, which keeps LIFO release.
- **Active accounting across processes.** A thread's association is in its
  engine (`assoc`) as now; for a family port it names an association entry in
  the arena, allocated under the arena lock at the first association of a
  thread of that member. Waiting elsewhere, waking, thread exit and leaving
  the port change the port's active count and the entry's count with atomic
  operations only, under the engine lock and never the arena lock (D272's lock
  order); a decrement that lets a packet go pokes the most recent remover
  (read without the lock; pokes are idempotent and removers re-check under the
  lock, with sequentially consistent register-then-check ordering). The sweep
  subtracts a dead member's entry counts from its ports.
- **Close.** A port closes when no member holds a handle to it: a member's
  last local handle clears its handle bit (the NT layer's existing last-handle
  rule, D267 item 8), and so does the sweep of a dead member. On close,
  packets go back to the pool, removers end `Abandoned`, later posts are
  refused. Proxies without a handle do not keep it open.
- **What stays local.** File associations: a file object's port is one of its
  process's proxies; an inheritable file that has a port still fails the
  export (D271), since its pending requests and notification modes are
  process state. Pending requests, the request executor and the thread pool's
  port (D268, process-private) stay local.

## Export and import

A timer record carries its family object (slot, generation) and name; a port
record its family object and name. Promotion copies the local state into the
arena (a timer's arming with the exporter as driver; a port's concurrency,
active count as an association entry of the exporter, queued packets, closed
flag) and ends local waiters and removers with a retry, as D272. Named timers
and ports stay out of the family catalog (D273).

**Unverified until tested:** native behaviour of a packet posted in one
process and removed in another, and of a timer set in the parent firing in
the child; the fixture `m9_inherit_native` is extended to observe both.

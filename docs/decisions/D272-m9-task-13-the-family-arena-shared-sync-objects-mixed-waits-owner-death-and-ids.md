# D272. M9 Task 13: the family arena: shared sync objects, mixed waits, owner death and process/thread ids

- **Status:** active
- **Recorded:** 2026-11-12
- **Milestone:** M9
- **Amended by:** D276, D532, D537, D1067
- **Superseded by:** —

**Decision.** A process and its descendants (a *family*, D223) share one
*arena*: a memfd mapped `MAP_SHARED` in every member, holding the
authoritative state of every inherited event, mutex and semaphore, the family's
process/thread id allocator and its member table. The arena has one lock, a
process-shared robust mutex. The existing engine (D69, D219, D243) stays the
only engine of each process and keeps its in-process path unchanged: an object
becomes a family object only when it is exported to a child (*promotion*), and
a process that never creates a child never creates an arena. A wait that
involves a family object is satisfied by the waiting thread itself, under the
arena lock and then its engine lock, after a signaller *pokes* it through a
process-shared futex word. No process proxies another's NT calls or waits, no
engine copy or copied flag stands for an inherited object, and `/dev/ntsync`
is not used.

## The arena (version 1)

A memfd of fixed size, created by the first process that exports, sent to each
child as the bootstrap's family descriptor (D271 tag 8), mapped by every
member; a member keeps its one descriptor and mapping for its lifetime. It
holds no descriptor numbers. Little-endian, offsets in bytes:

- **Header** (page 0): magic `MWFAMLY1`, version `u32` (1), the capacities
  below, the id allocator `next_id` (`u64`), the last sweep time, and at offset
  64 the lock: a `pthread_mutex_t` initialised `PTHREAD_PROCESS_SHARED` and
  `PTHREAD_MUTEX_ROBUST` by the creator.
- **Members**: 64 slots, each a state (free, reserved, live), a generation, the
  Windows process id, the host pid and the parent's member index.
- **Objects**: 4,096 slots, each a generation, a kind (free, semaphore, mutex,
  event), the state words (semaphore count and maximum; mutex owner thread id,
  recursion count, abandoned flag and owner member; event manual and signalled
  flags), a reference bitmap with one bit per member, and a bitmap of the
  waiter slots registered on it (1,024 bits).
- **Waiters**: 1,024 slots, each a state, the owning member, the Windows thread
  id and a 32-bit poke word that its thread sleeps on with a shared futex.

The capacities are bounds (plan §8): exhausting objects fails the export with
`STATUS_INSUFFICIENT_RESOURCES`; exhausting waiter slots fails that wait with
the same status. **Confirm (user):** 64 live members, 4,096 family objects and
1,024 concurrent waits on family objects per family.

## Locking and wakeup

- **Order.** The arena lock is taken before an engine lock, never after. A
  signaller of a family object holds only the arena lock and never takes an
  engine lock; a local signaller holds only its engine lock and never takes the
  arena lock. A waiter that involves a family object holds both, arena first.
  Critical sections are short; no guest code, no blocking call and no other
  lock runs under the arena lock (a `FUTEX_WAKE` and the sweep's `fcntl`
  queries do).
- **Signal.** Every change to a family object happens under the arena lock;
  after it, the signaller increments the poke word of every waiter slot whose
  bit is set on the object and wakes it (`FUTEX_WAKE`, not private). It takes
  nothing on a waiter's behalf.
- **Wait (mixed or family-only).** The waiting thread loops: take the arena
  lock, then its engine lock; apply a signal-and-wait signal once; end for a
  cancellation, for queued user APCs (alertable, D247) or for a published local
  outcome (an alert or a cancel that its engine delivered); try the objects
  (wait-all: every local object signalled for it in its engine and every family
  object signalled for it in the arena, then take all of them in that one step;
  wait-any: the lowest index signalled in either, then take it); on success,
  unregister and return. Otherwise a pending alert ends it, a passed deadline
  ends it, else it registers once: a waiter slot whose bit it sets on each of
  its family objects, and a queued engine waiter on its local objects that is
  marked as *poked* rather than satisfied. It reads its poke word, releases both
  locks, and sleeps on the word while it holds that value, at most 250 ms.
- **Local changes reach mixed waiters.** When an engine object changes, a
  poked waiter queued on it is poked instead of satisfied, and the engine goes
  on to the next waiter as if the poked one were not there, so no wake is lost
  when the poked waiter times out, is cancelled, or loses the object to
  another. Cancels and alerts that end a poked waiter publish its outcome and
  poke it.
- **Atomicity.** Every family object changes under the arena lock and every
  local object under its engine lock; the waiter holds both while it tests and
  takes, so a mixed wait-all takes all of its objects or none, and no other
  thread sees a part taken.
- **Promotion.** Exporting an object takes the arena lock, then the engine
  lock; copies the object's state into a free slot (reference bit of the
  exporter set); marks the engine object as a family proxy; and ends every
  engine waiter queued on it with an internal *retry* that makes the waiter
  start its wait again, now on the family path. A file object's own event is
  promoted the same way (D271).
- **Fairness.** Family objects have no FIFO hand-off: the first poked waiter to
  take the arena lock takes the object. Windows documents no FIFO order. A
  `PulseEvent` on a family event pokes the waiters and resets the event; a
  waiter that has not re-tried by then misses it, which Windows documents as
  possible ("PulseEvent ... is unreliable").

## Owner death and recovery

- **Liveness.** Each member reopens the arena through `/proc/self/fd/N` (a
  new open file description, close-on-exec, never sent) and holds an
  open-file-description write lock (`F_OFD_SETLK`) on its own liveness byte
  (offset 2^40 + 2i + 1). A parent reserving a member slot for a child holds
  the child's reservation byte (2^40 + 2i) on its own description until the
  child's ack. A member is alive while either byte is locked (`F_OFD_GETLK`
  from another description). The kernel releases the locks when the last
  descriptor of the description closes, at exit, crash or `SIGKILL`, so
  liveness needs no heartbeat and no pid comparison (pid reuse cannot fool it).
- **Sweep.** Under the arena lock, for each member that is not free and not
  alive: abandon every mutex it owns (owner 0, count 0, abandoned) and poke its
  waiters, clear its reference bits and free each object whose bitmap becomes
  empty (generation incremented), free its waiter slots, free its member slot.
  The sweep runs when the robust lock returns `EOWNERDEAD` (then the lock is
  marked consistent first), when a family waiter's 250 ms sleep ends, at most
  once per 100 ms per family, and when Task 14 reaps a child.
- **Crash inside the lock.** A member killed while it holds the arena lock may
  leave its own last update half done; each state field is written whole, the
  sweep removes everything that member owned, and a partly taken wait-all of a
  dead process is the one inconsistency the sweep cannot undo (a dead thread's
  take is not observable as such).
- **After the parent exits.** The arena lives while any member maps it; each
  member holds its own descriptors (D273). The parent's exit is a member death:
  its mutexes are abandoned, its references dropped, and the children go on.
- **Thread exit.** A thread's exit abandons its family mutexes as well as its
  local ones (`Engine::abandon`), within the same exit path as today.

## References and lifetime

An engine proxy holds its process's reference bit; the bit clears when the
proxy's last clone drops (the last handle and the last wait). A parent that
exports an object for a child sets the child's bit before the bootstrap is sent,
so the object outlives a parent that closes it or exits before the child
imports; the child's import checks the slot's generation and its own bit. A
failed bootstrap clears those bits (D271 rollback). A slot is freed when its
bitmap is empty; its generation never repeats, so a stale record is refused.

## Process and thread ids

Windows process and thread ids share one namespace (D37, D40): multiples of 4,
never 0 or 4. A process without a family allocates them as now. Creating the
arena moves the creator's allocator into it (`next_id` starts at the
creator's next value); children and every later thread of every member take
ids from `next_id` under the arena lock. Ids are never reused within a family
(stronger than Windows, which reuses ids of objects nobody references). The
member table maps a Windows process id to its member while the member is
alive; Task 14 extends it with process objects, exit status and the pidfd
each parent holds for its children. **Confirm (user):** never-reuse ids, and
OFD-lock liveness in the arena with pidfds held by parents (Task 14) for
waits and exit codes, as the reading of "backed by pidfd lifetime".

## What stays as it is

Handle tables are process-local; pseudo-handles `-1`/`-2` are interpreted by
each process for itself. Unexported objects, readiness sources, completion
ports and timers stay engine-local. Local-only waits never touch the arena.

**Unverified (to be checked by tests):** the cost of the family path relative
to the local one (a benchmark is Task 44's if it matters); the behaviour of
robust pthread mutexes under `SIGKILL` of the owner inside the critical
section on the reference kernel and glibc (a host test kills a member holding
the lock).

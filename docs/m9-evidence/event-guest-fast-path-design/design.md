# Design proposal: a guest-side fast path for process-local events and semaphores

Status: **proposed, not recorded.** This is the design D323 deferred
("the guest-side fast path, deferred") and that the user agreed on
2026-11-16 may amend D69 in a new entry. It becomes a decision when it is
implemented and measured; nothing in the tree changes with this document.

## 1. What it buys

Today every `SetEvent`, `ResetEvent`, `ReleaseSemaphore` and every
`WaitForSingleObject`/`WaitForMultipleObjects` is a gateway call: guest
ntdll, the gate, `gw_call`, decode, the NT-layer lock, the engine's lock,
the reply, guarded copies back. A profile of `wait-multiple` on master
(`profile-wait-multiple-master.txt`, one `SetEvent` plus a zero-timeout
wait-any over 8 auto-reset events) puts about 60% of the time in that
round trip (decode 10.3%, `gw_call` 9.3%, the gateway 16.5%, guarded copies
9.9%, dispatch 12.6%) and about 16% in the engine's own work.

| workload | reference PC today | expected with the fast path |
|---|---:|---:|
| `wait-multiple` (set + poll, no waiter) | 264 ns | 40 to 60 ns (D323's estimate) |
| `SetEvent` nobody waits for | one gateway call (~130 ns) | one `lock cmpxchg` (~5 to 10 ns) |
| wait on an already signalled event/semaphore | one gateway call | one `lock cmpxchg` |
| `event-ping-pong`, `threadpool-work` | unchanged | unchanged (their cost is waking a sleeping thread, D323) |

Games' job systems signal events and semaphores that often have no
sleeping waiter (the worker is busy) and poll them with zero timeouts; that
is the case this targets.

## 2. Scope

**In:** events (manual and auto reset) and semaphores that are
*process-local*: unnamed, or named but never opened by another process of
the family, never inherited, never duplicated into another process.

**Out (always the gateway, as today):** mutexes (owner, recursion and
abandonment stay in the engine), threads, processes, timers, completion
ports; family objects (D272, shared across processes); `PulseEvent`;
`NtQueryEvent`/`NtQuerySemaphore`; alertable waits; waits with a non-zero
timeout that are not satisfied at once; wait-all; any wait that includes a
non-fast object.

## 3. State in guest memory

Each fast object gets one 32-bit **state word** in a guest-visible arena
that ntdll can read and write and the host also maps (the guest and host
share one address space since the ring gateway is gone, D323):

```
bit 31        SLOW     the host took the object back (family, inherited,
                       duplicated out): every guest op goes to the gateway
bit 30        WAITERS  at least one engine waiter is queued on it
bits 29..0    STATE    event: 0 or 1; semaphore: the current count
```

The arena is allocated in pages and never unmapped while the process
lives; a freed object's word is set to `SLOW` before it is reused, so a
stale pointer (a program that uses a handle after closing it) only ever
reaches the gateway. Guest-written garbage breaks only its own process
(the user's 2026-11-16 condition).

A **handle table** in the same arena maps a handle's index to
`{ word address, kind (event-manual, event-auto, semaphore), granted
access, semaphore maximum, generation }`. The host writes an entry under
the NT-layer lock when a fast object's handle is created or duplicated
inside the process, and clears it (generation bump) when the handle
closes. Guest ntdll reads the entry with a seqlock (generation before and
after); a mismatch or an empty entry means "use the gateway". Access is
checked from the entry exactly as the engine checks it
(`EVENT_MODIFY_STATE`, `SEMAPHORE_MODIFY_STATE`, `SYNCHRONIZE`); a missing
right goes to the gateway, which returns the same status as today.

## 4. The protocol

The invariant: **the guest changes STATE only when WAITERS and SLOW are both
clear, and only with a compare-and-swap that checks they are clear.** Every
host change to the word is an atomic RMW too.

- **Guest `SetEvent`:** CAS `{0,0,s} → {0,0,1}`; the previous state is `s`.
  Any other word (a waiter, slow) goes to the gateway.
- **Guest `ResetEvent`:** CAS `{0,0,s} → {0,0,0}`.
- **Guest `ReleaseSemaphore(n)`:** CAS `{0,0,c} → {0,0,c+n}` if `c + n <=
  maximum` (else `STATUS_SEMAPHORE_LIMIT_EXCEEDED`, as the engine).
- **Guest wait, single object, non-alertable:** event-auto: CAS `{0,0,1} →
  {0,0,0}`; event-manual: read `{0,0,1}`; semaphore: CAS `{0,0,c} →
  {0,0,c-1}` for `c > 0`. Success returns `STATUS_WAIT_0`. A zero timeout
  that finds it not signalled returns `STATUS_TIMEOUT` without the gateway
  only when the word is `{0,0,0}` (no waiter can be about to make it
  signalled for us: there is none). Anything else goes to the gateway.
- **Guest wait-any, all objects fast, non-alertable:** scan in index order,
  try each object's consume CAS; the first success returns
  `STATUS_WAIT_0 + i`, which is Windows' lowest signalled index *at the
  instant of its CAS*. If an earlier object was signalled meanwhile by
  another thread, the outcome is one Windows can also produce (the waits
  are not linearisable against concurrent signals there either). A zero
  timeout with nothing signalled and no WAITERS on any returns
  `STATUS_TIMEOUT`; otherwise the gateway.
- **Host, queuing a waiter on a fast object (engine lock held):**
  `fetch_or(WAITERS)`, then evaluate the object from the word it got back:
  if a guest CAS signalled it before the OR, the engine sees it and
  satisfies the waiter now; after the OR, every guest CAS fails and goes to
  the gateway, which takes the engine lock. When the last waiter leaves,
  the engine clears WAITERS with a CAS that keeps STATE.
- **Host signal/consume** (the gateway's set/reset/release, an I/O
  completion's event, a wait satisfied by the engine): CAS loops on the
  word, under the engine lock.
- **Wait-all** including a fast object: the engine sets WAITERS on every
  object of the set first (so no guest CAS can change any of them), then
  evaluates and acquires atomically under its lock as today, then clears
  the bits of the objects it does not keep a waiter on.
- **Taking an object back** (it becomes a family object, is inherited by a
  child, or duplicated into another process): under the engine lock,
  `fetch_or(SLOW)`, then copy STATE into the engine's own state and stop
  using the word; clear its handle-table entries. From then on it is an
  ordinary engine object.

Why no wake-up is lost: a guest signal never needs to wake anyone, because
it only happens when WAITERS is clear, and a waiter makes WAITERS set
before it evaluates the word; the OR and the CAS are on the same word, so
one of them sees the other.

## 5. What stays exactly as today

`NtQueryEvent`, `PulseEvent`, mutexes, alertable waits (queued user APCs
are delivered first, D243, and only the engine knows them), timeouts that
must sleep, and every refusal (bad handle, wrong type, access) all go to
the gateway. The statuses a program sees do not change; only who computes
them does, for the cases above.

## 6. Test plan

1. **The ntsync differential test (D69)** gains operations that run the
   guest fast path against the same word, interleaved with engine ops from
   other threads, and must still match `/dev/ntsync` exactly. It runs where
   the device exists (the development machine). **This is the reason this
   change is not implemented in the session that wrote this document: the
   VM has no ntsync (`CONFIG_NTSYNC is not set`), so D69's oracle cannot run
   there.**
2. Engine unit tests: WAITERS set before evaluation; a guest CAS racing a
   queued waiter (loom-style or a stress loop with barriers); wait-all with
   a guest signaller hammering one member; SLOW take-back with a guest
   holding a stale entry.
3. Guest conformance cases: `k32_*` events and semaphores, `m9_*` waits,
   every case that uses `SignalObjectAndWait`, `PulseEvent`, alertable
   waits, `DuplicateHandle` (in and out of process), inheritance into a
   child, and named objects opened by a child (family promotion).
4. Benchmarks: `wait-multiple`, `event-ping-pong`, `threadpool-work`,
   `critical-section-contention`, `srw-contention` (the last two must not
   move: they use `RtlWaitOnAddress`, not events).

## 7. Steps

1. The arena and the handle table (host writes, guest reads), with SLOW set
   everywhere: no behaviour change, every op still the gateway. Tests:
   table lifetime, generations, close/duplicate.
2. The engine reads and writes STATE through the word (CAS loops,
   WAITERS), still with no guest fast path. The differential test must pass
   unchanged.
3. Guest `SetEvent`/`ResetEvent`/`ReleaseSemaphore` fast paths.
4. Guest single-object waits, then wait-any.
5. Take-back on family promotion, inheritance and duplication out.

Each step is its own commit with its measurements.

## 8. Rejected

- **ntsync in the guest** (Wine's model): D69's reasons hold.
- **A fast path for mutexes:** owner and abandonment need the engine.
- **Lock-free wait-all:** cannot be atomic without the engine (D69).
- **Keeping state only in the engine and caching "no waiters" in the
  guest:** the cache is always stale by one signal; the word above is the
  smallest shared state that is correct.

# D539. One inbox per process, and a host thread that delivers other processes' posts

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M10
- **Amended by:** D540, D548, D579
- **Superseded by:** —

**Decision.** A message posted to another process's window does not wait
in an inbox per thread that the receiver's message waits include, as D538
said. Instead:
- **One inbox per process.** Each process in a region has a single inbox:
  a family event (D272) in its slot of the region's inbox table, made with
  the process's first window.
- **The record.** The poster writes a record (thread id, HWND, message,
  64-bit wParam and lParam, a sequence number) into the region's ring of
  8,192 posted records and sets the event.
- **Delivery.** A host thread of the receiving process, `minwine-inbox`,
  waits on the event. It takes every record for its process in sequence
  order and resets the event in the same locked step, then posts each
  record into the target thread's local queue as a local `PostMessage`
  does.
- **Waking.** That local post notifies the thread's readiness source
  (D331), so `GetMessage`, `PeekMessage`, `MsgWaitForMultipleObjects` and a
  sender's wait see the message with no change to any wait path.

It amends D538's inbox paragraph. Nothing else of D538 changes:
- every window procedure still runs on its own window's thread;
- only the owner writes its queues;
- a full ring is `ERROR_NOT_ENOUGH_QUOTA`, as a full queue is on Windows;
- a post to a window that is gone, or whose process has no inbox, is
  `ERROR_INVALID_WINDOW_HANDLE`.

## Why

D538's design needed three wait paths to include a family object next to
the queue's readiness source:
- `GetMessage`'s;
- `MsgWaitForMultipleObjects`'s, D331's single engine wait;
- a sender's wait.

Each would have had to drain the inbox when woken. Delivering through a
local post reuses D331's wake rules as they are, so a message from another
process cannot be lost between a look at the queue and a wait. One event
per process costs one host thread per process with windows, and the
thread exits when the process does.

## Order and limits

- **Order.** Posts keep each poster's order, and all posts their global
  order, by the ring's sequence number.
- **Time.** A posted message's time is the receiver's clock when it is
  delivered.
- **A dead process.** The sweep frees its inbox and the records posted to
  it, with its windows (D272, D538).
- **Thread messages.** `PostThreadMessage` to another process's thread is
  not part of this entry. It stays `ERROR_INVALID_THREAD_ID`, as D334 says.

## Sends

Sends (D538 step 4) use the same inbox and thread for their records. The
reply path is decided with them.

## Rules out

- A receiver thread draining the region itself in its message waits.
- Delivery that runs a procedure or calls into another process.

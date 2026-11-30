# D540. Sends across processes: a proxy queue, send and reply records, and a data pool

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** D541, D548, D600
- **Superseded by:** —

**Decision.** `SendMessage`, `SendMessageTimeout`, `SendNotifyMessage`
and `SendMessageCallback` to another process's window go through the
region's ring and the receiver's inbox thread (D539). Neither process
calls into the other.

**The sender.**
- A send to a foreign window (D538) writes a *send* record into the ring
  and sets the receiver's inbox event. The record holds:
  - the HWND and the thread that owns it;
  - the message and its 64-bit wParam and lParam;
  - the sender's process slot and thread id;
  - a key.
- A synchronous send (`SendMessage`, `SendMessageTimeout`,
  `SendMessageCallback`) also queues an *outgoing* envelope in the
  sender's own queues, under that key.
  - The sender waits on that envelope, as for a send to another thread
    of its own process (D235, D329).
  - While it waits it serves the sends that reach it, which is what makes
    nested sends work in both directions.
  - Timeouts, `SMTO_BLOCK` and `SMTO_NOTIMEOUTIFNOTHUNG` keep their local
    meaning.
- A `SendNotifyMessage` writes a *notify* record and returns at once.

**The receiver.**
- Each process with an inbox has a *proxy queue*, thread id 1, which is
  never a guest thread id.
- The inbox thread turns each send record into a local send from the
  proxy queue to the window's thread. A synchronous one gets the new kind
  `SendKind::Proxy`, which `InSendMessageEx` reports as `ISMEX_SEND`; a
  notify is an ordinary notify. The window procedure runs on its own
  thread, through the existing receive path.
- When the procedure returns, its result comes back to the proxy queue as
  a local result does. The inbox thread writes a *reply* record (the key
  and the result) into the ring for the sender's inbox.
- The sender's inbox thread completes the outgoing envelope with the
  result. That wakes the waiting thread through its readiness source
  (D331), or queues the callback of a `SendMessageCallback`.

**Records in the ring.**
- A record waiting for its answer stays in the ring, marked *taken*, until
  the receiver replies.
- If the receiver dies first, the sweep (D272) turns each taken or pending
  send to it into a *dead* reply for the sender. The sender's call then
  returns 0, as D538 says for a receiver that ends.
- If the sender is gone when the reply comes, the reply is freed with its
  inbox.
- A reply that arrives after `SendMessageTimeout` has given up finds no
  outgoing envelope, and is dropped.

**WM_COPYDATA.**
- It is the one message whose lParam points at data that crosses (D538's
  `ERROR_MESSAGE_SYNC_ONLY` holds for every other pointer message).
- The sender copies `cbData` bytes into a slot of the region's data pool:
  64 slots of 64 KiB each. It sends `dwData` in the record's lParam and the
  slot's number with it.
- A larger `cbData` is refused with `ERROR_INVALID_PARAMETER`. A full pool
  is `ERROR_NOT_ENOUGH_QUOTA`, as a full ring is.
- The receiver's inbox thread frees the slot when it takes the record. It
  builds a `COPYDATASTRUCT` and the data in a private allocation of its own
  process, and passes that address as lParam. It releases the allocation
  once the procedure has returned, not when the sender is answered: the
  proxy queue gets a second completion for that (below).
- Host threads that write guest memory install the fault handlers for
  guarded copies first, as the I/O reactor's does (D255).

It amends:
- **D538:** the step 4 rules for sends are these;
- **D539:** its "Sends" paragraph.

## Why

A send has to wait for an answer that only the receiver's window thread
can produce, and the sender must keep serving its own sent messages
meanwhile. The local send machinery (D235, D329) already does both for
threads of one process. The proxy queue makes another process's send look
like a local one to the receiver. The outgoing envelope makes the reply
look like a local result to the sender. So no wait path changes, and the
rule of D538 that only an owner writes its queues still holds.

## Limits

- **Not observed natively yet.** `SMTO_ABORTIFHUNG`'s idea of a hung
  receiver is not modelled: a receiver counts as hung only by not
  answering before the timeout. Step 5 of phase 4 is the native run for
  it.
- **UIPI.** A broadcast post's last error (probe line
  `window-child-broadcast-post`) is 5 on Windows and 0 here. No rule is
  taken for it until the native run shows where it comes from.
- **`ReplyMessage`.** It answers a send from another process as it does a
  local one. The proxy queue gets the result at once, and the inbox thread
  writes the reply. A second completion, when the procedure returns, tells
  the inbox thread that what the call borrowed (a WM_COPYDATA copy) can be
  freed.

## Rules out

- Running another process's window procedure in the sender, or sharing
  guest memory to pass pointers other than WM_COPYDATA's.
- A second ring or a second host thread for replies.

# D548. Cross-process sends: an indexed ring, and replies from the window thread

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M10
- **Amended by:** D600
- **Superseded by:** —

**Decision.** The region's ring of posted records (D539, D540, D541) and
the inbox threads that serve it change in five ways. What a program can
observe stays the same, except for the ordering point under "Order".
- **Each inbox is a list.** Each member's inbox entry holds the head and
  tail of a FIFO list of the records waiting for that member. Free records
  form a free list in the region's header.
  - A post, a send, a notify, a reply and a withdrawal mark are appended to
    their member's list under the region lock.
  - `take_inbox` unlinks the whole list. It no longer reads all 8,192
    records.
  - Allocating a record pops the free list instead of searching for a free
    one.
  - A taken send that waits for its answer is on no list. Its receiver
    answers it by record number and sequence, as before.
- **A withdrawal names its record.** A sender that times out withdraws the
  record that `send_to_window` returned to it, checked by sequence number
  and key. It no longer searches the ring for its key.
- **The window thread answers.** The proxy queue's table of sends being
  answered (record, sequence, WM_COPYDATA copy) moves from the inbox thread
  into the process's queues.
  - The thread that produces the result writes the reply record into the
    ring. That is the window thread when the procedure returns or calls
    `ReplyMessage`, or any thread that ends the send otherwise (the
    receiver's thread exits, the window is gone).
  - The inbox thread is no longer woken to answer. It is still woken once
    the procedure has returned, but only for a send that borrowed a
    WM_COPYDATA copy, which it then frees.
  - The locks are taken in the order that already exists: the process's
    window state first, then the region.
- **A foreign window is found without its texts.** A send checks whether
  its window belongs to another process from the window table's owner
  field. It no longer reads the published class and title.
- **WM_COPYDATA copies are reused.** The receiver keeps freed copy
  allocations, each one `COPYDATASTRUCT` plus 64 KiB (the largest
  `cbData` D540 allows). It reuses them instead of reserving and releasing
  memory for each message. A reused copy is rewritten up to `cbData` only.

**Order.** Records reach an inbox in the order they were appended, not
sorted by sequence number. Each poster's posts keep their order, as D539
requires. A reply now takes its place by when it was written, not by the
sequence number of the send it answers. So a message the receiver posts
before it answers reaches the sender before the answer does, as on
Windows, where both go through the server in order.

**Consequences.** The region's layout version changes from 4 to 5 (D537,
as D543 did). A live region of version 4 is refused, and recreated once
nothing uses it. The sweep (D272) still reads every record of a member
that died, which happens rarely, and it keeps the lists consistent.

It amends:
- **D539:** take every record, sorted by sequence number;
- **D540:** the inbox thread writes the reply record, and the sender
  withdraws by searching for its key;
- **D541:** the withdrawal is by record.

## Why

The benchmark workloads of D547 measured a cross-process round trip at
29.8 µs (`send-message-process`) and 32.3 µs (`copydata-process`). Wine
11.22 takes 10.5 µs and 11.0 µs. A same-process send between threads
takes 1.96 µs.

A profile of `send-message-process` (perf, user cycles) put 69 % of all
cycles in the inbox threads' `take_inbox` loop. Timing it inside the build
showed:
- **The scans.** Each call reads 8,192 records of 80 bytes (640 KiB) under
  the region lock, which takes 7.7 µs in the receiver and 6.1 µs in the
  sender. A round trip makes three such calls: the receiver's on the send,
  the receiver's on the window thread's answer (finding nothing), and the
  sender's on the reply. All three are on the critical path, about 21 µs.
- **The hops.** A round trip makes five thread hops:
  - the sender to the receiver's inbox thread;
  - that thread to the window thread;
  - the window thread back to the inbox thread;
  - the inbox thread to the sender's inbox thread;
  - that thread to the sending thread.
  Wine makes four: through wineserver, out and back.

The lists remove the scans. Answering from the window thread removes the
third hop, so a round trip makes four hops, as Wine's does. The other two
changes remove smaller fixed costs from every send: the reads of a
window's texts, and an mmap/munmap pair and a page fault for every
WM_COPYDATA.

**Result.** With all five changes, measured the same way (30 samples,
median): `send-message-process` 7.16 µs against Wine's 10.42 µs, and
`copydata-process` 8.26 µs against 10.61 µs. Same-process sends did not
change: `send-message-thread` 1.93 µs, `post-message` 0.81 µs.

## Rules out

- A sender's or receiver's message wait that drains the ring itself. D539
  rules it out and still does: the two remaining hops through the inbox
  threads stay.
- Spinning in the inbox threads to hide wake-up latency.

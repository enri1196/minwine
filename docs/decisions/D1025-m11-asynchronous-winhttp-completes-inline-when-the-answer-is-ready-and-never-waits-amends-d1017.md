# D1025. M11: asynchronous WinHTTP completes inline when the answer is ready, and never waits (amends D1017)

- **Status:** active
- **Recorded:** 2026-12-21
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

An asynchronous `WinHttpQueryDataAvailable` or `WinHttpReadData` is polled
once, at once, when it is submitted. Two outcomes:

- **The answer is ready** (data already received, or the end of the body):
  the operation completes inside the call, on the calling thread. The count
  goes to the caller's pointer (D1017), the bytes go to the buffer, and the
  `DATA_AVAILABLE` or `READ_COMPLETE` callback runs. All of this happens
  before the call returns TRUE, and no completion is queued.
- **It is not ready:** the call returns TRUE at once, and the operation
  completes later on the callback thread, as D751 describes.

The calling thread never waits for another thread. This replaces D1017's
wait, which the user rejected on 2026-12-21 ("we're essentially blocking").
The `settle` wait, its event and its 200 ms bound are removed.

## Why

- **What God of War Ragnarök needs.** It reads the count from its pointer
  right after the call returns, and expects an operation whose data is
  buffered to be over by then (D1017). That is exactly the "ready" case, so
  inline completion gives it what it needs without a wait.
- **Wine completes buffered operations on the calling thread too.** The
  Proton trace of D1017 (`pr3`) shows it, and Learn allows a status callback
  on the calling thread ("may be called on the same thread").
- **The wait was wrong in three ways:**
  - It blocked even when nothing was buffered, which cannot help, because
    the operation finished later anyway.
  - Its 200 ms timeout restarted on every pass. When a `READ_COMPLETE`
    callback started the next read, the caller stayed blocked until the
    whole chain ended.
  - Its callback ran on another thread while the caller waited. A caller
    holding a lock that the callback needs stalled for the full timeout.

## Rules

- Only these two operations complete inline, as in D1017. Send, receive and
  write keep D751's path.
- A callback that runs inline may start the next operation, and that one may
  complete inline too. Nesting is bounded: past a small depth, an operation
  that is ready is queued instead, so a large buffered body cannot grow the
  stack without limit. The depth is minwine's choice.
- The handle's busy flag and the order of D750 item 9 (the count, then the
  callback) are the same as on the callback thread.
- The pointer writes of D1017 stay.

## What is inferred

None of this has been observed on Windows:

- that Windows completes an operation on the calling thread when its data
  is already there (Learn's wording, and Wine's behaviour, not a native
  run);
- the nesting bound, which is minwine's.

Amends D1017: its wait is removed, and its pointer writes stay.

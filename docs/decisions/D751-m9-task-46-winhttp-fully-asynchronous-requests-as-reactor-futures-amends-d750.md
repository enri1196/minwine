# D751. M9 Task 46: WinHTTP fully asynchronous, requests as futures on the reactor, one completion queue and one callback thread per process (amends D750)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D1025, D1059, D1060
- **Superseded by:** —

**Decision.** A WinHTTP operation is a future that minwine's per-process
reactor (D218, D257, D723) drives, not a blocked thread. `MinwineHttp`
(syscall 158) submits an operation and returns; the request's hyper and
rustls futures run on the reactor's thread, woken by its ring completions.
Finished operations go to a per-process completion queue on the host,
signalled through an ordinary sync-engine event. In winhttp.dll one
callback thread per process waits on that event, drains the queue through
syscall 158 and calls each request's status callback. A synchronous
request submits the same way and waits for that request's completion on
the calling thread. There is no thread per request on either side. The
user decided on 2026-12-07 to make WinHTTP fully asynchronous along these
lines, and on the same day accepted tokio's `sync` feature, which hyper 1.x
requires (D750 item 1, `docs/dependencies.md` §1g): it stays the one
tokio crate, with no runtime, I/O driver or timer, and nothing in minwine
calls it.

This replaces D750 item 3's "Driving" paragraph (a guest thread driving
its request inside each call with a parking `block_on`) and D750 item 9's
worker thread per request. Everything else in D750 stands.

Evidence labels as in D750: **Learn** is Microsoft Learn's WinHTTP
reference, **inferred** is minwine's reading, waiting for a native run
(none taken for this entry). Nothing here was observed on Windows.

## 1. Where the futures run

- **One executor per process** (`http_client::rt::Exec`), made with the
  process's first request. A task is a boxed `Send` future. Its waker puts
  it on a ready queue; the first wake of a burst posts one run to the
  reactor, which polls the ready tasks on its own thread between ring
  passes (a new `Executor::post`, D257's command queue: the job runs once
  on the reactor's thread, without the NT-layer lock, before the next
  `io_uring_enter`). One run polls at most 256 tasks, then posts itself
  again, so a busy executor never starves the ring.
- **I/O stays D750's readiness model.** Sockets are non-blocking; a call
  that would block arms a one-shot `POLL_ADD` (`Executor::poll_once`)
  whose completion wakes the task. The reasons of D750 item 3 hold
  (hyper's traits lend borrowed buffers; no new opcode in D218's set).
- **Timers are reactor timeouts**: `Executor::sleep_once`
  (`IORING_OP_TIMEOUT` on the poll table) behind `hyper::rt::Timer`; each
  phase is raced against one (D750 item 6).
- **`hyper::rt::Executor`** spawns a connection's tasks (the
  `client::conn::http1` connection future, a tunnel's) onto the process
  executor as their own tasks, recorded in the request's task group, which
  cancels them when the connection is no longer needed.
- **TLS crypto runs inline** in the task's poll on the reactor's thread.
  The one blocking step on that path, building a session's rustls
  configuration (the host CA bundle is read and parsed once per process,
  the roots once per session), is done before the future is spawned, on
  the submitting guest thread outside the NT-layer lock; the future finds
  it cached.
- **DNS** stays glibc's `getaddrinfo` on a short-lived host thread per
  lookup whose result wakes the task (D750 item 3); an IP literal
  (`127.0.0.1`, `::1`) is parsed in place, with no thread.
- **No reactor** (`MINWINE_IO_URING=off`, a failed ring, the NT layer's
  unit tests): a refused post, poll or timeout leaves the work on the
  executor's ready and deferred lists, and the threads waiting for
  completions run it: each waits at most 10 ms while such work is left,
  then runs the executor inline (D749's fallback, applied to the waiter).
  The executor nudges them (sets the completion event, notifies the
  synchronous waiters) when work becomes deferred.

## 2. The completion queue

- Per process, in the NT layer (`nt_layer::http`): a FIFO of finished
  operations, each the request's host id, its tag (the guest's
  `HINTERNET`), the operation, its `Outcome` and its data (a `RECEIVE`'s
  headers answer, a `READ`'s bytes).
- Signalled through an **auto-reset NT event** that winhttp.dll creates
  with `NtCreateEvent` and registers once with the new operation
  `QUEUE` (12). The host keeps the event's sync-engine object and sets it
  from the reactor's thread (`Engine::set_event`), as D749's event
  selection does. The callback thread's wait is an ordinary
  `NtWaitForSingleObject`, so thread and process termination end it (D72).
- `DRAIN` (13) returns the oldest completion with its record, or "empty"
  with the wait the caller should use (0: until signalled; 10 ms while the
  executor has deferred work, item 1). A completion that does not fit the
  caller's buffer stays queued (`STATUS_BUFFER_TOO_SMALL` with the size).
  `DRAIN` runs without the NT-layer lock.
- At most one operation per request is in flight (D750 item 9's busy rule,
  checked by the host too), so a request's completions leave the FIFO in
  the order they were submitted.

## 3. The callback thread

- winhttp.dll creates **one callback thread per process** with
  `CreateThread`, at the first asynchronous operation (the first
  `WinHttpSendRequest` on an asynchronous session), not at
  `WinHttpOpen`: a program that opens an asynchronous session and makes no
  request (OpenTTD 15.3's scripted, offline run, D750 item 14) gets no
  thread. It lives until the process ends.
- It waits on the event, then drains until the queue is empty. For each
  completion it checks, under the handle table's lock, that the handle is
  still the request with that host id and is not closing, clears the busy
  flag (so the callback may start the next operation, as OpenTTD does),
  notes that a callback is running on the handle, and calls the callbacks
  in D750 item 9's per-request order: `SENDREQUEST_COMPLETE`; `REDIRECT`
  per followed redirect, then `HEADERS_AVAILABLE`; `DATA_AVAILABLE`;
  `READ_COMPLETE` (the bytes copied into the program's buffer first);
  `SECURE_FAILURE` before the `REQUEST_ERROR` of a failed handshake;
  `REQUEST_ERROR` with the API id of the failed call. Requests interleave
  freely; each request's own callbacks keep this order.
- **Where Windows differs.** Learn says only that the callback "can be
  called in a thread context different from the thread that initiated the
  request" and must be reentrant; WinHTTP's own pool of worker threads,
  and how many callbacks run at once for different requests, are
  inferred, not documented. Learn's `WinHttpReadData` remarks say a read
  can complete synchronously, with `READ_COMPLETE` called inside
  `WinHttpReadData` on the calling thread (hence its warning about stack
  depth when the callback reads again); minwine never does that: every
  completion of an asynchronous request comes from the callback thread,
  after the call returned (allowed by Learn's wording; a program that
  handles both cases handles this one). Callbacks of different requests
  never run concurrently in minwine (inferred to differ: Windows may run
  them on several pool threads).
- Busy rule unchanged: a second asynchronous call on a request before the
  first's completion was delivered fails with
  `ERROR_WINHTTP_INCORRECT_HANDLE_STATE` (12019). An asynchronous call
  whose arguments or state the host rejects at submission (a header line
  that is not a header, a phase error) fails at once with that error and
  no completion (inferred: Windows checks these in the call).

## 4. Synchronous requests

A request of a session without `WINHTTP_FLAG_ASYNC` (`OPEN_REQUEST` says
which, a new flag) submits the same operation; the host runs the same
future on the reactor, stores the completion on the request instead of
the queue, and the calling thread waits for it inside the same
`MinwineHttp` call, parked in the sync engine on a ready source the
completion notifies (so termination ends the wait, D72). One code path:
`SEND`, `RECEIVE`, `AVAILABLE` and `READ` return the completion's outcome
and data in their reply. `SECURE_FAILURE` and `REDIRECT` are still
delivered on the calling thread before the call returns (D750 item 9).

## 5. Cancellation and closing

- `WinHttpCloseHandle` on a request marks it closing, then `CLOSE` on the
  host: the request's future is dropped (its sockets close, its ring polls
  and timeouts are removed), its connection tasks are cancelled, a
  completion still queued for it is discarded, a synchronous caller
  waiting on it returns `ERROR_WINHTTP_OPERATION_CANCELLED`, and its host
  state is freed.
- When the closing thread is not the callback thread and a callback for
  the handle is running, it waits for that callback to return (an event
  the callback thread sets). Then, if an asynchronous operation was in
  flight, it delivers `REQUEST_ERROR` with
  `ERROR_WINHTTP_OPERATION_CANCELLED` and the operation's API id (D750
  item 9), then `HANDLE_CLOSING` last, and frees the handle. So once
  `WinHttpCloseHandle` returns no callback for that handle runs, as in
  D750 (stricter than Learn requires; Windows may deliver
  `HANDLE_CLOSING` later from its pool, inferred). Closing from inside the
  handle's own callback delivers `HANDLE_CLOSING` there.
- `CANCEL` stays: it ends the operation in flight with
  `ERROR_WINHTTP_OPERATION_CANCELLED`, delivered as its completion.
- **Process exit** (`NtTerminateProcess` of the current process) closes
  every request and session: the executor drops every task, which removes
  their polls and timeouts and closes their sockets; the queue is emptied.
  The callback thread ends with the process's other threads.

## 6. ABI

New operations `QUEUE` (12, handle 0, input the event's NT handle) and
`DRAIN` (13, handle 0; output `Outcome`, a 24-byte `Completion` record
`{tag: u64, id: u64, operation: u32, wait_ms: u32}`, the data).
`RequestHeader` grows to 40 bytes with `tag` (u64, offset 32);
`request_flags::ASYNC` (0x10) marks an asynchronous request. For an
asynchronous request `SEND`, `RECEIVE`, `AVAILABLE` and `READ` answer an
`Outcome` at once: error 0 means accepted, a completion follows. A
`RECEIVE` completion's data is the `HEADERS` answer, so no second call
fetches the headers. `docs/abi.md` lists the details.

**What this rules out.** A guest or host thread per request; a guest
thread driving a request's futures; a second executor thread beside the
reactor's; delivering an asynchronous completion on the calling thread;
a callback for a handle after `WinHttpCloseHandle` returned.

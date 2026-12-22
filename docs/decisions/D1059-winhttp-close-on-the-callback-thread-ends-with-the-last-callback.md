# D1059. M11: a WinHTTP request closed on the callback thread ends with its last callback (amends D751)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When `WinHttpCloseHandle` runs on the callback thread while another thread is
inside an inline callback for the same request, it returns TRUE at once and
leaves the end of the close to the last of the request's callbacks to return.
The thread that ran that callback then delivers `REQUEST_ERROR` with
`ERROR_WINHTTP_OPERATION_CANCELLED`, if an operation was in flight, then
`HANDLE_CLOSING`, and frees the handle. The user chose this on 2026-12-22.

## Why

- `HANDLE_CLOSING` is the last callback for a handle (Learn), so a program
  frees the request's memory there. It must not come while another callback
  for the handle still runs.
- D751 item 5 has the closing thread wait for a running callback, except when
  it is the callback thread, which would have waited for itself. Every
  asynchronous callback ran on that thread, so nothing else could be running.
- D1025 lets a callback run on the thread that called
  `WinHttpQueryDataAvailable` or `WinHttpReadData`. A close on the callback
  thread then delivered `HANDLE_CLOSING` during such a callback. Case
  `m11_winhttp_inline` part (e) reproduced it in every round.

## Rules

- Every other close is as in D751: a close on another thread waits for the
  callbacks of other threads, and a close with no other callback running
  delivers `HANDLE_CLOSING` before it returns.
- The handle is invalid from the start of the close, deferred or not.
- In the deferred case, callbacks for the handle can still run after
  `WinHttpCloseHandle` returned: the ones already running, `REQUEST_ERROR` and
  `HANDLE_CLOSING`. This amends D751's "a callback for a handle after
  `WinHttpCloseHandle` returned", which it ruled out.

D1025 already amended D751 item 3 (a completion of an asynchronous request may
run on the calling thread) without saying so. D751's header now names both.

## What this rules out

Waiting on the callback thread. It would hold back the callbacks of every
other request, and would deadlock when the other callback needs a lock that
the closing callback holds.

## What is inferred

Nothing here was observed on Windows. Learn says that `HANDLE_CLOSING` is the
last callback. That Windows may deliver it after `WinHttpCloseHandle` returned
is inferred, as in D751.

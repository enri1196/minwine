# D1255. M11: asynchronous sockets without a window or a buffer (amends D1203)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`WSAAsyncGetHostByName` takes a NULL window and a NULL buffer and gives a
request. D1203 had inferred WSAEINVAL and WSAEFAULT from the call itself.
Native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`) gave no error for either, in
both widths ("observe name request without a window 0", "without a buffer 0").

- **NULL window:** the message is posted to no window, which reaches the calling
  thread's queue as `PostMessage` documents. That it does so on Windows is
  inferred.
- **NULL buffer:** the message carries the error. It is WSAENOBUFS with the size
  needed if the given length is too small, else WSAEFAULT (inferred).
- A window that is not NULL and does not exist is still WSAEINVAL (inferred;
  not asked).

Three lines failed there without saying what Windows answered. minwine is
unchanged there, and `m11_async_sockets` prints the answers for the next run:

| line | D1203's rule | known from the run |
|---|---|---|
| disconnect data | WSAENOPROTOOPT | something else; a send after it was WSAESHUTDOWN, so the sending side was shut down |
| `lEvent` 0 without a window | success | not that |
| cancelling a request that has answered | WSAEALREADY, as Learn has it | something else |

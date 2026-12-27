# D1203. M11 WoW64: the window-message calls of Windows Sockets (amends D749, D801)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1255, D1325, D1441
- **Superseded by:** —

**Decision.** ws2_32 exports `WSAAsyncSelect`, `WSAAsyncGetHostByName`, `WSACancelAsyncRequest` and `WSASendDisconnect`, in both widths. wsock32 forwards the first three at ordinals 101, 103 and 108, the ones BioShock imports. The ordinals are those native runs 48735496584 and 48747319914 listed. advapi32 exports `TraceMessage`. The rest follows Microsoft's documentation; no Windows run was made for this entry.

## WSAAsyncSelect

- It is `WSAEventSelect` (D749 item 7) with one event shared by every selected socket. A worker thread in ws2_32 waits for the event, takes each socket's record and posts one message per network event. The NT layer needed nothing new for it.
- The record gives an event once, until the call that enables it again. That is also Learn's rule for the messages.
- Learn's other rules hold: the socket becomes non-blocking, `lEvent` 0 ends the messages, `WSAEventSelect` and `WSAAsyncSelect` cancel each other, and an accepted socket has the listening one's selection.
- ws2_32 loads user32 when a call first names a window, and does not import it.
- Inferred:
  - When one record holds several events, the messages come in the order connect, accept, out-of-band, read, write, close.
  - At most 1024 sockets have a selection. One more is WSAENOBUFS.
- A message already posted when the socket is closed stays in the queue, as Learn warns.

- A `recv` or an `accept` now enables its event again after the host call, not before it. The poll could otherwise see the data that the same call was about to take, and post one FD_READ too many. That holds for `WSAEventSelect` as well (D749 item 7).

## Name requests

- Each request runs `gethostbyname`'s lookup on a thread of its own and writes the `hostent` into the caller's buffer. The low half of `lParam` has the size used, or the size needed with WSAENOBUFS.
- After a successful `WSACancelAsyncRequest` the buffer is not written and no message comes.
- Inferred: a window that does not exist is WSAEINVAL and a NULL buffer is WSAEFAULT, both from the call itself. More than 64 requests at once is WSAEWOULDBLOCK.
- The other lookups (`WSAAsyncGetHostByAddr`, the protocol and service ones) stay missing: nothing imports them.

## Sending after a shutdown

`WSASendDisconnect` is `shutdown(SD_SEND)`. Disconnect data is WSAENOPROTOOPT, since TCP has none. Its test showed that a send after `shutdown` failed with WSAECONNRESET, the usual meaning of the host's `EPIPE`. The NT layer now remembers that the program shut the sending side down, and the send is WSAESHUTDOWN, as Learn documents.

## TraceMessage

The call writes to an event tracing session. minwine has none, and no function that gives out a session handle, so every handle is ERROR_INVALID_HANDLE.

## Coverage

`m11_async_sockets` and `m11_wow64_async_sockets` for the sockets, over loopback; `m11_game_calls` and `m11_wow64_game_calls` for `TraceMessage`; `a_send_after_shutdown_is_wsaeshutdown` in the NT layer's tests.

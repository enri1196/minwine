# D749. M9 Task 46: ws2_32 (Winsock 2) over host sockets and the io_uring reactor (amends D735)

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D914, D1074, D1075, D1203, D1441, D1657
- **Superseded by:** —

**Decision.** ws2_32.dll becomes a guest DLL (`guest-dlls/ws2_32`, base
`0x3FF8_2500_0000`) that exports exactly the functions listed below, each
at its Windows ordinal. ws2_32 leaves `docs/absent-dlls.txt` (amends D735).
Every other ws2_32 export stays absent, so a static import of it binds to a
fail-closed thunk and `GetProcAddress` returns NULL (D54, D735). No export
succeeds without doing its work. A socket is an NT handle to a new object
kind backed by one host socket descriptor. Every socket call goes through
one minwine-private syscall, `MinwineSocket`. Calls that wait do so through
the io_uring reactor's one-shot `POLL_ADD` and the sync engine, never under
the NT-layer lock. Pure logic lives in `crates/winsock` (no_std). The
user's brief of 2026-12-07 asked for this slice and its thirteen questions.
The answers are below.

Evidence labels: **observed** means seen on Windows. Here that is only the
export table of ws2_32.dll 10.0.26100.9818 x64, from Microsoft's symbol
server (sha256 `d4dbce97…1a4b`), with ordinal base 1; the list is filed in
`docs/m9-evidence/task46-winsock/exports-26100.9818.txt`. **Learn** and
**SDK** mean the documentation and the Windows SDK headers. **inferred**
means neither: minwine's reading, waiting for a native run (the prepared
`.github/workflows/m9-winsock-windows.yml`, not yet run).

## Exports

By ordinal (observed, and as the user listed them): accept 1, bind 2,
closesocket 3, connect 4, getpeername 5, getsockname 6, getsockopt 7,
htonl 8, htons 9, ioctlsocket 10, inet_addr 11, inet_ntoa 12, listen 13,
ntohl 14, ntohs 15, recv 16, recvfrom 17, select 18, send 19, sendto 20,
setsockopt 21, shutdown 22, socket 23, gethostbyaddr 51, gethostbyname 52,
gethostname 57, WSAGetLastError 111, WSASetLastError 112, WSAStartup 115,
WSACleanup 116, __WSAFDIsSet 151.

By name, each at its observed ordinal: FreeAddrInfoW 26 (optional),
GetAddrInfoW 31 (optional), GetNameInfoW 33 (optional), WSACloseEvent 45,
WSACreateEvent 50, WSADuplicateSocketW 59, WSAEnumNetworkEvents 64,
WSAEventSelect 67, WSAIoctl 78, WSAPoll 88, WSAResetEvent 95 (optional),
WSASetEvent 100, WSASocketA 119, WSASocketW 120,
WSAWaitForMultipleEvents 124 (optional), freeaddrinfo 191,
getaddrinfo 192, getnameinfo 193, inet_ntop 194, inet_pton 195
(optional). The optional ones cost nothing new: each reuses a required
path. Windows gives `freeaddrinfo` and `FreeAddrInfoW` one address, and the
same for `htonl`/`ntohl` and `htons`/`ntohs` (observed). minwine also
shares one implementation between each pair.

Not exported: getprotobyname 53, getservbyname 55 and getservbyport 56
are imported by Python's `_socket.pyd` and by `libcrypto-3.dll`, which
OpenTTD and Chocolate Doom do not load at start. The brief says "exactly
these exports", so they stay absent. Adding them is an open question for
the user. Also out of scope and absent: overlapped I/O, completion ports,
`AcceptEx`/`ConnectEx` (and `SIO_GET_EXTENSION_FUNCTION_POINTER`),
`WSAAsyncSelect`, wsock32, mswsock, raw sockets, IPX, Bluetooth, QoS,
layered providers, and Winsock 1.x behaviour beyond version negotiation.
Nothing here closes a door to them: see "Later work".

## 1. A SOCKET is an NT handle

`socket` returns a handle to a new object kind, `Object::Socket`, which
holds one host socket descriptor plus Winsock's own state: family, type,
protocol, blocking mode, timeouts, connect progress, event selection, and
whether its last handle is closed. The SOCKET value is the handle value.
`closesocket` closes the handle, after checking that it names a socket
(`WSAENOTSOCK` otherwise). `CloseHandle` on a socket also closes it, and
`DuplicateHandle` duplicates it. The host descriptor is always
`O_NONBLOCK` and close-on-exec. Windows' blocking behaviour is built on
top (item 3), so no host call ever blocks a broker thread.

The object kind is new rather than a variant of `Object::File`. Each file
path then refuses a socket by default (fail closed) instead of reaching a
host `read` by accident. To file queries a socket answers as follows:
- `NtQueryVolumeInformationFile(FileFsDeviceInformation)` returns
  `FILE_DEVICE_NAMED_PIPE`, so `GetFileType` gives `FILE_TYPE_PIPE`
  (inferred; widely relied on, not observed here).
- `NtReadFile` and `NtWriteFile` on a socket, and so `ReadFile` and
  `WriteFile`, fail with `STATUS_NOT_SUPPORTED` (`ERROR_NOT_SUPPORTED`).
  This is a recorded limit: Windows lets a non-overlapped socket be read
  and written that way through AFD. No selected program does it; the
  CRT's `_open_osfhandle` on a socket is the likely first user.
- Every other file call (information classes, flush, locks, change
  notifications, sections, `NtDeviceIoControlFile`) answers
  `STATUS_OBJECT_TYPE_MISMATCH` or `STATUS_INVALID_DEVICE_REQUEST`, as
  for the CNG device.
- A wait on a socket handle (`WaitForSingleObject(s)`) fails with
  `STATUS_OBJECT_TYPE_MISMATCH`. Windows signals the underlying file
  object (inferred). Programs wait on `WSAEventSelect` events instead.

## 2. Call path: a private syscall, not AFD

One Broker syscall, `157 MinwineSocket` (D9's private-call shape, like
`MinwineConsole`, D651):
`MinwineSocket(Handle, Operation, Input, InputLength, Output,
OutputLength, ReturnLength)`. The operations, records and limits are in
`nt_types::socket`. Input is copied in at decode, at most
`MAX_TRANSFER` (1 MiB), and output is a guest range of at most the same.
The host work is in `nt_layer::sockets`: state and metadata operations
under the lock, and the calls that move data or may wait as a `Wait` off
it (item 3). Host calls are in
`sys::ip` (sockets) and `sys::resolver` (glibc's resolver and
`getifaddrs`). None of these modules is named `network.rs`, which D737
already uses for sensapi.

AFD emulation was not chosen. That would mean `\Device\Afd` opened by
`NtCreateFile` with an extended-attribute record, and every operation as
an `NtDeviceIoControlFile` code with its own structures. It is the larger
surface, it is undocumented, and nothing in scope needs it. ws2_32 is the
only caller of `MinwineSocket`. A program that opens `\Device\Afd` itself
fails as before.

Errors cross the call as NTSTATUS values. A Winsock error `e` is
`0xE057_0000 | e` (severity error, customer bit, facility `0x057`). The
guest maps such a status back to `e`. It maps the few real statuses a
socket call can return as follows:
- `STATUS_INVALID_HANDLE` and `STATUS_OBJECT_TYPE_MISMATCH` give
  `WSAENOTSOCK`.
- `STATUS_ACCESS_VIOLATION` gives `WSAEFAULT`.
- `STATUS_INSUFFICIENT_RESOURCES` and `STATUS_NO_MEMORY` give
  `WSAENOBUFS`.
- Anything else gives `WSAEINVAL`.

## 3. Blocking without the NT-layer lock

The calls that move data or may wait (`accept`, `connect`, `send`,
`recv` and their variants, `select` and `WSAPoll`) make no host call
under the NT-layer lock, as D95 has a file's reads and writes. Under the
lock they only find the socket and check its Winsock state, then become
`Blocking::Socket`, and the gateway runs that op without the lock. A
send's bytes move from the request to the op without a copy. The op tries
the host call, non-blocking: a host call on an `O_NONBLOCK` descriptor
never waits. If it would block on a socket in blocking mode, the op arms
a one-shot reactor `POLL_ADD` on the descriptor for the events it needs,
through a new `Executor::poll_once` (D257's reactor; no epoll). The
poll's sink notifies a sync-engine `ReadySource`, and the thread waits on
that source with the call's timeout. On readiness the op tries its host
call again. A completed `accept` returns a `Finish` that inserts the new
handle under the lock. A call whose socket's last handle closed between
the dispatch and the op fails with `WSAEINTR`, as a waiting one does.

The other operations (create, bind, listen, shutdown, the names, options,
ioctls and event selection) are single non-blocking host calls that move
no data. They stay under the lock, as D95 leaves a file's metadata calls.

A blocking `connect` whose failure another thread's `select` or
`WSAPoll` noticed first takes the error that call kept for `SO_ERROR`,
or `WSAECONNREFUSED` if `SO_ERROR` already read it (inferred). It does
not poll the failed socket again.

What ends the wait:
- **Readiness**: the call is retried.
- **The timeout** (`SO_RCVTIMEO` for `recv`/`recvfrom`/`accept`,
  `SO_SNDTIMEO` for `send`/`sendto`/`connect`, none by default) fails
  the call with `WSAETIMEDOUT`.
- **`closesocket` from another thread**: when the socket's last handle
  closes, every op blocked on it is woken (each blocked op registers its
  source on the socket). The call fails with **`WSAEINTR` (10004)**.
  Learn says pending blocking calls "are canceled", without naming the
  error; `WSAEINTR` is inferred and the conformance case marks it
  `observe`. The host descriptor closes when the last op holding it
  ends.
- **Process or thread termination**: the engine's `cancel(owner)`
  (D72, D243) ends the wait, and the thread gets no reply, as for every
  other broker wait.

A Winsock blocking call is not alertable. The wait passes
`alertable: false`, so a queued user APC runs at the thread's next
alertable wait, not during `recv` (inferred: Winsock 2 has no blocking
hooks, and Learn lists no `WSA_IO_PENDING`-style APC delivery for
non-overlapped calls).

A blocking `send` sends everything before it returns: Windows does not
return a short count from a blocking send (Learn: "If no buffer space is
available within the transport system to hold the data to be transmitted,
send will block"). A non-blocking `send` returns what the host took, or
`WSAEWOULDBLOCK`.

## 4. Non-blocking mode

- `ioctlsocket(FIONBIO = 0x8004667E)` sets or clears the mode, and
  `FIONREAD = 0x4004667F` returns the host's `FIONREAD`. Both are SDK
  values, also accepted by `WSAIoctl`. `SIOCATMARK = 0x40047307`
  answers from the host's `SIOCATMARK`. Every other `ioctlsocket` command
  fails with `WSAEINVAL`.
- A non-blocking `connect` that has started fails with `WSAEWOULDBLOCK`
  (10035; Learn). The socket remembers the connect is in progress. A
  second `connect` while it is in progress gives `WSAEALREADY`, and one
  after it succeeded gives `WSAEISCONN` (Learn).
- Success shows in `select`'s writefds and failure in its **exceptfds**
  (Learn), never in writefds. `getsockopt(SO_ERROR)` gives the result.
  When minwine first sees the failure (`POLLERR`), it reads the host's
  `SO_ERROR` once, keeps the translated error, and answers it from
  `SO_ERROR` until it is read. Windows clears it on read (Learn: "the
  error code is reset").

## 5. select and fd_set

`fd_set` is `u_int fd_count; SOCKET fd_array[64]` (SDK, `FD_SETSIZE` 64),
8 + 64×8 bytes on Win64. Only the first `fd_count` entries are read, and
a count above 64 fails with `WSAEINVAL` (inferred). `nfds` is ignored.
`timeval` is two 32-bit `long`s, seconds and microseconds. A negative
member fails with `WSAEINVAL` (inferred), a NULL `timeval` waits forever,
and `{0, 0}` polls once. All three sets NULL or empty fails with
`WSAEINVAL` (Learn). A non-socket handle in a set fails with
`WSAENOTSOCK`. Results are compacted: each set keeps, in its original
order, only the sockets that are ready, and `fd_count` says how many. The
return value is the total over the three sets. `__WSAFDIsSet` is a plain
search of the first `fd_count` entries.

Readiness, from host `poll` revents plus the socket's state:
- **Readable**: data, end of stream, a pending connection on a
  listening socket, or a reset (`POLLIN`/`POLLHUP`/`POLLERR` on a socket
  with no connect in progress).
- **Writable**: `POLLOUT` on a connected socket, or a non-blocking
  connect that has completed.
- **Exception**: out-of-band data (`POLLPRI`), or a failed non-blocking
  connect.

The wait arms one poll per socket, all feeding one `ReadySource`, so a
`select` of 64×3 sockets is one engine wait, under D243's 64-object
limit. A socket whose last handle closes while a select waits on it
wakes the select, which then reports that socket readable (inferred).
`recv` on it then fails with `WSAENOTSOCK`. The NT layer tells the two
cases apart with two readiness bits of `nt_types::socket::ready`: `NVAL`
(not a socket when the call began: `select` fails with `WSAENOTSOCK`) and
`CLOSED` (closed during the wait: readable).

## 6. WSAPoll

The flag values are SDK values: `POLLRDNORM 0x100`, `POLLRDBAND 0x200`,
`POLLIN 0x300`, `POLLPRI 0x400`, `POLLWRNORM 0x10`, `POLLOUT 0x10`,
`POLLWRBAND 0x20`, `POLLERR 1`, `POLLHUP 2`, `POLLNVAL 4`.

Requested `events` translate to host interest as follows:
- `POLLRDNORM` and `POLLRDBAND` map to `POLLIN`.
- `POLLPRI` maps to `POLLPRI`.
- `POLLWRNORM` maps to `POLLOUT`.
- `POLLWRBAND` maps to `POLLOUT`.

Host `revents` translate back as follows, and only what was asked for is
reported, except the last three:
- `POLLIN` gives `POLLRDNORM`.
- `POLLPRI` gives `POLLPRI` if asked, else `POLLRDBAND` if asked.
- `POLLOUT` gives `POLLWRNORM`.
- `POLLERR`, `POLLHUP` and `POLLNVAL` are always reported.

`events` bits outside the SDK set fail the call with `WSAEINVAL`
(Learn), and so does a count of 0 (inferred). An entry with a negative
`fd` (`INVALID_SOCKET` included) is skipped and its `revents` cleared
(Learn). When every entry is skipped the call returns 0 at once, without
waiting out the timeout (inferred; Learn's `WSAEINVAL` "if none of the
sockets ... were valid" may mean this case, a question for the native
run). An entry whose handle is not a
socket gets `POLLNVAL`, and so does a socket whose last handle closes
while the call waits (inferred). A failed non-blocking connect reports
`POLLHUP | POLLERR` (inferred, `observe`). The timeout is in milliseconds,
negative meaning forever. The return value is the number of entries with
non-zero `revents`.

## 7. WSAEventSelect and WSAEnumNetworkEvents

The network event bits are SDK values: `FD_READ 1`, `FD_WRITE 2`,
`FD_OOB 4`, `FD_ACCEPT 8`, `FD_CONNECT 0x10`, `FD_CLOSE 0x20`. Their
indices into `iErrorCode[10]` are 0 to 5. `WSANETWORKEVENTS` is a `long`
followed by `int[10]`, 44 bytes.

`WSAEventSelect(s, hEvent, mask)`:
- The mask keeps the six bits above. The other bits of `FD_ALL_EVENTS`
  (0x3FF: `FD_QOS`, `FD_GROUP_QOS`, `FD_ROUTING_INTERFACE_CHANGE`,
  `FD_ADDRESS_LIST_CHANGE`) are accepted and never posted, since nothing
  here produces them. A bit above 0x3FF fails with `WSAEINVAL`
  (inferred).
- It puts the socket in non-blocking mode, then records `(event, mask)`
  and clears the socket's recorded network events. Learn: "issuing a
  WSAEventSelect for a socket cancels any previous ... for the same
  socket and clears the internal network event record".
- With a non-zero mask, `ioctlsocket(FIONBIO, 0)` fails with
  `WSAEINVAL` (Learn).
- A mask of 0 cancels the selection. The socket stays non-blocking.
- A NULL `hEvent` with a non-zero mask fails with `WSAEINVAL`
  (inferred).

The event is the sync-engine event behind `hEvent`, set from reactor
completions:
- For each event in the mask that is currently enabled, minwine arms a
  one-shot poll for its host interest.
- The poll's sink (on the reactor thread, without the NT-layer lock)
  records the network event and its error, disables it, and sets the
  event.
- Each event stays disabled until its re-enabling call (Learn), and a
  re-enabled event is polled again, so a level that persists posts
  again.

| event | recorded when | re-enabled by |
|---|---|---|
| FD_READ | data to read (host `POLLIN` with bytes to peek) | `recv`, `recvfrom` |
| FD_WRITE | first writable after connect/accept, or after a send that failed with WSAEWOULDBLOCK | `send`, `sendto`, `connect` (a WSAEWOULDBLOCK result) |
| FD_OOB | `POLLPRI` | `recv` with `MSG_OOB` |
| FD_ACCEPT | a connection pending on a listening socket | `accept` |
| FD_CONNECT | a non-blocking connect ends; error from `SO_ERROR` | (once per connect) |
| FD_CLOSE | end of stream (peek gives 0) or reset; error 0 or `WSAECONNRESET` | never: posted once |

A peer's close with data still unread posts `FD_READ`. `FD_CLOSE` comes
only after the data has been drained, once a later poll finds a zero-byte
peek. This is inferred: Learn says FD_CLOSE should be handled even if
data remains, so programs read until `recv` returns 0 either way.

`WSAEnumNetworkEvents(s, hEvent, lpNetworkEvents)` copies and clears the
record in one step under the socket's lock, then resets `hEvent` if it is
not NULL. Each `iErrorCode` slot of a recorded event carries its error.
The other slots are 0.

`WSACreateEvent` creates a manual-reset, non-signalled, unnamed event
(`NtCreateEvent`). `WSASetEvent`, `WSAResetEvent` and `WSACloseEvent` are
`NtSetEvent`, `NtResetEvent` and `NtClose`, returning FALSE on failure.
They need no `WSAStartup`. Their errors are Learn's:
`WSA_INVALID_HANDLE` (6) for a handle that is not an event,
`WSA_NOT_ENOUGH_MEMORY` (8) without memory, else
`WSA_INVALID_PARAMETER` (87). `WSAWaitForMultipleEvents` is
`NtWaitForMultipleObjects` with `WSA_WAIT_EVENT_0` 0,
`WSA_WAIT_IO_COMPLETION` 0xC0 and `WSA_WAIT_TIMEOUT` 0x102 (SDK). A count
outside 1 to 64 (`WSA_MAXIMUM_WAIT_EVENTS`), or a NULL array, returns
`WSA_WAIT_FAILED` with `WSA_INVALID_PARAMETER` (Learn).

## 8. Constants and layouts: explicit tables, never passed through

`crates/winsock` translates every Windows value to a neutral form, and
`sys::ip` turns that into the host's. No number is passed through because
it happens to match. Each table has a test, and each layout has size and
offset assertions.

Every Windows structure (`WSADATA`, `fd_set`, `timeval`, `WSAPOLLFD`,
`WSANETWORKEVENTS`, `hostent`, `addrinfo`, the `sockaddr`s, `linger`,
`ip_mreq`, `ipv6_mreq`, `INTERFACE_INFO`, `WSAPROTOCOL_INFOW`) and every
`MinwineSocket` record is declared once with `abi_struct!`
(`nt_types::abi::winsock`, `nt_types::socket`). ws2_32 reaches the
program's memory through guest-common's `GuestPtr` and `field!`, and the
host crates encode and decode with `Plain`, so no code spells a layout as
byte offsets (D688 rule 13).

Families, types and protocols:
- `AF_UNSPEC 0`, `AF_INET 2`, `AF_INET6 23`. Any other family fails with
  `WSAEAFNOSUPPORT`.
- `SOCK_STREAM 1`, `SOCK_DGRAM 2`. `SOCK_RAW 3` and the rest fail with
  `WSAESOCKTNOSUPPORT`.
- `IPPROTO_TCP 6` and `IPPROTO_UDP 17`, or 0 for the type's default.
  Any other protocol fails with `WSAEPROTONOSUPPORT`.
- The `sockaddr` family field is translated both ways (23 ↔ the host's
  10).

Socket options:
- `SOL_SOCKET` is 0xFFFF: `SO_DEBUG 1`, `SO_ACCEPTCONN 2`,
  `SO_REUSEADDR 4`, `SO_KEEPALIVE 8`, `SO_DONTROUTE 0x10`,
  `SO_BROADCAST 0x20`, `SO_LINGER 0x80`, `SO_OOBINLINE 0x100`,
  `SO_DONTLINGER ~0x80`, `SO_EXCLUSIVEADDRUSE ~4`, `SO_SNDBUF 0x1001`,
  `SO_RCVBUF 0x1002`, `SO_SNDTIMEO 0x1005`, `SO_RCVTIMEO 0x1006`,
  `SO_ERROR 0x1007`, `SO_TYPE 0x1008`.
- `IPPROTO_TCP`: `TCP_NODELAY 1`.
- `IPPROTO_IP` is 0: `IP_TTL 4`, `IP_MULTICAST_IF 9`,
  `IP_MULTICAST_TTL 10`, `IP_MULTICAST_LOOP 11`, `IP_ADD_MEMBERSHIP 12`,
  `IP_DROP_MEMBERSHIP 13`.
- `IPPROTO_IPV6` is 41: `IPV6_UNICAST_HOPS 4`, `IPV6_MULTICAST_IF 9`,
  `IPV6_MULTICAST_HOPS 10`, `IPV6_MULTICAST_LOOP 11`,
  `IPV6_ADD_MEMBERSHIP 12`, `IPV6_DROP_MEMBERSHIP 13`,
  `IPV6_V6ONLY 27`.
- Any other level or name fails with `WSAENOPROTOOPT`, and an option on
  a level whose family does not match fails with `WSAEINVAL` (inferred).
- A boolean option accepts any `optlen` of at least 1 and reads the
  first byte when `optlen` is below 4 (inferred, as Windows tolerates
  `BOOL`/`char` mixups). `getsockopt` writes a 4-byte `DWORD`/`BOOL`
  and sets `*optlen` to 4.
- `SO_LINGER` is two `u_short`s (`l_onoff`, `l_linger`), 4 bytes.
- `SO_RCVTIMEO` and `SO_SNDTIMEO` are `DWORD` milliseconds, 0 meaning
  forever. minwine keeps them itself, because the host descriptor is
  non-blocking.
- **`IPV6_V6ONLY` defaults to TRUE on Windows** (Learn), so minwine sets
  it to 1 on every `AF_INET6` socket at creation. Linux's default comes
  from `net.ipv6.bindv6only`.

Other values:
- `MSG_OOB 1`, `MSG_PEEK 2`, `MSG_DONTROUTE 4`, `MSG_WAITALL 8`. Other
  flags fail with `WSAEOPNOTSUPP`. `MSG_WAITALL` on a blocking stream
  socket loops until the buffer is full, the stream ends, or an error
  occurs.
- `addrinfo` (SDK, Win64) is `ai_flags`, `ai_family`, `ai_socktype`,
  `ai_protocol` (4 bytes each), `size_t ai_addrlen` at 16,
  `char *ai_canonname` at 24, `sockaddr *ai_addr` at 32 and
  `ai_next` at 40, 48 bytes in all. `ai_canonname` comes before
  `ai_addr`, the reverse of glibc's order.
- `AI_PASSIVE 1`, `AI_CANONNAME 2`, `AI_NUMERICHOST 4`,
  `AI_NUMERICSERV 8`, `AI_ALL 0x100`, `AI_ADDRCONFIG 0x400`,
  `AI_V4MAPPED 0x800`. Other flags fail with `WSAEINVAL`
  (`EAI_BADFLAGS`).
- `NI_NOFQDN 1`, `NI_NUMERICHOST 2`, `NI_NAMEREQD 4`,
  `NI_NUMERICSERV 8`, `NI_DGRAM 0x10`. `NI_MAXHOST` is 1025 and
  `NI_MAXSERV` is 32.
- Resolver errors map to `WSAHOST_NOT_FOUND 11001`, `WSATRY_AGAIN 11002`,
  `WSANO_RECOVERY 11003`, `WSANO_DATA 11004`, `WSAEINVAL`,
  `WSAEAFNOSUPPORT`, `WSAESOCKTNOSUPPORT`, `WSATYPE_NOT_FOUND 10109`
  (a service name that does not resolve) and `WSA_NOT_ENOUGH_MEMORY 8`.
  The `EAI_*` value `getaddrinfo` returns is the WSA code itself, as on
  Windows, where `EAI_NONAME` is `WSAHOST_NOT_FOUND`.
- `hostent` is `char *h_name`, `char **h_aliases`, `short h_addrtype`,
  `short h_length`, then `char **h_addr_list` at 24 (aligned), 32 bytes
  in all.
- `WSADATA` on Win64 is `wVersion`, `wHighVersion`, `iMaxSockets`,
  `iMaxUdpDg`, `char *lpVendorInfo` at 8, `szDescription[257]` at 16
  and `szSystemStatus[129]` at 273, 408 bytes in all. The Win64 order
  puts the three fields before the strings. `iMaxSockets` and
  `iMaxUdpDg` are 0 for version 2 (Learn), and `lpVendorInfo` is NULL.
  The description is `"WinSock 2.0"` and the status `"Running"`
  (inferred).
- `WSAPROTOCOL_INFOW` is 628 bytes (SDK).

Per-thread buffers: `gethostbyname` and `gethostbyaddr` share one
`hostent` buffer per thread, and `inet_ntoa` has its own 16-byte buffer
per thread. Lifetime rule (Learn): a result stays valid until the same
thread's next call of that family, and the buffers are freed when the
thread ends (`DLL_THREAD_DETACH`). They live in a TLS slot, as combase's
thread state does.

## 9. Errors and WSAStartup

- `WSAGetLastError` and `WSASetLastError` read and write the TEB's last
  error directly (`guest_common::ptr`), as kernelbase's
  `GetLastError`/`SetLastError` do, so `GetLastError` sees the same
  value.
- Every failing call sets it. A successful call leaves it alone,
  including `select` and `WSAPoll` (inferred; Learn does not say they
  clear it).
- One table in `crates/winsock` maps Linux errno to Winsock errors:
  `EAGAIN` → `WSAEWOULDBLOCK 10035`, `EINPROGRESS` → `WSAEWOULDBLOCK`,
  `EALREADY` → `WSAEALREADY 10037`, `EBADF` → `WSAENOTSOCK 10038`,
  `EADDRINUSE` → `WSAEADDRINUSE 10048`,
  `EADDRNOTAVAIL` → `WSAEADDRNOTAVAIL 10049`,
  `ENETDOWN` → `WSAENETDOWN 10050`, `ENETUNREACH` → `WSAENETUNREACH 10051`,
  `ECONNABORTED` → `WSAECONNABORTED 10053`,
  `ECONNRESET`/`EPIPE` → `WSAECONNRESET 10054`,
  `ENOBUFS`/`ENOMEM` → `WSAENOBUFS 10055`, `EISCONN` → `WSAEISCONN 10056`,
  `ENOTCONN` → `WSAENOTCONN 10057`, `ESHUTDOWN` → `WSAESHUTDOWN 10058`,
  `ETIMEDOUT` → `WSAETIMEDOUT 10060`,
  `ECONNREFUSED` → `WSAECONNREFUSED 10061`,
  `EHOSTUNREACH` → `WSAEHOSTUNREACH 10065`,
  `EMSGSIZE` → `WSAEMSGSIZE 10040`, `EACCES` → `WSAEACCES 10013`,
  `EINTR` → `WSAEINTR 10004`, `EMFILE` → `WSAEMFILE 10024`,
  `EOPNOTSUPP` → `WSAEOPNOTSUPP 10045`, `EINVAL` → `WSAEINVAL 10022`,
  `EFAULT` → `WSAEFAULT 10014`, `EAFNOSUPPORT` → `WSAEAFNOSUPPORT 10047`,
  `ENOPROTOOPT` → `WSAENOPROTOOPT 10042`. Any other errno gives
  `WSAEINVAL`.
- `WSAStartup` negotiates as Learn describes:
  - A requested version below 1.0 fails with `WSAVERNOTSUPPORTED`
    (10092), and `WSADATA` still carries 2.2 as `wHighVersion`.
  - Otherwise `wVersion` is the lesser of the request and 2.2, and
    `wHighVersion` is 2.2.
  - A NULL `lpWSAData` fails with `WSAEFAULT` (returned, not set).
  - Each success counts one, and `WSACleanup` takes one away.
  - Every socket function except the byte-order and `inet_*` helpers,
    `WSAGetLastError`/`WSASetLastError`, the event wrappers and
    `__WSAFDIsSet` fails with **`WSANOTINITIALISED` (10093)** before
    the first `WSAStartup` and after the last `WSACleanup`.
  - `WSACleanup` with a count of 0 fails with `WSANOTINITIALISED`.
  - The last `WSACleanup` leaves open sockets open (inferred; Learn
    says they are reset and closed, but no selected program relies on
    it, and closing handles behind a program's back is the riskier
    choice).
- The count lives in the guest DLL, guarded by an atomic.

## 10. The resolver

`getaddrinfo`, `getnameinfo`, `gethostbyname` and `gethostbyaddr` use the
host's glibc `getaddrinfo` and `getnameinfo`, called from `sys::resolver`
(the only unsafe code, with SAFETY comments). They are called inside a
`Blocking::Socket` op on a broker thread, so the NT-layer lock is never
held. At process exit the thread is not waited for: a broker call is
"parked" for D72's exit, its reply is dropped, and glibc's call ends on
its own. The results cross as a flat neutral list (`nt_types::socket`),
and the guest builds Windows' `addrinfo` chain with one heap block per
node (node, `sockaddr` and canonical name together), so `freeaddrinfo`
frees from the node it is given to the end.

Arguments are checked before anything is resolved:
- In `getaddrinfo`'s hints every field past `ai_protocol` must be 0 or
  NULL, else `WSANO_RECOVERY` (Learn). Flags outside the set of item 8
  fail with `WSAEINVAL`, among them `AI_RETURN_PREFERRED_NAMES`,
  `AI_FQDN`, `AI_FILESERVER` and `AI_DISABLE_IDN_ENCODING`, which have no
  host counterpart (the case observes `0x10000`). NULL node and NULL
  service together fail with `WSAHOST_NOT_FOUND` (Learn).
- `getnameinfo` with a NULL host (or service) buffer leaves that part
  out and looks nothing up for it. A buffer too small for the result
  fails with `WSAEFAULT` (inferred). Flags outside item 8's set fail with
  `WSAEINVAL`.
- `inet_ntop` with a buffer too small fails with
  `WSA_INVALID_PARAMETER` (Learn) and returns NULL. `inet_pton` returns 1,
  0 for text that is not an address of the family, or -1 with
  `WSAEAFNOSUPPORT` for another family and `WSAEFAULT` for a NULL
  pointer (Learn).

`gethostname` gives **"MINWINE"**, the same name as kernelbase's
`GetComputerNameEx` for every DNS format (D37, which keeps the host's
name out of the guest). The host cannot resolve that name, so it is
treated as the local host by name, case-insensitively, wherever a name
is resolved:
- `getaddrinfo`, `gethostbyname` and `GetAddrInfoW` of "MINWINE" resolve
  the host's own node name instead.
- If that fails, they give the loopback addresses, `127.0.0.1` and, for
  `AF_INET6` or `AF_UNSPEC`, `::1`.

This is an open question for the user: the alternative is the host's real
name, consistently in both DLLs. `gethostname` with a buffer shorter than
the name plus its NUL fails with `WSAEFAULT` (Learn).

## 11. Inheritance and WSADuplicateSocketW

Sockets from `socket` and `WSASocket` are inheritable unless created with
`WSA_FLAG_NO_HANDLE_INHERIT` (0x80) (Learn: "A socket handle created by
the WSASocket or the socket function is inheritable by default").
`WSASocketA`/`W` accept `WSA_FLAG_OVERLAPPED` (1), which every socket
from `socket` carries on Windows: such a socket works for every call
here, and an overlapped call on it still fails (item 12). A non-zero
group, or any other flag, fails with `WSAEINVAL` (inferred). D271
fails `CreateProcess` when an inheritable handle cannot cross, so sockets
cross. A new `Inherited::Socket` record carries the descriptor, through
D271's descriptor passing, with family, type, protocol, blocking mode and
timeouts. An event selection does not cross: the child's socket has none,
and it is non-blocking if the parent's was. The child's handle is the
same value, as for every inherited handle.

`WSADuplicateSocketW(s, pid, info)`:
- For the calling process's own id, it fills `WSAPROTOCOL_INFOW` (family,
  type, protocol, `iVersion` 2, provider name "MSAFD Tcpip [TCP/IP]" or
  "[UDP/IP]" (inferred), and a duplicate handle in `dwProviderReserved`,
  as a 32-bit value). `dwCatalogEntryId` carries minwine's mark
  `0x4D575344` so `WSASocket` can recognize the structure. `WSASocketW`
  or `WSASocketA` given that structure with `FROM_PROTOCOL_INFO` (-1)
  arguments returns that handle, once, and zeroes `dwProviderReserved`.
  A second use of the same structure fails with `WSAEINVAL` (inferred).
- For any other process it fails with **`WSAEINVAL`**. This is a recorded
  limit: Windows duplicates into the target process. glib calls it only
  when it spawns with inherited sockets.
- `WSADuplicateSocketA` is not exported.

## 12. WSAIoctl

Only these codes are realized:
- `FIONBIO` and `FIONREAD`, as `ioctlsocket`.
- `SIO_GET_INTERFACE_LIST` (`0x4004747F`), which OpenTTD 15.3's
  `NetworkFindBroadcastIPs` uses:
  - It returns one `INTERFACE_INFO` per IPv4 interface address: `u_long
    iiFlags`, then three 24-byte `sockaddr_gen` (`iiAddress`,
    `iiBroadcastAddress`, `iiNetmask`), 76 bytes each.
  - The flags come from the host's (`IFF_UP 1`, `IFF_BROADCAST 2`,
    `IFF_LOOPBACK 4`, `IFF_POINTTOPOINT 8`, `IFF_MULTICAST 0x10`; SDK
    values, translated from Linux's).
  - A buffer too small for all of them fails with `WSAEFAULT`, which is
    the signal OpenTTD's doubling loop expects.
  - The host's list comes from glibc's `getifaddrs`.

SDL2_net calls no `WSAIoctl`. Every other code fails with
`WSAEOPNOTSUPP`, including `SIO_GET_EXTENSION_FUNCTION_POINTER`, so a
program that looks up `AcceptEx` takes its fallback. Overlapped arguments
(`lpOverlapped` or `lpCompletionRoutine` non-NULL) fail with
`WSAEOPNOTSUPP` everywhere.

## 13. SO_REUSEADDR

`SO_REUSEADDR` maps to Linux's `SO_REUSEADDR`. On Linux it lets a
listening socket bind over `TIME_WAIT` connections. It does not let a
second socket bind a port another socket is listening on, which Windows
allows ("port stealing"). minwine does not emulate that. A second bind
fails with `WSAEADDRINUSE` where Windows would succeed. For UDP, Linux
requires every binder to set it, and Windows only the later ones.
`SO_EXCLUSIVEADDRUSE` is accepted and recorded, and has no host effect:
Linux's default already refuses a second bind. Reading either option
returns what was set.

## Ledger

The 51 exports are `partial` rows (`api/status.txt`), planned M9 in
`api/scope.txt` and owned by rule `t46-winsock` (T46, family
`target-blockers`), which replaces D735's `absent-ws2_32`. Every other
ws2_32 export stays `later` and falls to the catch-all POST rule. The
reference list (`api/reference/exports-x64.tsv`) spelled ws2_32's names
with 32-bit stdcall suffixes (`accept@12`), because
`lib-common/ws2_32.def.in` keeps them after preprocessing for x86_64.
mingw-w64 builds every import library with `dlltool -k`, so the x64
names are bare. `cargo xtask api-ref import-mingw` now strips the suffix
the same way (`apiref::kill_at`). Regenerated from the same mingw-w64
commit, only those 181 ws2_32 rows change.

## Later work

Overlapped sockets would be `Object::Socket` requests on D255's pending
path, with the same readiness polls. `AcceptEx`/`ConnectEx` would be
`SIO_GET_EXTENSION_FUNCTION_POINTER` answers. Completion ports would use
D267's port binding. None of these needs a different object or call path.

**What this rules out.** AFD emulation for these calls. Success stubs.
Passing Windows constants, layouts or errno values through unchecked. A
host call that blocks, or any wait under the NT-layer lock. Port stealing.
Exporting a ws2_32 function this entry does not list.

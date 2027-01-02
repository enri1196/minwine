# D1325. Winsock's remaining functions

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1441, D1657
- **Superseded by:** —

Package P17 of the broad API work (D1270) adds 58 functions of ws2_32 over the
socket calls minwine has (D749): no new NT call.
Decided by the agent building the package and flagged for review in the pull
request.

The sources are Microsoft Learn and the SDK's headers; the ordinals are those of
the filed export list `docs/m9-evidence/task46-winsock/exports-26100.9818.txt`.
No Wine or ReactOS source or test was opened; Wine ran as the test oracle.
*Inferred* marks a rule no source states; the
`tests/guest-progs/m11_b_p17_{winsock,lookup}_learn.c` programs check them and
print more on `observe` lines, for a native run.

## Sockets

- *`WSAAccept`.* The host has completed the connection before the condition
  function is asked, which Learn says of Windows too. A refused connection is
  closed with a reset. A deferred one waits in ws2_32: the next `accept` or
  `WSAAccept` takes it first and closing the listening socket refuses it, but
  `select`, `WSAPoll` and `WSAEventSelect` do not show it. A condition function
  that closes the listening socket and defers has nothing left to defer on: the
  connection is refused and the call fails with `WSAENOTSOCK` (inferred), so that a
  new socket with the same number never gets it. A value that is no
  answer is `WSAEINVAL` (Learn) and leaves the connection for the next call
  (inferred). The group is not used: minwine has no socket groups.
- *`WSAConnectByList` and `WSAConnectByName`* try one address after the other. An
  IPv6 socket reaches an IPv4 address by its mapped form. The time limit is
  looked at between two attempts (Learn). Inferred: a datagram socket and a
  negative time limit are `WSAEINVAL`, and an address buffer that is too small is
  `WSAEFAULT` before anything is connected. For a second attempt on one socket the
  NT layer now asks Linux once more after `ECONNABORTED`, which is Linux's late
  answer for the attempt that failed; `connect` gains by this too. It asks only
  after an attempt known to have failed, and only once, so that a second refusal
  reaches the program.
- *`WSARecvFrom`, `WSASendTo`, `WSASendMsg`* are the overlapped calls of D914 with
  an address. The sender is written when the receive completes. A stream socket
  ignores both addresses (Learn). `WSASendMsg` with control data is
  `WSAEOPNOTSUPP`: the host side takes none, and a datagram sent without what the
  program asked for would be a false success.
- *Extension functions.* `WSAIoctl` still has none (D749): `AcceptEx`, `ConnectEx`,
  `DisconnectEx` and `WSARecvMsg` are `WSAEOPNOTSUPP`, which the self-checking case
  now shows. A program that gets `AcceptEx` goes on to a completion port, which a
  socket cannot be bound to here, so handing it out would take a working fallback
  away. Overlapped accepts and connects come with sockets on completion ports.
- *`WSARecvDisconnect`* is `shutdown` of the receiving side. A buffer for
  disconnect data, which TCP does not have, is `WSAENOPROTOOPT`.
- *`WSAEnumProtocols`* lists TCP and UDP for IPv4 and IPv6, the four kinds a
  socket can have. The provider's GUID is zero, the catalog numbers are 1 to 4 and
  the service flags are inferred. `WSADuplicateSocketA` shares its information and
  D749's limit: the calling process alone.
- *`WSAJoinLeaf`* and quality of service have nothing behind them. The first
  always fails; `WSAGetQOSByName` has an empty list of templates, and a name is
  `WSAEINVAL` (inferred).
- *The blocking hooks* of Windows Sockets 1.1 (`WSASetBlockingHook`,
  `WSAUnhookBlockingHook`, `WSACancelBlockingCall`) fail with `WSAEOPNOTSUPP`
  (inferred; Learn says that they are gone, the filed list has them).
  `WSAIsBlocking` is FALSE, which without hooks is the truth.

## Names

- *One provider.* The only name space is `NS_DNS`, asked through the host's
  resolver as `getaddrinfo` is. Its GUID and its name are minwine's own: Windows'
  are not documented. Another name space or provider is `WSASERVICE_NOT_FOUND`,
  and the two peer-to-peer ones are `WSAEINVAL` (Learn).
- *`GetAddrInfoEx`.* An asynchronous lookup runs on a thread of its own.
  Whichever comes first of its answer, its time limit (`WSAETIMEDOUT`, inferred)
  and `GetAddrInfoExCancel` completes it, once; the host's lookup itself cannot be
  stopped and its thread runs on, which Learn allows. For that reason ws2_32
  stays loaded once a lookup was started. The completion routine runs on that
  thread; which one it is on Windows is not documented. At most 256 lookups are
  pending at a time.
- *`WSALookupService`.* A query gives one result: the name and its addresses for
  `SVCID_INET_HOSTADDRBYNAME`, `SVCID_TCP` and `SVCID_UDP`, the computer's name for
  `SVCID_HOSTNAME`, the name of a numeric address for
  `SVCID_INET_HOSTADDRBYINETSTRING`. The record queries (`SVCID_DNS`) want a blob in
  the DNS wire format, which the host's resolver does not give: they are
  `WSASERVICE_NOT_FOUND`, and no result has a blob or an alias.
  The values of `LUP_FLUSHPREVIOUS` and `LUP_FLUSHCACHE` are the SDK header's;
  Learn's table has them the other way round.
- *Registration.* DNS registers nothing (Learn), so `SetAddrInfoEx`, `WSASetService`
  and `WSAInstallServiceClass` fail with `WSAEOPNOTSUPP` (the first two codes are
  inferred). Learn calls `WSASetService` a "NOP for the DNS namespace", which may
  mean success on Windows; minwine refuses rather than report a service published
  that is not.

## Lookups that answer by a message

`WSAAsyncGetHostByAddr`, `WSAAsyncGetProtoByName`, `WSAAsyncGetProtoByNumber`,
`WSAAsyncGetServByName` and `WSAAsyncGetServByPort` are requests like D1203's
`WSAAsyncGetHostByName`: a thread each, the entry with all it points to in the
program's buffer, 64 requests at once, `WSACancelAsyncRequest`. A buffer that is
too small is `WSAENOBUFS` with the size needed. D1203 left them missing because
nothing imported them; the broad API work (D1270) adds them.

Learn has the message bring the error of an address that cannot be read. The same
is inferred for a NULL name, an address too short and an unknown address type, and
what D1255 infers for a NULL window and a NULL buffer holds here too. wsock32 does
not forward the five: they are not in the package's rows.

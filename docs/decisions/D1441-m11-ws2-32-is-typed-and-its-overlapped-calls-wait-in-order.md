# D1441. M11: ws2_32 is typed, its overlapped calls wait in the order they were made, and it answers as Windows was seen to

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** ws2_32 is converted as the small system DLLs were (D1440; `docs/plans/typed-guest-dlls.md`, row B). Its overlapped calls no longer have a thread each: the calls of one socket and direction stand in a line, and one thread waits for all lines. A call belongs to a socket and not to the socket's number, and it ends with the socket, with its thread, or with the last `WSACleanup`. Wherever fourteen native runs (B4 to B17, `docs/m11-evidence/typed/`) showed another answer than minwine's, Windows' answer is taken, except for the list at the end. It amends D749, D914, D979, D1074, D1075, D1203 and D1325, and D806 for wsock32's `recv` and `recvfrom`.

**Types.**
- A `Socket`, an `HLookup`, an event and a thread are types of their own. `WsaError` is a Winsock error; the exports that return one say so.
- `NewSocket` closes its socket unless it is given to the program. `Waker` does the same for the DLL's own socket. `Chain` owns an `addrinfo` list until it is given away. `Turn` is the right to try a call of a line, and ends on every way out.
- `Hints`, `Resolved`, `NumericHost`, `Transfer`, `Completion`, `Lane` and `HostAddress` stand where there were tuples and numbers. One function over the character type serves both forms of an export.
- The program's addresses are read and written in `address.rs`, the requests to the runtime in `request.rs`, and the questions about a socket's state in `state.rs`.

**Overlapped calls** (amends D914).
- A line is a socket and a direction. A call is tried at once only if nothing stands before it; otherwise it answers `WSA_IO_PENDING` and waits. `send`, `recv` and `shutdown(SD_SEND)` stand behind the calls that wait.
- The result is written and the completion routine queued before the next call of the line gets its turn. The event is set after that. It is the event that the block named when the call was made, held by a handle of the DLL's own; one that is no event is error 6 at the call.
- `closesocket` ends the waiting calls once the DLL's thread has let go of the socket, which takes 100 ms at most. The end of a thread ends its calls without their routines, except a send that has gone out in part.
- ws2_32 stays loaded while its thread runs, and the thread ends a while after the last call. If there can be no thread, the call is `WSAENOBUFS` and its block untouched.
- A number that the host gives out again is a new socket. Sockets are made under a lock that the thread shares, so that no old call is tried on a new one.

**Defects of the DLL before.** `m11_socket_edges` and `m11_socket_unload` show each of them on that DLL.
- *Data to the wrong place.* A receive that waited on a closed socket took the data of the next socket with its number. Two receives of one stream were served in any order, a `recv` could overtake them, and a second send went out in the middle of a first.
- *Data and sockets lost.* `recvfrom` threw a datagram away when `*fromlen` was too small. A stream shut down before its connection had no data later. A failed `accept` and a `WSADuplicateSocket` to a bad address left sockets open. A receive without memory for its pieces dropped the data and said it had worked.
- *Programs that waited for ever or crashed.* The 1025th completion that waited for its routine was never reported. The event was read from the program's block after the call had ended, when the block may be gone. `FreeLibrary` with a call pending ran code that was no longer there. A bad buffer of a `WSAAsyncGet` function left a lock taken. The 1089th load of the DLL failed, since each kept a TLS slot. A receive wrote to a program's buffer after its thread had ended.
- *Answers.* The last `WSACleanup` left the sockets open. `WSAPoll` refused the whole array for one socket that was closed. `WSAEventSelect` with nothing to record, socket options, flags, small rooms, texts of addresses, names of services and the order of errors differed from Windows in many places.

**What Windows refuted.** These looked like defects and are none, so the DLL does as Windows does: the structure of one `WSADuplicateSocket` may be used more than once; `accept` with a bad address loses the connection; `WSALookupServiceNext` and `WSAEnumNetworkEvents` with a bad address have used up the entry and the record; a senseless verdict of a condition function ends the connection. D979's errors for connection data, D1203's for disconnect data, D1325's for name spaces and time limits, and D1075's strict texts were inferred, and wrong.

**An association of avrt (D1442) and a thread that is terminated.** `TerminateThread` sends no `DLL_THREAD_DETACH`, so such a thread's association stays. A later thread would find it only if it had the same id. minwine never gives an id out twice: `ClientIds::allocate` and `Family::allocate_id` in `crates/nt-layer` only count up, and none of 8,000 threads got an id back. So avrt does not check. If ids are ever used again, it has to.

**Where minwine still differs from Windows**, and why:
- *The host's sockets.* There are no raw and no Unix sockets. A blocked call on a socket that is closed is `WSAEINTR`, there `WSAECONNABORTED` for a stream. A closed peer is reset where Windows ends in order. `SO_ERROR` stays when it is read. An unaddressed `send` of a datagram socket that fails binds it. A datagram socket is readable after `shutdown(SD_RECEIVE)`. `SO_OOBINLINE` reads stop before the urgent byte. The sizes of buffers and the time to live are the host's. `MSG_OOB` and too much data on an unconnected datagram socket have other errors. A `send` after a refused connection is `WSAECONNREFUSED`, there `WSAENOTCONN`.
- *Not there.* `IP_DONTFRAGMENT`, `IP_OPTIONS`, `SO_MAX_MSG_SIZE`, `SO_CONNECT_TIME` and `SO_REUSE_UNICASTPORT`; control data of `WSASendMsg`; packets to a completion port.
- *Not in ws2_32.* `CancelIo` and `CancelIoEx` do not reach its calls (kernelbase). `FD_READ` is recorded again without a `recv`.
- *Bad addresses.* Where Windows answers `WSAEFAULT` for an address that is not there, the access faults in the guest (D14). NULL is answered as there. In 32 bits Windows faults itself in more places.
- *A blocking `recv` on a datagram socket without an address* waits; Windows says `WSAEINVAL`. An overlapped one is refused as there.
- *The status `Internal` holds while a lookup waits* is `STATUS_PENDING`, there 10036.
- *Unknown name spaces.* The type and the port in the entries that Windows makes for a number there are not copied. Nor is an exception that leaves its service class calls in 32 bits.
- *A computer's own name* gives the addresses of its host here.
- *Large sends.* Windows takes 6 MiB at once; here the send waits until the peer has read.

**Inferred still:** a `shutdown` while the connection is being made is `WSAENOTCONN`; four services that Windows names are TCP. That the worker of the old DLL could deadlock with the loader lock was read, never seen; that worker is gone.

**What it rules out.** A thread for each call. Finding a call's socket by its number. Reading the program's `OVERLAPPED` after it was told that the call is over. Holding a lock of the DLL while the program's memory is touched.

**Checks.**

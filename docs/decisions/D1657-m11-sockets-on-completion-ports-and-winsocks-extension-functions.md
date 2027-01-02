# D1657. M11: sockets on completion ports, Winsock's extension functions, and overlapped socket calls in the io_uring reactor

- **Status:** active
- **Recorded:** 2027-01-02
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** An overlapped call on a socket is an I/O request of the NT layer that the process's io_uring reactor carries out, as a file's or a pipe's is. It ends through the one path they all have (the status block, the event, the APC, the completion packet, the skip on success) and is cancelled through it. So a socket can be bound to a completion port, and `AcceptEx`, `GetAcceptExSockaddrs`, `ConnectEx`, `DisconnectEx`, `TransmitFile`, `WSARecvMsg` and `WSASendMsg` are there, for programs that ask `WSAIoctl` for them. The user made the call on 2027-01-02 that these calls are to run on the io_uring reactor and not on a thread of ws2_32, and that the overlapped calls there were move to it too, so that there is one mechanism. ws2_32's own (its lines of waiting calls, and the thread that polled for them, D1441) is removed.

It amends D749 (items 1 and 12: no overlapped calls and no extension functions in `WSAIoctl`), D914 and D1441 (how ws2_32 keeps and serves overlapped calls), D1325 (the functions left out), D1453 (the hook in kernelbase, and the list of open points) and D1454 (where a cancel finds a socket's calls). It also amends D257 (the ring's completion queue has 8192 entries, so that every request of a process can be in it, and not 512), D258 (a socket's request ends with its thread, as D1441 observed, unless the socket has a port) and D267 (a socket can be associated with a port). What the Winsock ones say that a program sees stays, and their conformance cases pass unchanged, but for `m11_b_p17_winsock_learn`, which expected no extension functions.

**Why.** Crimson Desert asks for five of these functions when its network starts, and exits when it gets `WSAEOPNOTSUPP`. D1325 had left them out because a program that gets `AcceptEx` goes on to a completion port, which a socket could not have.

## How it works

- **One control code.** ws2_32 turns each overlapped call into `NtDeviceIoControlFile` with minwine's own code `TRANSFER` (`docs/abi.md`, "M9 Winsock"), whose `IO_STATUS_BLOCK` is the program's `OVERLAPPED`. A program's completion routine is the APC. The low bit of `hEvent` keeps the packet away, by an APC context of 0. What Windows' own ws2_32 asks of `\Device\Afd` is not imitated.
- **A job of stages.** `crates/nt-layer/src/sockets/overlapped.rs` checks the call and makes a job of it: accept, connect, take, give, read the file, shut, and see that the connection is over. The reactor (`crates/runtime/src/io.rs`) runs one ring operation after another for it. `crates/sys/src/uring.rs` has the operations accept, connect, receive, send and shutdown for it.
- **At once if it can.** A receive or a send that need not wait is done in the call, without the ring. It has its packet all the same, unless the program asked for the skip on success.
- **In order.** The calls of one socket and direction run one after another, with the blocking ones of D1441 and a `shutdown` of the sending side in their places. `AcceptEx` calls on one listener get their connections in order. One that has its connection and waits for data does not keep the next from its own.
- **The same descriptor.** `AcceptEx` and `DisconnectEx` with `TF_REUSE_SOCKET` put another host socket behind the socket's descriptor (`dup3`). It gets the options that the program had set.
- **Cancel.** `CancelIo`, `CancelIoEx`, `NtCancelIoFile`, `NtCancelIoFileEx`, `closesocket`, `CloseHandle` of the last handle and the end of the thread find the calls as requests. The private export `minwine_cancel_on_socket` of kernelbase is gone. Statuses and what becomes of the connection are those of D1441, D1453 and D1454.
- **The thread pool** needs nothing of its own: `CreateThreadpoolIo` and `TpAllocIoCompletion` put the socket on the pool's port.
- **Without io_uring** a call that can end at once does. One that would have to wait fails with `WSAEOPNOTSUPP`, and a send that is partly out ends with its count. Files and pipes have no other fallback for a pending request either (D257).

**Threads left in ws2_32.** None for overlapped calls. Three other uses make one: `GetAddrInfoEx` with an `OVERLAPPED`, the `WSAAsyncGet...` lookups, and `WSAAsyncSelect`, which waits for events and posts messages.

## By Microsoft's documentation

- `SIO_GET_EXTENSION_FUNCTION_POINTER` gives the seven functions. Another GUID is `WSAEINVAL`.
- `AcceptEx` needs a listening socket and one that is neither bound nor connected, and room for each address and 16 bytes more. With room for data it ends with the first data, without it with the connection. `SO_CONNECT_TIME` tells the program how long a connection stands, 0xFFFFFFFF for none.
- `ConnectEx` needs a bound socket (`WSAEINVAL`), and sends its buffer once it is connected. After a refused connection the socket may try again.
- `DisconnectEx`: `dwReserved` and a flag other than `TF_REUSE_SOCKET` are `WSAEINVAL`. Without a connection it is `WSAENOTCONN`, and so it is without `TF_REUSE_SOCKET` when the sending side has ended already. Without an `OVERLAPPED` it waits.
- **What a reuse waits for.** Learn says it on `TransmitFile` with `TF_DISCONNECT` and `TF_REUSE_SOCKET`: the call does not complete until the program has received all that the peer sent, and the peer has closed the connection. So minwine leaves that data to the program and discards none. The host tells of the peer's end. It has no event for "the last data is taken", so from that end on the job looks again after 1 to 100 ms, until it is. `DisconnectEx` waits for the same (inferred: its page only says that the transport can delay it).
- `TransmitFile` takes the offset from the `OVERLAPPED`, else the file's position; at most 2,147,483,646 bytes; `TF_REUSE_SOCKET` only with `TF_DISCONNECT`; a datagram socket is `WSAEINVAL`. A file handle that may not read is `ERROR_ACCESS_DENIED` (inferred). `TF_WRITE_BEHIND`, `TF_USE_SYSTEM_THREAD` and `TF_USE_KERNEL_APC` only say how Windows is to do its work, and change nothing here.

## Inferred

No native run was made. `tests/guest-progs/m11_socket_ports_probe.c` and its 32-bit twin ask Windows for these and print what they see:

- each address lies at the start of its room behind the data, as a plain `sockaddr`; Learn says only that `GetAcceptExSockaddrs` finds it;
- `AcceptEx`: no `OVERLAPPED` is 87, no buffer or no room for the peer's address `WSAEFAULT`, too little room `WSAEINVAL`; its calls are served in their order;
- an `AcceptEx` or `ConnectEx` whose socket is closed ends as cancelled (995);
- the statuses of failed connections are those with the names that fit (0xC0000236 for a refused one), with the Win32 errors 64, 1225, 1231, 1232, 1234 and 1236 in `GetQueuedCompletionStatus`. The mappings are new in `crates/rtl/src/error.rs`;
- `TransmitFile` does not move the file's position; an unknown flag, or more bytes than the most, is `WSAEINVAL`;
- a socket that `DisconnectEx` made free is still bound, for `ConnectEx`, and also good for `AcceptEx`. Windows keeps the two kinds apart after a `TransmitFile`;
- receives that wait on a socket that is being freed end first, with 0 bytes;
- the calls of a socket that has a port go on when their thread ends;
- what `getpeername`, `shutdown` and the like say before `SO_UPDATE_ACCEPT_CONTEXT` and `SO_UPDATE_CONNECT_CONTEXT`: minwine's sockets are whole from the start, and the two options only check their value;
- `WSARecvMsg` on a stream socket is `WSAEOPNOTSUPP`; the lookups are answered on a datagram socket too; a NULL place in `GetAcceptExSockaddrs` is left out.

## Limits

- minwine has no `mswsock.dll`, so a program that imports `AcceptEx`, `TransmitFile` or `GetAcceptExSockaddrs` from it does not start. The functions are here for it to forward to.
- `BindIoCompletionCallback` and `RtlSetIoCompletionCallback` stay out of scope (`api/scope.txt`).
- `ReadFile` and `WriteFile` on a socket fail as before, and a socket handle cannot be waited for. A program without an event or a port has no way to wait for its call.
- `WSARecvMsg` gives no control data (length 0), and `WSASendMsg` takes none.
- At most 4096 requests of a process are pending and hold 256 MiB (D257); past that a call is `WSAENOBUFS`. A stream receive that waits takes 64 KiB at most when its data comes, one that ends at once 1 MiB.
- `AcceptEx` does not get a connection that `WSAAccept` deferred.
- A reused socket waits as long as the peer does not close: Linux has no time limit that the NT layer could see.
- D262's diagnostic hold does not apply to sockets.

## What this rules out

A thread or a poll loop in ws2_32 for overlapped calls. A list of calls outside the NT layer. Reading the peer's data away to finish a disconnect. Special handling for one program.

## Speed

Nanoseconds a round of 64 bytes over loopback, median of 9 (of 3 in the last row; three runs of each build in turns), against a build of the commit before, 40d24f1ae, whose other changes do not touch sockets:

| | 64-bit, before | now | 32-bit, before | now |
|---|---|---|---|---|
| `WSASend`, then `WSARecv` that finds the data | 4,419 | 4,785 | 5,106 | 5,252 |
| `WSARecv` that waits, then `WSASend` | 8,176 | 7,090 | 9,825 | 7,163 |
| `send`, then `recv` | 3,753 | 3,745 | 4,017 | 4,010 |

A call that waits is 13 to 27 % faster, one that ends at once 3 to 8 % slower: it is a request with a record of its own now.

## Checks

`m11_socket_ports` and `m11_wow64_socket_ports` (self-checking, loopback only) pass in both widths, as do D914's, D1325's, D1441's, D1453's and D1454's cases. Unit tests: `crates/nt-layer/src/tests/m9_sockets.rs` for bad arguments and lengths, `crates/runtime/src/io/tests/sockets.rs` for the jobs in a real ring. With a build of the day's first slices, Crimson Desert went past its network start into a saved game. Its log does not show whether it called any of the functions.

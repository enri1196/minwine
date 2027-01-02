# D1441. M11: ws2_32 is typed, its overlapped calls wait in the order they were made, and it answers as Windows was seen to

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1453, D1657
- **Superseded by:** —

**Decision.** ws2_32 is converted as the small system DLLs were (D1440; `docs/plans/typed-guest-dlls.md`, row B). Its overlapped calls no longer have a thread each: the calls of one socket and direction stand in a line, and one thread waits for all lines. A call belongs to a socket and not to the socket's number, and it ends with the socket, with its thread, or with the last `WSACleanup`. Wherever fourteen native runs (B4 to B17, `docs/m11-evidence/typed/`) showed another answer than minwine's, Windows' answer is taken, except for the list at the end. It amends D749, D907, D914, D979, D1074, D1075, D1203 and D1325, and D806 for wsock32's `recv` and `recvfrom`.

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

**Defects of the DLL before.** `m11_socket_edges` and `m11_socket_unload` show them on that DLL. A throwaway program showed the bad buffer of a `WSAAsyncGet` function, and the receive without memory was only read.
- *Data to the wrong place.* A receive that waited on a closed socket took the data of the next socket with its number. Two receives of one stream were served in any order, a `recv` could overtake them, and a second send went out in the middle of a first.
- *Data and sockets lost.* `recvfrom` threw a datagram away when `*fromlen` was too small. A stream shut down before its connection had no data later. A failed `accept` and a `WSADuplicateSocket` to a bad address left sockets open. A receive without memory for its pieces dropped the data and said it had worked.
- *Programs that waited for ever or crashed.* The 1025th completion that waited for its routine was never reported. The event was read from the program's block after the call had ended, when the block may be gone. `FreeLibrary` with a call pending ran code that was no longer there. A buffer of a `WSAAsyncGet` function that was gone ended the process. The 1089th load of the DLL failed, since each kept a TLS slot. A receive wrote to a program's buffer after its thread had ended.
- *Answers.* The last `WSACleanup` left the sockets open. `WSAPoll` refused the whole array for one socket that was closed. `WSAEventSelect` with nothing to record, socket options, flags, small rooms, texts of addresses, names of services and the order of errors differed from Windows in many places.

**Repaired after a review of the first typed form.** The DLL of commit `131dd1326` had these:
- `WSALookupServiceNext` asked for the size of an entry under one lock and copied it under a second one. If the query was ended in between and its handle given out again, the entry of the other query was copied into the room of the first, and past it. The size is compared again under the second lock, and every part of an entry is checked against its room (`Place`). `m11_socket_edges`, part `N-again`.
- The status of a call was stored directly while its line's turn was held. A block that the program had given back left the turn taken for ever, so that `closesocket` never returned, or ended the DLL's thread. The runtime writes `STATUS_PENDING` now; if the block is gone, the call is `WSAEFAULT` and the turn ends. Part `O-block`. The final status is still one store, after the runtime has found the block there: the runtime copies byte by byte, and a program that watches `Internal` could take half of a status for the end. Part `O-watch` sees such halves in every run if the status is stored in single bytes; with the runtime's copy it saw none on this processor in 120,000 calls.
- With two texts of the program, a second one that is not there left the copy of the first on the heap. Both are touched before the first is copied. The records of a waiting `WSAAsyncGet` call and of a lookup are made with `try_box!`, so that no memory is an error and not the end of the process. Part `N-texts` shows the first.
- ws2_32 was pinned with a turn held. It is pinned before the turn is asked for. No test shows this: pinning does not wait for the loader's lock in minwine. Part `O-loader` guards the order in which it would.

**What Windows refuted.** These looked like defects and are none, so the DLL does as Windows does: the structure of one `WSADuplicateSocket` may be used more than once; `accept` with a bad address loses the connection; `WSALookupServiceNext` and `WSAEnumNetworkEvents` with a bad address have used up the entry and the record; a senseless verdict of a condition function ends the connection. D979's errors for connection data, D1203's for disconnect data, D1325's for name spaces and time limits, and D1075's strict texts were inferred, and wrong. D914 had a send with `MSG_PARTIAL` refused with `WSAEOPNOTSUPP`; a stream sends it as any other (run B10). D907 had `InetNtopW` without room fail with Learn's `WSA_INVALID_PARAMETER`; it is `WSAEINVAL` (run B9).

**Locks.** The DLL before made its worker threads, and looked its own module up, with a lock of its own held. That takes the loader's lock, and the end of a thread takes them in the other order. No thread is made, and nothing of the loader is asked, under a lock of ws2_32 now. What still happens under one: memory of the process heap is taken and given back (`STATE`, `SELECTIONS`, `REQUESTS`, `OPEN`, `BLOCKS` and the deferred connections); a socket is made, or a waiting call is tried without waiting, under `BIRTHS`; the reactor's poll is woken under `STATE`; `WSAEventSelect` and the record's request run under `SELECTIONS`; an answer is copied by the kernel under `REQUESTS`. Those are system calls and the heap, which never come back to ws2_32. While a line's turn is held nothing of the program's memory is touched but through the runtime, and nothing of the loader is asked.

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

**Inferred still:** a `shutdown` while the connection is being made is `WSAENOTCONN`; four services that Windows names are TCP. The deadlock with the loader's lock was read, never seen.

**Still numbers.** `check-lints` counts 18 pointers made from numbers and 114 raw addresses (D1407). They are the pointer fields of the SDK's structures, which `nt_types::abi` shares with the host; the imports of the heap and the locks; a thread's argument; the socket numbers in requests to the runtime; `size_t` arguments; and the stack addresses that say whether a condition function has been left.

**What it rules out.** A thread for each call. Finding a call's socket by its number. Reading the program's `OVERLAPPED` after it was told that the call is over. Holding a lock of the DLL while the program's memory is touched.

**Checks.**
- Cases `m11_socket_edges` with `m11_socket_texts` (39 parts, five of them from the review) and `m11_socket_unload` (3) and their 32-bit twins. The DLL before fails 33 of the first 34 parts in each width, and its 1089th load. The new one passed 20 runs of each case in each width, in a release and in a debug build. In run 24 of an earlier series one part failed with `WSAEACCES`: the host's connection table was full, from the series itself, and Linux refused every datagram.
- The first typed form fails `O-block`, `N-again` and `N-texts` in every run, in both widths.
- On Windows 38 of the 39 parts pass in both widths, and so do `m11_socket_unload` and `m11_wsa_overlapped` (run B18), `m9_winsock` and the four learn tests (B16). The other part, `N-texts`, is minwine's own: Windows keeps a block for each call of `getaddrinfo`, `GetAddrInfoExA` and `WSAConnectByNameA` whose second text is not there, and a later call of the part ends its process. It is a case by itself, `m11_socket_texts`, and not part of what is asked of Windows.
- Of the 187 cases that import a DLL of row B, 180 pass; the other seven fail on this PC whatever the DLLs are (no sound, no Mesa, the focus). 47 cases of ws2_32, wsock32, winhttp, wininet and the small DLLs pass, also with the heap that overwrites freed memory (D1406), and there `m11_socket_edges` 6 times and `m11_socket_unload` 8 times in each width.
- `m11_socket_random` makes the same random calls here and on Windows. Of about 16,200 answers (run B16), 9,692 were right before and after, 5,982 are right only now, 2 were right only before, 213 are wrong as before and 289 are wrong in another way. The list above has the reasons. Of 268,143 more random answers, 114,509 are the old DLL's; the others differ in the same kinds of call or come after such a difference on the same socket. Both widths answer alike.
- An overlapped receive that waits takes 36 µs (270 before), in a 32-bit program 45 (662). `inet_pton` takes 20 ns (14) and `socket` with `closesocket` 4.2 µs (4.0). The other seven measured calls are within 5 % or faster.
- Six examples of a misused type no longer compile. Of the other DLLs only `ntdsapi` has other code: a function of `crates/winsock` is no longer inlined in it. Its cases pass.

# D1453. M11: CancelIo and CancelIoEx end a socket's overlapped calls

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** D1454, D1657
- **Superseded by:** —

**Decision.** `CancelIoEx` and `CancelIo` also end the overlapped `WSARecv`, `WSASend` and their kin that wait on a socket. The user agreed to the change on 2026-12-31. Until now `CancelIoEx` answered 1168 (`ERROR_NOT_FOUND`), `CancelIo` answered TRUE, and the calls waited on. It amends D914, D1441, D1444 and D1451 where they say that the two do not reach these calls.

**What they do.**
- `CancelIoEx` with an `OVERLAPPED` ends the call that has this one, without one all calls of the socket, whichever thread made them. If there is none it fails with 1168. The `OVERLAPPED` is only compared, never read.
- `CancelIo` ends the calls that the calling thread made. That there are none is no error.
- A cancelled call ends once, as any other: status 0xC0000120, error 995, its event set, or its completion routine called with 995 in an alertable wait of its thread. `WSAGetOverlappedResult` and `GetOverlappedResult` say the same.
- The calls behind a cancelled one keep their order and wait on.
- A call that completes at that moment ends with its data, and the cancel finds nothing.

Microsoft's pages for the two functions say this (read 2026-12-31). Its page on overlapped sockets leaves undefined what a socket does after a cancel.

**How kernelbase reaches them.** `minwine_cancel_on_socket` is a private export of kernelbase. ws2_32 gives it one function when it pins itself, which it does before a socket's first overlapped call can wait. kernelbase asks that function only when the NT layer has accepted the handle and has nothing of its own to cancel there (`CancelIoEx`), or after the NT layer's part (`CancelIo`). So kernelbase loads nothing, knows no socket, and in a process without waiting socket calls asks nobody. An export of ws2_32 that kernelbase looks up was ruled out: that asks the loader in every cancel, and ws2_32 may be unloading. So was a list in the NT layer: the calls are ws2_32's.

**The races that were looked at.**
- *A call that is being tried.* The cancel waits until the try is over. It then finds the call still waiting or finds it gone. Nobody else can tell the program of a call that was taken out of the line, so it is told once.
- *A socket number that is used again.* All calls are taken out in one look under the lock, so they are of one socket. A number that is a file's now is asked of the NT layer first. Lines that `CloseHandle` left behind belong to a socket and not to its number (D1441).
- *The program's memory and code.* The lock is let go before a block is written, an event set or a routine queued.
- *A thread that is ended.* `TerminateThread` waits while a cancel has calls in its hands.
- *Unloading.* ws2_32 stays loaded once it has given its function (D1441: a pinned module).
- *No memory.* The room for the calls is taken first: either all end, or none does and the function fails with error 8 (inferred).
- *The end of the sending side* that waits behind a send is no call of the program's and is never cancelled.

**What Windows says** (native run B46, `docs/m11-evidence/typed/B46/`, both widths alike). What a cancelled call looks like, `CancelIoEx` without an `OVERLAPPED`, a routine, an ended call, a wrong or bad `OVERLAPPED` and a datagram socket are as above. One thing differs, and the run did not come to the end of the test:
- *Windows ends more than was asked.* A cancel of one waiting receive of a stream ended the socket's other waiting receives too, also those of another thread, with 995. minwine follows the documentation: only the calls that were named end. A program that relies on the others ending as well was not seen.
- *Not answered by Windows*, so inferred: a cancel after `shutdown` or `closesocket`, a socket number that is used again, and a cancel at the moment the data comes. So is a send that is partly on its way: it ends with 995 and the bytes that went, and the stream lacks the rest. On Windows the 64 MiB send of the test was complete at once.

**Still open.**
- A second handle of the socket (`DuplicateHandle`) finds nothing: 1168, and the calls wait on. ws2_32 keeps them by the socket's number.
- `CancelIoEx`, `CancelIo` and `CancelSynchronousIo` do not end a blocking `recv` or `accept`. What Windows does was not answered.
- `NtCancelIoFileEx` and `NtCancelIoFile` that a program calls itself do not reach these calls.
- Sockets have no completion ports, and there is no `AcceptEx` or `ConnectEx`, so nothing of theirs can be cancelled.

**Speed** (nanoseconds a round, median of 7 runs in turns, old, new):

| | 64-bit | 32-bit |
|---|---|---|
| `WSASend`, then `WSARecv` that finds the data | 4,263, 4,296 | 6,153, 6,023 |
| `WSARecv` that waits, then `WSASend` | 75,669, 76,294 | 80,762, 79,746 |
| `CancelIo` of a file, no socket call before | 191, 201 | 384, 381 |
| `CancelIo` of a file after one | 186, 306 | 379, 698 |
| `CancelIo` of a socket without calls | 169, 394 | 362, 762 |
| `WSARecv` that waits and `CancelIoEx` | not possible, 12,623 | not possible, 22,346 |

The ways of sending and receiving were not changed. The differences are smaller than those between two runs.

**Checks.** `m11_cancel_sockets` and its 32-bit twin: the parts that Windows answers are the cases `m11_cancel_sockets` and `m11_wow64_cancel_sockets`, minwine's own those with `_own`. On the DLLs before, 37 checks of the first fail and 18 of the second, in each width. The part `C-race` cancels 6,000 receives at about the moment their byte comes, half of them with a routine: 816 got the byte and 5,184 were cancelled (1,355 and 4,645 in 32 bits), each ended once, and no byte was lost.

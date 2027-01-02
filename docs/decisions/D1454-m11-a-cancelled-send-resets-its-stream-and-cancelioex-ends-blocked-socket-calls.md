# D1454. M11: a cancelled send resets its stream, and CancelIoEx ends blocked socket calls

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** D1657
- **Superseded by:** —

**Decision.** Native run B47 (`docs/m11-evidence/typed/B47/`), which the user agreed to on 2026-12-31, answered what D1453 had to infer about `CancelIo` and `CancelIoEx` on sockets. Three answers were others than minwine's, and Windows' are taken. It amends D1453 where that says that a partly sent send ends and the stream lacks the rest, that a second handle of the socket finds nothing, and that a blocked `recv` or `accept` waits on.

**A cancelled send resets the connection.** The cancelled call ends with 995. Every other call that waits on the socket ends with `WSAECONNABORTED` (10053, status 0xC0000241), later ones fail with it, and the peer gets a reset (10054). That holds for a send of which nothing has gone out too. Before, the peer got a stream with a hole, or without its end, and nobody was told. `op::SHUTDOWN` of `MinwineSocket` has one more way for it, `SHUT_ABORT` (3): the host disconnects the socket, and the NT layer remembers that it did. ws2_32 asks for it while the lines are locked. Whoever closes the socket has to take its lines first, so the number cannot be another socket's by then. Sends of datagrams are only cancelled.

**Any handle of the socket will do.** If nothing that is meant was made with the handle given, ws2_32 looks for a line with such calls whose handle is of the same socket (`NtCompareObjects`). An ordinary cancel asks nothing more. Calls that were made through two handles of one socket are ended for one of them at a time.

**`CancelIoEx` without an `OVERLAPPED` ends blocked calls.** An `accept` or a receive that any thread is blocked in fails with `WSAEINTR` (10004), and the socket goes on. `NtCancelIoFileEx` does it in the NT layer, so a program that calls it itself has it too, and it needs no overlapped call before. `CancelIo` and `CancelSynchronousIo` do not end such a call, as there. A blocked `connect` or `send` is left alone: Windows was not asked. Nor is `select`.

**A thread that ends.** ws2_32 took a line out of its list when the ending thread's call was the last one that waited in it, although another thread's call before that one was being tried. If that had to wait again, it was lost: its event was never set. `m11_cancel_sockets` shows it (`C-ends`): one thread has a big send on its way, others send behind it and end. On the DLL before, the first round loses the send in both widths. A line stays now until nobody tries its first call. The other places that take lines out did it already (`take_out`, `take_calls`, `Start::now`) or are the thread that tries (`serve`, `Turn::end`).

**What still differs from Windows.**
- The cancel of one receive of a stream ends the socket's other waiting receives there, whoever made them and in whatever order. minwine ends only the named ones, as documented (D1453).
- The end of a thread has the same effect there: it ends other threads' receives on the stream, and resets the connection if it ends a send. Here a thread's end ends only its own calls, and a send that is partly on its way goes on (D1441).
- The peer of a reset connection may still read what had arrived. On Windows it got nothing.
- A cancel that finds a call as its data comes can succeed there while the call gets the data. Here it says 1168 then.
- Sockets have no completion ports.

**Inferred.** That the send itself which is partly on its way ends with 995 and the bytes that went, and that a waiting receive of the same socket ends with 10053.

**Checks.** `C-send`, `C-shutdown`, `C-duplicate` and `C-blocking` are in the cases `m11_cancel_sockets` and `m11_wow64_cancel_sockets` now, `C-partly` and `C-ends` in those with `_own`. The NT layer has a test for the cancel of blocked calls and one for the reset, the host socket one for the disconnect. The ways of sending and receiving are the same but for a look at the socket's state when the host reports an error.

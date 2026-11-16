# D240. Hold WM_QUIT behind pending messages (M9 Task 04)

- **Status:** active
- **Recorded:** 2026-11-09
- **Milestone:** M9
- **Amended by:** D330
- **Superseded by:** —

The user decided on 2026-11-09 that a thread's `WM_QUIT` is returned by `GetMessageW` or `PeekMessageW` only when no other posted message is pending on that thread, whatever the filter. A filtered call still returns a matching message even when non-matching messages are queued ahead of it.

**Context.** `Queues::peek` in `crates/nt-layer/src/messages.rs` returned the quit whenever no posted message matched the filter. Probes run on a native Windows VM under WinBoat (build `10.0.26300.9457` as reported by `ver`) showed three things. A non-matching message ahead of `WM_QUIT` blocks a filtered `GetMessageW`, even after a matching message has been taken. A filtered `PeekMessageW` does not report the quit in those cases. Once the other messages are removed, the quit comes out whatever the filter. The [GetMessage documentation](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getmessage) says `WM_QUIT` is always retrieved, and the VM did not behave that way. The GitHub Windows Server 2025 runner hung at the same quit check in runs `42670207909` and `42674265865`. That is consistent with the rule, but the probes were not run there. Evidence: [`docs/m9-evidence/task04-windows/`](../m9-evidence/task04-windows/README.md).

**Consequences.**
- `Queues::peek` returns the quit only when the thread's posted queue is empty. The unit test `quit_waits_for_pending_messages` covers the rule.
- `tests/guest-progs/m9_window.c` removes messages not addressed to its own window before its quit check. On Windows, showing a window adds messages for other windows on the same thread (for example message `0x60` addressed to a window the fixture did not create). Those messages survive `DestroyWindow` and hold back the quit.
- minwine does not reproduce the messages that system windows post, and it does not generate `WM_PAINT`. `WM_PAINT` belongs to Task 24.

**Rules out.** Returning `WM_QUIT` past a pending message under any filter, including a simplification that returns the quit whenever the filter matches nothing.

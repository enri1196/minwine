# D231. Original-main platform owner and bounded private commands (M9 Task 03)

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** M9
- **Amended by:** D1647, D1655
- **Superseded by:** —

Recorded 2026-11-08 before implementation. Live inspection corrects the task's
starting assumption: run_prepared already creates a registered guest-main
worker. Preserve that setup, main guest TID, TEB/GS, DLL/TLS and full terminal
status. Replace the original host main's ProcessEnd wait with a platform owner
loop. Console startup sleeps on a condvar with no SDL initialization. Requests,
terminal completion and shutdown wake it. Once video is active, bounded waits
pump SDL on that same original thread. No guest code runs there.

A safe platform service owns a bounded command queue. Requests and completions
carry monotonic IDs plus a service generation, bounded owned bytes and explicit
errors. A dropped/timed-out waiter owns no memory retained by SDL. Only sys
calls SDL and owns its non-Send owner token. Video explicitly selects Wayland;
no dummy/X11 fallback. Test backends are injected and labeled mocks.

Append private Local call numbers after the existing table, never export a new
Windows API. The version-1 envelope has exact lengths, checked arithmetic and
bounded payload. Task 03 supplies initialization/identity operations, not window,
message, input or audio semantics. Guest common provides the private gate helper;
ntdll does not export private names. ABI details live in docs/abi.md.

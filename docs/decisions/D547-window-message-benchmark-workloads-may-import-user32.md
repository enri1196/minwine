# D547. Window-message benchmark workloads may import user32

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** The common benchmark harness (D99) accepts imports from
`user32.dll` for four workloads, the ones that time window messages:
`post-message`, `send-message-thread`, `send-message-process` and
`copydata-process`. Every other workload keeps the import rule it had:
ntdll, kernel32 and kernelbase, the CRT for `printf`, and advapi32 for the
`registry-*` workloads. A `Minwine*` name is refused from every DLL, user32
included. Nothing else in the harness changes: not the result protocol, not
the manifest schema, not any engine's setup.

**Context.** Until now the common workloads timed only kernel and runtime
paths. Window messages are the path PR 15 widened to several processes
(D538 to D541, with message-only windows in D543 and D544), and programs
reach them through user32's documented exports. The harness checks every
workload's imports before timing, so these workloads cannot run without
this change. The registry workloads were let in the same way, for advapi32
(commit 78185ed).

- **No display is needed.** The workloads use message-only windows (a
  parent of `HWND_MESSAGE`). They run under minwine and under the installed
  Wine with `DISPLAY` and `WAYLAND_DISPLAY` unset, which is how the harness
  starts Wine and Proton. The harness passes minwine its own environment
  unchanged, as before.
- **The same exe everywhere** (D99, D101, D102). The programs call only
  documented Win32 and start their own exe as the child where a second
  process is needed. Process start is outside the timed batch: the child
  times its own sends and gives the parent its result in two messages.

**What it rules out.** It does not let other workloads import user32, and
it does not admit gdi32 or any DLL that needs a display. A workload that
needs a visible window would need its own entry, since the harness runs
Wine and Proton without a display.

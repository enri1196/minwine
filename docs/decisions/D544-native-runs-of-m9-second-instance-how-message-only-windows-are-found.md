# D544. Native runs of m9_second_instance: how message-only windows are found

- **Status:** active
- **Recorded:** 2026-11-28
- **Milestone:** M10
- **Amended by:** —
- **Superseded by:** —

**Decision.** Two native runs of `m9_second_instance` on Windows Server 2025
(build 10.0.26100.33828) show how another process finds a message-only
window. D543 item 1 said `FindWindow` skips it, which is wrong. The rules
become:

| Lookup of another process's message-only window | Windows (run) | minwine |
|---|---|---|
| `FindWindow` | found (r1, r2) | found, after the top-level windows |
| `FindWindowEx` with parent 0 | found (r2) | found, after the top-level windows |
| `FindWindowEx` with the desktop window as parent | not found (r2) | not found |
| `FindWindowEx` with `HWND_MESSAGE` as parent | found (r2) | found; only message-only windows are searched |
| `EnumWindows` | not listed (r2) | not listed |
| `GetParent` (in its own process) | 0 (r2) | 0 |
| `GetAncestor(GA_PARENT)` (in its own process) | a window that is not the desktop window (r2) | 0, a recorded difference |

- **`FindWindowEx(HWND_MESSAGE, …)` finds them.** D543 recorded the opposite
  as a difference; that difference is closed.
- **The message root stays a difference.** Windows parents every
  message-only window to a hidden window of its own. minwine has none, so
  `GetAncestor(GA_PARENT)` gives 0. `N-msgonly-parent` stays xfail until a
  target needs that window.
- **What does not change.** The rest of D543 item 1 stays as recorded (no
  showing, no native window, sends and posts across processes), as do
  items 2 to 4.

**Context.**
- **Run r1** (46134229772, built from 5487955): every check passed but
  `N-msgonly-hidden`. That check expected `FindWindow` not to find the
  window, and Windows found it. It is recorded in
  `docs/m9-evidence/second-instance-r1-windows`.
- **Run r2** (46138080600, built from d316a0e): it checks each lookup in the
  table, and all 23 checks passed with exit code 0. It is recorded in
  `docs/m9-evidence/second-instance-r2-windows`.
- Under minwine, the same case is ok with `N-msgonly-parent` its only
  xfail.

It amends **D543** (item 1, the lookups of message-only windows).

Evidence: `docs/m9-evidence/second-instance-r1-windows`,
`docs/m9-evidence/second-instance-r2-windows`,
`tests/conformance/m9_second_instance/case.txt`.

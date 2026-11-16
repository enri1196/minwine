# D339. M9 Task 25: DPI awareness contexts, manifests and the process setters

- **Status:** active
- **Recorded:** 2026-11-16
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Context.** Task 25 implements the DPI awareness functions of user32 and
shcore. Native probe runs r1 to r5 of `m9_dpi_probe` (Windows Server 2025
build 10.0.26100.33674; runs 43946106606, 43946622197, 43947414727,
43957236838, 43967288572,
`docs/m9-evidence/task25-dpi-probe-r{1,2,3,4,5}-windows`) measured them in 29
child processes, each with its own manifest or first setter. The rules
below are those runs' lines; the code is `crates/display/src/dpi.rs`.

**Decision.**
- *Context values.* GetThreadDpiAwarenessContext and
  GetWindowDpiAwarenessContext return `dpi << 8 | 0x10` unaware (0x6010),
  `dpi << 8 | 0x11` system aware (the system DPI), 0x12 per monitor, 0x22
  per monitor v2 and `0x40000000 | 0x6010` GDI-scaled unaware. The pseudo
  contexts -1 to -5 and those values are valid; 0, 1, 0x10, 0x11 and
  anything else are ERROR_INVALID_PARAMETER (IsValid 0, awareness -1, DPI
  0). AreDpiAwarenessContextsEqual compares what two valid contexts mean
  (-2 equals 0x6011 at 96 dpi, not 0x9011); an invalid one is
  ERROR_INVALID_PARAMETER. GetDpiFromDpiAwarenessContext is 0 for the
  per-monitor contexts.
- *The process's awareness is set once:* by its manifest or by the first
  setter that succeeds. SetProcessDpiAwarenessContext of an invalid
  context is ERROR_INVALID_PARAMETER and sets nothing; once set (even to
  the same value, even by the manifest) it is ERROR_ACCESS_DENIED.
  shcore's SetProcessDpiAwareness answers E_INVALIDARG above 2 and
  E_ACCESSDENIED once set. SetProcessDPIAware answers TRUE always and sets
  system awareness only when nothing was set. A window created before the
  setter does not stop it (run r1, a-window-first).
- *Manifests* (read by the host from the compiled process context before
  any guest code, D314): the first token of `dpiAwareness` (2016
  namespace) that Windows knows (unaware, system, permonitor,
  permonitorv2, case-insensitive) wins; without one, `dpiAware` (2005
  namespace): `true` system, `true/pm` and `per monitor` per monitor,
  anything else unaware. `gdiScaling` true in an unaware process makes its
  windows' context the GDI-scaled one while its threads stay unaware.
  Run r1: "system, unaware" is system; "bogus, PerMonitorV2" per monitor
  v2; dpiAware true with dpiAwareness unaware is unaware. Whether an
  unrecognised `dpiAwareness` falls back to `dpiAware` was not observed;
  minwine falls back.
- *Threads and windows.* A new thread starts in the process's context,
  not its creator's override. SetThreadDpiAwarenessContext returns the old
  context or NULL with ERROR_INVALID_PARAMETER. A window keeps the context
  of the thread that created it. GetDpiForWindow is 96 for an unaware
  window, the system DPI for a system-aware one and its monitor's DPI for
  a per-monitor one. GetDpiForSystem is 96 for an unaware thread and the
  system DPI otherwise (documented; at 96 dpi the runs cannot tell).
  The desktop window's context is 0x12. A window procedure called
  through user32 (the creation messages, SendMessage, DispatchMessage,
  CallWindowProc even with a plain procedure pointer, and the host's
  geometry work) runs with the thread in the window's context, the
  thread's own restored after (probe run r5, run 43967288572,
  `proc-ctx-*`, both ways: a per-monitor-v2 window from an unaware thread
  and an unaware window from a system-aware one). Without it a
  per-monitor window made by an unaware thread paints its 96-DPI size
  (desktop run at 125%).
- *shcore's GetProcessDpiAwareness* answers for this process (NULL or the
  current-process pseudo-handle); another handle is E_INVALIDARG with -1
  written (run r1, bad-handle), since minwine cannot read another
  process's awareness. A NULL output faults, as on Windows.
- *DefWindowProc* does nothing with WM_DPICHANGED and answers FALSE to
  WM_GETDPISCALEDSIZE, in every awareness (run r3, dpichanged-*).
- *System DPI.* The primary monitor's DPI when the process first asks
  about the display (Windows: at logon); it does not change while the
  process runs.

**Rules out:** inferring awareness from the program's imports or name; a
per-thread system DPI; letting a later setter change a set awareness.

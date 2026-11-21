# D377. M9 Task 26: compositor focus that is not the user's choice, and activation details (amends D367)

- **Status:** active
- **Recorded:** 2026-11-19
- **Milestone:** M9
- **Amended by:** D404
- **Superseded by:** —

**Context.** D367 made every native focus gain on one of the process's
toplevels that is not the logical foreground window the user's choice,
turned into SetForegroundWindow on the window's thread. The first
implementation, run under minwine on the COSMIC desktop with release guest
DLLs, showed two kinds of gain that are not a choice: the compositor
focused toplevels minwine showed without activation (SDL's
ACTIVATE_WHEN_SHOWN hint set to 0 for the show; the `m9_wnd_state` case
then saw WM_KILLFOCUS where Windows sends none), and a gain answering an
older request (an activating show) arrived after the program had moved the
logical foreground on, which re-activated the older window. Comparing the
`m9_focus_probe` output under minwine with native run r3 (run
44389690549) also settled details D367 left open.

**Decision: gains that are not a choice.**
- *A show without activation.* For one second after minwine shows a
  toplevel without activation, a native focus gain on it is the
  compositor's policy: the logical state stays, the process holds the
  native focus, and the runtime logs `restriction focus-on-show policy`
  once per process (D376's format). Keyboard input that reaches that
  surface is routed to the logical focus window (Task 27).
- *An older request.* When minwine asks the compositor to focus a toplevel
  (an activating show, or a raise after a logical foreground change), a
  gain on another of the process's toplevels within one second, before the
  asked one's, answers an older request: it is acknowledged without a
  logical change. The asked toplevel's gain ends the wait; after a second
  every gain is the user's choice again, as D367 says.
- *The foreground lock after the last window.* When the foreground state's
  last active window goes, the foreground leaves the process (Windows gives
  it to another process: r3 `state-after-destroy-last fg=x`) and the
  process no longer holds the native focus. A later show does not take the
  foreground back; only the compositor's focus (a gain) or a forced choice
  does. D367's startup rule applies to the process's first activation only.

**Decision: details from r3.**
- WM_ACTIVATEAPP between two attached threads tells the deactivated
  thread its own id and the activated thread 0
  (`thr-attached-setfocus-other-trace`: `actapp:0,self` and `actapp:1,0`);
  activation to no window tells the old thread 0 (another client, D367).
- A call that ran an activation or focus change leaves the last error 0
  (`act-setfocus-b B 0`, `act-show-a 0 0`, `act-minimize-active 24 0`);
  a capture change and a call that changed nothing leave it
  (`cap-set-a-again A 12345`, `act-setactive-a A 12345`).
- The activation's WM_WINDOWPOSCHANGING carries a zero rectangle (Task 25
  run r2, `show-trace-overlapped`: `poschanging:0,0,0,0 swp:3`).
- A window minimized goes to the bottom of the z-order, so the next
  window's z-order step changes nothing (`act-minimize-active-trace`).
- A window being restored is not minimized for its own activation
  (`act-restore-trace`: `A.act:1,0,B`); after the restore an active window
  gets the focus back if it has none, then WM_ACTIVATE(WA_ACTIVE, 0).
- SW_SHOWNOACTIVATE of a hidden window adds SWP_NOZORDER
  (`act-show-b-noactivate-trace`: posing `0x57`), and a show without
  activation reports SWP_NOZORDER in WM_WINDOWPOSCHANGED
  (`act-showna-on-hidden-trace`: `0x10001857`); the internal bit
  0x40000000 D341 records stays SetWindowPos's own, not ShowWindow's.
- SetWindowPos's z-order move is a change of its own (D366): HWND_TOP,
  HWND_BOTTOM, HWND_TOPMOST, HWND_NOTOPMOST or a window, and the
  activation's z-order step inside a SetWindowPos of the same window is
  only its WM_WINDOWPOSCHANGING (`act-swp-top-a-trace`).

**Differences kept** (for the `m9_focus` fixture's rules): r3's runner
held the foreground at several points (`fg=x`, WM_ACTIVATEAPP naming the
console's thread), which minwine, with no other process's windows, shows
as 0; whether the activation's z-order step sends WM_WINDOWPOSCHANGED after
a show without activation follows from where Windows puts such a window,
which r3's families do not settle (`act-setfocus-b-trace` and
`cap-activate-other-trace` have none, the owner family's order `P P2 A`
contradicts a show to the top); the compositor's own focus decisions arrive
at whatever point the program next retrieves messages.

**Amends D367:** a native focus gain is the user's choice only outside the
two windows above; the foreground lock also holds after the process's last
window went.

**Rules out:** following a compositor's focus of a window shown without
activation into the logical state; re-activating a window because of a
stale focus answer; taking the foreground back on a show after the process
lost it.

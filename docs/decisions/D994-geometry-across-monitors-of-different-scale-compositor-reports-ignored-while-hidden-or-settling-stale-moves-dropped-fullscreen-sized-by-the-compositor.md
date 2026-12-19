# D994. Geometry across monitors of different scale: compositor reports ignored while hidden or settling, stale compositor moves dropped, a program's move follows the monitor with WM_DPICHANGED, fullscreen sized by the compositor (amends D340, D341, D824)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

A top-level window on a desktop whose monitors have different scales keeps
the geometry the program gave it. The runtime ignores the compositor's
output reports (`E::Display`) while the window is hidden and while it is
settling after a show. It drops a stale compositor move (`private::GEOMETRY`)
once the window is hidden, minimized or fullscreen, or once it is already on
its monitor. When the program moves a window to another monitor, the record
moves there too, and a per-monitor window is sent `WM_DPICHANGED` as it
would be after a drag. A fullscreen window takes its size from the
compositor, not from the runtime.

**Context.** Clair Obscur: Expedition 33 (Unreal Engine 5) on KDE Plasma
Wayland, with a 2560x1440 monitor at 100% and a 2160x3840 monitor at 125%,
moved its borderless window between the two and in the end collapsed it to
1x1 (PR #29, by agrumi). Several things caused it:
- The compositor's first output report came before the window was shown,
  or while it was settling. It used up D824's "first report is placement"
  flag, so the next report, still the initial placement, moved the record
  to the other monitor.
- Queued `private::GEOMETRY` work ran after the program had already
  moved the window or made it fullscreen, and moved it back.
- `pos_commit` asked the compositor for a size at the old monitor's
  scale (2048x1152 for a 2560x1440 fullscreen) after the fullscreen request.
- user32 passed `WM_DPICHANGED` a `RECT` on its own stack. UE5 defers the
  message (`FWindowsApplication::DeferMessage`) and read the rectangle
  after that stack was reused.

**The rules.**
1. *Reports while hidden or settling.* An `E::Display` for a window that is
   not visible changes nothing. A report while `settling > 0` counts as the
   compositor's placement: the window stays on its record's monitor, and
   `placed` is not yet set. Leaving fullscreen clears `placed`, so the
   compositor's report after the restore also counts as placement (amends
   D824).
2. *Stale compositor moves.* `private::GEOMETRY` work now carries
   `pos::FROM_COMPOSITOR`. A move-only compositor `SetWindowPos` is dropped
   when the window is hidden, minimized or fullscreen, or when its rectangle
   is already on its record's monitor (amends D341).
3. *A program's move to another monitor.* When the program places a visible
   top-level window on another monitor, or makes it fullscreen on one,
   `geo.monitor` becomes that monitor. This is the monitor `MonitorFromWindow`
   finds on Windows. A per-monitor window keeps `monitor_dpi` and is queued
   `WM_DPICHANGED` for the new monitor's DPI, as D340 requires. Windows sends
   that message whenever a per-monitor window ends up on a monitor with a
   different DPI. Any other window takes the monitor's DPI at once. The
   change is never silent: setting the DPI without the message was rejected
   in review (enri1196, 2026-12-19).
4. *Fullscreen size.* On entering fullscreen the runtime sends no
   `Video::Resize`, and `geo.asked` becomes the output's logical size. A
   fullscreen surface gets that size whatever the window's DPI was before
   its `WM_DPICHANGED`. While fullscreen, the compositor's `E::Size` updates
   `asked` without resizing the window record. Pointer mapping and the
   confinement of D995 use that value. `WM_DPICHANGED` for a fullscreen
   window suggests the monitor's whole rectangle, not the old rectangle
   scaled, which would take the window out of fullscreen (amends D340, D341).
5. *`WM_DPICHANGED`'s `lParam`.* user32 passes the suggested `RECT` from a
   ring of 16 static slots in `ptr.rs`. A program that defers the message
   still reads the right rectangle until 16 more `WM_DPICHANGED` messages
   have been sent. On Windows the rectangle's lifetime is not documented
   beyond the call. The ring is a compatibility margin, not a promise.

**Known gap.** A report while settling never sets `placed`, so the first
report after settling still counts as the compositor's placement. If the
window was already on its final output while it settled, that next report
may be a real drag by the user to another monitor. That drag is then
ignored once: the record stays put and no `WM_DPICHANGED` is sent. The
next report moves it. This is accepted as rare.

**Rules out:** changing a per-monitor window's DPI without `WM_DPICHANGED`;
a compositor move overriding where the program has since put the window;
a `Video::Resize` for a window the compositor is sizing as fullscreen;
stack storage for message parameters that a program may keep.

**Amends** D340 (rules 3 and 4), D341 (rules 2 and 4) and D824 (rule 1).

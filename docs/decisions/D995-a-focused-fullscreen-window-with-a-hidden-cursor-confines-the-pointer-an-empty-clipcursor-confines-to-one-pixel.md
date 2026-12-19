# D995. A focused fullscreen window with a hidden cursor confines the pointer, and an empty ClipCursor confines to one pixel (amends D432)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

When no `ClipCursor` rectangle is in force, the runtime confines the host
pointer to the foreground top-level window's surface if three things hold:
the window is fullscreen (D342), the process has the keyboard focus, and the
cursor is hidden. The rectangle is the fullscreen output's logical size. It
falls back to the size asked of the compositor only when the output is not
known. The confinement ends as soon as the cursor shows again, focus leaves
or the window leaves fullscreen. An empty `ClipCursor` rectangle
(`left == right` or `top == bottom`) confines to the one physical pixel
where `nt_layer::mouse::clipped` pins the cursor, `(left - 1, top - 1)`.
It no longer confines to nothing. This is a deliberate difference from Windows and from D432,
which confined only for `ClipCursor`.

**Context.** PR #29 and PR #30, both by agrumi. In Clair Obscur:
Expedition 33, on a two-monitor KDE Plasma Wayland desktop, the physical
pointer left the fullscreen game for the next monitor. On Windows a game
that hides the cursor and steers with `SetCursorPos` keeps the pointer in
place, because the warp works anywhere on the desktop. On Wayland a warp only
works over the program's own surface (D428, D432's `cursor-warp-outside`
row). Once fast motion carries the pointer off the surface, the game can
neither bring it back nor see its motion, and the camera stops. Confining
the pointer stands in for the warp that Wayland does not allow.

**The trade-off.** Many games hide the system cursor and draw their own,
menus included. On a desktop with several monitors, the user can reach
another monitor only by switching away from the game (Alt+Tab, or the
compositor's own shortcut), which ends the confinement. Wine's X11 driver
makes the fullscreen grab an option that is off by default. There, X11's
global `XWarpPointer` lets a game recentre a pointer that has left the
window. minwine has no such warp on Wayland, so the grab is on
unconditionally. No setting is added. If a target program needs the pointer
free in fullscreen with a hidden cursor, a setting gets its own decision.

**Dependency.** The rectangle must not come from a size asked before
fullscreen: that size can be the old monitor's (2048x1152 on a 2560x1440
output). The pointer would then be trapped in the top-left part of the
output. Hence the output's logical size, the size D994 says the
compositor gives a fullscreen surface.

**Rules out:** confining a window that is not fullscreen, or one whose cursor
is visible, without `ClipCursor`; confining while the process lacks the
focus; an empty `ClipCursor` leaving the pointer free.

**Amends** D432 (confinement).

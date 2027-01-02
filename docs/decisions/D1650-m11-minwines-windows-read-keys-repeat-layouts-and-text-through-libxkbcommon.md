# D1650. M11: minwine's windows read keys, repeat, layouts and text through libxkbcommon

- **Status:** active
- **Recorded:** 2026-12-31
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

For the windows minwine makes itself (D1647), what SDL told of the keyboard
comes from `wl_keyboard` and the system's libxkbcommon (D1649). The code is in
`crates/sys/src/wayland/` (`seat.rs`, `keyboard.rs`, `xkb.rs`). What crosses to
the runtime is D406's events, unchanged, so D407's rules for layouts and D419's
for unknown ones hold as they are. This amends D406, D407, D413 and D419 for
these windows; the user agreed to the plan on 2026-12-30.

- **Keys** are the compositor's evdev codes. When the focus comes, the program
  gets the locks and those keys that are down and are modifiers. When it goes,
  minwine forgets which keys are down; there are no key-ups of SDL's kind.
- **Repeat** is minwine's: the compositor's rate and delay, for the keys the
  keymap lets repeat. It is counted by the compositor's clock, so a release
  that is read late brings no repeat too many.
- **Locks** are Caps Lock and Num Lock as the compositor has them. Scroll Lock
  has no xkb modifier and stays off, as with SDL on Wayland.
- **The layout** (`Keymap`) is the plain, Shift and third level of each
  character key in the current xkb group, with D413's rule for a level a key
  lacks. A dead key has no character: SDL's US character for it is gone, and
  D413's comparison never read it. It is told at the start, when the keymap or
  the group changes under the focus, and when a focus brings another one.
- **Text** of a key comes from its keysym, or from libxkbcommon's compose
  sequence for the session's locale (`LC_ALL`, `LC_CTYPE`, `LANG`), never with
  Ctrl or Alt. A sequence may give several characters, where SDL gives one. It
  is made for every key, since the runtime uses it for unknown layouts alone;
  text input on or off (D410) is for input methods only.
- **The compose table is read when the first key comes that can begin a
  sequence**: a dead key, Compose, or a key with a Unicode keysym. That
  takes the main thread 2 ms (`en_US.UTF-8`, the test container), which programs
  on a layout without such keys never pay.

A machine without libxkbcommon has no windows of minwine's own, as without
libwayland-client.

It rules out a second source for the characters of the layouts minwine has
tables for: Windows' observed tables (D407) stay the only one.

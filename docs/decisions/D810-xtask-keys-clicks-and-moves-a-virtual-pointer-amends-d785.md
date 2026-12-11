# D810. xtask keys clicks and moves a virtual pointer (amends D785)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `cargo xtask keys --stdin` also reads two kinds of pointer
line:

- `button:<left|right|middle> [hold-ms]` presses the button, holds it
  `hold-ms` (default 0), and releases it;
- `move <dx> <dy>` moves the pointer relatively.

Both go through one `zwlr_virtual_pointer_v1` pointer, made at the first
pointer line and held for the session. Each request ends with a `frame`
and a roundtrip.

## Why

God of War (2018) asks for the left mouse button to swing the axe (D809).
D785's keyboard could not give it. A pointer that sends a button before
any motion has not entered a surface, so a `move` comes first, as with a
real mouse.

## Safety

D785's rule is unchanged. The socket must be a nested compositor's, never
the caller's own display, so pointer input reaches only a compositor the
caller started.

## Files

- `xtask/src/wayland.rs`:
  - `PointerHold::button`, `motion` and `roundtrip`;
  - `button_code`;
  - the stdin loop.

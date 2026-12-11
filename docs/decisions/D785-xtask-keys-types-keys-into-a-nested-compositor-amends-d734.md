# D785. xtask keys types keys into a nested compositor (amends D734)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D810
- **Superseded by:** —

**Decision.** `cargo xtask keys --socket <path> [--pause-ms N]
[--hold-ms H] <key>...` types each key or combination through D734's
virtual keyboard into the compositor at `<path>`. Keys go `N` ms apart
(default 300), and each is held `H` ms before its release (default 0).
`--stdin` keeps one keyboard for a whole session and reads lines of
`<key> [hold-ms]` until end of input. It drives a program in a nested
headless compositor, as the Witcher 3 launches do (D783).

## Why one keyboard per session

A virtual keyboard that connects, types and leaves is a new seat device
each time. The Witcher 3 shows "[HOLD]" prompts and took no hold from a
keyboard that left while the key was down. One keyboard kept for the
session, fed by a file, made the holds work.

## Never the user's display

The command refuses a socket that may be the caller's own display:
`$WAYLAND_DISPLAY`, or any socket in `$XDG_RUNTIME_DIR`, where the
session's displays live, compared after resolving links. A nested
compositor is started with a runtime directory of its own, so keys go
only to a compositor the caller started for the purpose. A unit test
covers the rule on temporary paths.

## Files

- `xtask/src/wayland.rs` (`keys_command`, `is_user_display`,
  `may_be_display` and its test).
- `xtask/src/main.rs` (the `keys` command and its help line).

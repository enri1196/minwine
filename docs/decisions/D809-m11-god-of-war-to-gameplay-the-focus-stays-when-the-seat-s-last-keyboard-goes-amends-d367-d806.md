# D809. M11: God of War (2018) to gameplay: the focus stays when the seat's last keyboard goes (amends D367, D806)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** When the compositor takes the keyboard focus away because
the seat's last keyboard went, minwine keeps the process's foreground
window and focus. Windows does not deactivate a window when a keyboard
is unplugged (inferred: no native run removes a keyboard). With that,
and the raw input D431 already delivers, God of War (2018) goes from its
first-run brightness screen to its main menu and into gameplay.

## Where the key was lost (slice 9 trace)

Runs k2 and k3 traced the key path: compositor, then SDL's key event,
then `Keyboard::key`, then the WM_INPUT and its key message, then
GetRawInputData.

- **The registrations.** God of War registers the keyboard (usage page
  1, usage 6) and the mouse (page 1, usage 2), with flags 0 and no
  target window. Legacy key messages therefore still come (D431).
- **Each key arrives.** Every press is queued as WM_INPUT, then
  WM_KEYDOWN. The game reads each record it takes with
  `GetRawInputData(RID_INPUT)`: 40 bytes, the RAWINPUTHEADER and
  RAWKEYBOARD layouts in `nt-types/src/abi/rawinput.rs`.
- **The game drops a first press.** Its window procedure ignores
  WM_INPUT until a key message (WM_KEYDOWN to WM_SYSKEYUP) has set its
  "keyboard in use" flag. A focus loss (WM_KILLFOCUS, deactivation)
  clears the flag again.
  - So after each activation, the game drops the WM_INPUT of the first
    press, which comes before that press's own WM_KEYDOWN.
  - A second press works. In run k3 it confirmed the brightness screen.
  - This is read from the game's code, not seen natively. Windows queues
    WM_INPUT before the key message too (D431's order), so the first
    press is inferred to be lost on Windows as well. It is the game's
    behaviour, not minwine's.
- **Why slice 8's presses all failed.** wtype makes a new virtual
  keyboard for each invocation. In the nested compositor:
  - the seat's keyboard appearing brought `wl_keyboard.enter`
    (Focus(true));
  - its going brought `wl_keyboard.leave` (Focus(false)), then SDL's
    keyboard removal.
  - minwine turned that leave into a deactivation. Every wtype press was
    therefore the first after an activation, and the game dropped it.

## The change

In `deliver_events`, a focus loss immediately followed by the removal of
the seat's last keyboard (`WindowEvent::Keyboard(false)`) no longer
counts as the process losing the native focus:

- no deactivation, no end of menus, no clip reset;
- the keys are still released, as they are at any keyboard removal
  (D406).

The next keyboard's focus gain finds the window already in the
foreground, so it sends nothing (`native_focus`).

A focus loss on its own is unchanged. Unit test:
`a_keyboard_going_keeps_the_focus`.

Run k5 checked the change: after the keyboard was re-created, a single
Return opened the difficulty menu.

## How far the game got (runs k3 and k5)

The frames are in `target/gow-work/frames/`:

- **k3-a01:** the brightness screen confirmed by Return.
- **k3-b0x:** the PlayStation data-collection dialog. It was declined
  with Esc, the privacy-preserving answer.
- **k3-c0x, k5-b0x:** the main menu.
- **k5-c02:** NEW GAME, then SELECT DIFFICULTY ("Balanced" left as the
  default).
- **k5-d0x:** the opening cutscene, then gameplay with the prompt to
  swing the Leviathan Axe (left mouse button).
- **k5-e03, k5-f0x:** raw mouse clicks through D810's virtual pointer.
  Kratos swings, the tree falls, and gameplay continues.

Raw mouse input needed no change. The game reads its records and acts
on them.

## The subsystem-10 probes (D806)

Native run 48747319914 is filed under
`docs/m11-evidence/steam-layer/run-48747319914/`. Every one of the six
one-field subsystem-10 variants still exits 0xC000007B, in both builds:

- load config 0x100;
- load config 0x70;
- NET_RUN_FROM_SWAP;
- linker 14.16;
- 4 MiB reserve;
- computed CheckSum.

None of those fields explains the refusal. The question is parked, and
minwine keeps refusing nothing.

## Not done

- **The lookup misses** (GetTimeFormatEx, GetDateFormatEx,
  EnumSystemLocalesEx, CompareStringEx, GetLogicalProcessorInformation)
  are left as they are. They are GetProcAddress lookups, and the game
  reaches gameplay without them.
- **RIM_INPUTSINK** is still never sent: minwine delivers no background
  raw input (D431, D803).

## Files

- `crates/runtime/src/windows.rs` (`deliver_events`, the test).

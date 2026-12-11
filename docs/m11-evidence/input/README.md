# Gamepad evidence (D817)

Run p1 took place on 2026-12-11.

**Setup:**
- God of War (2018) under `minwine run --steam`, headless in the nested
  sway under `target/gow-work`.
- The prefix was `target/gow-work/prefix`, never the shared compat
  prefix.
- Sound was off, and the game folder was read-only.

**The pad:** one SDL virtual pad, made by the test script
(`MINWINE_TEST_GAMEPADS`):

```text
attach p1 045e 028e wired rumble Xbox 360 Controller
follow
```

`target/gow-work/pad.sh` appended each press as a `down` line, then an
`up` line about 150 ms later. The game read the pad through
`xinput1_4.dll` (ordinals 2 and 3).

**Isolation.** The host's input devices were out of the game's reach:

- tmpfs mounts covered `/dev/input`, `/dev/bus/usb` and `/run/udev`;
- `/dev/null` was bind-mounted over each `/dev/hidraw*`;
- SDL's udev and HIDAPI paths were off.

minwine's process had no input, hidraw or USB descriptor open.

| Frame | After |
|---|---|
| `pad-main-menu.png` | start: main menu, NEW GAME highlighted |
| `pad-menu-dpad-down.png` | d-pad down: SETTINGS highlighted |
| `pad-select-difficulty.png` | d-pad up, then south (A) on NEW GAME |
| `pad-axe-prompt.png` | south on the difficulty; the cutscene; the prompt "Press RB to swing the Leviathan Axe", with Xbox glyphs |
| `pad-axe-swing.png` | right shoulder (RB): the axe hits the tree |

The run logged no `gamepad-test FAIL` line. It was stopped by a TERM
sent to the PID the launch recorded.

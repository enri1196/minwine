# D465. M9 Task 30: the m9_dinput fixture and its rules

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `tests/guest-progs/m9_dinput.c` is Task 30's self-checking
fixture. It uses Windows APIs only and has three modes and three
conformance cases:
- *default:* compares the native probe with native run r3 line by line,
  under the named rules below;
- *scripted* (minwine only): checks D462 and D463 on SDL virtual pads and
  joysticks;
- *hands* serves the physical session.

It passes on Windows: fixture run r2, run 45889493931 from 142c96c,
`m9 dinput: pass`, `docs/m9-evidence/task30-dinput-r2-windows`.

**The default mode** (case `tests/conformance/m9_dinput`, native-windows,
with that run as `windows-evidence`; under minwine case
`m9_dinput_nopads`, with an empty test script and a desktop profile,
because the probe's cooperative-level families need windows).
- *What it compares.* The fixture runs `m9_dinput_probe.exe` from its own
  directory. It compares each line with r3's line of the same family,
  name and occurrence. r3 is run 45870533287, embedded unedited.
  `export-*` lines are matched by ordinal.
- *What fails.* A missing or extra line fails unless a rule allows it.
- *The rules.* Each also accepts r3's own line:
  - DIRECTORY (D460): the export tables' module name in any case, and
    the counts without the post-M9 exports.
  - POST-M9 (D459, D460): the post-M9 exports and `GetdfDIJoystick` may
    be absent, with the lines that depend on them.
  - UNLOAD (D460): dinput8's `DllCanUnloadNow` may answer 0 where
    Windows' aggregation leak answers 1, on four named lines.
  - ACTION-MAPPING (D461): `EnumDevicesBySemantics` may answer
    `DIERR_UNSUPPORTED`, and that call's device lines may then be
    absent.
  - ABS-BASE (D463): the mouse's absolute axes start at an arbitrary
    value on Windows.
    - In `joy-on-mouse-state-80` and `-state2-272`, the nonzero count may
      be 16 to 24 and the untouched (0xcc) count at most 16 fewer. Fixture
      run r1 had `nonzero=23 untouched=1`.
    - `dm-abs-before`/`-after` may hold any lX and lY.
    - The records must carry the probe's own values. The deltas stay
      exact.
  - NO-INJECTION: where user32 has no SendInput (minwine, post-M9), the
    ten injecting families may each be replaced by
    `family-absent-<family> sendinput`.
  - FOCUS-LOCK (D367, D463): where the compositor did not give a later
    probe window the focus, `da-*-acquire-1` answers
    `DIERR_OTHERAPPHASPRIO`, and that device's following lines must be
    exactly the not-acquired answers.
- *No timing rule.* r2 and r3 agree on the sequence gaps and time-stamp
  relations, so these stay exact.
- *Desktop-dependent.* On the user's desktop the `coop` family can fail
  when the probe's windows open on another screen while the pointer
  moves, like m9_focus, m9_keyboard and m9_dpi. That is not a regression.

**The scripted mode** (case `m9_dinput_scripted`, no-display, with
`gamepads.txt` as `MINWINE_TEST_GAMEPADS`). Fourteen script steps, one
per `XInputEnable(TRUE)` (D454), check:
- enumeration order and filters, the DI8 and legacy types;
- PIDVID and MINWNE GUIDs, the `IG_` path for pads only, FindDevice and
  GetDeviceStatus;
- objects, offsets, names and usages, formats and properties;
- SDL's `CoCreateInstance` route;
- the pad's Z from the triggers and the POV angles, dead zone and
  saturation;
- one sequence number per pump, records only for changed objects;
- XInputEnable(FALSE) not gating DirectInput;
- unplugging and replugging pads and joysticks;
- the truncation restriction for a joystick beyond DIJOYSTATE2.

The case requires `stderr-has` that restriction and `stderr-lacks`
`gamepad-test FAIL`. On Windows the mode prints a skip line.

**The hands mode.** `m9_dinput.exe hands <seconds>` (`hands 0`: the
usage only) lists every device with its objects. It acquires the
keyboard and the mouse (foreground, non-exclusive; F2 toggles the mouse
exclusive) and every game controller (background), and prints every
record, a state line per controller each second, focus loss and
hotplug. It ends by itself at its limit or at Esc, with everything
unacquired. The session of 2026-11-26 is
`docs/m9-evidence/task30-physical-wayland`.

**What this rules out.** Golden files for DirectInput; comparing timing
values beyond r3's relations; real controllers in automated cases;
rules that accept a minwine line without naming the decision behind it.

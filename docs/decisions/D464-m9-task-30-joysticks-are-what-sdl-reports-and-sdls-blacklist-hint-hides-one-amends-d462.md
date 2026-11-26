# D464. M9 Task 30: joysticks are what SDL reports, and SDL's blacklist hint hides one (amends D462)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** DirectInput keeps listing every joystick SDL reports
without a gamepad mapping, as D462 says, even when that device is not a
game controller in Windows' sense. minwine adds no device-specific rule
and no shape heuristic. A user who wants a device out of DirectInput
names its ids in SDL's own `SDL_JOYSTICK_BLACKLIST_DEVICES` environment
variable, which SDL honours. The user chose this on 2026-11-26. It adds
to D462's list of joysticks; the rest of D462 stands.

**Context.** The fixture's `hands 2` mode on the user's desktop (slice
4, `target/m9/task-30/logs/s4-hands2.log`) listed
`ZSA Technology Labs Ergodox EZ System Control` (3297:4974) as a generic
joystick: type 0x10214, 1 axis, 19 buttons and 1 hat, X at rest. That is
the System Control interface of the user's keyboard. SDL on Linux
reports its input node as a joystick, so native SDL programs on the same
host see it too. Windows' DirectInput would not list a keyboard's system
control collection as a game controller, so a program that takes "the
first game controller" could take it.

**The options weighed.**
- *Follow SDL* (chosen): no code beside SDL, as the user prefers (D458).
  The listing matches what SDL programs on the host see, and SDL's own
  hint removes a device.
- *A shape rule* (list an unmapped joystick only with two or more axes):
  this hides the keyboard, but also button boxes and single-axis pedals.
  It was rejected as a heuristic that guesses wrong both ways.
- *Doing nothing:* rejected, because the behaviour would stay
  undocumented.

**The hint** (pinned SDL 3.4.20, `SDL_hints.h` 1332 to 1348,
`SDL_ShouldIgnoreJoystick` in `SDL_joystick.c` 3468):
`SDL_JOYSTICK_BLACKLIST_DEVICES=0xVVVV/0xPPPP[,...]`, or `@file`, set in
minwine's environment. SDL then does not open the device, so neither
DirectInput nor XInput sees it. Checked on 2026-11-26: `m9_dinput.exe
hands 2` without a display listed the keyboard as device 2. With
`SDL_JOYSTICK_BLACKLIST_DEVICES=0x3297/0x4974` it did not. The README's
gamepad paragraph names the variable.

**What this rules out.** Vendor or product checks in minwine's joystick
path; guessing a device's purpose from its axes, buttons or name; hiding
devices SDL reports without the user asking.

# D457. M9 Task 29: the m9_xinput fixture, its rules and xinput1_4's pointer design (amends D454)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** `tests/guest-progs/m9_xinput.c` is Task 29's self-checking
fixture, in three modes, with two conformance cases. Its default mode
compares native probe run r1 line by line under the named rules below. Its
scripted mode checks the connected rules of D453 and D456 on SDL virtual
pads, minwine only. Its `hands <seconds>` mode serves the physical session.
`xinput1_4.dll` makes its callers' memory accesses itself, as Windows'
does, which replaces D454's sentence that the operation writes outputs
through guarded guest memory.

**The default mode** (case `tests/conformance/m9_xinput`, profiles
no-display and native-windows, `oracle = no`). It runs `m9_xinput_probe.exe`
from its own directory and compares each line with r1's line of the same
name and occurrence (run 45830642271, embedded unedited from
`docs/m9-evidence/task29-xinput-probe-r1-windows`). `export-<dll>` lines are
matched by ordinal. A probe line beyond r1's occurrences of its name fails.
Every rule also accepts r1's own line, so the fixture passes on Windows.
- *DIRECTORY:* `exports-xinput1_4` may differ in the module name's case,
  the name count may be r1's or one less (no `DllMain`), the base may be 1
  or 2, and the table must reach ordinal 108.
- *DLLMAIN* (D11): `export-xinput1_4 1` and `byordinal-1` may be absent,
  and `byname-DllMain` may be `no`.
- *UNEXPORTED* (D453): the `export-xinput1_4` and `byordinal-*` lines of
  101 to 104 and 109 may be absent.
- *NOT-SHIPPED* (D452 item 3): `load-xinput9_1_0` and `load-xinputuap` may
  be `absent 126`, and that DLL then has no other line.
- *TIMING:* `timing-*` lines must be present as `<=N` and are not compared.

Before the fixture existed, the probe under minwine differed from r1 only
on those rules' lines. It prints `FAIL` lines, `probe against r1: ok|fail`
and `m9 xinput: pass|fail`, and exits with the failure count.

**The scripted mode** (`m9_xinput.exe scripted`, case
`tests/conformance/m9_xinput_scripted`, no-display, minwine only, with
`gamepads.txt` as `MINWINE_TEST_GAMEPADS` through the case's `host-env`).
Forty-three script steps, one per `XInputEnable(TRUE)`, check:
- slots: the lowest free slot, a fifth pad waiting, and a returning pad as a
  new connection with packet number 1;
- every button bit and its VK_PAD key, with Guide only through ordinal 100
  and with no keystroke;
- stick endpoints, Y inverted and 0 at rest, and triggers 0 and 255;
- packet numbers;
- the capability values, battery and audio answers;
- keystrokes: order, repeat after 400 ms, 255 taking the oldest, and
  ERROR_EMPTY;
- XInputEnable(FALSE);
- disconnection;
- the access violation of a bad pointer on a connected slot;
- the vibration each virtual pad received.

A failed script check is logged `gamepad-test FAIL` and fails the case
through the runner's new `stderr-lacks` key. On Windows the mode prints a
skip line and exits 0.
- *Scripted pads only* (test rule within D454): when `Start` carries a
  script, sys opens only the script's virtual pads, so a real pad on the
  host never reaches the test.
- *SDL's Guide delay:* SDL holds back a Guide release that comes within
  250 ms of its press (`SDL_MINIMUM_GUIDE_BUTTON_DELAY_MS`), so the fixture
  waits 300 ms around the Guide steps. Real pads are subject to the same
  delay: a Guide tap shorter than 250 ms reaches XInput's ordinal 100 late.

**The hands mode.** `m9_xinput.exe hands <seconds>` (`hands 0`: the usage
only) lists each connection with its capabilities and battery, prints every
state change and keystroke, rumbles the left motor while A is held and the
right while B is held, stops every motor at its end, and ends by itself.

**xinput1_4's pointers (amends D454).** The DLL imports nothing: it uses
guest-common's gate, last-error and memory helpers, so it has no
`imports.rs` and no `unsafe` of its own. For the queries (STATE, STATE_EX,
CAPS, CAPS_EX, BATTERY, KEYSTROKE) the operation writes into the DLL's own
stack buffer, and the DLL copies to the caller's pointer only when the
answer wrote (success, and the battery's empty-slot answer). So an empty
slot's pointer is never touched (r1 `getstate-bad-0`, `caps-bad-0`), and a
bad one on a connected slot faults in the caller's thread as Windows' write
would. XInputSetState and XInputGetAudioDeviceIds pass the caller's
pointers. The operation reads them only for a connected slot (r1
`setstate-bad-0`). If it answers ERROR_NOACCESS, the DLL makes the same
access itself, so the access violation is raised. A bad battery pointer on
an empty slot faults, because that answer is written; this is minwine's
rule and Windows has not shown it. If the gate call fails, the DLL answers
1167, never success. Exports are assembly labels jumping to the Rust
functions (as oleaut32's, D321). Guest-build and `check-guest-binaries`
now support `@N NONAME`. The table has base 2, 107 slots and 7 names.

**What this rules out.** Golden files for XInput; comparing timing; real
pads in automated cases; a guest pointer written or read by the host
before the slot is known.

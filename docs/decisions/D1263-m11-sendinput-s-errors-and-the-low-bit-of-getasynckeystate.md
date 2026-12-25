# D1263. M11: SendInput's errors by width, inputs of no type, and the low bit of GetAsyncKeyState (amends D406 and D1208)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `SendInput` answers its bad arguments as Windows Server 2025 does, and
`GetAsyncKeyState` sets its low bit for a key or button that went down since the last call.
The evidence is `m11_sendinput` and `m11_wow64_sendinput` of run 51756426351
(`docs/m11-evidence/wow64-games/run-51756426351`).

| rule | D1208 | now | from |
|---|---|---|---|
| no array | 998 | 998 in 64-bit code, 87 in 32-bit | run |
| an input whose type is none of the three | stops the call with 87 | does nothing and counts as inserted, the last error left alone | run (`unknown-type-second-of-3 3 4660`) |
| `GetAsyncKeyState` right after an injected press | 0x8000 | 0x8001 | run (`async-after-down 1 1`), Learn |

## What the run confirms of D1208's inferences

A wrong size and no inputs are 87. `INPUT_HARDWARE` stops the call with 120 after the event
before it. A time stamp given is the message's time. An event that a low-level hook refuses
counts as inserted, and the hook sees the unit of a `KEYEVENTF_UNICODE` event as its scan code.
A move, both X buttons and the wheels act as inferred.

## The low bit

Learn: it is set if the key was pressed after the previous call, and is not to be relied on. The
keyboard probe's run r4 has it for Caps Lock after a tap (`tg-async-capital 0x1`) and not in a
child that asks next (`tg-child-async-capital 0x0`), which agrees. Its last line does not: after
another tap, `tg-async-capital-end` is 0x0. Nothing explains that line, so the rule here is
Learn's.

Inferred: that a call by any thread of the process clears the bit, that a repeat sets it, that
Shift, Ctrl and Alt set it for the side and the combined key, that mouse buttons have it, and
that it outlives a loss of the keyboard focus. `m11_sendinput` now prints these for the next run,
except the last.

## Set aside

A relative move by (3, 2) went (1, 1) and (2, 1) on the runner: the user's pointer speed and
acceleration, which minwine leaves to the compositor (D1208).

Cases `m11_sendinput` and `m11_wow64_sendinput`; unit tests of `runtime::inject`.

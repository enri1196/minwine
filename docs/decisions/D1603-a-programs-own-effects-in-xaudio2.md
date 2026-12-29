# D1603. A program's own effects in XAudio2

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** D1604
- **Superseded by:** —

**Decision.** XAudio2 effect chains take a program's own effects: COM objects
with `IXAPO`, and `IXAPOParameters` if they have parameters. For each one,
`xaudio2_9.dll` makes an FAudio effect whose functions call the program's
object. `restriction xaudio2-custom-xapo` is gone. This is step 3 of
`docs/plans/faudio-in-the-program.md`, which the user approved on 2026-12-28.

It amends D549 item 5 (a program's effect is refused), D554 (that difference)
and D560 items 4 and 5 (which effects a chain takes, and their parameters).

## Why an effect of FAudio's in between

FAudio's effect is a structure of cdecl functions in an order of its own. A
program's object has a vtable of stdcall functions. FAudio's C code stays
unmodified, so the two meet in a block of ours
(`guest-dlls/xaudio2_9/src/faudio/program.rs`).

## What native run r1 shows, and minwine does

- The calls, in order: `GetRegistrationProperties` twice and `LockForProcess` on
  the thread that gives the chain; `Process` on the engine's; `GetParameters` on
  the caller's; `SetParameters` on the engine's, before the next `Process`;
  `UnlockForProcess` on the thread that ends the chain.
- Two references while a chain holds the effect: `IXAPO` and `IXAPOParameters`.
- `Initialize`, `Reset` and the two format questions are never called.

FAudio's own calls of the first two and of `UnlockForProcess` do not reach the
program. FAudio locks an effect with the wrong rate, and with 0 frames when it
makes the voice, and it makes the voice even if the effect refuses. The DLL locks
the effects first, and makes no voice if one refuses.

## Inferred, not observed on Windows

- **The sound** in `LockForProcess`: 32-bit float at the rate of the voice's first
  target, or the mastering voice's without one, because a voice's effects run
  after it has resampled. `MaxFrameCount` is a pass at that rate.
- **Refusals.** An object without `IXAPO`, and one that fails to register or to
  lock, give their own answer. `XAUDIO2_E_INVALID_CALL` for other channels than
  the effect's flags allow, for an effect that does not take one buffer in and
  one out, for parameters of 0 bytes, and for parameters of an effect without
  `IXAPOParameters`.
- **Silence.** FAudio calls a buffer silent after looking at a part of it. The
  block looks at the rest, so an effect is never told that sound is silence. What
  an effect calls silent becomes zeros, whatever it left there.
- **The engine's end** unlocks and releases the effects of voices that still
  exist, on the engine's thread.
- **In place.** An effect that does not say `XAPO_FLAG_INPLACE_SUPPORTED` gets a
  buffer of its own to write to.

## Differences from Windows

- One object is in one chain at a time, as for the DLL's own effects (D560 item
  4). Windows lets two chains share a volume meter (r4).
- A chain that changes the channel count twice, the second time to more channels
  than the voice has, is refused with `E_NOTIMPL` and a `restriction
  xaudio2-effects` line. FAudio would write past the voice's buffer.

## Rules out

- Effects of XAudio2 2.7 and earlier, whose `IXAPO` has another identifier.
- A lock around the program's calls. FAudio holds the voice's effect lock in
  `Process`, as it does for its own effects. An effect that changes its own chain
  from there is not made to work.

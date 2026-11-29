# D565. M9 Task 34: native runs r7 to r9: an out-of-range reverb parameter is fatal on Windows (amends D561, D564)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D566, D567
- **Superseded by:** —

**Decision.** The main session applies native runs r7, r8 and r9 of
`m9_xaudio2` (GitHub runs 46304359288, 46304895923 and 46305520450,
Windows Server 2025 with VB-CABLE Driver Pack 46; filed unedited as
`docs/m9-evidence/task34-xaudio2-r{7,8,9}-windows/m9_xaudio2/`).
Recorded before the fixture change it governs.

1. *D564 item 3 named the wrong call.* r7 (built from 8c93955, with
   `echo-set-index-1` already minwine-only) ended at the same place,
   0xC0000005 after `echo-after-size-13-x1000`. r8 (built from 23c75ee)
   printed native markers after the echo's `SetEffectChain(NULL)` and its
   `DestroyVoice`: the echo part completes. r9 (built from 7c20a5c)
   printed every check of the `fx` family as it ran: the last is
   `reverb-set-range`, and the readback after a 50 ms sleep never
   printed. The fault comes from the 2.9 reverb after
   `SetEffectParameters` with `ReflectionsDelay` 301 (the documented range
   is 0 to 300), which Windows answers S_OK (r4) and then faults on, on
   its audio thread.
2. *What minwine does.* D561's answer stays: the field is clamped to its
   range and the call answers S_OK, so the readback shows 300. That is a
   recorded difference: Windows accepts the value and then ends the
   process. D564's `echo-set-index-1` also stays minwine-only (the call
   was never observed natively; minwine answers
   `XAUDIO2_E_INVALID_CALL`).
3. *The fixture.* The out-of-range set and its readback become
   minwine-only. The `fx` family keeps its native step trace (each check
   prints `observe fx step <name>` before its result) until a native run
   passes the whole family.

Rules out: treating a native S_OK as Windows' acceptance of a value when
the run ends in a fault after it.

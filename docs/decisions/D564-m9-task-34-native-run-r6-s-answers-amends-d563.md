# D564. M9 Task 34: native run r6's answers (amends D563)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D565
- **Superseded by:** —

**Decision.** The main session applies native run r6 (GitHub run
46303796508, Windows Server 2025 with VB-CABLE Driver Pack 46, built from
0f9bd1c; filed unedited as `docs/m9-evidence/task34-xaudio2-r6-windows/`).
Recorded before the fixture change it governs.

1. *`m9_xaudio2_probe`* exits 0 with every family, the first full native
   run of the probe since D563 dropped `followup-meter-set`. Its keys
   repeat r5's answers; nothing new is settled.
2. *`m9_xaudio2_stress`* passes again (exit 0, `m9 xaudio2 stress:
   pass`), and *`m9_xaudio2_freed`* again ends with 0xC0000005 after
   "freeing the queued buffer", as D562 and D563 expect.
3. *`m9_xaudio2`* passes every family through `adpcm`. In `fx` it
   prints the echo's 13-byte-block line (`echo-after-size-13-x1000
   200000`, as minwine answers) and then ends with 0xC0000005 at the next
   call: `SetEffectParameters` with effect index 1 on a voice whose chain
   holds one effect. No probe line ever observed that call natively
   (r1 to r6 observe `EnableEffect` and `GetEffectState` past the chain,
   which answer `XAUDIO2_E_INVALID_CALL` and leave the state untouched).
   Windows does not check the index there and faults; minwine keeps
   refusing it with `XAUDIO2_E_INVALID_CALL`, a recorded difference
   like D563's meter `SetEffectParameters`. The fixture's
   `echo-set-index-1` line becomes minwine-only.

Rules out: running in a native fixture a call whose Windows outcome is a
process fault.

# D567. M9 Task 34: native run r11: the faults are asynchronous; an oversized effect parameter block (amends D563, D565, D566)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The main session applies native run r11 (GitHub run
46306659097, Windows Server 2025 with VB-CABLE Driver Pack 46, built from
4a7f0d8; filed unedited as `docs/m9-evidence/task34-xaudio2-r11-windows/`).
Recorded before the fixture change it governs.

1. *`m9_xaudio2_stress`* passes (exit 0) and *`m9_xaudio2_freed`* ends
   with 0xC0000005 after "freeing the queued buffer", as in r5 and r6.
2. *`m9_xaudio2` ended with 0xC0000005 in the middle of a line*: its
   last output is `observe fx` with no step name, after
   `reverb-default-wet`, a point r10 passed without a fault. The fault is
   asynchronous: it comes from Windows' audio thread, not from the call
   being made. This corrects D565 item 1's reading of r9, which took the
   last printed check for the faulting call. The faults of r6 to r11 all
   came at varying points after the echo sub-family, and r10 had none.
3. *The likely cause* is the echo sub-family's `SetEffectParameters`
   with a 13-byte block on FXEcho, whose parameters are 12 bytes (D563
   took S_OK from r5's probe for acceptance). XAudio2 copies the block
   for the audio thread, so a longer block can overrun that copy and
   corrupt memory that faults later. The call becomes minwine-only;
   minwine keeps D563's answer (S_OK, the effect's own 12 bytes used), a
   recorded difference. D565's out-of-range reverb set stays minwine-only
   as well: the documented range forbids it, and no native run passed it
   without a fault.
4. *Confirmation.* The next native run of the fixture must pass with the
   `fx` trace on. If it faults again, the remaining native `fx`
   sub-families are narrowed further before the case claims a run.

Rules out: reading the last line printed before an asynchronous fault as
the call that caused it.

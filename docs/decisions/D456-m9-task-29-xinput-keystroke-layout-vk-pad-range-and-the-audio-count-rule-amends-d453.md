# D456. M9 Task 29: XInput's keystroke layout, the VK_PAD range and the audio count rule (amends D453)

- **Status:** active
- **Recorded:** 2026-11-26
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Three statements of D453 are wrong and are replaced here; the
rest of D453 stands.
1. *XINPUT_KEYSTROKE is 8 bytes*, not 12: VirtualKey (WORD), Unicode
   (WCHAR, 0), Flags (WORD), UserIndex (BYTE), HidCode (BYTE, 0), as the
   public `xinput.h` declares and D453's own field list adds up to.
   XInputGetKeystroke writes exactly 8 bytes. (Run r1's `keystroke-*` lines
   print 12 bytes of the probe's buffer; none was written, so they do not
   show the size.)
2. *The VK_PAD keys run from 0x5800 to 0x5837*, not to 0x5835, and there
   is no VK_PAD key for the Guide button. Keystrokes come from fourteen
   buttons (A, B, X, Y, the two shoulders, the D-pad's four directions,
   start, back and the two stick presses), the two triggers
   past XINPUT_GAMEPAD_TRIGGER_THRESHOLD, and each stick's eight
   directions, as `xinput.h`'s VK_PAD_* table lists them. The Guide bit
   (ordinal 100's 0x0400) makes no keystroke.
3. *XInputGetAudioDeviceIds' count rule* follows run r1, not "both count
   pointers are needed": it is ERROR_BAD_ARGUMENTS (160) when a buffer is
   given without its count, or when both counts are null; a null buffer
   with its count, and one count with its buffer while the other pair is
   null, pass (r1 `audio-null-buffers` 1167, `audio-render-only` 1167,
   `audio-capture-only` 1167, `audio-null-counts` 160, `audio-null-all` 160).

**How it was found.** Task 29's implementation slice 1 (2026-11-26)
checked D453 against `xinput.h` and r1 while writing `nt_layer::gamepad`,
and implemented these three rules; this entry records them before the
slice is committed. D453's body is unchanged; its header names this entry.

**What this rules out.** Writing 12 bytes into a caller's 8-byte
XINPUT_KEYSTROKE, inventing a Guide keystroke, and refusing a call r1 shows
Windows accepts.

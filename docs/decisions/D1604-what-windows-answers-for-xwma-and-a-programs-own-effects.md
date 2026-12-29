# D1604. What Windows answers for xWMA and a program's own effects

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine answers as native run 52524971790 of
`tests/guest-progs/m11_xaudio2_native_probe.c` shows, wherever D1602 and D1603
had inferred another answer, apart from the differences listed at the end. The
run's output is in `docs/m11-evidence/xaudio2-r1-windows/`. This amends D1602
and D1603.

## A program's own effects

1. One object may be in several chains, twice in one chain, and in the chain
   that replaces its own. Each place has its own FAudio effect in
   `program.rs`. An effect of our own DLL stays in one chain (D560 item 4).
2. Every effect of a chain is asked for its registration properties first;
   then each is asked again and locked, in the chain's order.
3. An effect whose `LockForProcess` fails is unlocked too, and its status is
   the call's. A failing `GetRegistrationProperties` is
   `XAUDIO2_E_INVALID_CALL`, not the effect's status.
4. `XAPO_FLAG_CHANNELS_MUST_MATCH` is left to the effect: XAudio2 does not
   enforce it.
5. `SetEffectParameters` and `GetEffectParameters` for an effect without
   `IXAPOParameters` answer `S_OK` and call nothing. No bytes or a NULL block
   are still `XAUDIO2_E_INVALID_CALL`.
6. The output format of an effect that does not work in place has the channel
   mask 0, and so has the input of the effect after it.
7. The output's `BufferFlags` are `XAPO_BUFFER_SILENT` when `Process` is
   called, unless the effect works in place.

The run confirms the rest of D1603, the rate and the frames that a source
voice's effect gets included: those of the voice's target.

## xWMA and `wmadmod.dll`

1. A `PlayLength` past the sound's end plays up to the end.
2. `AudioBytes` that end in a part of a packet, and a table of decoded sizes
   longer than the data, are taken. The table's entry for the last whole packet
   gives the length.
3. The decoder's stream infos have no flags, its output types have
   `MF_MT_AUDIO_PREFER_WAVEFORMATEX` set, its samples have times when its input
   had none, counted from 0, and a full output buffer has
   `MFT_OUTPUT_DATA_BUFFER_INCOMPLETE`. That a buffer filled exactly by the
   last frames has it too is inferred.

The run also gave a WMA Pro sound from Windows' own encoder, now
`tests/fixtures/media/tone-wmapro.xwma`. It plays in XAudio2 with the tone and
levels that the encoder was given.

## Recorded differences

- **The end of a WMA Pro sound.** Windows decodes the sound above to 44100
  frames, minwine to 43588: its last 11.6 ms are missing. The stream says that
  1468 frames of the last block are to be cut. FFmpeg cuts them; Windows cuts
  956. The 512 frames between hold the tone. One sound does not show the rule
  (512 frames, or a quarter of a block), so none is made up here.
- **The last frames come at another call.** Windows' decoder gives them with
  the last packet, ours when it is drained. The total is the same.
- **A submix voice's effect.** Windows tells it the submix voice's own rate
  (22100 Hz, 221 frames). FAudio runs it after the conversion, at its target's
  rate (48000 Hz, 480 frames), and minwine tells the effect that.
- **A chain that changes its channels twice**, to more than its voice has:
  Windows takes it; minwine answers `E_NOTIMPL` (D1603).
- **The engine's release with a voice alive.** Windows calls `Reset` and
  `UnlockForProcess` on the caller's thread; minwine calls `UnlockForProcess`
  alone, on the engine's thread.
- **Tables without sizes.** Windows faults on a NULL table and on 0 packets,
  and takes a table of zeros, whose voice played nothing; minwine answers
  `XAUDIO2_E_INVALID_CALL` for each.
- **WMA v1 and WMA Lossless.** Windows' decoder lists them as inputs; ours
  lists WMA v2 and WMA Pro, the formats that XAudio2 takes.
- **Sounds of FFmpeg's encoder.** Windows' XAudio2 played 24576 frames of the
  45056 of the filed WMA v2 sound, though Windows' decoder gives them all;
  minwine plays them all. Windows plays the sounds of its own encoder whole.

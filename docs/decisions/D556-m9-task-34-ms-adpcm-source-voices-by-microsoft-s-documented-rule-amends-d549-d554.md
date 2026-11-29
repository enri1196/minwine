# D556. M9 Task 34: MS-ADPCM source voices by Microsoft's documented rule (amends D549, D554)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D561
- **Superseded by:** —

**Decision.** CreateSourceVoice accepts MS-ADPCM (`WAVE_FORMAT_ADPCM`, 2)
formats that keep Microsoft's documented rule for XAudio2's ADPCM, and
refuses every other ADPCM format with `XAUDIO2_E_INVALID_CALL`
(0x88960001, r1's answer), the out pointer untouched. FAudio's core decodes
MS-ADPCM (mono and stereo), so no restriction line is written. Recorded
in slice 4, before its code. A probe family (`adpcm2`, below) lets the
next native run confirm the rule.

**Why D554 item 7 is corrected.** D554 refused MS-ADPCM because r1 refused
every ADPCM format the probe tried. Every one of them had 1000 or 1012
samples per block (`src-adpcm-mono` 512-byte mono blocks of 1012 samples,
`src-adpcm-stereo` 1024-byte stereo blocks of 1012, `src-adpcm-badspb`
1000, `src-adpcm-3ch` and `src-adpcm-3coef` 1012), and Microsoft's
documentation of XAudio2's ADPCM bounds the block at 512 samples. So r1
shows only that blocks above 512 samples are refused, which the rule below
also refuses. Its five `src-adpcm-*` answers and `buf-adpcm-voice` stay as
r1 printed them.

**Microsoft's rule** (what minwine checks, each item with its source):
- *ADPCMWAVEFORMAT Structure* (Learn, previous-versions `ee415686(v=vs.85)`,
  the DirectX SDK's XAudio2 reference): `wfx.wFormatTag` must be
  `WAVE_FORMAT_ADPCM`; `wSamplesPerBlock` is the block's size in samples,
  "which must be between 32 and 512"; "XAudio2 currently only supports
  Microsoft ADPCM", which "always uses exactly 7 coefficients
  (wNumCoef is always 7)": {256, 0}, {512, -256}, {0, 0}, {192, 64},
  {240, 0}, {460, -208}, {392, -232}; and `wSamplesPerBlock =
  wfx.nBlockAlign * 2 / wfx.nChannels - 12`.
- *ADPCM Overview* (Learn, `win32/xaudio2/adpcm-overview`): "The smallest
  block size is 32 samples, and the highest is 512 samples."
- *XAUDIO2_BUFFER* (Learn, `ns-xaudio2-xaudio2_buffer`): for ADPCM data
  `PlayLength` and `LoopLength` "must be a multiple of wSamplesPerBlock".
- The brief for this slice named the set {32, 64, 128, 256, 512}; the pages
  above give a range, not a set, so minwine follows the pages. Whether
  Windows takes a block size inside the range that is not a power of two is
  checked by `adpcm2` (100 and 500 samples).

**Accepted formats.** All of:
1. `wFormatTag` 2 in a plain WAVEFORMATEX (the extensible ADPCM subformat
   stays refused: r1 `src-ext-adpcm-sub`);
2. `nChannels` 1 or 2 (MS-ADPCM's own channel counts; FAudio decodes only
   these; r1 refused 3 channels);
3. `nSamplesPerSec` 1000 to 200000 (as PCM, D554 item 7);
4. `wBitsPerSample` 4 (MS-ADPCM's sample size; `adpcm2` checks 0 and 16);
5. `cbSize` exactly 32 (the seven coefficient pairs: 4 bytes of
   `wSamplesPerBlock` and `wNumCoef`, then 28);
6. `wSamplesPerBlock` 32 to 512;
7. `nBlockAlign * 2 == (wSamplesPerBlock + 12) * nChannels` (the documented
   formula, exact: mono 512 samples is 262 bytes, stereo 524; mono 32 is 22);
8. `wNumCoef` 7 and the seven pairs above, in that order.
`nAvgBytesPerSec` is not checked (the pages give no rule; `adpcm2` prints
Windows' answer for a wrong one). minwine gives FAudio the 50-byte format
as the program wrote it.

**Buffers on an ADPCM voice** (SubmitSourceBuffer, D554 item 8's rules with
these changes): `AudioBytes` a whole number of blocks (`nBlockAlign`); the
buffer's frames are blocks × `wSamplesPerBlock`; `PlayLength` and
`LoopLength` multiples of `wSamplesPerBlock` (documented; 0 still means
"to the end"); the play and loop regions are then checked in frames as for
PCM. `PlayBegin` and `LoopBegin` are not required to be multiples (the
pages do not say so); FAudio rounds them down to a block, which minwine
leaves as it is: **to check** (`adpcm2` submits a non-multiple
`PlayBegin`).

**Probe family `adpcm2`** (new, after the existing families; their keys are
unchanged): CreateSourceVoice for mono and stereo at 32, 64, 128, 256 and
512 samples per block with the formula's block align, at 100 and 500, at
1012, with a block align off by one, `wNumCoef` 6 and 8, one coefficient
changed, `cbSize` 30 and 34, `wBitsPerSample` 0 and 16, a wrong
`nAvgBytesPerSec`, 3 channels at 512; on a mono 512-sample voice:
SubmitSourceBuffer of whole and partial blocks, `PlayLength` a multiple and
not, `LoopLength` a multiple and not, `PlayBegin` not a multiple; then a
silent ADPCM buffer played to its end, with the voice's OnBufferEnd and
OnStreamEnd and SamplesPlayed printed.

**What this rules out.**
- Refusing ADPCM that Microsoft's documentation describes as XAudio2's.
- Passing FAudio an ADPCM format the rule above refuses (FAudio's decoder
  does not check the block size against the format).

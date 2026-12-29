# D1602. xWMA through FAudio's decoder and our `wmadmod.dll`

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** D1604
- **Superseded by:** —

**Decision.** XAudio2 source voices take xWMA: WMA v2 (`0x161`) and WMA Pro
(`0x162`), plain and as subformats. FAudio's own decoder source for Windows,
`FAudio_platform_win32_wmadec.c`, is linked unmodified into `xaudio2_9.dll`. It
calls Media Foundation, so minwine gets a `wmadmod.dll` with
`CWMADecMediaObject`, and the host decodes the packets with FFmpeg. `restriction
xaudio2-xwma` is gone. This is step 2 of `docs/plans/faudio-in-the-program.md`,
which the user approved on 2026-12-28.

It amends D549 item 4 and D554 item 7 (xWMA refused), and D1004 (the list of
decoders).

## Why this way

- FAudio's C code stays as it is, which the user asked for. The other way, a
  decoder of ours behind FAudio's internal functions, would have to follow its
  private structures.
- Windows has the same class in the same DLL. A program that asks for it by name
  finds it, without XAudio2.
- FFmpeg is already built and pinned. `wmav2` was in the build; `wmapro` is
  added by name, as D1004 asks. FFmpeg has no other new part.

## How

- **`xaudio2_9.dll`** gives FAudio `MFCreateSample`, `MFCreateMemoryBuffer` and
  `MFCreateMediaType`, which load `mfplat.dll` at the first call. A program that
  plays no xWMA loads neither mfplat nor wmadmod.
- **Formats.** `mfcore::wma::decodes` says what the host's decoders take, and
  both DLLs ask it. WMA v2: 1 or 2 channels, 1000 to 50000 Hz. WMA Pro: 1 to 8
  channels, above 16000 Hz. FAudio does not check what the decoder answers, so
  xaudio2_9 refuses a format before FAudio sees it.
- **Buffers.** An xWMA voice needs an `XAUDIO2_BUFFER_WMA` with 1 to 65536
  packets whose last decoded size is at least a frame; no other voice takes one.
  FAudio dereferences it without a check. Play and loop regions count decoded
  frames. FAudio reads the array of sizes as long as it has the buffer, but only
  its last entry, so it gets a copy of that one, and the program may free its
  array at once.
- **Loops.** FAudio loops an xWMA buffer from its first frame, whatever
  `LoopBegin` says. Its code says that WMA knows no other loop.
- **The media extension** (D1005) gets four operations for packets without a
  container (`docs/abi.md`, "Host extensions").

## The decoder's first frame

A WMA decoder's first output has no frame before it to overlap with. FFmpeg
leaves out two frames of WMA v2 at a stream's start, which makes a sound one
frame shorter than its file says. The host leaves out one itself, so what is
decoded is as long as the last entry of the file's `dpds` chunk. That Windows
does the same is **inferred** from what the chunk is for.

## Not observed on Windows

Native runs r1 to r6 show that `CreateSourceVoice` takes both formats, and
nothing more. Inferred until a run of its own: what `SubmitSourceBuffer`
refuses, where a region begins to the frame, loops with a `LoopBegin`, two
buffers that are one stream, and every answer of the transform. WMA Pro has no
test sound: FFmpeg has no encoder for it, and Windows' has to make one.

## Rules out

- XMA2, which desktop Windows does not decode (D549).
- WMA Lossless, which FAudio would pass on and XAudio2 does not document.
- An `IMediaObject` on the class, the same decoder's older interface: nothing
  known asks for it. `QueryInterface` answers `E_NOINTERFACE`.

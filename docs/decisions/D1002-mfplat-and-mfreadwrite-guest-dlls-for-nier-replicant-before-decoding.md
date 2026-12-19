# D1002. mfplat and mfreadwrite guest DLLs for NieR Replicant, before decoding (amends D945)

- **Status:** active
- **Recorded:** 2026-12-19
- **Milestone:** M11
- **Amended by:** D1005, D1006
- **Superseded by:** —

**Decision.** `mfplat.dll` and `mfreadwrite.dll` become guest DLLs and leave
D735's absent list, ahead of D945's FFmpeg slice. mfplat implements the ten
functions NieR Replicant looks up: MFStartup, MFShutdown, MFCreateAttributes,
MFCreateMediaType, MFCreateDXGIDeviceManager, MFCreateAsyncResult,
MFInvokeCallback, MFllMulDiv, MFGetStrideForBitmapInfoHeader and MFCopyImage,
with real objects (IMFAttributes, IMFMediaType, IMFDXGIDeviceManager,
IMFAsyncResult). mfreadwrite exports MFCreateSourceReaderFromByteStream,
which answers MF_E_UNSUPPORTED_BYTESTREAM_TYPE, logged once, until
`crates/media` reads containers. Bases: mfplat `0x3FF8_4900_0000`,
mfreadwrite `0x3FF8_4A00_0000`. The pure rules are the new no_std crate
`crates/mfcore`.

## Why

NieR Replicant (1113560) crashed about 45 s into its idle title screen, as
its attract movie starts: mfplat's absent image gave no MFCreateDXGIDeviceManager,
the game's wrapper answered E_NOINTERFACE, and it called
IMFDXGIDeviceManager::ResetDevice on NULL (access violation at
exe+0x7AF61E). With mfplat implemented the next call was
`mfreadwrite.dll!MFCreateSourceReaderFromByteStream`, a fail-closed thunk
that ended the process. With the refusal, the game survives the 240 s run
and the screen stays black where the movie would play
(`target/nier-work/mf-70s.png`, `mf-190s.png`).

The movies (`data/movie/*.arc`) are ASF behind a 24-byte `MARC` header:
WMV2 video 1920x1080 at 30 fps and WMA v2 audio, 48 kHz stereo (ffprobe of
the first 30 MB of `MOVIE_ATRACT_REPLICANT.arc`). Playing them needs D945's
FFmpeg with the `asf` demuxer and the `wmv2` and `wmav2` decoders, in
addition to Clair Obscur's MP4, H.264 and AAC.

## Rules taken without native evidence (inferred)

- MFStartup accepts `MF_VERSION` 0x20070 and Vista's 0x10070 only.
- MFllMulDiv saturates on overflow and on division by zero.
- Strides: RGB D3DFORMATs padded to 4 bytes, YUV FOURCCs not.
- IMFMediaType::IsCompressedFormat: MF_MT_COMPRESSED, else not
  MF_MT_ALL_SAMPLES_INDEPENDENT. IsEqual's format data: every item but
  MF_MT_USER_DATA.
- IMFAttributes::Compare goes through the other object's own
  GetCount/GetItemByIndex/CompareItem, so a program's implementation works.
- The device manager's handle generations and its 64 open handles;
  blocking LockDevice waits in Sleep(1) steps.
- MFInvokeCallback runs Invoke on a new thread instead of a work queue and
  then sets `hEvent`.

A guest probe and native runs, each with the user's yes, should replace
these with observed rules.

## Rules out

- A source reader that answers success without reading the stream: until
  decoding exists, the refusal stays a visible failure (invariant 5).

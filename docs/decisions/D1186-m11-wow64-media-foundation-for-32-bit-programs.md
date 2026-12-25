# D1186. M11 WoW64: Media Foundation for 32-bit programs

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1267
- **Superseded by:** —

**Decision.** `mfplat.dll` (`0x6D40_0000`) and `mfreadwrite.dll`
(`0x6D00_0000`) join the 32-bit set from the same sources as the 64-bit ones,
and a 32-bit program may call `MinwineExtension`. Containers are read and
decoded on the host as before (D945, D1005). Part of the WoW64 work the user
asked for (`docs/wow64-games-plan.md` §7 F).

## What differs in 32-bit code

- **`MinwineExtension`.** Its five arguments are 64-bit values in both widths:
  an extension's request is a block of the extension's own fixed-width fields,
  with addresses in 8 bytes, so the 32-bit thunk passes it on unconverted. Id 2,
  the media extension, is the only one a 32-bit DLL uses.
- **64-bit values passed by value** take two stack slots: `SetSampleTime`,
  `SetSampleDuration`, `IMFByteStream::SetCurrentPosition`,
  `IMFAttributes::SetUINT64`, `OnReadSample`'s timestamp.
- **`PROPVARIANT`** is 16 bytes on x86 and 24 on x64.
- **`MFASYNCRESULT`**, which a program may allocate itself, has an `OVERLAPPED`
  of 20 bytes and 4-byte fields after it; `D3D11_SUBRESOURCE_DATA` is 12 bytes.

## Tests

- `m11_mf_reader` is new, in both widths: a source reader over the program's
  own `IMFByteStream` read to its end. It reads a WMV2 video, seeks and reads it
  again, reads its WMAv2 audio, reads the video through
  `IMFSourceReaderCallback`, then an MP4's H.264, and checks times, sizes,
  counts and reference counts. The two one-second files are
  `tests/fixtures/media/`'s, compiled into the program. Samples are counted;
  nothing is played or shown.
- `m11_wow64_mfplat` compares the 32-bit probe with native run 50537807182 of
  the 64-bit one, whose lines hold no size or address. That 32-bit Windows
  answers the same is **inferred**; no 32-bit native run is filed.

## Rules out

- Decoding in 32-bit code.
- The other extensions from 32-bit DLLs until one needs them: each has to keep
  its request block free of the program's own layouts first.

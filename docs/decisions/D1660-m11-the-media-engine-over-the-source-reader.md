# D1660. M11: the Media Engine, mfmediaengine.dll, over the source reader (amends D945, D1005)

- **Status:** active
- **Recorded:** 2027-01-02
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`mfmediaengine.dll` is a guest DLL with the class `CLSID_MFMediaEngineClassFactory`. Its
engines read a medium through minwine's own `IMFSourceReader`, which decodes on the host with
the pinned FFmpeg (D945, D1004). They work in the frame-server mode: the program asks for a
new picture at each of its frames (`OnVideoStreamTick`) and has it copied into a Direct3D 11
texture (`TransferVideoFrame`). Sound goes to the default endpoint through WASAPI. The user
asked for it on the FFmpeg base (2027-01-02): Crimson Desert shows its logos and its menu's
background so, and both were black.

## The engine

- **Two threads for each engine.** One reads, decodes ahead, plays the sound and follows the
  clock. The other tells the program of events, in order and with no lock held. `Shutdown`
  waits for both, but for a bounded time, as the program may hold a lock its callback wants.
- **The clock is the system's** (the interrupt time), not the sound device's. Pictures come at
  their times and a medium ends at its end with or without a device. Sound more than 40 ms
  off is put right: frames left out, or silence before them.
- **Ahead of the clock** there are up to 4 pictures and half a second of sound. A source that
  does not keep up gives `WAITING`, the clock stands, and `PLAYING` follows. Pictures the
  program did not ask for in time are counted in `GetStatistics(FRAMES_DROPPED)`.
- **A picture** goes from memory to the texture with `UpdateSubresource` through the texture's
  own device, in B8G8R8A8 or R8G8B8A8, linear or sRGB, with a source part, a place and a border
  colour. It keeps its proportions. One of another size is scaled on the processor.
- **Sources** are an `IMFByteStream` or the address of a file. A network address is
  `MF_MEDIA_ENGINE_ERR_SRC_NOT_SUPPORTED`. When the pinned FFmpeg lacks the codec, the log
  names it.
- **The class** is registered by seed level 25 in both registry views.

## The source reader changes too (D1005)

- A video of more than 1280 x 720 pixels is decoded on up to 6 threads. One thread does not
  decode a heavy 4K stream in its time.
- Conversion to RGB uses the stream's own matrix and range. Without them it is BT.709 above
  576 lines, else BT.601, as Learn describes for Media Foundation; swscale took BT.601 for all.

## What is not built

Each of these answers `E_NOTIMPL` and is logged once: playing into a window or a visual,
`SetSourceElements`, `GetPlayed`, `UpdateVideoStream`, `FrameStep`, stream selection and stream
attributes, presentation attributes but for the duration, `GetStatistics` of bytes and buffers,
effects, stereo video, the windowless swap chain, mirroring, media source extensions, media keys,
and a target that is no `ID3D11Texture2D` (WIC bitmaps, Direct3D 9 surfaces). At a rate other than
1 a medium plays without sound. `FORMATCHANGE` is never sent. `mf.dll` stays absent (D735).

## Measured

Ryzen host with an RX 9070 XT, headless and without a sound device, 20 s clips of H.264 at
40 Mbit/s with AAC, at real-time speed, three runs each. CPU time is the whole process's.
`ffmpeg -f null` needs 11.2 s and 15.1 s to decode the 30 and the 60 Hz clip alone.

| clip and texture | pictures | not shown | CPU time | `TransferVideoFrame`, mean and 99 % |
|---|---|---|---|---|
| 3840x2160 at 30 Hz, same size | 600 of 600 | 0 | 15.3 to 15.4 s (77 % of a core) | 1.8 ms, 2.7 ms |
| 3840x2160 at 30 Hz, into 2560x1440 | 600 of 600 | 0 | 20.4 to 21.4 s (102 to 107 %) | 12.9 ms, 14.1 ms |
| 3840x2160 at 60 Hz, same size | 1200 of 1200 | 0 | 23.6 s (118 %) | 1.9 ms, 2.7 ms |

The time of `TransferVideoFrame` is the program's own thread's. Scaling takes most of a frame at
60 Hz there. Scaling on the GPU would need shaders of ours on the program's device; it is open.

## What is not Windows' observed behaviour

Documented (Learn, "Media Engine API"): the interfaces, the attributes, the events' meaning, and
that the engine follows HTML5's media element. In the game, both logos and the menu's looping
video play, with D1661.

Inferred, and asked by `tests/guest-progs/m11_mf_engine_probe.c`, which has not run on Windows:

- the order of events where Learn gives none: replacing a source (`ABORT`, `EMPTIED`,
  `LOADSTART`), a loop's turn (`SEEKING`, `SEEKED`), and a seek;
- `MF_E_ATTRIBUTENOTFOUND` without a callback, `MF_E_INVALIDREQUEST` without a source, and
  `MF_E_SHUTDOWN` from the methods that can fail, after `Shutdown`;
- the class's name and its threading model `Both` in the registry.

## Ruled out

- FFmpeg or the decoding inside the guest DLL, and a second decoder path beside the source
  reader (D945).
- The sound device as the clock: it would stop a video on a host without one.
- Code of Wine's (D1).

Cases: `m11_media_engine` and `m11_wow64_media_engine`.

# D945. Media Foundation in M11: guest DLLs over a host media crate and a pinned FFmpeg (amends D858)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1002, D1003, D1004, D1005, D1007, D1660
- **Superseded by:** —

**Decision.** Video playback through Media Foundation moves from plan §5
"Later (not scheduled)" into M11. minwine implements `mfplat.dll`, `mf.dll`
and `mfreadwrite.dll` as guest DLLs, and they leave D735's absent list.
`mfplay.dll` is needed too, because UE's WmfMedia loads it. The COM objects
live in the guest DLLs. Container reading and decoding run on the host, in
a new crate over an FFmpeg that minwine pins, builds itself and ships. The
guest reaches it through one window-bridge operation. The user made both
calls on 2026-12-16: Media Foundation now, and a pinned self-built FFmpeg
through the `ffmpeg-next` bindings, over a pure-Rust decoder stack and over
the host's own libavcodec.

## Why

Clair Obscur: Expedition 33's cutscenes stay black under minwine
(`docs/m11-evidence/media/`, filed with the first slice).

- **What the game plays.** H.264 Main (1920x1088 and 3840x2160, 30 fps)
  with AAC-LC, in MP4. The files sit uncompressed inside
  `pakchunk800-Windows.pak` and `pakchunk999-Windows.pak`, plus two loose
  loading-screen MP4s in `Sandfall/Content/Movies`.
- **What plays them.** UE's WmfMedia plugin. `MFPlat.DLL`,
  `MFReadWrite.dll` and `MF.dll` are delay imports of
  `SandFall-Win64-Shipping.exe`. It has no Electra player and no Bink
  video.
- **Where it stops today.** The game loads `mf.dll` and `mfplat.dll`
  (D735's absent images, so LoadLibrary succeeds), then `mfplay.dll`, which
  minwine does not have. WmfMedia gives up there, before `MFStartup`, so no
  player factory exists and every movie opens to nothing. Evidence:
  `target/clair-work/fix17/strace.txt`, and no `MFStartup` in any of that
  run's lookup misses.
- **With `mfplay.dll` present.** A run with an absent `mfplay.dll` added
  to a copy of System32 (run mf1) logs `mfplat.dll!MFStartup (absent DLL,
  D735)` and the process ends with an access violation. WmfMedia calls
  `MFStartup` at startup, so `mfplay.dll` cannot be added alone: Media
  Foundation has to work.

## The parts

- **Guest DLLs.** `guest-dlls/mfplat`, `guest-dlls/mf`,
  `guest-dlls/mfreadwrite` and `guest-dlls/mfplay`, each with its base in
  `docs/abi.md`. Each export is added when a program under minwine needs
  it, starting with what Clair Obscur calls. A missing one is still a
  lookup miss or a fail-closed thunk (D735), never a success stub.
- **Host crate.** `crates/media`: reading a container from bytes the guest
  supplies on request, decoding a compressed sample into raw video or PCM,
  and seeking. Its FFmpeg calls go through a safe module of `crates/sys`,
  where host `unsafe` lives (invariant 4, D92).
- **The bridge.** One new window-bridge operation carries open, read,
  decode and seek. The guest supplies the stream's bytes when the host asks
  for them, because a program may hand Media Foundation its own
  `IMFByteStream`: Clair Obscur's reads its pak files. The operation and
  its ABI are recorded in their own entry before code.
- **FFmpeg and its bindings.** Each is its own entry (CLAUDE.md "Hard
  rules"): the pinned FFmpeg release, how `cargo xtask` fetches and builds
  it, which decoders and containers are enabled, how it ships, and its
  licence; and the binding crates.
- **Evidence.** Media Foundation's event order and media types are
  observed: guest programs in `tests/guest-progs/`, native runs through the
  workflows with the user's yes for each run, and self-checking
  conformance cases (D49).

## Amends D858

D858 made the three Media Foundation DLLs absent and ruled out success
stubs for them. The rule stands: what is not implemented still fails
visibly. The DLLs leave the absent list as they are implemented.

## Rules out

- Using the host's FFmpeg, GStreamer or any decoder the distribution
  provides. Fedora and openSUSE remove H.264 from their FFmpeg, and the
  library's version differs between distributions.
- Decoding inside the guest DLLs.
- A Media Foundation function that answers success without doing its work.

# D818. dsound.dll over WASAPI, for Bink's video sound (amends D735)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D1188
- **Superseded by:** —

**Decision.** minwine gets a guest `dsound.dll` (`0x3FF8_3800_0000`,
imports ntdll and kernelbase), and `dsound.dll` leaves D735's absent list.
It is DirectSound over our `mmdevapi.dll`, as Windows' DirectSound sits on
WASAPI since Vista:

- **Exports**, at Windows' ordinals: `DirectSoundCreate` 1,
  `DirectSoundEnumerateA` 2, `DirectSoundEnumerateW` 3,
  `DirectSoundCreate8` 11. The other eight (`DllCanUnloadNow`,
  `DllGetClassObject`, `GetDeviceID`, the capture and full-duplex
  functions) are not exported: GetProcAddress gives NULL and a static
  import binds to a fail-closed thunk, D735's rule for what minwine does
  not implement.
- **Device object:** `IDirectSound8`'s 12 methods, on the default render
  endpoint only. `DirectSoundCreate` answers `IDirectSound`;
  `DirectSoundCreate8` answers `IDirectSound8` too, and its buffers
  `IDirectSoundBuffer8`.
- **Buffers:** `IDirectSoundBuffer8`'s 24 methods. The secondary buffers
  are mixed. The primary buffer keeps its format, volume, pan and play
  state, and its volume and pan apply to the whole mix.
- **Mixing:** one thread per device object, a shared-mode, event-driven
  WASAPI client in the endpoint's mix format as 32-bit float. It mixes
  each playing secondary buffer: PCM 8, 16, 24 and 32 bits and float 32,
  1 to 8 channels, resampled to its frequency by linear interpolation, at
  its volume (hundredths of a decibel) and pan.
- **Logic** that the host can test (formats, descriptions, Lock's regions,
  the cursors, volume and pan, the channel matrices, the resampler) is the
  no_std crate `crates/dsound`, with unit tests. The guest DLL is
  `guest-dlls/dsound`.

Not served, each with a log line: 3D (`IDirectSound3DBuffer`,
`IDirectSound3DListener`; a `DSBCAPS_CTRL3D` buffer plays without it),
`IDirectSoundNotify`, buffer effects (`SetFX` with effects), writing the
primary buffer (`DSSCL_WRITEPRIMARY`), and devices other than the default
render endpoint. The capture interfaces are not exported.

## Why

D815's runs logged a lookup miss for `dsound.dll!DirectSoundCreate` on
every God of War (2018) start. Its boot-logo videos are Bink videos, and
Bink's sound output is DirectSound: with dsound absent the videos play
silent. Disassembling the game's `bink2w64.dll` (Steam's copy, read only)
shows what it calls, all through the vtables:

- `DirectSoundCreate(NULL, &ds, NULL)`, then `SetCooperativeLevel(hwnd,
  DSSCL_PRIORITY)` and `GetCaps` with a 96-byte `DSCAPS`, reading the
  `DSCAPS_EMULDRIVER` bit;
- the primary buffer: `CreateSoundBuffer` with a 24-byte (DirectX 3)
  `DSBUFFERDESC` and `DSBCAPS_PRIMARYBUFFER`, then `SetFormat` and
  `Play(0, 0, DSBPLAY_LOOPING)`;
- one secondary buffer per sound track: flags `0x180E0`
  (`CTRLFREQUENCY | CTRLPAN | CTRLVOLUME | GETCURRENTPOSITION2 |
  GLOBALFOCUS`), 600 ms of 8- or 16-bit PCM rounded up to 1024 bytes;
- streaming: `GetCurrentPosition` polled until two reads agree within
  1024 bytes, and after `Play` until the play cursor moves (at most
  50 ms); `Lock` with no flags, retried after `Sleep(10)` and `Restore`
  on `DSERR_BUFFERLOST`; `Unlock`; `Play` looping, `Stop`, `GetStatus`,
  `SetCurrentPosition(0)`;
- `SetFrequency`, `SetPan` (`(x - 0x8000) * 10000 >> 15`) and `SetVolume`
  (logarithmic, never below -10000);
- `Release` of each buffer, then of the device object.

So Bink needs a play cursor that moves with what the endpoint plays, and
a write cursor ahead of it. That rules out a dsound that only answers.

The Wine way, a DirectSound of its own over a host mixer, is not taken:
minwine's audio path is WASAPI over the audio service (D467, D500), and
Windows' DirectSound has sat on WASAPI since Vista. A WASAPI client keeps
dsound out of the host, as xaudio2_9's engine threads are (D550 item 2).

## What is Windows behaviour and what is inferred

No native run has called DirectSound yet.

**Microsoft's pages** (the IDirectSound8 and IDirectSoundBuffer8
reference) give the answers this DLL follows:

- the cooperative levels;
- `DSERR_CONTROLUNAVAIL` for a control the buffer was not created with;
- `DSERR_PRIOLEVELNEEDED` for the primary buffer's `SetFormat` below
  `DSSCL_PRIORITY`, and `DSERR_INVALIDCALL` for `SetFormat` on a
  secondary buffer;
- the primary buffer's `Play` needs `DSBPLAY_LOOPING`;
- a priority or a `DSBPLAY_LOC*` flag needs `DSBCAPS_LOCDEFER`;
- `GetFormat`'s size query;
- the 150 ms floor of a `DSBCAPS_CTRLFX` buffer (`DSERR_BUFFERTOOSMALL`);
- `DuplicateSoundBuffer`'s shared memory and stopped duplicate;
- `Initialize` on a created object (`DSERR_ALREADYINITIALIZED`);
- the volume, pan and frequency ranges, and the HRESULT values.

**The export ordinals** are those Windows' dsound.dll is known to export
at (old programs import `DirectSoundCreate` by ordinal 1). No native
export dump is on file. A native run should confirm them.

**Inferred** (minwine's reading, to check natively):

- what DirectSound does with the endpoint: the stream's 40 ms buffer, the
  primary format leaving the shared-mode mix format alone, the stream
  running from the first `Play` until the device object goes;
- the play cursor trails the write cursor by the frames still queued at
  the endpoint, counted per pass from the client's padding;
- `Stop` puts the position back at the play cursor;
- a one-shot buffer at its end stops at position 0;
- the primary buffer's position counts the frames mixed, at its format's
  rate, over a size of the endpoint buffer's length;
- `SetSpeakerConfig` changes nothing and answers `DS_OK`;
- `VerifyCertification` answers `DS_UNCERTIFIED`;
- a new buffer holds silence;
- `DirectSoundCreate` answers `DSERR_NODRIVER` with no COM or no endpoint,
  and for a GUID other than the default playback ones;
- `DirectSoundEnumerate` gives only the "Primary Sound Driver" entry
  (Windows then lists one entry per endpoint: partial);
- a buffer outlives its device object's last `Release` (its table entry
  stays; the thread ends);
- a call on an object whose last reference went answers
  `DSERR_UNINITIALIZED`;
- the channel matrices: mono to front left and right at full level,
  centre and back at -3 dB into stereo, LFE dropped below 5.1.

## Consequences

- **God of War's Bink videos play their sound.** Run a7 was headless,
  under `minwine run --steam` in `target/gow-work/prefix`, with the
  sound going only to the private sink (D815). Its recording
  (`docs/m11-evidence/audio/gow-a7-stats.txt`) has sound from second 25
  to 33. The PlayStation Studios logo video is 255 frames at 30 fps
  (8.5 s), by its Bink header. The game's own XAudio2 sound follows at
  second 34. In run a6 (D815), before dsound.dll existed, the recording
  was silent until second 34.
  - The user's PipeWire had 10 clients before the run and 11 after; the
    extra one is the watch's `pw-mon`.
  - No process of the run joined it.
- **No new ABI** with the host: no window-bridge operation, no syscall.
  `docs/abi.md` gets the image-base row and an "M11 DirectSound" section
  (objects, the mixing thread, the log lines).
- **The absent-DLL tests move:** `tests/guest-progs/t46_dlls.c` imports
  `opengl32.dll` statically and loads `wldap32.dll` (it loaded iphlpapi,
  which D808 made a guest DLL). The loader's and the runtime's absent-DLL
  unit tests use `normaliz.dll`, which the runtime test names without its
  extension so that it fits the fixture's 10 bytes.
- `api/scope.txt` plans the four exports for M11. The other eight stay
  `later`, and their `absent-dsound` ledger rule keeps them post-M9.
- **No conformance case yet:** it would play audio. A case on the private
  sink (D815) is open.
- **Device loss:** the endpoint going stops the device's passes, and the
  play cursors stop moving. Windows' answer, `DSERR_BUFFERLOST` on later
  calls, is not given.

## Rules out

- dsound talking to the host's audio itself, or a window-bridge
  operation for it.
- Faking DirectSound with cursors that do not follow the endpoint.
- Code from Wine's dsound.

## Files

- `crates/dsound/` (new): `hr`, `flags`, `guid`, `format`, `desc`,
  `cursor`, `gain`, `mix`, `caps`, `tests`.
- `crates/nt-types/src/abi/dsound.rs` (new), `crates/nt-types/src/abi.rs`.
- `guest-dlls/dsound/` (new): `Cargo.toml`, `build.rs`, `exports.def`,
  `src/{lib,imports,ptr,base,state,com,device,buffer,mixer}.rs`;
  `guest-dlls/Cargo.toml`.
- `xtask/src/checks.rs` (`GUEST_DLLS`), `docs/abi.md`.
- `docs/absent-dlls.txt`, `docs/m9-scope-rules.tsv` (comment),
  `api/scope.txt`, `api/status.txt`, `api/STATUS.md`.
- `crates/loader/src/thunks.rs`, `crates/runtime/src/modules/tests.rs`,
  `tests/guest-progs/t46_dlls.c`, `tests/conformance/t46_dlls/case.txt`.

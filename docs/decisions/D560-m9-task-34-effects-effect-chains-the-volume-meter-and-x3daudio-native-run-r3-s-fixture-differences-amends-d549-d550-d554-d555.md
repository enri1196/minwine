# D560. M9 Task 34: effects, effect chains, the volume meter and X3DAudio; native run r3's fixture differences (amends D549, D550, D554, D555)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D561, D563, D1603
- **Superseded by:** —

**Decision.** Slice 5 replaces slice 3's interim answers for
CreateAudioReverb, CreateAudioReverbV2_8, CreateAudioVolumeMeter, CreateFX,
X3DAudioInitialize, X3DAudioCalculate, effect chains, EnableEffect,
DisableEffect, GetEffectState and Set/GetEffectParameters with the rules
below, recorded before the code. Sources: native probe run r1
(`docs/m9-evidence/task34-xaudio2-probe-r1-windows/`, families `effects`,
`x3daudio`, `custom-xapo`), native run r3 of the probe and of
`m9_xaudio2` (GitHub run 46294034575, built from 0669bfe,
`docs/m9-evidence/task34-xaudio2-r3-windows/`), Microsoft's documentation
(Learn: *XAudio2CreateReverb*, *CreateAudioVolumeMeter*, *CreateFX*,
*XAUDIO2FX_REVERB_PARAMETERS*, *XAUDIO2FX_VOLUMEMETER_LEVELS*,
*IXAudio2Voice::SetEffectChain*, *SetEffectParameters*,
*GetEffectParameters*, *SetOutputMatrix*, *XAPO_REGISTRATION_PROPERTIES*,
*IXAPO*, *X3DAudioInitialize*, *X3DAudioCalculate*,
*X3DAUDIO_DSP_SETTINGS*), and FAudio 26.11's source where it constrains
what minwine may hand it. **To check** marks an answer no run observed;
**difference** a recorded difference from Windows.

**1. Creating effects** (D549 item 2, r1 `fx-*`).
- `CreateAudioReverb` makes XAudio2 2.9's reverb over FAudio's
  `FAudioCreateReverb9`; `CreateAudioReverbV2_8` (r1 `export-xaudio2_9`:
  Windows exports it) the same reverb with XAudio2 2.8's parameters over
  `FAudioCreateReverb`; `CreateAudioVolumeMeter` FAudio's
  `FAudioCreateVolumeMeter`; `CreateFX` with `CLSID_FXEQ`,
  `CLSID_FXMasteringLimiter`, `CLSID_FXReverb` or `CLSID_FXEcho`
  (`xapofx.h`, 2.8 and later) FAudio's `FAPOFX_CreateFX` with the matching
  `FAPOFX_CLSID_FX*`.
- A NULL out pointer: `E_POINTER` from the three factories (r1
  `fx-reverb-null-out`); CreateFX writes through it, so it faults in the
  program as on Windows (r1 `fx-create-null-out`). A 2.7 (XAPOFX 1.x) or
  unknown CLSID: `E_OUTOFMEMORY`, out untouched (r1 `fx-create-eq27`,
  `fx-create-random`).
- CreateFX's initial parameters are used when their size is the effect's
  parameter size; any other size is ignored and the defaults stay (r1
  `fx-create-echo-short-init 0x0` with 3 bytes; whether Windows reads a
  short block is **to check**). FAudio would copy any size into a block of
  the parameter size.
- Parameter layouts are Microsoft's packed (`#pragma pack(1)`) ones:
  2.9's `XAUDIO2FX_REVERB_PARAMETERS` is 57 bytes (with `SideDelay` and
  `DisableLateField`), 2.8's 52 (neither), `XAUDIO2FX_VOLUMEMETER_LEVELS`
  20, `FXEQ_PARAMETERS` 48, `FXMASTERINGLIMITER_PARAMETERS` 8,
  `FXREVERB_PARAMETERS` 8, `FXECHO_PARAMETERS` 12. r1 could not tell the
  reverbs' sizes (GetEffectParameters took every size, item 5): **to
  check**. FAudio's 2.9 reverb has no `DisableLateField`: the facade keeps
  the value set and reports it back; the late field is never disabled
  (**difference** in sound).
- FAudio 26.11's four XAPOFX effects pass audio through unchanged (their
  `Process` is a TODO upstream): **difference** in sound, recorded, not
  worked around (minwine does not reimplement FAudio's DSP).

**2. The effect object** (D549 item 5, r1 `fx-*-qi-*`). A COM object of
the DLL: IUnknown and IXAPO at the same pointer, IXAPOParameters at another
(r1 `same`/`other`); the 2.7 IXAPO IID and anything else `E_NOINTERFACE`
with NULL written (r1); a NULL out `E_POINTER` (**to check**). One count
for both pointers. XAudio2 holds two references per chain the object is in
(r1 `xapo-refs-after-create 3` after a program reference and one chain,
`xapo-refs-end 1` after DestroyVoice): AddRef and Release answer the
program's references plus two per chain use, and the effect itself stays
alive in the runtime while a chain holds it, after the program's last
Release (which frees the facade's object: nothing but the chain refers to
it then).

**3. Calls on the object** (D549 item 5 amended):
- GetRegistrationProperties: a `CoTaskMemAlloc` block (XAPO's
  documentation makes `XAPOFree`, CoTaskMemFree, the caller's) with r1's
  values: names `Reverb` (both reverbs), `VolumeMeter`, `EQ`,
  `Mastering Limiter`, `Reverb` (FXReverb), `Echo`; version 1.0; flags
  0x1e for CreateAudioReverb's and CreateAudioReverbV2_8's, 0x3f for the
  others; buffer counts 1 to 1. The CLSID is Microsoft's for the class
  (`xaudio2fx.h` 2.9: AudioVolumeMeter `4FC3B166-972A-40CF-BC37-7DB03DB2FBA3`,
  AudioReverb `C2633B16-471B-4498-B8C5-4F0959E2EC09`; the four `CLSID_FX*`),
  not printed by r1: **to check**. CopyrightInfo is FAudio's own line for
  its effects (Windows' is 35 characters, r1 `copyright-len=35`:
  **difference**). These come from the facade, not from FAudio, whose
  names, versions and CLSIDs differ (`FXEQ`, 0.0, zero CLSIDs).
- IsInputFormatSupported and IsOutputFormatSupported: the two reverbs
  answer `E_NOTIMPL` and write nothing (r1 `reg-input-*`); the others
  answer S_OK for 32-bit float (`WAVE_FORMAT_IEEE_FLOAT`) at 1 to 64
  channels and 1000 to 200000 Hz without writing, and otherwise
  `XAPO_E_FORMAT_UNSUPPORTED` (0x88970001) with a `CoTaskMemAlloc` format
  (float, the channels and rate clamped) written when the out pointer is
  not NULL (r1 `0x88970001 set`). FAudio's own answer writes through the
  program's pointer without allocating, so it is not used.
- CalcInputFrames and CalcOutputFrames answer their argument (r1 480).
- Initialize, Reset, LockForProcess, UnlockForProcess and Process stay as
  D549 item 5 says (`E_NOTIMPL`, Process nothing, `restriction
  xaudio2-xapo-direct`).
- IXAPOParameters::SetParameters and GetParameters as SetEffectParameters
  and GetEffectParameters (item 5) on the effect itself; both return
  nothing, so a refused call does nothing.

**4. Effect chains** (D549 item 5 amended; Microsoft's SetEffectChain and
XAudio2CreateReverb pages; FAudio 26.11 `FAudioVoice_SetEffectChain`).
- On CreateSourceVoice, CreateSubmixVoice, CreateMasteringVoice and
  SetEffectChain. A NULL chain or a count of 0 is no chain. Each
  descriptor's effect must be one of this DLL's objects of the same
  process; a NULL `pEffect` is `XAUDIO2_E_INVALID_CALL` (**to check**).
- **A program's own XAPO stays refused**: `E_NOTIMPL` with
  `restriction xaudio2-custom-xapo absent`, owner M11 (D549 item 5 kept).
  r1 shows Windows takes the probe's XAPO and calls it: GetRegistrationProperties
  twice and LockForProcess on the calling thread at creation
  (`xapo-create-trace reg@t0 reg@t0 lock@t0`), Process on the audio thread
  (`xapo-play-trace process@t1`), GetParameters on the caller's thread and
  SetParameters on the audio thread (`xapo-params-trace pget@t0 pset@t1`),
  UnlockForProcess on the caller's thread at DestroyVoice. Supporting it is
  not simple: FAudio would call a shim FAPO from inside the pass with host
  buffers, so each Process would copy every buffer into guest memory and
  back around a nested guest call, and the shim's LockForProcess,
  GetRegistrationProperties and UnlockForProcess run on whatever program
  thread calls SetEffectChain or DestroyVoice, where minwine has no
  callback context (D232 contexts are registered only for the engine
  thread, D550 item 6). It stays a recorded difference until a target
  needs it.
- One effect object is in at most one chain at a time; a second use (in
  another voice, twice in one chain, or again in a SetEffectChain of the
  voice whose current chain holds it) is `XAUDIO2_E_INVALID_CALL` (**to
  check**, the probe's `fx-meter-shared` was not reached; FAudio's effects
  hold one lock state each, and FAudio locks a new chain's effects before
  it unlocks the old chain's, so a shared or re-set effect would be
  unlocked while in use).
- Channels: the volume meter and the XAPOFX effects keep the channel
  count (r1's flags 0x3f include `XAPO_FLAG_CHANNELS_MUST_MATCH`); the
  reverbs take mono to mono or 5.1 and stereo to stereo or 5.1, at 20000
  to 48000 Hz (*XAudio2CreateReverb*). A chain outside these:
  `XAUDIO2_E_INVALID_CALL` (**to check**, the probe's `fx-meter-outch-3`
  was not reached). The checks are made before FAudio sees the chain:
  FAudio's voice creation ignores its own SetEffectChain failure.
- The last effect's output channels are the voice's output channels:
  SetOutputMatrix's SourceChannels (its page) and SetChannelVolumes' count
  (FAudio's rule for 2.8 and later; **to check**) are checked against them,
  and default matrices are FAudio's for them. SetEffectChain on an existing
  voice may not change the output channel count, and a NULL chain is
  accepted only when the input and output counts are equal
  (`XAUDIO2_E_INVALID_CALL`, SetEffectChain's page; r1 `chain-null 0x0`
  for a 2-to-2 chain).
- The mastering voice's chain must keep its channel count: FAudio sizes
  the mix from the chain only at creation, and minwine's client is made
  for the voice's input channels. A chain that changes it is
  `XAUDIO2_E_INVALID_CALL` with `restriction xaudio2-effects absent`
  (**difference**).
- `InitialState` is kept as given (r1 `enabled 1` after a TRUE
  descriptor).

**5. The effect calls on a voice** (r1 `fx-*-chain`, `-enabled`,
`-disable`, `-enable-1`, `-param-sizes`).
- An index past the chain: `XAUDIO2_E_INVALID_CALL` for EnableEffect,
  DisableEffect, SetEffectParameters and GetEffectParameters (r1
  `enable-1 0x88960001`); GetEffectState writes nothing. Operation sets
  as FAudio's (D558 item 7).
- GetEffectParameters accepts any size from 1 (r1: every size 1 to 128 on
  each effect) and writes the smaller of that size and the effect's
  parameter size; size 0 is `XAUDIO2_E_INVALID_CALL` (**to check**).
  Windows copies the requested size whatever it is; minwine never writes
  past the parameters' own size (**difference**, invisible to a program
  that passes the right size).
- The volume meter's GetEffectParameters takes the 20-byte
  `XAUDIO2FX_VOLUMEMETER_LEVELS`: a size below 20 or a `ChannelCount` other
  than the meter's channels is `XAUDIO2_E_INVALID_CALL` (**to check**; r1's
  meter family ended in an access violation on the probe's own
  zero-pointer structure, `family-exception-effects`, also in r3). The
  peak and RMS levels of the last pass go through the guarded copy into
  the program's arrays, either of which may be NULL; an array that cannot
  be written is `E_INVALIDARG` (Windows faults: **difference**). The host
  never writes through a program pointer.
- SetEffectParameters needs the effect's exact parameter size, else
  `XAUDIO2_E_INVALID_CALL` (**to check**; FAudio copies the given size
  into its block). The reverbs' parameters must be within
  `XAUDIO2FX_REVERB_PARAMETERS`' documented ranges, else
  `XAUDIO2_E_INVALID_CALL` (**to check**): FAudio asserts rather than
  clamps some of them and sizes its delay lines by the maxima. The volume
  meter has no parameters to set: `XAUDIO2_E_INVALID_CALL` (**to check**).
  The XAPOFX parameters are passed as given.

**6. X3DAudio** (D549 item 2, r1 `x3d-*`). Pure computation through
operation 115 into FAudio's F3DAudio; no engine.
- X3DAudioInitialize writes the 20-byte `X3DAUDIO_HANDLE` into the
  program's memory as Windows does: F3DAudio's layout (mask, channel count,
  LFE index, speed of sound, the speed's bits minus one) is the layout r1
  shows (`x3d-init-*`), so the handle is plain data and holds no host
  pointer. Every r1 case answers S_OK with r1's bytes; mask 0 is written
  with a channel count of 1 as r1 shows (F3DAudio counts 0). The facade
  writes the handle, so a NULL handle faults as on Windows (r1
  `x3d-init-null`).
- X3DAudioCalculate copies the handle, listener (56 bytes), emitter (128),
  their cones (32), the emitter's azimuths and five distance curves, and
  the DSP settings (56) in through the guarded copy, runs
  `F3DAudioCalculate` on host copies and writes back what the flags ask
  for: the matrix, the delay times (stereo), the coefficients, levels,
  angle, distance and velocity components; the DSP settings' pointer
  fields are never written. The facade reads the handle, and the first
  matrix element when `X3DAUDIO_CALCULATE_MATRIX` is set, itself, so a
  NULL handle or matrix faults as on Windows (r1 `x3d-calc-null-matrix`).
- Bounds, from the documentation's requirements: ChannelCount 1 to 64,
  azimuths present when ChannelCount is above 1, curves of 2 to 1024
  points, `DstChannelCount` the handle's channel count, `SrcChannelCount`
  the emitter's, and the handle's mask one of the ten speaker
  configurations F3DAudio knows. Otherwise nothing is written (**to
  check**; F3DAudio would read or write out of bounds).
- What F3DAudio computes for r1's three reference calculations (found
  while writing this slice, `crates/sys/tests/faudio_engine.rs`): every
  scalar output of configurations 1 and 2 is Windows' within 1e-4 (LPF
  coefficients, reverb level, Doppler factor, angle, distance, velocity
  components); three things are not, each a **difference** of FAudio's
  F3DAudio that minwine records and does not patch (it does not
  reimplement FAudio): the matrix uses another panning law (configuration
  1: 0.176777, 0.530330 where Windows has 0.207107, 0.500000, the same
  sum; configuration 2 within 0.011 of Windows'); `DELAY` is unimplemented
  upstream (delay times written as 0; Windows 0.707107, 0); the listener's
  cone is not applied (the cone configuration: matrix 0.25, 0.25 and LPF
  direct 0.75 where Windows has 0.125, 0.125 and 0.5). The fixture asserts
  r1's values natively and F3DAudio's values under minwine as [minwine]
  lines, within 1e-4.

**7. Native run r3 of the fixture** (`differs` lines, exit 3).
- `differs tone pass-one-thread got 192 want 0` and `differs sequence
  pass-one-thread got 54 want 0`: Windows' callbacks change thread within
  one pass (probe r3 `cb-threads 4`). D554 item 9 already dropped a single
  callback thread as a requirement; the per-pass check becomes a
  [minwine] line (observed natively), the order checks and "never the
  caller's thread" stay.
- `differs lifetime release-returned got 0 want 1`: on Windows the
  engine's last Release called inside OnProcessingPassEnd never returns
  (probe r3 `lifetime-cb-release-returned 0`,
  `lifetime-cb-passes-after-release 0`; r1 had answered 1). minwine keeps
  D550 item 7 and D555's deferral (the Release returns 0 and the engine
  ends after the pass): Task 34 forbids a deadlock there. **Difference**;
  the fixture runs that part under minwine only.
- r3's probe also shows `com-master-implicit-mta 0x0 set`, contrary to
  D557's rule; that and r3's other new families are a later slice's.

**What this rules out.** Effects other than this DLL's in a chain;
FAudio's own XAPO answers where they differ from r1's; a host pointer in
the X3DAudio handle; host writes through a program's pointers; FAudio
seeing an effect chain, parameter block or X3DAudio structure it would
read or write out of bounds.

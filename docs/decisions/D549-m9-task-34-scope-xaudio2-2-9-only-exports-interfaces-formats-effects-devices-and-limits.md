# D549. M9 Task 34: scope: XAudio2 2.9 only, its exports, interfaces, formats, effects, devices and limits

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D554, D556, D558, D560, D898, D1601, D1602, D1603
- **Superseded by:** —

**Decision.** Task 34 provides one guest DLL, `xaudio2_9.dll`, with
XAudio2 2.9's interfaces in XAudio2 2.9's vtable order, over the pinned
FAudio 26.11 (D221, D550). It implements eight of the ledger's ten
`xaudio2_9.dll` exports and moves the two undocumented ones to `POST`, as
D477 item 4 did for mmdevapi. No other XAudio2 version is provided.
Effects are FAudio's own. A program's own XAPO, xWMA and XMA2 are refused
with a restriction line. Undocumented answers come from the native probe
`m9_xaudio2_probe` (D552) and are marked **to check (probe)** with the
family that settles them. Recorded before any code of the task.

**Context** (slice 0 and slice 1, `master` at 3f3ebd4; the orientation is
in Task 34's execution record):
- *The ledger* gives Task 34 ten `xaudio2_9.dll` rows (rule
  `xaudio2-faudio`) and no other XAudio2 DLL. No corpus program and no
  selected target imports any XAudio2 DLL (Task 34's orientation).
- *Microsoft's documentation*, read on 2026-11-29: the reference pages of
  XAudio2Create, IXAudio2::RegisterForCallbacks, UnregisterForCallbacks,
  CreateMasteringVoice, IXAudio2Voice::DestroyVoice,
  IXAudio2SourceVoice::SubmitSourceBuffer and XAUDIO2_BUFFER; the
  constants and error codes below are those of Microsoft's `xaudio2.h`
  (Windows SDK) as those pages and "XAudio2 Error Codes" name them.
- *FAudio 26.11* (`target/deps/FAudio-26.11`, read only): `FAudio.h`,
  `FAudioFX.h`, `FAPOFX.h`, `F3DAudio.h`, `src/FAudio.c`,
  `src/FAudio_internal.c`. The counterparts named below are its public
  functions.

**1. One version: XAudio2 2.9, `xaudio2_9.dll`.** No `xaudio2_8.dll`, no
XAudio2 2.7 COM classes (`xaudio2_7.dll` and older, created through
`CoCreateInstance` with `IXAudio2::Initialize`), no `x3daudio1_7.dll` or
`xapofx1_5.dll`, and no DLL that aliases another version's vtables. Why:
the ledger has only `xaudio2_9.dll`; no target or corpus program imports
any XAudio2 DLL, so no program asks for another version; 2.7's IXAudio2
has three more slots (GetDeviceCount, GetDeviceDetails, Initialize) and
other IIDs, and 2.8 differs in IIDs and in behaviour the documentation
marks per version, so an alias would answer a 2.7 or 2.8 program with the
wrong slots. Another version needs its own entry and ledger rows.
- The slot order of every interface is Microsoft's `xaudio2.h` for 2.9
  (`XAUDIO2_VER` 9), with IXAudio2 =
  QueryInterface, AddRef, Release, RegisterForCallbacks,
  UnregisterForCallbacks, CreateSourceVoice, CreateSubmixVoice,
  CreateMasteringVoice, StartEngine, StopEngine, CommitChanges,
  GetPerformanceData, SetDebugConfiguration. `crates/xaudio2` holds the
  slot tables, and each guest vtable is tested against them. mingw-w64's
  `xaudio2.h` (llvm-mingw 20261006) is used only to build the probe; the
  probe's native run is the check that the order its calls assume is
  Windows' (a wrong slot shows as a wrong answer or a fault).

**2. Exports.**
- `XAudio2Create(ppXAudio2, Flags, XAudio2Processor)` and
  `XAudio2CreateWithVersionInfo(ppXAudio2, Flags, XAudio2Processor,
  ntddiVersion)` are implemented. Flags: the page says the value "must be
  0"; what Windows answers for `XAUDIO2_1024_QUANTUM` (0x8000), for
  `XAUDIO2_DEBUG_ENGINE` (1) and for an unknown bit is **to check (probe,
  `exports`)**, as is what `ntddiVersion` changes. Processors:
  `XAUDIO2_DEFAULT_PROCESSOR` and any processor mask are accepted and
  recorded (FAudio has one engine thread; the mask only names a CPU), and
  the answer to 0 or an invalid mask is **to check (probe, `exports`)**.
  Programs built with a recent Windows SDK may reach these exports through
  `LoadLibraryEx` and `GetProcAddress` rather than an import; both paths
  find the same exports.
- `XAudio2CreateV2_9` and `XAudio2CreateWithSharedContexts` are
  undocumented: no Microsoft page describes them. They stay absent, so
  `GetProcAddress` returns NULL (D477 item 4's precedent). The probe records
  only whether Windows exports them. Rule `xaudio2-undocumented-post` in
  `docs/m9-scope-rules.tsv`, placed before `xaudio2-faudio`, moves them to
  `POST`; the ledger is regenerated with `docs/m9-ledger.awk`.
- The effect factories are backed by FAudio's own effects:
  - `CreateAudioReverb(IUnknown**)`: XAudio2 2.9's reverb
    (`XAUDIO2FX_REVERB_PARAMETERS` with `DisableLateField`), FAudio's
    `FAudioCreateReverb9` (`FAudioFXReverbParameters9`);
  - `CreateAudioReverbV2_8(IUnknown**)`: the reverb with XAudio2 2.8's
    parameter structure, FAudio's `FAudioCreateReverb`
    (`FAudioFXReverbParameters`). No Learn page documents this export; its
    name and its parameter size (`GetEffectParameters` on the native
    object) are **to check (probe, `effects`)**, and if Windows does not
    export it, its row moves to `POST` in its own entry;
  - `CreateAudioVolumeMeter(IUnknown**)`: FAudio's
    `FAudioCreateVolumeMeter` (`FAudioFXVolumeMeterLevels`);
  - `CreateFX(REFCLSID, IUnknown**, const void *pInitData, UINT32
    InitDataByteSize)` for `CLSID_FXEQ`, `CLSID_FXMasteringLimiter`,
    `CLSID_FXReverb` and `CLSID_FXEcho` (the 2.8 and later CLSIDs):
    FAudio's `FAPOFX_CreateFX` with `FAPOFX_CLSID_FX*`. The XAPOFX 1.x
    CLSIDs (`FAPOFX_CLSID_*_LEGACY`) and any other CLSID answer what
    Windows answers: **to check (probe, `effects`)**.
- `X3DAudioInitialize(SpeakerChannelMask, SpeedOfSound, Instance)` and
  `X3DAudioCalculate(Instance, pListener, pEmitter, Flags, pDSPSettings)`
  are FAudio's `F3DAudioInitialize8` (which returns a result, as 2.9's
  `X3DAudioInitialize` does) and `F3DAudioCalculate`: pure computation,
  no engine and no device. Both structures are packed (`#pragma pack(1)`)
  in FAudio's `F3DAudio.h`; the layout is checked against Microsoft's
  `x3daudio.h` when `crates/xaudio2` declares it, and the probe's
  reference values (`x3daudio`) check the arithmetic.

**3. Interfaces.**
- IXAudio2: every 2.9 slot.
- IXAudio2Voice, IXAudio2SourceVoice, IXAudio2SubmixVoice and
  IXAudio2MasteringVoice: every 2.9 slot (GetVoiceDetails, SetOutputVoices,
  SetEffectChain, EnableEffect, DisableEffect, GetEffectState,
  Set/GetEffectParameters, Set/GetFilterParameters,
  Set/GetOutputFilterParameters, Set/GetVolume, Set/GetChannelVolumes,
  Set/GetOutputMatrix, DestroyVoice; Start, Stop, SubmitSourceBuffer,
  FlushSourceBuffers, Discontinuity, ExitLoop, GetState,
  Set/GetFrequencyRatio, SetSourceSampleRate; GetChannelMask). Voices are
  not COM objects: they have no IUnknown slots.
- Delivery of the program's IXAudio2VoiceCallback (OnVoiceProcessingPassStart,
  OnVoiceProcessingPassEnd, OnStreamEnd, OnBufferStart, OnBufferEnd,
  OnLoopEnd, OnVoiceError) and IXAudio2EngineCallback
  (OnProcessingPassStart, OnProcessingPassEnd, OnCriticalError), on the
  engine's processing thread (D550).
- Operation sets and `CommitChanges` (`XAUDIO2_COMMIT_NOW`,
  `XAUDIO2_COMMIT_ALL`, a set number) are FAudio's
  `FAudio_CommitOperationSet`. FAudio's `FAudio_StopEngine` commits and
  executes every pending set; whether Windows' StopEngine does is **to
  check (probe, `opsets`)**.
- `GetPerformanceData` is FAudio's `FAudio_GetPerformanceData`; the fields
  FAudio leaves at 0 and what Windows reports after a short tone are **to
  check (probe, `perf`)**.
- `SetDebugConfiguration` is accepted and passed to
  `FAudio_SetDebugConfiguration`. FAudio's Release build defines
  `FAUDIO_DISABLE_DEBUGCONFIGURATION`, so it changes nothing there, which
  is also what a retail Windows XAudio2 shows a program (no output it can
  read).
- IXAudio2Extension (2.9, IID `84ac29bb-d619-44d2-b197-e4acf7df3ed6`):
  provided only if the probe shows that IXAudio2::QueryInterface answers
  it on Windows (**to check (probe, `exports`)**). Its GetProcessingQuantum
  is FAudio's `FAudio_GetProcessingQuantum` (numerator the quantum in
  frames, denominator the mastering rate), and GetProcessor answers the
  processor given at creation (FAudio has no counterpart; the value is the
  facade's). Until the probe answers, QueryInterface for it answers
  `E_NOINTERFACE`.
- IXAudio2's QueryInterface answers IUnknown and IXAudio2 (2.9's IID
  `2b02e3cf-2e0b-4ec3-be45-1b2a3fe7210d`); anything else `E_NOINTERFACE`,
  and the exact set is **to check (probe, `exports`)**.

**4. Formats.** A source voice accepts what FAudio decodes:
- `WAVE_FORMAT_PCM` 8 and 16 bits, `WAVE_FORMAT_IEEE_FLOAT` 32 bits, and
  `WAVE_FORMAT_EXTENSIBLE` with the PCM or float subformat in those
  sizes. Which other sizes (PCM 24 and 32 bits) and channel masks Windows
  accepts is **to check (probe, `formats`)**; minwine accepts exactly the
  answered set and refuses the rest with Windows' code (FAudio's
  `FAudio_CreateSourceVoice` asserts on what it cannot decode, so the
  facade checks first and FAudio never sees a refused format);
- `WAVE_FORMAT_ADPCM` (MS-ADPCM, `ADPCMWAVEFORMAT`), mono and stereo, as
  FAudio's MS-ADPCM decoder does;
- xWMA (`WAVE_FORMAT_WMAUDIO2`, `WMAUDIO3`) and XMA2
  (`WAVE_FORMAT_XMA2`, 0x166) are refused with
  `minwine[guest]: restriction xaudio2-xwma` or
  `restriction xaudio2-xma2`. FAudio's non-Win32 build has no WMA decoder
  (`HAVE_WMADEC` is set only with `PLATFORM_WIN32`), and desktop Windows
  has no XMA decoder. The HRESULT minwine answers for xWMA is Windows'
  answer for a format it refuses, and the one for XMA2 is Windows' own
  XMA2 answer: both **to check (probe, `formats`)**.
- NULL and malformed formats, `MaxFrequencyRatio` outside
  [`XAUDIO2_MIN_FREQ_RATIO`, `XAUDIO2_MAX_FREQ_RATIO`] and the voice
  flags answer as Windows does: **to check (probe, `formats`)**.
- `crates/wasapi`'s WAVEFORMATEX reader is reused by `crates/xaudio2` if
  its rules fit; XAudio2's accepted set is XAudio2's own, not D468's.

**5. Effects.** Only effect objects this DLL made (CreateAudioReverb,
CreateAudioReverbV2_8, CreateAudioVolumeMeter, CreateFX) may appear in an
`XAUDIO2_EFFECT_CHAIN`. The facade recognizes them by their vtable; the
chain reaches the runtime as effect ids, never as pointers.
- A program's own XAPO is refused with
  `minwine[guest]: restriction xaudio2-custom-xapo` and `E_NOTIMPL`
  (Windows accepts it; this is a recorded difference). FAudio would call
  it from the engine pass with buffers the host owns, through an FAPO
  vtable that would have to wrap the program's COM object; nothing here
  needs it. It is left with an owner: M11 (game compatibility). What
  Windows does with the minimal XAPO of the probe is recorded (probe,
  `effects`).
- Direct calls on this DLL's effect objects: IUnknown (with IXAPO and
  IXAPOParameters by QueryInterface, as the probe shows Windows answers
  them), IXAPO::GetRegistrationProperties (the properties copied out into
  memory from `CoTaskMemAlloc`, which XAPO's documentation makes the
  caller's to free with `XAPOFree`), IsInputFormatSupported,
  IsOutputFormatSupported, CalcInputFrames and CalcOutputFrames (pure
  answers, forwarded to the FAPO), and IXAPOParameters::SetParameters and
  GetParameters (forwarded). Initialize, Reset, LockForProcess,
  UnlockForProcess and Process called by the program answer `E_NOTIMPL`
  (Process, which returns nothing, does nothing) with
  `restriction xaudio2-xapo-direct`: they would run the effect outside
  any engine. Once in a chain, the effect is driven only by FAudio.

**6. Mastering voice devices.** Through mmdevapi (D550 item 2):
- `szDeviceId` NULL is the default render endpoint. Windows 10 and later
  use the "WASAPI virtualized client" for NULL unless `Flags` has
  `XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT` (CreateMasteringVoice's page); minwine
  maps NULL to a stream that follows the default (D468's *following*
  stream, as `ActivateAudioInterfaceAsync` on the default render device
  interface gives, D477 item 4) and NULL with
  `XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT` to the default endpoint at creation (a
  fixed stream). What Windows' engine does when the default changes, in
  each case, is **to check (probe, `mastering`, and Task 48's matrix)**.
- No default render endpoint and NULL: `ERROR_NOT_FOUND` as an HRESULT
  (the page's answer; its exact value **to check (probe, `mastering`)**).
- A D480 endpoint ID of an active render endpoint gives a fixed stream on
  that endpoint. There is no device-count limit (FAudio's own
  one-digit index is not used, D550 item 2). Any other string, a capture
  endpoint's ID or an inactive endpoint answers Windows' error: **to check
  (probe, `mastering`)**.
- `InputChannels` 0 and `InputSampleRate` 0 take the endpoint's mix
  format (IAudioClient::GetMixFormat), as "detect the system speaker
  configuration" says; a rate must be a multiple of
  `XAUDIO2_QUANTUM_DENOMINATOR` (100) within [`XAUDIO2_MIN_SAMPLE_RATE`,
  `XAUDIO2_MAX_SAMPLE_RATE`], channels at most
  `XAUDIO2_MAX_AUDIO_CHANNELS`; the codes for each violation are **to
  check (probe, `mastering`)**.
- One mastering voice per engine: a second answers
  `XAUDIO2_E_INVALID_CALL` (the page). FAudio asserts instead, so the
  facade checks first.
- `CreateMasteringVoice`, `RegisterForCallbacks` from a callback:
  `XAUDIO2_E_INVALID_CALL` (the pages). `UnregisterForCallbacks` and
  `DestroyVoice` from a callback are documented as invalid without an
  answer; D550 item 6 says what minwine does.

**7. Limits.** From `xaudio2.h` as the pages above name them, each
checked by the facade before FAudio is called (FAudio's bounds are the
same values, `FAudio.h`):
- `XAUDIO2_MAX_QUEUED_BUFFERS` 64 per source voice;
- `XAUDIO2_MAX_BUFFER_BYTES` 0x80000000 per buffer;
- `XAUDIO2_MAX_LOOP_COUNT` 254, `XAUDIO2_LOOP_INFINITE` 255;
- `XAUDIO2_MAX_AUDIO_CHANNELS` 64; sample rates 1000 to 200000;
- frequency ratios 1/1024 to 1024 (`XAUDIO2_DEFAULT_FREQ_RATIO` 2);
- volumes within ±`XAUDIO2_MAX_VOLUME_LEVEL` (2^24);
- filter frequency at most `XAUDIO2_MAX_FILTER_FREQUENCY` (1.0), 1/Q at
  most `XAUDIO2_MAX_FILTER_ONEOVERQ` (1.5).
The exact answers at and past each edge (refused, clamped or accepted)
are **to check (probe, `buffers`, `params`)**.

**8. Physical playback** is not this task's evidence: by D530 item 1 the
physical session belongs to Task 48, which inherits XAudio2's tone (D552).

**What this rules out.**
- Any XAudio2 version but 2.9, and vtables aliased across versions.
- Guessed behaviour for the two undocumented creation exports.
- A program's own XAPO, xWMA and XMA2 (each with its restriction line).
- A device-count limit from FAudio's one-digit device index.

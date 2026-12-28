# D550. M9 Task 34: FAudio's core with minwine's own platform layer, output through WASAPI, the engine thread and operation 115 (amends D221, D225, D229, D469)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D553, D554, D555, D557, D558, D560, D561, D562, D755, D1421
- **Superseded by:** —

**Decision.** XAudio2 sits on WASAPI, as Windows' XAudio2 does. FAudio's
core sources stay byte-for-byte unmodified, but FAudio's own platform
layer (`FAudio_platform_sdl3.c`) is not built: minwine supplies the
platform functions FAudio's core calls, as original code in `crates/sys`.
FAudio therefore opens no device and runs no thread. Each IXAudio2 engine
has one guest thread made by `xaudio2_9.dll`, the engine's audio
processing thread: it plays through minwine's own mmdevapi and WASAPI
(Task 32) as an event-driven shared-mode client, and on each buffer event
it asks the runtime, through window-bridge operation `XAUDIO2` (115), to
run FAudio's engine pass into the WASAPI buffer. FAudio's voice and engine
callbacks fire inside that pass, on that guest thread, and reach the
program's callback objects through one D232 callback context and a thunk
inside `xaudio2_9.dll`. The user chose this output path on 2026-11-29
(option A below). Recorded before any code of the task.

**Context.**
- *The three options the user was given (2026-11-29):*
  - **(A)** minwine's own FAudio platform layer: FAudio's core unmodified,
    built without its platform file; the guest engine thread pumps the
    engine pass into a Task 31 stream, so XAudio2 sits on minwine's WASAPI
    path (session volume, endpoint IDs, default following, device loss,
    D531's drain), as Windows' XAudio2 sits on WASAPI.
  - **(B)** unmodified FAudio with its SDL3 platform; an
    `FAudio_SetEngineProcedureEXT` procedure runs the pass and writes the
    mix into a Task 31 stream, returning silence to FAudio's own SDL
    stream, an extra silent logical device whose callback clocks the
    passes.
  - **(C)** FAudio's own SDL device carries the output; XAudio2 then
    bypasses session volume and the endpoint, default and loss handling of
    Tasks 31 and 32.
  The user chose **A**.
- *Why the stream is a WASAPI client of mmdevapi, not a stream the
  runtime opens.* The main session's first wording put the engine's
  stream in the runtime's StreamTable directly. But a process's audio
  sessions and their volumes live in `mmdevapi.dll` (`crates/wasapi`'s
  `session.rs`, applied by the DLL to its own streams through operation
  114's `GAIN`), so a stream the runtime opened would not follow the
  session volume. A WASAPI stream *is* a StreamTable stream (D468, D483),
  so playing through IAudioClient keeps option A's stream and adds the
  session by construction. It is also D500's layering, which made waveOut
  a COM client of mmdevapi for the same reasons. The main session
  confirmed this reading of option A on 2026-11-29.
- *FAudio's platform contract* (`src/FAudio_internal.h` of 26.11, lines
  808 to 846, and `FAudio_INTERNAL_InitSIMDFunctions` at line 783): the
  platform functions below, plus the platform's duty to
  call `FAudio_INTERNAL_UpdateEngine(audio, output)` (line 591) once per
  quantum. Every FAudio platform (SDL2, SDL3, Win32) does exactly that.
- *FAudio's callbacks* (`src/FAudio_internal.c`): every voice and engine
  callback is made inside the pass (`FAudio_INTERNAL_GenerateOutput` and
  the functions it calls). `FlushSourceBuffers` defers its OnBufferEnd
  calls to the next pass (`FAudio_INTERNAL_FlushPendingBuffers`). No
  function of `src/FAudio.c` calls a callback, so no callback is made on a
  program's thread outside a pass. Around each voice callback FAudio
  releases its source, send and buffer locks; OnProcessingPassStart and
  OnProcessingPassEnd run with its `callbackLock` held.
- *FAudio's mutexes* are `SDL_CreateMutex` mutexes in its SDL3 build, and
  the minwine platform layer keeps them (item 4). The pinned SDL 3.4.20
  build defines `SDL_THREAD_PTHREAD_RECURSIVE_MUTEX`
  (`target/deps/sdl3-build/include-config-release/build_config/SDL_build_config.h`),
  so `SDL_CreateMutex` makes a `PTHREAD_MUTEX_RECURSIVE` mutex
  (`src/thread/pthread/SDL_sysmutex.c`): a program's call made from inside
  a callback on the engine thread may take a lock that thread already
  holds.
- *Microsoft's documentation* (read 2026-11-29): callbacks run on the
  audio processing thread; DestroyVoice "waits for the audio processing
  thread to be idle" and is invalid from a callback; RegisterForCallbacks
  and CreateMasteringVoice from a callback return
  `XAUDIO2_E_INVALID_CALL`; UnregisterForCallbacks from a callback is
  invalid; SubmitSourceBuffer from a callback with `XAUDIO2_COMMIT_NOW`
  takes effect at once.

**1. What the user's decision changes in older entries.**
- D221 (FAudio as a host-native library behind an original facade): FAudio
  is still used unmodified, but as its core sources without its platform
  file. The platform layer is minwine's own. No FAudio source file is
  edited, and none of minwine's code is compiled into FAudio's objects.
- D225 and D229 (FAudio built by `cargo xtask faudio-build`, static,
  against the pinned SDL3): the build keeps FAudio's own CMake configure
  and compile with the same options; what changes is the library minwine
  links (item 3). The build change itself is a later slice of this task;
  until then `faudio-build` is unchanged.
- D469: amended by item 6.

**2. The output path.** The engine thread is a COM client of minwine's
`mmdevapi.dll` (Task 32), in the MTA it initializes on its own thread (it
never initializes COM on a program's thread, D500 item 1's rule).
- `CreateMasteringVoice` resolves its device on the engine thread:
  - NULL without `XAUDIO2_NO_VIRTUAL_AUDIO_CLIENT`:
    `ActivateAudioInterfaceAsync` on the default render device interface,
    a stream that follows the default (D477 item 4; Windows' "WASAPI
    virtualized client");
  - NULL with that flag: `IMMDeviceEnumerator::GetDefaultAudioEndpoint
    (eRender, eConsole)`, a fixed stream;
  - a D480 endpoint ID: `IMMDeviceEnumerator::GetDevice`, a fixed stream.
  The errors are mmdevapi's, mapped to the answers D549 item 6 sets.
  FAudio's one-digit `szDeviceId` index (`FAudio_CreateMasteringVoice8`)
  is never used: the runtime calls `FAudio_CreateMasteringVoice` with
  device index 0 and explicit channels and rate, so FAudio never asks the
  platform layer about devices and has no device-count limit.
- Defaults (`InputChannels` 0, `InputSampleRate` 0) come from
  `IAudioClient::GetMixFormat` before FAudio is called.
- The client is initialized in shared mode with
  `AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUTOCONVERTPCM |
  SRC_DEFAULT_QUALITY`, in FAudio's mix format: 32-bit float
  `WAVE_FORMAT_EXTENSIBLE` at the mastering voice's output channels and
  rate, as the platform layer records them (item 4). The buffer duration
  is a whole number of quanta (at least two), set in the implementation
  slice and checked against the probe's `perf` latency.
- Each event: GetCurrentPadding, then as many whole quanta as the free
  space holds go through GetBuffer, operation 115's `PASS` (item 5) and
  ReleaseBuffer. A quantum is FAudio's update size, a hundredth of a
  second at the mastering rate (or the 21.33 ms quantum with
  `XAUDIO2_1024_QUANTUM`, if D549 item 2's probe line accepts it).
- What WASAPI gives the stream, XAudio2 has: the process's session and its
  volume (Task 32), default following, D531's drain when the client is
  released, and `AUDCLNT_E_DEVICE_INVALIDATED` when its endpoint goes.
  Then the engine thread calls each registered IXAudio2EngineCallback's
  OnCriticalError(`XAUDIO2_E_DEVICE_INVALIDATED`) once and stops passing
  (guest code calling guest code; the host is not involved). Whether a
  default-following engine on Windows reports an error on a default
  change, and whether XAudio2's stream appears in the process's session,
  are **to check (probe, `session` and `mastering`)**.
- `StopEngine` leaves the stream running: FAudio's pass then writes
  nothing (it returns while the engine is inactive), so silence is
  written, as FAudio's own platforms do. Whether Windows stops its stream
  is visible to a program only through the session's state: **to check
  (probe, `session`)**.

**3. The FAudio build and link.** FAudio's CMake keeps configuring and
compiling the pinned 26.11 sources with the options of
`docs/dependencies.md` §5 (`BUILD_SDL3=ON`, `CMAKE_BUILD_TYPE=Release`,
static), so every object has upstream's compile definitions
(`FAUDIO_SDL3_PLATFORM`, `FAUDIO_DISABLE_DEBUGCONFIGURATION` and `NDEBUG`
in Release) and the pinned compiler's flags. From that build, xtask makes
the archive minwine links, `libFAudio-core.a`, with exactly the objects of
these 14 sources:
`F3DAudio.c`, `FAPOBase.c`, `FAPOFX.c`, `FAPOFX_echo.c`, `FAPOFX_eq.c`,
`FAPOFX_masteringlimiter.c`, `FAPOFX_reverb.c`, `FAudio.c`,
`FAudioFX_collector.c`, `FAudioFX_reverb.c`, `FAudioFX_volumemeter.c`,
`FAudio_internal.c`, `FAudio_internal_simd.c`, `FAudio_operationset.c`.
Left out: the four platform files (`FAudio_platform_sdl2.c`,
`FAudio_platform_sdl3.c`, `FAudio_platform_win32.c`,
`FAudio_platform_win32_wmadec.c`; the last three compile to empty
objects in this configuration), and `FACT.c`, `FACT3D.c`,
`FACT_internal.c` and `XNA_Song.c`, which are XACT and XNA, not XAudio2.
This keeps the sources and their compile definitions upstream's and
leaves FAudio's CMake the only thing that compiles them; the derived
archive is a selection of its objects, checked by D552's provenance check.
The core still includes SDL3's `SDL_stdinc.h`, `SDL_assert.h`,
`SDL_endian.h` and `SDL_log.h` (`FAudio_internal.h` under
`FAUDIO_SDL3_PLATFORM`) and calls `SDL_malloc` and the like, so the link
order is `crates/sys`'s objects, then `libFAudio-core.a`, then the pinned
static `libSDL3.a`.

**4. The platform layer, in `crates/sys`.** Rust `#[no_mangle] extern "C"`
functions with FAudio's declared signatures. Each one the 14 objects
reference is provided; the others are not, so a new reference fails the
link rather than reaching a stub.

| Function | Referenced by | Provided as |
|---|---|---|
| `FAudio_PlatformAddRef` | `FAudio.c` (engine construction) | calls `FAudio_INTERNAL_InitSIMDFunctions(SDL_HasSSE2(), SDL_HasNEON())`, as FAudio's SDL3 platform does; no `SDL_InitSubSystem` (the runtime has started the platform's audio part, D469 `START`, before an engine exists) |
| `FAudio_PlatformRelease` | `FAudio.c` | nothing |
| `FAudio_PlatformInit` | `FAudio.c` (mastering voice) | opens no device: records, for the runtime, the mix format FAudio passes (32-bit float extensible, channels and rate) and the quantum (rate/100 frames, or the 21.33 ms quantum with `FAUDIO_1024_QUANTUM`, the SDL3 platform's arithmetic), writes the format back unchanged and returns a non-null marker |
| `FAudio_PlatformQuit` | `FAudio.c` | forgets the record |
| `FAudio_PlatformGetDeviceCount` | `FAudio.c` | 0: never reached, since the runtime passes explicit channels and rate (item 2); a call is logged as a minwine bug |
| `FAudio_PlatformGetDeviceDetails` | `FAudio.c` | `FAUDIO_E_INVALID_CALL`, logged as above |
| `FAudio_PlatformGetThreadID` | `FAudio_internal.c` (log lines) | the host thread id (`gettid`) |
| `FAudio_PlatformCreateMutex`, `DestroyMutex`, `LockMutex`, `UnlockMutex` | every object | `SDL_CreateMutex`, `SDL_DestroyMutex`, `SDL_LockMutex`, `SDL_UnlockMutex`: the recursive mutexes FAudio's SDL3 build has |
| `FAudio_timems` | `FAudio_internal.c` (log lines) | milliseconds of `CLOCK_MONOTONIC`, truncated to 32 bits as `SDL_GetTicks` is by FAudio's SDL3 platform |
| `FAudio_PlatformCreateThread`, `WaitThread`, `ThreadPriority`, `FAudio_sleep`, `FAudio_fopen`, `FAudio_memopen`, `FAudio_memptr`, `FAudio_close` | only `FACT*.c` and `XNA_Song.c` | not provided (not linked) |
| `FAudio_fopen_out`, `FAudio_close_out` | `FAudio.c` under `FAUDIO_DUMP_VOICES` only (off) | not provided |
| `FAudio_UTF8_To_UTF16` | only the SDL3 platform file | not provided |

**5. The code's layers.**
- `sys::faudio`: hand-declared FFI (no crate exists, D225) for exactly
  the functions used, from the pinned `FAudio.h`, `FAudioFX.h`,
  `FAPOFX.h`, `F3DAudio.h` and `FAudio_internal.h` (only
  `FAudio_INTERNAL_UpdateEngine` and `FAudio_INTERNAL_InitSIMDFunctions`,
  the platform contract), the platform layer of item 4, the C-ABI
  trampolines FAudio calls (one `FAudioEngineCallback` per engine, one
  `FAudioVoiceCallback` per voice that has a program callback, each
  carrying its engine or voice id), and safe owned wrappers (an engine,
  its voices, effects). All unsafe stays in `sys`.
- `crates/xaudio2`: a new `no_std`, `forbid(unsafe_code)` logic crate
  (like `crates/wasapi`): structure layouts and parsing (XAUDIO2_BUFFER,
  XAUDIO2_VOICE_SENDS, XAUDIO2_EFFECT_CHAIN, XAUDIO2_FILTER_PARAMETERS,
  XAUDIO2_VOICE_STATE, XAUDIO2_PERFORMANCE_DATA, XAUDIO2_VOICE_DETAILS,
  WAVEFORMATEX, WAVEFORMATEXTENSIBLE, ADPCMWAVEFORMAT, the X3DAudio
  structures), the argument checks and limits of D549, flags, HRESULTs,
  and the vtable slot tables the guest DLL is tested against.
- `crates/runtime/src/xaudio2.rs`: per-process engines, voices and effect
  objects in slot and generation tables. The guest sees ids only, never a
  native pointer. Program pointers (`pContext`, the callback objects) are
  carried as opaque guest values and never dereferenced by the host.
- Window-bridge operation `XAUDIO2` = 115 in `nt_types::window`, after
  `AUDIO` (114); `LAST` moves to it. Like 112 to 114 it gives the thread
  no message queue. Its ledger row is the private
  `minwine-private xaudio2-service-bridge` (`M9-private-new`, T34). Its
  selectors: `ENGINE_CREATE`, `ENGINE_RELEASE`, `ENGINE_START`,
  `ENGINE_STOP`, `COMMIT`, `PERF`, `DEBUG_CONFIG`, `QUANTUM`,
  `THREAD_REGISTER` (the engine thread's callback context), `PASS`,
  `MASTER_CREATE`, `SOURCE_CREATE`, `SUBMIX_CREATE`, `VOICE_DESTROY`,
  `VOICE_DETAILS`, `OUTPUT_VOICES`, `EFFECT_CHAIN`, `EFFECT_ENABLE`,
  `EFFECT_STATE`, `EFFECT_PARAMS`, `FILTER`, `OUTPUT_FILTER`, `VOLUME`,
  `CHANNEL_VOLUMES`, `OUTPUT_MATRIX`, `SOURCE_START`, `SOURCE_STOP`,
  `SUBMIT`, `FLUSH`, `DISCONTINUITY`, `EXIT_LOOP`, `STATE`, `FREQ_RATIO`,
  `SOURCE_RATE`, `CHANNEL_MASK`, `FX_CREATE`, `FX_RELEASE`, `FX_XAPO`,
  `X3D_INIT`, `X3D_CALC`. The argument layouts go to `docs/abi.md` with
  the implementation; each selector checks its ids (slot, generation,
  owning process and engine), its guest ranges through the guarded copy
  (D92) and D549's limits before FAudio is called, and copies guest data
  once.
- `guest-dlls/xaudio2_9` (Rust, like `guest-dlls/mmdevapi`): the exports,
  the COM objects and vtables, the engine thread, and the callback thunk.

**6. The engine thread and callbacks (amends D469).** At `XAudio2Create`
the DLL creates the engine's thread with `CreateThread`: it is XAudio2's
"audio processing thread". The thread initializes COM (MTA), registers
one callback context (D232) for the DLL's callback thunk through
`THREAD_REGISTER`, then loops on `WaitForMultipleObjects` over its command
event and, once a mastering voice exists, the client's buffer event.
Commands (made by program threads and awaited by them): create and
destroy the mastering voice's client, quit. A buffer event runs item 2's
passes.
- `PASS` runs on the engine thread, inside its own gate call:
  `FAudio_INTERNAL_UpdateEngine` once per quantum into a host staging
  buffer (allocated with the mastering voice), each quantum then copied
  into the WASAPI buffer the thread got from GetBuffer (guarded copy).
  FAudio's callbacks fire synchronously inside it, in FAudio's own order.
  Each reaches `sys`'s trampoline, then the runtime, which checks that it
  is on that engine's thread and invokes the context with a record (the
  kind, the voice id, the program's callback object as an opaque value,
  and the arguments: buffer context, bytes required, error). The thunk in
  `xaudio2_9.dll` makes the program's COM call, for example
  `cb->lpVtbl->OnBufferEnd(cb, ctx)`, and returns. A callback on any other
  thread cannot happen (FAudio has no thread, item 4); if one did, it is
  dropped with a log line.
- The engine callbacks: FAudio gets one `FAudioEngineCallback` per
  engine; the program's IXAudio2EngineCallback list is the DLL's own, so
  RegisterForCallbacks and UnregisterForCallbacks never change FAudio's
  list while it walks it.
- *D469 is amended.* D469 ruled out "host-initiated guest calls for
  audio progress" and said Task 34 would relay FAudio's callbacks through
  the service queue to a guest thread. For XAudio2's engine pass only,
  the callbacks are nested guest calls made on the guest's own engine
  thread inside its own gate call, like a window procedure under
  DispatchMessage (D232). No SDL thread, no FAudio thread (there is none)
  and no host thread runs guest code, so D469's rule that no SDL callback
  leads to guest code holds. The relay is not done because FAudio expects
  each callback to have returned before it goes on:
  OnVoiceProcessingPassStart's `BytesRequired` is answered by a
  SubmitSourceBuffer that the same pass decodes, OnBufferEnd hands the
  buffer back before the next one starts, and SubmitSourceBuffer from a
  callback "takes effect immediately". An asynchronous relay would reorder
  all of that; a synchronous relay to another thread would deadlock where
  FAudio holds `callbackLock` (the engine callbacks) or spin where
  `destroy_voice` waits for `processingSource` to change. On the same
  thread, a program's call from a callback that takes a lock the pass
  holds succeeds, because FAudio's mutexes are recursive.

**7. Calls from inside a callback.** The runtime counts, per engine, the
depth of callbacks in progress on its thread. While it is non-zero, a
call from that thread:
- `RegisterForCallbacks`, `CreateMasteringVoice`: `XAUDIO2_E_INVALID_CALL`
  (their pages).
- `UnregisterForCallbacks`, `DestroyVoice`, and the IXAudio2 `Release`
  that would end the engine (all documented as invalid there): deferred
  to the end of the pass, with one log line each; FAudio's own
  `destroy_voice` would spin forever on the thread that is processing that
  voice. A voice marked for destruction gets no further callback (the
  program may already have freed its callback object), and a released
  engine's thread leaves its loop after the pass.
- `CreateSourceVoice` and `CreateSubmixVoice`: allowed if FAudio's list
  walk tolerates a voice added during the pass, otherwise
  `XAUDIO2_E_INVALID_CALL`; settled with the probe's `lifetime` family
  and a host test.
- Everything else runs at once (SubmitSourceBuffer, SetVolume, Stop and
  the rest), as the documentation allows.

**8. Locks and waits.**
- The runtime's XAudio2 state lock protects its tables only. It is never
  held across a FAudio call that can call back (`PASS`, and anything that
  takes a lock a pass holds), nor across a guest callback, nor across a
  guarded copy that can fault.
- `PASS` never waits: it runs the quanta it was asked for. The engine
  thread waits only in guest code (`WaitForMultipleObjects`), so no host
  thread blocks on a guest.
- A program thread's DestroyVoice or IAudioClient command waits for the
  engine thread to finish its current pass, which is Windows' documented
  DestroyVoice wait. From the engine thread itself it is deferred (item
  7), so no thread waits on itself. A program callback that blocks on a
  thread that is waiting for the engine deadlocks there as it would on
  Windows.

**9. Lifecycle.**
- `XAudio2Create`: `ENGINE_CREATE` (`FAudioCreate` with the facade's flags
  and processor, after D549's checks), then the engine thread. The
  platform's audio part is started first (D469 `START`); if audio is
  unavailable, the answer is what Windows gives without an audio device
  (**to check (probe, `exports`)**).
- The last IXAudio2 `Release` from a program thread: the quit command;
  the engine thread finishes its pass, releases its WASAPI objects (the
  stream drains, D531), leaves its loop and ends; `Release` waits for the
  thread, then `ENGINE_RELEASE` runs `FAudio_Release` on the releasing
  thread, with no pass possible.
- Process exit (`stop_platform`): every engine whose pass is not in
  progress is released before SDL's audio quits. An engine whose pass a
  terminated thread interrupted is left as it is: FAudio may hold one of
  its mutexes there, and under this platform layer it holds no device,
  thread or OS resource.

**What this rules out.**
- FAudio's SDL, SDL2 or Win32 platform layers, and any edit of FAudio's
  sources; XACT (FACT) and XNA_Song in minwine's link.
- An audio device opened by FAudio, and an XAudio2 output that bypasses
  mmdevapi's endpoints, sessions and invalidation.
- A host, SDL or FAudio thread running guest code; relaying XAudio2's
  callbacks to another thread.
- FAudio's one-digit device index and its device-count limit.
- A host pointer or a dereferenced program pointer in operation 115's
  guest-visible data.

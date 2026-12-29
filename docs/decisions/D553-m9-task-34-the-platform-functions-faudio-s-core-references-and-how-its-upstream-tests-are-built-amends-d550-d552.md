# D553. M9 Task 34: the platform functions FAudio's core references, and how its upstream tests are built (amends D550, D552)

- **Status:** active
- **Recorded:** 2026-11-29
- **Milestone:** M9
- **Amended by:** D1601
- **Superseded by:** —

**Decision.** Two points of D550 and D552 change with what slice 2 found
in the pinned build, before the code that depends on them:
- *D550 item 4's table.* `FAudio_PlatformGetThreadID` and `FAudio_timems`
  are not provided. D550's own rule ("each one the 14 objects reference is
  provided; the others are not") decides it: in the pinned Release build
  the 14 core objects do not reference them, because only FAudio's debug
  log lines call them and `FAUDIO_DISABLE_DEBUGCONFIGURATION` compiles those
  out. The objects reference exactly ten platform functions:
  `FAudio_PlatformAddRef`, `Release`, `Init`, `Quit`, `GetDeviceCount`,
  `GetDeviceDetails`, `CreateMutex`, `DestroyMutex`, `LockMutex` and
  `UnlockMutex`; `crates/sys/src/faudio/platform.rs` defines those and no
  other, and `cargo xtask faudio-check` fails if the two sets ever differ.
  Their other rows stand as D550 wrote them (thread creation, waiting,
  priority, sleep and the I/O functions stay unprovided).
- *D552 item 3 (a).* FAudio's `tests/xaudio2.c` is built and run as
  upstream builds it, not against minwine's core archive:
  `cargo xtask faudio-tests` configures the same pinned, unmodified sources
  in its own build directory (`target/deps/faudio-tests-build`) with
  `faudio-build`'s options plus `BUILD_TESTS=ON` and `FAUDIO_INSTALL=OFF`,
  so the program links FAudio's own SDL3 platform, and runs it on SDL's
  dummy audio driver (`SDL_AUDIO_DRIVER=dummy`) under `timeout`. The
  program's streaming tests wait for callbacks from a platform that runs
  passes on its own clock; minwine's platform layer runs no pass by itself
  (D550), so linked against the core archive the program could only hang.
  Evidence about the core as minwine links it is `crates/sys`'s headless
  host test (`tests/faudio_engine.rs`), which runs the passes itself.
  The test program is linked with `-Wl,--allow-multiple-definition`
  (`CMAKE_EXE_LINKER_FLAGS`): `tests/xaudio2.c` defines
  `DATAFORMAT_SUBTYPE_PCM`, which `src/FAudio.c` also defines. Upstream's
  default shared library resolves that by ELF interposition (one
  definition, the program's); a static link refuses the duplicate, and a
  shared FAudio cannot take the pinned static SDL3, whose objects are not
  position-independent (checked: the link stops at `SDL_render_sw.c.o`,
  `R_X86_64_PC32`). The flag gives the static link the shared build's
  outcome (the first definition, the program's; both are the same GUID)
  and no source file is edited (D552 rules out editing the program).

**Context.**
- The archive's undefined symbols, as `faudio-check` lists them: the ten
  platform functions (minwine's); `SDL_Log`, `SDL_acosf`, `SDL_atan2f`,
  `SDL_ceil`, `SDL_cosf`, `SDL_fabsf`, `SDL_free`, `SDL_log10`,
  `SDL_malloc`, `SDL_memcmp`, `SDL_pow`, `SDL_realloc`, `SDL_sinf`,
  `SDL_sqrtf` and `SDL_tan` (each defined by the pinned `libSDL3.a`); and
  `memcpy`, `memmove`, `memset`, `__stack_chk_fail` and
  `_GLOBAL_OFFSET_TABLE_` (libc and the linker). The core reads no
  third-party decoder: stb_vorbis and qoa are included only by
  `FACT_internal.c` and `XNA_Song.c`, which the core leaves out.
- Seen in the headless test and recorded for the probe to compare with
  Windows (D552 item 2, `callbacks`): FAudio ends a buffer in the pass that
  asks for a frame past it (`FAudio_INTERNAL_DecodeBuffers` calls
  `end_buffer` only then), so a buffer of exactly N quanta gets OnBufferEnd
  in pass N+1, and one that ends inside a pass gets it in that pass;
  `SamplesPlayed` returns to 0 after an end of stream, as
  XAUDIO2_VOICE_STATE documents; a new engine runs (FAudio_Initialize
  starts it), as XAudio2Create's does.

**What this rules out.**
- Platform functions the core does not reference, and stubs for them.
- Linking FAudio's test program against minwine's platform layer as
  evidence about FAudio itself; editing the program or FAudio's sources to
  make it link.

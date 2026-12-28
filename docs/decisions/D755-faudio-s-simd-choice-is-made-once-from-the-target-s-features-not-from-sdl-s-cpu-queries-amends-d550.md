# D755. FAudio's SIMD choice is made once from the target's features, not from SDL's CPU queries (amends D550)

- **Status:** active
- **Recorded:** 2026-12-09
- **Milestone:** M9
- **Amended by:** D1421
- **Superseded by:** —

minwine's FAudio platform layer calls `FAudio_INTERNAL_InitSIMDFunctions`
once per process, under a `std::sync::Once` in `FAudio_PlatformAddRef`,
with SSE2 and NEON taken from the target's compile-time features
(`cfg!(target_feature = ...)`). Engine constructions that arrive while
that call runs wait for it. This replaces D550's row for
`FAudio_PlatformAddRef`, which called
`FAudio_INTERNAL_InitSIMDFunctions(SDL_HasSSE2(), SDL_HasNEON())` on every
engine construction, as FAudio's SDL3 platform does.

## Why

`crates/sys/tests/faudio_engine.rs` crashed with SIGSEGV about once in 100
to 200 parallel runs, on master as well. The cores showed every SIMD pointer
of FAudio (`FAudio_INTERNAL_Convert_S16_To_F32`, `_ResampleMono`,
`_Amplify` and the others) still NULL while several independent engines were
in their first pass. Each jumped to address 0 from
`FAudio_INTERNAL_DecodePCM16`'s tail call to the 16-bit converter.

The cause is SDL 3.4.20's CPU feature cache. `CPU_calcCPUIDFeatures`
(`src/cpuinfo/SDL_cpuinfo.c`) sets its `checked` flag before it runs CPUID.
A second thread that arrives meanwhile builds `SDL_CPUFeatures` from
all-zero CPUID data and caches it. From then on `SDL_HasSSE2()` is false
for the whole process. On x86-64 FAudio is built without scalar
fallbacks (`NEED_SCALAR_CONVERTER_FALLBACKS 0`), so
`FAudio_INTERNAL_InitSIMDFunctions(0, 0)` stores nothing and the pointers
stay NULL. The tests construct engines on many threads at once. A
program creating XAudio2 engines on several threads could hit the same
crash under the runtime.

The target's features are what FAudio's own build uses to decide which
SIMD paths exist, so they never disagree with it. SSE2 is part of the
x86-64 baseline. Calling once also ends the concurrent stores to FAudio's
plain C globals.

## Consequences

- `sdl3_sys::cpuinfo` is no longer used by the platform layer.
- The test `engines_constructed_at_once_return_with_the_simd_pointers_set`
  constructs eight engines behind a barrier and checks the 16-bit converter
  is set when each construction returns.
- SDL's own cache can still be poisoned by concurrent first calls inside
  SDL. That affects only SDL's choice of its own code paths, not FAudio,
  and is upstream's to fix.

Rules out: going back to SDL's CPU queries for FAudio's SIMD choice, and
calling `FAudio_INTERNAL_InitSIMDFunctions` per engine.

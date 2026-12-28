# D1185. M11 WoW64: XAudio2 for 32-bit programs (amends D1147, D1151)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1421
- **Superseded by:** —

**Decision.** `xaudio2_9.dll` joins the 32-bit set at `0x76C0_0000`, from the
same source as the 64-bit one. FAudio and the mixing stay on the host in
64-bit code; the DLL and the operation-115 thunk convert what a program can
see. Part of the WoW64 work the user asked for (`docs/wow64-games-plan.md`
§7 F).

## What differs in 32-bit code

- **Structures.** `XAUDIO2_BUFFER` is 36 bytes on x86 and 44 on x64, packed to
  one byte in both; `XAUDIO2_VOICE_STATE`, the X3DAudio listener, emitter, DSP
  settings and distance curves, the effect chain, descriptors and XAPO
  structures hold pointers too. Each has both layouts in
  `crates/nt-types/src/abi/{xaudio2,x3daudio}.rs`. The converters of
  `crates/nt-abi/src/wow64/window/xaudio2.rs` widen the ones that go to the
  host with a pointer in them, an emitter with its five curves.
- **Callbacks.** The host's pass calls the DLL's one thunk (D550). The
  32-bit thunk calls the program's `IXAudio2VoiceCallback`,
  `IXAudio2EngineCallback` or `IXAPO` as `stdcall`, on the engine thread,
  nested inside the pass. A callback that destroys its voice, releases the
  engine, or ends its thread or the process works as in 64-bit code.
- **Volume meter levels.** `XAUDIO2FX_VOLUMEMETER_LEVELS` has two pointers, but
  reaches `GetEffectParameters` as untyped bytes, so the thunk cannot tell it
  from another effect's. The DLL asks for the effect's kind with the new
  selector `EFFECT_KIND` (46) of operation 115 and widens the levels itself.
  The 64-bit DLL does not use the selector.
- **`cdecl` exports.** `CreateFX`, `X3DAudioInitialize` and `X3DAudioCalculate`
  are `cdecl` on x86 and the rest `stdcall`. The toolchain's import libraries
  for `xaudio2_8` and `xapofx1_5` have them undecorated, and Microsoft's 32-bit
  `XAPOFX1_5.dll` returns from `CreateFX` with a plain `ret`. The toolchain's
  own list for `xaudio2_9` decorates `CreateFX` as `stdcall`, which is stale:
  `check-guest-binaries` has it on the list of such decorations, which can now
  say that an export pops nothing.

## Tests

`m11_wow64_xaudio2`, `_freed`, `_hotplug` and `_stress` are the 64-bit cases
built for x86, with the same recorded tones. In `m9_xaudio2.c` only the three
`cdecl` function pointer types changed their spelling (`WINAPIV`), which is the
same code on x64. All check themselves against native run r1 of the 64-bit
probe (D554). That a 32-bit process gets the same answers is **inferred**: no
32-bit native run is filed.

## Rules out

- A 32-bit FAudio, or mixing in 32-bit code.
- `xaudio2_8.dll`, and `xaudio2_7.dll` of our own: 32-bit games bring
  Microsoft's 2.7 with the DirectX redistributable (D1187).

# D1147. M11 WoW64: winmm and mmdevapi for 32-bit programs

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1185
- **Superseded by:** —

**Decision.** winmm and mmdevapi join the 32-bit set, 45 DLLs now, so a 32-bit program has the time functions, waveOut, PlaySound and WASAPI. Decided while continuing the WoW64 work the user asked for on 2026-12-23, and flagged for review with it.

## The port

- **The structures.** `WAVEHDR` is 32 bytes on x86 and `MIDIHDR` 64; every COM table has 4-byte slots. All have both layouts in `nt-types`. The wave formats are the same in both widths.
- **mmdevapi's own objects keep their 64-bit layout.** Only the vtable pointer at each interface's start is the program's to read, and its 8-byte slot holds it in the low half. The host's audio operations take 8-byte values in both widths, so they need no 32-bit case.
- **64-bit arguments by value.** `IAudioClient::Initialize` takes two `REFERENCE_TIME`s, which are one argument slot each on x64 and two each on x86.
- **`OnPropertyValueChanged` takes a `PROPERTYKEY` by value.** The Win64 convention passes a pointer to a copy (D490 item 2). stdcall passes its 20 bytes on the stack, so the x86 call has seven arguments.
- **The enumerator's class** is seeded in the 32-bit view too (registry seed level 20), with `%SystemRoot%\SysWOW64\MMDevApi.dll` as its server.

## The tests

`// rc:` works with `// arch: x86`: the toolchain's i686 windres compiles the script (`$WINDRES_X86` overrides). clang has no `__try` for MinGW x86, so `fault_code.h` gives the two test programs that need one a macro, which is `__try` on x64 and a vectored handler on x86.

## Coverage

- Cases `m11_wow64_winmm`, `m11_wow64_winmm_nodevice`, `m11_wow64_waveout`, `m11_wow64_playsound`, `m11_wow64_mmdevice` and `m11_wow64_wasapi`, `_activate`, `_capture`, `_session` and `_hotplug`: the 64-bit cases built for x86, with the same recorded tones, injected input and device changes.
- All are self-checking against the native evidence of the 64-bit cases. No 32-bit native run was made: the x86 layouts and argument lists are the SDK's.

## Rules out

- A 32-bit variant of the host's audio operations.
- dsound and xaudio2_9 for 32-bit programs, for now: they build on this port and need their own.

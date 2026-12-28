# Plan: FAudio inside the program, then xWMA and custom effects

- **Written:** 2026-12-28, on top of `baac6a21` (highest decision D1420).
- **Asked by the user (2026-12-28):** move FAudio into the program, keep minwine's own sound output,
  then add xWMA and custom effects. FAudio's C code is not edited. XACT is dropped for now. The XNA
  player is not wanted.
- **Status:** plan only. No code is changed, and the decision in section 6 is **proposed, not recorded**.

## 1. Goal

FAudio, the mixer behind `xaudio2_9.dll`, is a Linux library in the runtime today (D221, D550). The
DLL reaches it through window-bridge operation 115. After this plan FAudio is linked into
`xaudio2_9.dll` itself, built with its own Windows option, and calls our DLLs.

| | sound path |
|---|---|
| today | our engine thread → operation 115 → FAudio in the runtime → our WASAPI |
| after | our engine thread → FAudio → our WASAPI |

What this gives:

- FAudio no longer uses SDL. Its core calls 15 SDL functions today, and `platform.rs` four more.
- 32-bit programs get a 32-bit FAudio, without the converters of D1185.
- A program's callbacks and effects are called directly, not as nested guest calls from the host.
- xWMA and a program's own effects become possible. Windows accepts both (native run r1, D554) and
  minwine refuses both (D549 items 4 and 5).

### FAudio's files

| file | used |
|---|---|
| the 14 core sources of D550 | yes, unmodified |
| `FAudio_platform_win32_wmadec.c` | yes, unmodified, from step 2 |
| `FAudio_platform_win32.c` (WASAPI output) | **no**: section 2 |
| `FACT*.c` (XACT) | **no**: dropped for now |
| `XNA_Song.c` | **no**: not a Windows API |

### Not in this plan

`xaudio2_8.dll` and older versions, XMA2 (desktop Windows has no decoder for it, D549), and any change
to WASAPI or PipeWire.

## 2. Why our own output stays

Read in FAudio 26.11's `FAudio_platform_win32.c`: it stays on the device it opened when the default
changes, ends its thread without a word when the device goes (`OnCriticalError` is called nowhere in
FAudio), only asserts when a device does not open, and initializes COM on the caller's thread. Ours does
all four as D550, D557 and D562 have them, and the hotplug and stress cases cover it.

## 3. What was tried

Built in a scratch folder with the pinned llvm-mingw, from the unmodified sources, for x86-64 and i686:

- The 14 core sources and the WMA file compile and link into one DLL with stub platform functions.
- **FAudio marks its functions `dllexport`,** so its objects tell the linker to export them. With the
  objects' `.drectve` section removed (`llvm-objcopy`), the DLL exports `XAudio2Create` only. The
  sources stay untouched.
- Imports: the C runtime (memory and mathematics), a few of kernel32's functions, and three of
  mfplat's, all three of which our mfplat has.
- Size: 305 KB (x86-64) and 295 KB (i686). Our `xaudio2_9.dll` is 68 KB today.

The DLL was not run.

## 4. Steps

Each step is its own pull request and leaves minwine working.

### Step 1: FAudio in `xaudio2_9.dll`, same features

1. **Build.** `cargo xtask guest-dlls` compiles the 14 sources for both widths with
   `FAUDIO_WIN32_PLATFORM` and `FAUDIO_DISABLE_DEBUGCONFIGURATION`, removes `.drectve` and gives the
   archive to `guest-build`. This is the first C code in one of our own guest DLLs.
2. **Platform functions.** The ten that `crates/sys/src/faudio/platform.rs` has, and `FAudio_Log`, move
   to the DLL. The mutex becomes a critical section, which is recursive as FAudio needs. rustc exports
   every `#[no_mangle]` item of a cdylib (D11), so their names are given as `intrinsics.rs` gives its own.
3. **Memory** comes from the process heap, through `FAudioCreateWithCustomAllocatorEXT` and the other
   `WithCustomAllocatorEXT` functions (the user's rule for guest DLLs).
4. **The calls.** `engine.rs`, `voice.rs`, `effect.rs` and `thunk.rs` call FAudio where they call
   operation 115. What `crates/runtime/src/xaudio2.rs` does beyond passing a call on (argument checks,
   the voice graph, deferred destruction, unreadable buffers) moves to `crates/xaudio2`, where the host
   tests reach it.
5. **Compare, then remove.** The same voice graphs are rendered by both builds and compared sample by
   sample. Then `crates/runtime/src/xaudio2.rs`, `crates/sys/src/faudio*`, the 32-bit converters and
   the host build of FAudio go. Number 115 is retired in `docs/abi.md` and never used again.
6. **Checks.** `faudio-check` keeps its purpose (pinned, unmodified sources) for the new objects.
   `faudio-tests`, upstream's own test program, stays on its SDL build.

**Done when:** the eight `m9_xaudio2*` and `m11_wow64_xaudio2*` cases pass unchanged, the comparison
shows no audible difference with its largest error recorded, the time of an engine pass is measured
before and after, and `xaudio2_9.dll` exports what `exports.def` lists.

### Step 2: xWMA

1. **`wmadmod.dll`**, new: `DllGetClassObject` for `CWMADecMediaObject` and its `IMFTransform`. FAudio
   loads it by name. Decoding is FFmpeg's, through the media extension (`crates/media`), which today
   takes whole files and needs an entry that takes single packets.
2. **FFmpeg:** `wmav2` is built already. `WAVE_FORMAT_WMAUDIO3` needs `--enable-decoder=wmapro`, whose
   source is in the pinned archive.
3. **`xaudio2_9.dll`** takes `WAVE_FORMAT_WMAUDIO2`, `WMAUDIO3` and the WMAUDIO2 subformat, and
   `XAUDIO2_BUFFER_WMA`. XMA2 stays refused before FAudio sees it. mfplat is loaded at the first WMA
   voice, not at the DLL's load.

**Done when:** a WMA v2 and a WMA Pro tone play correctly in both widths, seeking and looping included,
and `restriction xaudio2-xwma` is gone.

### Step 3: a program's own effects

FAudio's effect object holds its functions itself, as `cdecl`. A program's `IXAPO` is a COM object with
a vtable, `stdcall` in 32-bit code. So each effect of a program gets a small adapter in our DLL that
passes the calls on, and keeps a reference to the effect while a chain holds it.

**Done when:** a guest effect in source, submix and mastering chains changes the recorded sound as it
should, in both widths, the order of its calls is the one native run r1 shows (`xapo-*-trace`), and
`restriction xaudio2-custom-xapo` is gone.

## 5. Risks and open points

| | |
|---|---|
| **Rounding** | Mathematics comes from our ucrtbase and the compiler is clang. Step 1's comparison decides whether a difference matters. |
| **Speed** | The mixer uses SSE2 in both builds. The pass is measured, not assumed. |
| **Faults** | A program that frees a queued buffer faults in guest code now, on the engine thread. The `_freed` cases must still end as D551 has it. |
| **Thread exit in a callback** | FAudio's frames are then on the guest's stack. The stress cases cover it. |
| **WMA Pro test sound** | FFmpeg has no WMA Pro encoder. A sample must come from a Windows run. |
| **Native evidence** | r1 shows that Windows accepts xWMA voices, not how they play. A probe run is needed, with the user's yes. |
| **Games** | No game on our list is known to be blocked by xWMA or custom effects. Some ship Microsoft's XAudio2 and use none of this. |

## 6. Proposed decision (not recorded)

> **FAudio runs inside the program, in `xaudio2_9.dll`.** FAudio 26.11's core is compiled unmodified as
> Windows code for both widths and linked into `xaudio2_9.dll`. minwine supplies its platform layer, so
> the engine thread, WASAPI output, default following and loss reports of D550, D557 and D562 stay.
> Window-bridge operation 115 is retired. FAudio no longer uses SDL.
>
> **Rules out:** editing FAudio's sources, using its WASAPI output, linking XACT or the XNA player, and
> a second FAudio in the runtime.

It would amend D221 (native library), D549 (items 4 and 5, with steps 2 and 3), D550 (host core and
operation 115), D551 (item 3, where a fault lands), D553 (the platform functions' place), D755 (where the
SIMD choice is made) and D1185, which rules out a 32-bit FAudio. Step 2 would also amend D1004 for the
FFmpeg decoder.

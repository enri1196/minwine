# D1421. FAudio runs inside the program, in `xaudio2_9.dll`

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** FAudio 26.11's core is compiled, unmodified, as Windows code for
x86-64 and i686 and linked into `xaudio2_9.dll`. minwine supplies its platform
layer in the DLL, so the engine thread, the WASAPI output, following the default
device and the loss reports of D550, D557 and D562 stay as they are.
Window-bridge operation 115 is retired: its number is not used again. FAudio no
longer uses SDL. The user decided this on 2026-12-28, for pull request 38, after
asking why FAudio still needed SDL.

The plan and its three steps (this move, then xWMA, then a program's own
effects) are in `docs/plans/faudio-in-the-program.md`.

## Why

- FAudio's core called SDL for memory, mathematics and mutexes. With
  `FAUDIO_WIN32_PLATFORM`, an option FAudio itself has, it calls the C runtime
  instead, which is ours.
- A 32-bit program gets a 32-bit FAudio. The structures it passes are the ones
  FAudio reads, so D1185's converters go.
- A program's callbacks are plain calls on the engine thread, not guest calls
  nested in a host call.
- xWMA and a program's own effects, which Windows takes (native run r1, D554)
  and minwine refuses (D549 items 4 and 5), need FAudio to call Windows code:
  the decoder it loads, and the program's `IXAPO`.

## How

- `cargo xtask guest-dlls` compiles the 14 sources of D550 item 3 with
  llvm-mingw, `FAUDIO_WIN32_PLATFORM` and `FAUDIO_DISABLE_DEBUGCONFIGURATION`,
  and for i686 with SSE2 mathematics and a realigned stack, because a program's
  threads enter with a stack aligned to 4 bytes. FAudio marks its functions
  `dllexport`; the objects' `.drectve` section is taken out, so the DLL exports
  what `exports.def` lists. The sources are not touched.
- The platform functions of D553 and `FAudio_Log` are the DLL's. The mutex is a
  critical section, which its owner may take again, as FAudio needs. The SIMD
  functions are still chosen once per process and from the target (D755).
- Memory comes from the process heap, through FAudio's functions that take an
  allocator. Mathematics comes from our `ucrtbase.dll`.

## What it changes in older decisions

- **D221, D550, D553, D755:** FAudio is not a host library, there is no
  operation 115, and the platform layer is the DLL's.
- **D549:** items 4 and 5 (xWMA and custom effects refused) hold until steps 2
  and 3 of the plan.
- **D551 item 3:** a queued buffer that the program freed faults in the
  program's own code, as an access violation on the engine thread, not in the
  host.
- **D1185:** it ruled out a 32-bit FAudio and gave no reason. The likely one, an
  inference, is that FAudio was a 64-bit host library then, so a second build of
  it was the larger change. That no longer holds.

## Rules out

- Editing FAudio's sources.
- FAudio's own WASAPI output (`FAudio_platform_win32.c`). It stays on the device
  it opened when the default changes, and reports no device loss.
- XACT, for now, and the XNA song player, which is no Windows API.
- A second FAudio in the runtime.

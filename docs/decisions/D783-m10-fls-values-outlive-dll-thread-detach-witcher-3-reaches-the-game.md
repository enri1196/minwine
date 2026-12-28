# D783. M10: FLS values outlive DLL_THREAD_DETACH; Witcher 3 reaches the game

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D1425
- **Superseded by:** —

**Decision.** A thread that ends runs its FLS callbacks, then
`LdrShutdownThread` (`DLL_THREAD_DETACH`, the TLS callbacks), and only
then frees its FLS values. Before, `RtlExitUserThread` ran the callbacks
and freed the values in one step, before the detach. With that fix The
Witcher 3 runs from the main menu into the game.

## What the game hit

Launches 26 to 28 died 50 to 200 seconds in, at the menu or just after a
menu step. D782's dump showed why. The dumping thread's own report says
"Process termination reason: signal 22", which is the game's `SIGABRT`
handler. The thread was new: the static CRT's thread start had called
`__acrt_getptd`, whose `FlsSetValue` failed, so it called `abort`.
minwine's `RtlFlsSetValue` failed because its list of live FLS arrays
(1024 entries) was full.

A diagnostic build showed "arrays full" before the abort. The arrays
leaked one per ended thread. A static CRT frees its per-thread data at
`DLL_THREAD_DETACH`, setting its FLS value to NULL (the UCRT source the
Windows SDK ships does this in `__acrt_freeptd`). minwine had already freed
the thread's FLS array by then. So `RtlFlsSetValue` made a new array for
the thread, and nothing freed it. After about 1024 ended threads, every
new thread's first `FlsSetValue` failed.

## The order

The FLS callbacks run first, then `DLL_THREAD_DETACH` and the TLS
callbacks, then the values are freed. A value a detach sets lands in the
thread's own array, which is freed after it. That a detach can set a
value without leaking it is inferred from the UCRT: it sets one at every
thread's detach, and on Windows its threads do not run out. That the
callbacks run before the detach is inferred too; an observe line prints
it.

## Witcher 3, in game

With D782 and this, launch 29 (headless sway, silent, offline, game
folder read-only) went from the main menu through NEW GAME, FRESH START,
the highlighted difficulty (Story and Sword), the tutorials' highlighted
OFF, and the Witcher 2 simulation's highlighted ON, to a loading screen
and the Kaer Morhen opening cutscene, rendered. Space showed the skip
prompt; a second Space ended the cutscene. Each key was sent through
`cargo xtask keys --stdin` (D785) to the owned headless compositor only.
The frames are under `target/witcher-work/frames/`, named
`r29-<step>-<key>-<seconds after the key>`:

- `r29-d09-space2-6s` (6 s after the second Space): Geralt in the
  bedroom, the HUD drawn. The minimap with its clock, the quest "KAER
  MORHEN: Use your Witcher Senses to find the key to the bedroom door",
  "Witcher Senses (Hold)", and the lit scene with shadows and the fire.
- `r29-d10-w2000-4s` (4 s after W held 2 s): Geralt has walked forward.
- `r29-d12-idle-8min`: still in game, eight minutes later.

No crash report was written in launch 29.

## Checks

m10_witcher_imports' I-fls: 1100 threads each set an FLS value and end,
and the exe's TLS callback sets it to NULL at `DLL_THREAD_DETACH`, as a
static CRT does. Every thread's set succeeds, every callback runs, and
every detach's set succeeds. With the old order, 77 of the 1100 threads
failed with `ERROR_NOT_ENOUGH_MEMORY`. Whether the callback ran before the
detach is an observe line.

## Files

- `guest-dlls/ntdll/src/thread.rs` (`RtlExitUserThread`).
- `api/status.txt` (`RtlExitUserThread`'s row), `api/STATUS.md`.
- `tests/guest-progs/m10_witcher_imports.c` (with a TLS callback and the
  reference to `_tls_used` that links the CRT's TLS directory), its
  conformance case and the workflow's comment.

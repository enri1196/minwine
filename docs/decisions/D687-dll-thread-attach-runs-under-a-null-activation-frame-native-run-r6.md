# D687. DLL_THREAD_ATTACH runs under a NULL activation frame (native run r6)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D686 (item 5 of "What they show", the difference it
left open) and D315 ("Inheritance": a `DllMain` "runs with the loading
thread's context"). Native run r6 shows the activation stack a DLL's
`DllMain(DLL_THREAD_ATTACH)` runs on, and minwine now matches it:
- while that `DllMain` runs, the top frame of the thread's activation stack
  has a NULL context and `Flags` 0x20;
- that frame sits above the thread's inherited frame;
- it takes no cookie sequence number;
- it is gone when `DllMain` returns.

**Evidence.** Probe run r6 of `m9_actctx_probe` with its observer DLL
`m9_actctx_dll.dll` (`docs/m9-evidence/task20-actctx-probe-r6-windows/`):
- run 47194617932 of `m9-inherit-windows` (`programs=m9_actctx_probe`,
  `dlls=m9_actctx_dll`), built from 940b737;
- `windows-2025`, Windows Server 2025 Datacenter, 10.0.26100.33828 (24H2);
- exe sha256 a1b87ca9661851f5b30b5223291a25eee230549562f84f1185a1a859c887e4f6
  and DLL sha256
  dc0b65aea7ffea66ae2a30771418e3e3c3804e2314c0ec7e6a3e8f2fe9dd3b90, both the
  same in the build and run hashes;
- exit 0, 2,206 lines, ending `observe done 1`. Every line r5 had is
  unchanged, except the cookies' per-boot high half.

The thread lines (`threads_family` creates a thread while context a is
active; the observer DLL, which has no manifest of its own, records
`GetCurrentActCtx` and the stack at `TEB+0x2C8` in its `DllMain` on that
thread; the first line is read in the start routine):
```
observe thread-inherited-frame stack-null=0 frame-null=0 ctx-is-a=1 prev-null=1 flags=0x2b stack-flags=0x0 next-cookie-seq=2
observe thread-dll-attach none ok=1 err=0
observe thread-dll-attach-stack stack-null=0 frame-null=0 depth=2 ctx=none flags=0x20 stack-flags=0x0 next-cookie-seq=2
```

**What they show.**
1. **A frame of NULL is on top during `DLL_THREAD_ATTACH`.** Its context is
   NULL and its `Flags` is 0x20. phnt names no 0x20 bit; the frame lacks
   0x8 (`RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_HEAP_ALLOCATED`), which
   both other frames r4 and r5 showed have. `GetCurrentActCtx` there
   returns TRUE with NULL (r5 already showed this).
2. **One frame is below it, by depth and sequence the inherited one.**
   There are two frames. The stack's next cookie sequence is 2 in
   `DllMain` and still 2 in the start routine, and the inherited frame took
   sequence 1 (D686). So the frame of NULL took no sequence number. The
   probe does not print the lower frame's context; that it is the
   inherited frame, already on the stack before `DllMain` ran, follows
   from the depth and the sequence.
3. **The frame is gone in the start routine.** There, the inherited frame
   is the top frame and has no previous frame.

Of the two mechanisms D686 named, r6 rules out "push the inherited frame
only after `DLL_THREAD_ATTACH`" (a second frame is there during it) and
fits "push a NULL context around `DllMain`".

**What changes.**
1. ntdll `actctx.rs`: `push_init_frame` pushes, on the calling thread's
   stack, a frame with context NULL, `Flags` 0x20 (`fr::INIT_ROUTINE`),
   cookie word 0 and no owned reference, without advancing
   `NextCookieSequenceNumber`. `pop_init_frame` takes that frame off by
   identity, not by cookie. Its cookie word is 0, which
   `RtlDeactivateActivationContext` treats as "nothing to do", so a program
   cannot pop it.
2. ntdll exports `minwine_call_init_routine(Entry, Base, Reason, Reserved)`,
   minwine's private export (no Windows API, as combase's `minwine_com_*`
   are): it pushes the frame, calls `Entry(Base, Reason, Reserved)` as
   `BOOL WINAPI (HINSTANCE, DWORD, LPVOID)`, pops the frame and returns the
   `BOOL`.
3. The runtime finds that export with `RtlUserThreadStart` and
   `KiUserExceptionDispatcher` (`set_thread_start`), and `thread_attach`
   calls each module's `DllMain(DLL_THREAD_ATTACH)` through it. Without
   ntdll (the host unit tests' mocks) it calls `DllMain` directly, as
   before.

**Scope ledger.** `minwine_call_init_routine` has an `api/status.txt` row
(`partial`, private) and no Windows name, so ntdll's reference list does
not hold it. `cargo xtask api-status --check` now accepts an export named
`minwine_*` in a DLL with a reference list without a reference name (xtask
`coverage::is_private`), and no coverage count includes it.
`api-status --list` lists no row for it, so `docs/m9-api-scope.tsv`,
regenerated with `docs/m9-ledger.awk`, is unchanged; T20 still owns 52
rows.

**Lookups during that `DllMain`.** With a NULL frame on top, D315's lookup
rule applies: a frame of NULL skips to the system default (D315, from
the probe's lines after `stack-activate-null`, such as
`stack-null-find-comctl32`, runs r1 to r6). So an activation-context lookup in
`DllMain(DLL_THREAD_ATTACH)` no longer sees the inherited context or the
process default. This follows from the observed frame plus D315's rule; no
run makes a lookup inside `DllMain`.

**minwine's choices (not observed).**
- **A thread with no activation stack.** The frame is pushed only on a
  thread that already has an activation stack when `DllMain` is called.
  Under minwine that is a thread created while a context was active (it
  carries the inherited frame, D685). A thread created with nothing active
  has no stack then, and its `DllMain` is called as before, with no frame
  and no stack made for it. r6 shows only a thread with an inherited frame;
  what Windows has during `DLL_THREAD_ATTACH` on a thread created with
  nothing active is not observed (D686 lists that thread's stack as not
  observed too).
- **Frames left above it.** If `DllMain` returns with frames of its own
  still active above the frame of NULL, `pop_init_frame` pops them as well,
  releasing any reference they own, down to and including its own frame. It
  does not raise. Their cookies were issued by this stack, so a later
  `DeactivateActCtx` with one is ignored (D315: a cookie no longer on the
  stack does nothing). What Windows does here is not observed.
- **The stack gone.** If the thread's stack is no longer the one the frame
  was pushed on (the routine freed it with
  `RtlFreeThreadActivationContextStack`, which frees the frame too) or the
  frame is no longer on it, `pop_init_frame` leaves the stack alone.
- **Memory.** minwine allocates the frame on the process heap like its
  other frames, so `RtlFreeThreadActivationContextStack` frees it the same
  way when `DllMain` ends the thread. The missing 0x8 bit is written as
  observed and has no behaviour in minwine. If the allocation fails,
  `DllMain` is called without the frame.
- **Exceptions.** An exception that no handler inside `DllMain` takes ends
  the process (`second_chance`), as before, so the stack is not used again.
  One that a handler inside `DllMain` takes leaves the frame where it is,
  and it is popped when `DllMain` returns. `ExitThread` in `DllMain` frees
  the stack and the frame with it (D685).

**Not observed, unchanged.** Only `DllMain` with `DLL_THREAD_ATTACH` is
observed, so these keep minwine's behaviour (no frame pushed):
- TLS callbacks for `DLL_THREAD_ATTACH`;
- `DLL_THREAD_DETACH` (TLS callbacks and `DllMain`);
- `DLL_PROCESS_ATTACH` and `DLL_PROCESS_DETACH`, at load, at unload and at
  process exit;
- a DLL with a manifest of its own: its manifest is still not read (D315),
  so its `DllMain` gets the same frame of NULL.

Under minwine, the probe's section from `begin-threads` to the end now
matches r6 line for line.

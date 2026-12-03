# D686. A new thread's inherited frame and stack, as Windows shows them (native run r5)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D687
- **Superseded by:** —

**Decision.** Amends D685, whose mechanism was minwine's choice when no run
showed it. Native run r5 shows a new thread's activation stack, and minwine
now matches it:
- the inherited frame's `Flags` is 0x2B;
- a stack made for a new thread has `Flags` 0;
- minwine reads ownership of the reference from the frame's `Flags`, as
  Windows records it, instead of a private word.

**Evidence.** Probe run r5 of `m9_actctx_probe` with its observer DLL
`m9_actctx_dll.dll` (`docs/m9-evidence/task20-actctx-probe-r5-windows/`):
- run 47188012948 of `m9-inherit-windows` (`programs=m9_actctx_probe`,
  `dlls=m9_actctx_dll`), built from 900bd1f;
- `windows-2025`, Windows Server 2025 Datacenter, 10.0.26100.33828 (24H2);
- exe sha256 2295214a8e81c404a21be8942b2cd56ab1640d25c90d4dfeba8f1c4b6ed512bf
  and DLL sha256
  308299449c2e27b789526bb9a58db05db98b75ae92f9e6acd7a521abdd0bb429, both the
  same in the build and run hashes;
- exit 0, 2,205 lines, ending `observe done 1`. Every line r4 had is
  unchanged, except the cookies' per-boot high half.

The new lines:
```
observe thread-inherited-frame stack-null=0 frame-null=0 ctx-is-a=1 prev-null=1 flags=0x2b stack-flags=0x0 next-cookie-seq=2
observe thread-dll-attach none ok=1 err=0
observe thread-ref-create handle err=0
observe thread-ref-deactivate ok 0x0
observe thread-ref-after-creator-release state=1 get=1 is-ctx=1 query=1 err=0 exception=0x0
```

**What they show.**
1. **The frame is there when the start routine runs.** A thread created
   while context a is active finds, in its start routine and before it
   activates anything, one frame for a with no previous frame. The stack's
   next cookie sequence is 2, so the frame took sequence 1. D685's frame
   matched all of this already.
2. **That frame's `Flags` is 0x2B.** That is 0x28, the value of a frame
   `ActivateActCtx` pushes (D684), plus phnt's
   `RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_RELEASE_ON_DEACTIVATION` (0x1)
   and `_NO_DEACTIVATE` (0x2). minwine wrote 0x28 there.
3. **The new thread's stack has `Flags` 0.** minwine wrote 2. The main
   thread's stack has `Flags` 2 at start (runs r1 to r4, `teb-stack`).
4. **The inherited frame keeps its context alive.** A thread created
   suspended under a fresh context can still get the context and query it
   (`state=1 query=1`, no exception) after its creator deactivated it and
   released its only reference. D685's owned reference matched this.
   Ordinary frames hold none (D315, run r1). The 0x1 bit is consistent
   with this.
5. **`DLL_THREAD_ATTACH` sees no context.** On that thread, `GetCurrentActCtx`
   in the observer DLL's `DllMain` returns TRUE with NULL. Under minwine it
   returns a, because D685 pushes the frame before the thread runs and
   minwine's loader activates nothing around `DllMain`. **This difference is
   not fixed here.** Matching it means either:
   - pushing a NULL context around each `DllMain` call; or
   - pushing the inherited frame only after `DLL_THREAD_ATTACH`, so the
     stack is empty during it.

   Each fits r5, and each leaves other behaviour unobserved: for example,
   whether lookups during `DllMain` see the process default context.

**What changes.**
- **The inherited frame's flags.** `ntdll::actctx::push` writes 0x2B in the
  `Flags` of the frame that takes over a reference
  (`RtlActivateActivationContextEx` with
  `RELEASE_ON_STACK_DEALLOCATION`).
- **Ownership.** `free_frame` releases the context when `Flags` has 0x1.
  D685's private word at 0x20 is gone, so a frame is 0x20 bytes again.
  minwine gives 0x2 (`NO_DEACTIVATE`) no behaviour; what Windows does when a
  program deactivates such a frame is not observed.
- **The stack's flags.** A stack made by another thread for a new thread
  has `Flags` 0. A stack a thread makes for itself keeps 2. What the bit
  means is not known.

**Not observed.**
- Whether Windows pushes the frame before the thread runs. r5 sees it only
  from the start routine.
- The `Flags` of a thread-pool callback's frame or an APC's frame.
- What a thread created with no context active has on its stack.

Under minwine, the probe's thread section now matches r5 line for line,
except `thread-dll-attach`.

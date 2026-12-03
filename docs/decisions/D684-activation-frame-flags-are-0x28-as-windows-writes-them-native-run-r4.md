# D684. Activation frame Flags are 0x28, as Windows writes them (native run r4)

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** Amends D683 item 8. Each frame minwine pushes on a thread's activation context
stack has `0x28` in its `ULONG Flags` (offset 0x10). This replaces the 0
D683 chose when no native run had shown the value.

**Evidence.** Probe run r4 of `m9_actctx_probe`
(`docs/m9-evidence/task20-actctx-probe-r4-windows/`):
- run 47165055973 of `m9-inherit-windows` (`programs=m9_actctx_probe`), built
  from 84665cc;
- `windows-2025`, Windows Server 2025 Datacenter, 10.0.26100.33828 (24H2);
- exe sha256 53d5f4fe536ec8b19967a1aa98ba3f6aad17d7ab2359f403711c8e8fea04c3a5,
  the same in the build and run hashes;
- exit 0, 2,200 lines, ending `observe done 1`.

After `ActivateActCtx(a)` then `ActivateActCtx(b)`, the probe reads the two
frames from `TEB.ActivationContextStackPointer`'s `ActiveFrame`:

```
observe stack-frame-b flags=0x28 ctx-is-handle=1 prev-null=0 word-0x18-is-cookie=1
observe stack-frame-a flags=0x28 ctx-is-handle=1 prev-null=1 word-0x18-is-cookie=1
```

- **`Flags` is 0x28 in both frames.** 0x8 is phnt's
  `RTL_ACTIVATION_CONTEXT_STACK_FRAME_FLAG_HEAP_ALLOCATED`. phnt names no
  0x20; minwine writes the value as observed and gives the bit no meaning.
- **`ActivationContext` (0x8) is the handle `CreateActCtxW` returned,** and
  `Previous` (0x0) links b to a and a to NULL. minwine already does both.
- **The word at 0x18, just after Windows' 0x18-byte frame, is the cookie
  `ActivateActCtx` returned for that frame.** minwine's cookie has been at
  0x18 since D683, so the layout a program can read is now the same.
- Every other line matches run r3, except the cookies' per-boot high half,
  which differs from run to run.

**What changes.** `ntdll::actctx::push` writes `fr::PUSHED` (0x28) in
`Flags`. `pop` and the cookie checks do not read `Flags`, so behaviour is
otherwise unchanged.

**Not observed.** The thread-pool callback's frame (`pool.rs`, the context
a work item was queued with) uses the same `push`, so it also gets 0x28.
Windows may build that frame differently, for example on the stack; no run
shows it. The flags Windows leaves in a frame after deactivation are also
unobserved, since minwine frees the frame in `pop`.

Under minwine the probe now prints `flags=0x28` with the other three values
as on Windows.

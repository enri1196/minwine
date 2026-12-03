# D685. A new thread's inherited activation frame owns its reference, and a thread's activation stack is freed at exit

- **Status:** active
- **Recorded:** 2026-12-03
- **Milestone:** M9
- **Amended by:** D686
- **Superseded by:** —

**Decision.** Amends D315 ("Lifetime" and "Inheritance"). A new thread's
first activation frame, the creator's active context, is pushed by
`CreateRemoteThreadEx` onto the new thread's stack before the thread runs,
with ntdll's `RtlActivateActivationContextEx` and
`RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`.
That frame owns the reference `CreateRemoteThreadEx` took and releases it
when it is popped or when the thread's stack is freed. Every other frame
still holds no reference, as D315 measured (run r1). ntdll's
`RtlFreeThreadActivationContextStack` frees a thread's activation stack
and every frame left on it, and `RtlExitUserThread` calls it.

**Why.** Under minwine, `m9_actctx_probe`'s `threads_family` ended the
process with an unhandled `STATUS_SXS_EARLY_DEACTIVATION` (0xC015000F). Its
`thread_seen` runs while context a is active, activates b and returns with
b still active. Native run r4
(`docs/m9-evidence/task20-actctx-probe-r4-windows/m9_actctx_probe-stdout.txt`)
shows that this is fine on Windows: `thread-new-sees 1` and the rest of the
family follow. minwine started such a thread through a kernelbase trampoline
that activated a, called the start routine, then deactivated a's cookie and
released a. With b's frame on top, the deactivation raised, and
`RtlUserThreadStart`'s `__except` ended the process. A start routine that
called `ExitThread` skipped the deactivation and the release, so a's
reference leaked. Separately, no thread's activation stack was ever freed:
ntdll makes it on the process heap at first use, and the runtime frees only
the TEB and stack memory.

**The Windows contracts (phnt `ntrtl.h`).**
- `NTSTATUS RtlActivateActivationContextEx(ULONG Flags, PTEB Teb, PVOID
  ActivationContext, PULONG_PTR Cookie)` pushes a frame on `Teb`'s stack,
  which may belong to another thread. Flag 0x1,
  `RTL_ACTIVATE_ACTIVATION_CONTEXT_EX_FLAG_RELEASE_ON_STACK_DEALLOCATION`,
  hands the caller's reference to the frame, which is what a new thread's
  inherited frame needs. phnt gives the declaration and the flag only: no
  native run shows that Windows' `CreateRemoteThreadEx` calls it, or when.
  minwine calls it on the new thread's TEB while the thread is suspended.
- `VOID RtlFreeThreadActivationContextStack(VOID)` frees the calling
  thread's stack and its frames.

**What changes.**
1. ntdll `actctx.rs`: `stack` and `push` take the TEB to work on (the
   calling thread's for `RtlActivateActivationContext` and the thread pool).
   A frame pushed on another TEB gets its cookie from that TEB's stack (its
   ID and sequence). `RtlActivateActivationContext(Flags, h, Cookie)` is the
   Ex path with the calling thread's TEB and no flag, and keeps its own
   check that `Flags` is 0. `RtlActivateActivationContextEx` accepts flags 0
   and 0x1 only (anything else is `STATUS_INVALID_PARAMETER`), and validates
   the handle and the cookie pointer the same way. A NULL `Teb` is
   `STATUS_INVALID_PARAMETER`, which is minwine's choice: no run shows what
   Windows does with it.
2. A frame keeps Windows' 0x18-byte header with `Flags` = 0x28 (D684) and
   minwine's cookie at 0x18. A new minwine-private word at 0x20 records
   whether the frame owns its reference, so a frame is now 0x28 bytes.
   Ownership stays out of Windows' `Flags`. No run shows the inherited
   frame's `Flags` on Windows, so minwine writes 0x28 there too. `pop`
   releases the context when the popped frame owns it.
3. `RtlFreeThreadActivationContextStack` clears
   `TEB.ActivationContextStackPointer`, then frees every frame from the
   active one down, releasing the references frames own, and then frees the
   stack. `RtlExitUserThread` calls it after `LdrShutdownThread`, because
   `DLL_THREAD_DETACH` may still read the context, and before the heap cache
   flush and `NtTerminateThread`. The last thread's exit ends the process
   and does not call it.
4. kernelbase `CreateRemoteThreadEx`: the trampoline is gone, so the
   thread's start address is the program's routine. When a context is
   active, the thread is created suspended with
   `PS_ATTRIBUTE_TEB_ADDRESS` next to `PS_ATTRIBUTE_CLIENT_ID`. kernelbase
   calls `RtlActivateActivationContextEx(0x1, teb, ctx, &cookie)` and then
   resumes the thread, unless the caller asked for `CREATE_SUSPENDED`. If
   the activation fails, kernelbase releases the context, ends the unstarted
   thread with `NtTerminateThread`, closes its handle and returns NULL with
   the error. If `NtCreateThreadEx` fails, the context is released, as
   before. `with_context` stays for `QueueUserAPC`'s dispatcher.

**Consequences.** The new thread's `DLL_THREAD_ATTACH` now runs with the
inherited context active, since the frame is pushed before the thread
runs. Whether Windows' `DLL_THREAD_ATTACH` sees it is not observed. A thread
ended with `TerminateThread` before it ran keeps its stack and the
reference its inherited frame owns, because nothing in that thread runs
`RtlExitUserThread`.

**Scope ledger.** The `actctx` rule in `docs/m9-scope-rules.tsv` now names
`RtlActivateActivationContextEx` and `RtlFreeThreadActivationContextStack`.
Both ntdll rows move from POST `missing` to T20 `partial`, with
`conformance:m9_actctx` as their test (its `threads_family` creates a thread
under a context). After regenerating with `docs/m9-ledger.awk`, T20 owns 52
rows, up from 50. No other row moves.

# D78. No new syscalls: continuing, raising and thread contexts stay in the guest (decided before M7)

- **Status:** active
- **Recorded:** —
- **Milestone:** —
- **Amended by:** D792, D1106, D1656
- **Superseded by:** —

Answered by the user. These calls change only the calling thread's own registers, which guest code controls anyway, so none is a `Local` or `Broker` call. M7 adds no syscall numbers and no `nt-abi` decoders.

- **`RtlRestoreContext`, `NtContinue` and `NtContinueEx`** are ntdll assembly. They load the general registers, XMM0 to XMM15, MXCSR and the x87 state, then leave with `iretq`, which sets RIP, RSP and EFLAGS at once in user mode without writing below the target RSP. `RtlRestoreContext` also handles a `STATUS_LONGJUMP` record (D80) and `STATUS_UNWIND_CONSOLIDATE`. The alert argument does nothing, because there are no APCs (D74).
- **`NtRaiseException(record, context, FirstChance)`.** With `FirstChance` TRUE it runs the same dispatch as `KiUserExceptionDispatcher`. With FALSE, which means nothing handled the exception, it logs one line through `MinwineLog` and calls `NtTerminateProcess(-1, code)`. That is what Windows does with no debugger attached.
- **`RtlRaiseException`** captures the context, sets the exception address from its return address and dispatches. If nothing handles the exception, it makes the second-chance call. `RaiseException` (kernelbase) builds the record with at most 15 parameters and the non-continuable flag, then calls `RtlRaiseException`.
- **`NtGetContextThread` and `NtSetContextThread`** work on the calling thread: the pseudo-handle, or a real handle whose `ThreadBasicInformation` client id is the caller's. Get returns the context as of the call's return, and set is a restore. Any other thread gets `STATUS_NOT_IMPLEMENTED`, since reading or setting another thread's context is a non-goal (plan §1). Debug registers read as zero, and setting a nonzero one is `STATUS_NOT_SUPPORTED`.

# D1190. M11 WoW64: the registers of another 32-bit thread, and what each state of it reports (amends D1106, D1125, D1131, D1143, D1154)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1192, D1194, D1218, D1219, D1250, D1251, D1656
- **Superseded by:** —

`NtGetContextThread`, `NtSetContextThread`, `GetThreadContext` and
`SetThreadContext` work in 32-bit programs, on the calling thread and on every
other 32-bit thread, whether it runs, waits, holds a lock or is inside a call.
D1106's mechanism is kept whole: one signal, one `ParkState`, one request at a
time, and a thread is never stopped in host code. What is new is what a 32-bit
thread's registers are and how a change reaches them.

## The form of the context

Inside minwine a context stays the x64 `CONTEXT`. **Its flags word says which
architecture it holds**: with minwine's private mark (`Context::X86`: bit
0x00800000 together with `CONTEXT_i386`, 0x10000), the low halves of `Rip`, `Rsp`, `Rbp`, `Rax`... are EIP, ESP,
EBP, EAX..., and the FXSAVE area holds the x87 and the SSE state. The parts are
the x86 ones, which are not the x64 ones: EBP belongs to `CONTEXT_CONTROL`,
the x87 state is `CONTEXT_FLOATING_POINT`, and MXCSR and the XMM registers are
`CONTEXT_EXTENDED_REGISTERS`. The mark is put on and taken off where the two
forms are converted, so no program sees it. It counts only without
`CONTEXT_AMD64`, which the conversion takes off: a 64-bit program that passes
every bit still selects the x64 parts, and an x86 flags word it passes by
mistake still selects nothing. Only `Context::copy_parts` knows this, so the NT
layer and the parking code have one path for both. The 32-bit `CONTEXT` (0x2CC
bytes, 4-byte alignment) is read and written at the edge, in
`nt-abi/src/wow64/context.rs`, and the conversions are in
`nt-types/src/abi/context32.rs`.

- The caller's structure may be at any alignment (inferred, probe
  `m11_wow64_context_probe`).
- A get writes the parts asked for and nothing else. The caller's
  `ExtendedRegisters` need to be there only when they are asked for.
- With `CONTEXT_FLOATING_POINT` and `CONTEXT_EXTENDED_REGISTERS` both set, the
  x87 state comes from `FloatSave`, and MXCSR and XMM from
  `ExtendedRegisters` (inferred: the documentation does not say which wins).
- Flags without `CONTEXT_i386` name no part: the call succeeds and copies
  nothing (inferred, probe `m11_wow64_context_probe`).
- Debug registers read as 0. Setting them to 0 succeeds and does nothing;
  another value is `STATUS_NOT_SUPPORTED`, as D78 and D1106 have it for 64-bit
  threads. Nothing is half set then.

## Every state a 32-bit thread can be in

"At once" means before the thread runs its next 32-bit instruction.

| State | Where the thread is | Registers reported | A changed context takes effect |
|---|---|---|---|
| 1. 32-bit code | CS 0x23 in the guest range | all, from the signal frame: general registers, EFLAGS, x87, SSE; FS as 0x53 | at once: it is written into the signal frame, and the return from the handler loads it |
| 2. The 32-bit half of the gate | CS 0x23, on the transition page, the far jump not yet run | as 1: the call has not begun | at once. A changed EIP means that the call is never made |
| 3. The gate's 64-bit half, going in | CS 0x33 on the transition page, or `minwine_wow64_gate` before `IN_HOST` is set | none: the request is asked again until the thread is in 4 or 1 (at most a few instructions) | not yet |
| 4. A host call | `IN_HOST`, below `gate_entry` | from the gate frame: EIP the return address of the call, ESP above it, EBX, EBP, ESI, EDI; EAX, ECX, EDX 0; EFLAGS 0x202; x87 and MXCSR as at the call; XMM0 to 5 zero, XMM6 and 7 as at the call; `CONTEXT_SERVICE_ACTIVE` | once, as the call leaves: it waits in the `ParkState`, tied to that call's gate frame |
| 5. The gate going out | `IN_HOST` clear, before the `retfq` or the `iretq` | none: asked again, as 3 | not yet; served in 1 a few instructions later |
| 6. A blocked wait | as 4 | as 4 | as 4. The change does not cut the wait short (D1106): the thread continues at the new EIP when the wait ends |
| 7. A fault handler | `on_fault`, the park signal is masked | none until the handler returns; then the first instruction of `KiUserExceptionDispatcher`, as 1 | at once, there |
| 8. Exception dispatch and `NtContinue` | 32-bit code of ntdll | as 1. The interrupted registers are in the `CONTEXT` on the stack, as on Windows | at once, for the dispatcher; the `CONTEXT` on the stack is not touched |
| 9. A callback from the host (window procedure, DLL entry point, APC) | 32-bit code above an outer host call | as 1, or as 4 for a call the callback makes: always the innermost guest code | as 1 or 4. A change that waits for an outer call stays with that call's frame |
| 10. Before the first instruction | created suspended, or not yet through its start gate | the start context, which the NT layer holds (D1191) | once, when the thread starts |
| 11. `DLL_THREAD_ATTACH` at the start | 32-bit code, or host code between two entry points | 32-bit code: as 1. Host code: the start context | as 1; or once, when the thread starts |
| 12. Its exit | the exit path of the host | `STATUS_UNSUCCESSFUL`, as D1106 | never |
| 13. One of ntdll's own spin locks | `no_stop` in the TEB32 not 0 | as 1, at once | put off until the count is 0, then as 1 or 4; also when the thread is in a host call, asleep on such a lock |
| 14. A direct Vulkan call | host code entered without the gate | put off to the end of the call (D1106, D1155) | as 1, after the call |

A thread suspended for the 32-bit code of 1 stays in the signal handler; one
suspended for 4 finishes its call, writes its results, and stops before it
leaves. That is D1106's order, unchanged: a call's results are never lost.

### Why a change takes effect exactly once

- In 32-bit code the change and the reply are one step of the handler.
- In a call the change is in the `ParkState` with the address of the gate
  frame it belongs to. The thread takes it out as it leaves that call, after
  its results are written (the thunk's write-backs run before the leave), and
  no other place reads it. A second change before that is merged into it, part
  by part. A get before that reports the change.
- The thread leaves in the ordinary way first: `IN_HOST` is cleared and the
  requests are read again. Only when none has come does it take the change
  out. From there on it is in state 5, where nothing is served; what comes
  next is served in 32-bit code, from the registers the change put there.
- A call left with a changed context does not return through its gate. The
  registers are loaded by one `iretq`, which takes CS, SS, EIP, ESP and EFLAGS
  together. The rest of the stack of the host is dropped like D1106 does.
- EAX is the call's result unless the change gives `CONTEXT_INTEGER`.

### Two rules D1106 lacked, for both architectures

- **A change waits while `no_stop` counts, in a host call too.** A thread that
  sleeps in the host for one of ntdll's spin locks would otherwise go on at
  the new address with the count still up, and no later suspension of it
  would ever hold.
- **A change of EIP or ESP that leaves a call sets `no_stop` and `no_kill` to
  0.** `no_kill` marks a thread in an address wait, which hands an unused
  wake-up on before it ends. Nothing says that the thread ever comes back to
  the code that takes the mark off, and `TerminateThread` would wait for that.
  It may come back, though, as when the new code ends in a jump to the old
  address: D1218 has what keeps that right.

### What differs from the 64-bit path

- The loader. x64 raises a signal frame's `sigreturn`; for 32-bit code the
  gate's own way out (`iretq` with the thread's FS selector) is used, so
  there is one way in which FS and the host's FS base are switched.
- The transition page lies in the guest range, and its second half is 64-bit
  code. The handler looks at CS as well as at RIP. The same holds for the
  single-step trap: a gate call by 32-bit code with TF set steps as one
  instruction (D982), through a twin of the gate that puts TF back on its way
  out. A trap in the 64-bit half never reaches the program.
- EFLAGS and the selectors a program sets are cut to what 32-bit code may
  have: status flags, TF, DF, AC, ID; CS 0x23; SS, DS, ES and GS 0x2B; FS
  0x53. They are cut as they are set, so a get before the thread runs shows
  them so.

## x87 state

`FloatSave` is the FNSAVE form: a tag word of two bits a register, where
FXSAVE has one. It is worked out from the registers' contents (valid, zero,
special, empty). The frame an exception builds had 0xFFFFFFFF there, so a
handler that read the x87 state saw eight empty registers; it now has the
true tags. Its `ExtendedRegisters` no longer show XMM8 to XMM15, which 32-bit
code does not have. `NtContinue` loads `FloatSave` and `ExtendedRegisters` when the
context has them, so a handler may change either.

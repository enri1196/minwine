# D1192. M11 WoW64: extended contexts, the instrumentation callback, and the result of a call a changed thread is in (amends D83, D990, D1106, D1154, D1190)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** D1251, D1253, D1431
- **Superseded by:** —

The extended-context functions of ntdll and kernelbase work in 32-bit programs
on the x86 `CONTEXT`, for x87 and SSE state as D83 has it for 64-bit ones. A
process instrumentation callback of a 32-bit program is entered as 32-bit
code. And a thread whose registers are written back while it is in a call keeps
that call's result, in 32-bit and in 64-bit programs.

## Extended contexts for x86

| | 64-bit | 32-bit |
|---|---|---|
| `CONTEXT` | 0x4D0 bytes, 16-byte aligned | 0x2CC bytes, 4-byte aligned |
| `CONTEXT_EX` behind it | 0x20 | 0x18: it ends at `XState` (inferred) |
| slack to align | 7 | 3 (inferred) |
| length `InitializeContext` asks for | 0x4F7 | 0x2E7 (inferred) |
| the flag every context has | `CONTEXT_AMD64` | `CONTEXT_i386`; without it `ERROR_INVALID_PARAMETER` |
| x87 and SSE state | `FltSave`, selected by `CONTEXT_FLOATING_POINT` | `ExtendedRegisters`, selected by `CONTEXT_EXTENDED_REGISTERS` |

- `LocateXStateFeature` gives feature 0 (x87) as the first 0xA0 bytes of
  `ExtendedRegisters` and feature 1 (SSE) as the 128 bytes of XMM0 to XMM7 at
  0xA0 [inferred]. x64 gives the same places of `FltSave`, with 256 bytes.
- `GetXStateFeaturesMask` is 3 for a context with
  `CONTEXT_EXTENDED_REGISTERS`, else 0; `SetXStateFeaturesMask` sets the flag
  [inferred].
- `CONTEXT_XSTATE` stays `ERROR_NOT_SUPPORTED` (D83). A program that asks
  `GetEnabledXStateFeatures` first is told that there is no AVX state.
- `EnableProcessOptionalXStateFeatures` is in the 32-bit DLL too; D1154 left it
  out.
- `RtlInitializeContext` is not in the 32-bit ntdll. It is undocumented there
  and nothing we know of calls it. `GetProcAddress` returns NULL and a static
  import gets the logging thunk.

## The instrumentation callback

Everything about the 32-bit form is inferred: Microsoft documents none of it,
and public write-ups cover the x64 one.

- **Setting it.** The information is the 4-byte address, or the 12 bytes
  `{Version, Reserved, Callback}`, where `Version` is 1, as write-ups give it
  for x86; 0 is taken too, and another is `STATUS_INVALID_PARAMETER`. The x64
  lengths 8 and 16 are `STATUS_INFO_LENGTH_MISMATCH`, memory that cannot be
  read is `STATUS_ACCESS_VIOLATION`.
- **Entering it.** On return from an ntdll stub: CS 0x23, EAX the status, ECX
  the address to go on at, EDX the callback's address, ESP as at the stub's
  `ret`. The callback ends with `jmp ecx`. ECX and EDX are lost in any system
  call, so a callback that keeps the other registers is safe.
- 32-bit code has no raw `syscall` here, so D990's second kind of return does
  not exist. A thread that leaves a call with changed registers (D1190) does
  not go through the callback, as in D990's list of returns not covered.

## The result of a call in progress

D1106 honours every register of a change made while the thread is in a call,
the volatile ones too, and D1190 said the same of EAX. `GetThreadContext`
reports 0 for EAX (RAX) there, since the call has no result yet. So a program
that stops a thread, reads `CONTEXT_FULL`, and writes the same registers back
turned the result of the call into 0: a wait that timed out, or a failed read,
looked like a success. Garbage collectors, samplers and injectors do exactly
this. `m11_wow64_xstate` found it: 3000 stops of a thread that closes a bad
handle gave 3000 wrong results.

**The result of the call stays in EAX (RAX) when the thread goes on where the
call returns to.** A change that also moves EIP (RIP) is honoured whole: the
code there is not the caller and has no use for the result.

- Windows is believed to keep the service's result in both cases, and to lose
  the other volatile registers too [inferred: write-ups on thread hijacking say
  that volatile registers set on a thread in a system call do not arrive]. A
  program that runs on Windows cannot depend on their loss, so honouring them
  is harmless.
- `GetThreadContext` between the change and the end of the call shows the EAX
  that was set, as before.
- `m11_wow64_context_probe` asks Windows for this.

## Checks

`m11_wow64_xstate` (self-checking, no golden: rules marked `(rule)` are
inferred), `sys::park::tests::host_code_runs_on_and_stops_as_it_leaves`,
`sys::wow64::park_tests::a_call_reports_its_registers_and_leaves_with_the_changed_ones`,
`nt_abi::wow64::tests::a_32_bit_instrumentation_callback_has_its_own_forms`.

# D1253. M11 WoW64: the x86 CONTEXT_EX and the forms of the instrumentation callback (amends D1192)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Two inferred parts of D1192 were wrong, by native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`).

## Extended contexts

| | D1192, inferred | Windows |
|---|---|---|
| `CONTEXT_EX` behind an x86 `CONTEXT` | 0x18 bytes | 0x20 |
| length `InitializeContext` asks for | 0x2E7 | 0x2EF |
| `All` | the `CONTEXT`, 0x2CC | the `CONTEXT` and the `CONTEXT_EX`, 0x2EC |
| `Legacy` | 0x2CC | 0xCC, and 0x2CC with `CONTEXT_EXTENDED_REGISTERS` |
| `XState` without that state | offset 0x18 | offset 33, length 0 |

The slack of 3, the places and sizes of the features 0 and 1, the masks and
error 87 without `CONTEXT_i386` are as D1192 has them. What `All` covers in a
64-bit context was not asked and stays.

Three things Windows does are left out:

- `CONTEXT_XSTATE` stays `ERROR_NOT_SUPPORTED`, since minwine has no AVX state
  (D83).
- Windows takes `CONTEXT_AMD64` flags in 32-bit `InitializeContext` and lays out
  an x64 context (0x4FF bytes). minwine refuses. Nothing known asks for it.
- The 32-bit ntdll exports `RtlInitializeContext`; minwine's does not (D1192).

## Setting the callback from 32-bit code

**The first 4 bytes of the information are the callback's address, whatever the
length is.** D1192 also took `{Version, Reserved, Callback}`, as write-ups give
it. On Windows every length from 4 on is accepted, 0 is
`STATUS_INFO_LENGTH_MISMATCH`, and:

- `{0, 0, address}` succeeds and no callback runs: the first word, 0, clears it.
- `{1, 0, address}` with 12 and with 16 bytes ends the process with an access
  violation: consistent with a callback at address 1 (inferred).
- The address alone, 4 bytes, ends it with a stack overflow: the callback is
  entered, and the probe's went on at ECX, which is not the return address.

So a 4-byte address does set a callback. Lengths 1 to 3 are refused like 0
(inferred).

**How a callback is entered stays minwine's own (ECX the address to go on at,
EDX its own), and is not Windows' convention**, by the stack overflow above.
What Windows passes is not known. The probe's sections `icb`, `icb-regs`,
`icb-go-ecx` and `icb-go-teb` print it in the next run, each in a process of its
own. Until then a 32-bit program that sets a callback of its own may fail;
none is known.

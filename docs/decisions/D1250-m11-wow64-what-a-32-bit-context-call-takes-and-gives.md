# D1250. M11 WoW64: what a 32-bit context call takes and gives (amends D1190, D1191, D1219)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1656
- **Superseded by:** —

`NtGetContextThread` and `NtSetContextThread` from 32-bit code take the flags
word, the alignment and the EFLAGS that Windows takes, and give what it gives.
All of it is what `m11_wow64_context_probe` printed in native run 51756426351 (Windows Server 2025, `docs/m11-evidence/wow64-games/run-51756426351/`),
unless marked as inferred.

| what | rule | minwine before |
|---|---|---|
| the structure's address | a multiple of 4, else `STATUS_DATATYPE_MISALIGNMENT`; NULL is `STATUS_ACCESS_VIOLATION` | any alignment (D1190, inferred) |
| `ContextFlags` without `CONTEXT_i386` | the parts are given, and the flag is in the answer | nothing was selected |
| bits that name no part (`CONTEXT_AMD64`, 0x80, 0x800000, 0x80000000) | dropped from the answer | left in it |
| `CONTEXT_XSTATE`'s bit 0x40 | `STATUS_INVALID_PARAMETER` (error 87) | ignored |
| the upper halves of `FloatSave`'s control, status, tag and data selector | 0 | 0xFFFF, as FNSAVE stores them |
| `MXCSR_MASK` in a start context | 0xFFFF | 0 |
| EFLAGS in a set | status flags, DF, RF and ID stay, IF is set, AC, NT and IOPL are cut; bit 1 reads 0 until the thread runs | AC stayed, RF was cut, bit 1 read 1 |
| a set on a thread that has ended | `STATUS_THREAD_IS_TERMINATING` | `STATUS_UNSUCCESSFUL`, which stays the get's answer |

TF stays too; the probe left it out of its question (inferred, as before). The
XSTATE refusal holds for the plain structure, which has no room for that state;
no form with room is offered (D83). The set of an ended 64-bit thread was not
asked: it keeps the get's status, and `m11_wow64_context_probe64` now asks.

## Confirmed

- D1191's registers: `RtlUserThreadStart` in EIP, the routine in EAX, its
  argument in EBX, 0 in EBP, ECX, EDX, ESI and EDI, EFLAGS 0x202, control word
  0x27F and MXCSR 0x1F80. `Wow64GetThreadContext` on a 64-bit thread is error 87.
- D1219: NT set by the program is there after a system call, and a get in the
  call reports it.

## Not changed

- **ESP at the start.** The run had 124 and 520 bytes below `StackBase` in two
  programs. minwine keeps D1191's 16. The variation is taken for the usual
  randomised stack start (inferred); no program can depend on a value.
- **Debug registers** can be set on Windows, addresses of the kernel included.
  minwine refuses a nonzero one (D78).
- **Selectors set on a thread in a call** read back uncut on Windows (CS 0x10,
  the others 0), and the thread ends as usual. minwine shows the cut ones. The
  probe did not let such a thread go on, so what it would run with is not known.
- **In a call** Windows reports the stub's own registers: EIP 12 bytes into
  it, the program's ESI, EBP and EFLAGS, what is left in EAX. minwine's stubs
  for waits are longer code, so EIP, ESI and EBP differ there, and EAX reads 0
  (D1190).
- **Another 32-bit process's thread** can be read and set on Windows with the
  `Wow64` functions. minwine's reach ends at the process (D278).

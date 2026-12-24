# D1134. M11: a process says whether another one is 32-bit, and 32-bit GetWriteWatch (amends D1110, D1114)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `NtQueryInformationProcess(ProcessWow64Information)` is answered by the NT layer for every process handle, for 64-bit and for 32-bit callers. It gives the process's PEB32, and 0 for a 64-bit process. kernelbase's `IsWow64Process` and `IsWow64Process2` ask it in both widths. Until now 64-bit code always heard "no", and 32-bit code heard "no" of every process but itself (D1110, D1114).

**Where the answer is.** Each member record of the family arena (D272) had an unused word at offset 36. It now holds the member's PEB32:
- a reservation clears it;
- the creator of a PE32 child writes 1 (`WOW64_STARTING`) with the reservation, because `CreateProcess` returns before the child has built its process blocks, and a caller may ask at once;
- the child writes its PEB32 when that is built.

A caller that reads the class itself in that short time gets 1: not 0, so the process counts as 32-bit, and not a valid address, so a read through it fails. Windows has the PEB32 by then. The arena's version stays 8, because the word was always 0 before, which reads as "64-bit".

**`GetWriteWatch` from 32-bit code.** `NtGetWriteWatch` had no thunk (D1114), so the 32-bit function failed. Its address array can be as long as the caller likes, so it is not copied through the thunk area. The thunk marks its address as an x86 one, as it does an `IO_STATUS_BLOCK32`'s (D1117), and the handler writes 4-byte addresses there.

**Checks.** Unit tests in nt-layer (`wow64_information_is_the_peb32_or_zero`, `members_that_are_32_bit_say_so`), nt-abi and the runtime (`a_32_bit_array_gets_4_byte_addresses`). In case `m11_environment_width`, a 64-bit program, its 32-bit child and that one's 64-bit child each ask about themselves and about the next one while it is still suspended. Cases `m11_process_calls` and `m11_wow64_process_calls` check `GetWriteWatch`.

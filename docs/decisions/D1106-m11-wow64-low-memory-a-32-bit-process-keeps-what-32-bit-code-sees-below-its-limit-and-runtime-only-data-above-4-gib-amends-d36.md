# D1106. M11 WoW64 low memory: a 32-bit process keeps what 32-bit code sees below its limit, and runtime-only data above 4 GiB (amends D36)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1110
- **Superseded by:** —

**Decision.** This is item 1 of D876. It changes the address space only in a process whose exe is i386. In such a process, everything 32-bit code can see or is handed is placed below the process's 32-bit limit. Runtime data that 32-bit code never sees is placed from 4 GiB up. Processes whose exe is x86-64 keep D36's placement unchanged. The user chose this on 2026-12-16 from three options; the other two are under "Rules out".

**The 32-bit limit.**
- It is `0x7FFE_FFFF` for an exe without `IMAGE_FILE_LARGE_ADDRESS_AWARE`, and `0xFFFE_FFFF` with it. These are the values Windows' WoW64 is documented to give. The native probe of Phase 3 (`m11_wow64_probe`) must confirm both. If it shows other values, a new entry amends this one.
- Below the limit go:
  - the exe and every 32-bit DLL;
  - the 32-bit stacks;
  - the heaps;
  - the TEB32 and PEB32;
  - the process parameters and the environment block;
  - the 32-bit `PEB_LDR_DATA` and its entries;
  - the activation-context data the PEB points at;
  - the fail-closed thunks that 32-bit imports bind to;
  - every buffer that is returned to 32-bit code.
- A thread's TEB32 sits at its TEB64 plus `0x2000`, in one block below the limit, as in Windows' layout (`TEB32.WowTebOffset`). The probe checks the offset.

**Runtime-only data.** A reservation that 32-bit code never sees or receives is placed from `0x1_0000_0000` up, through the VA manager's ranged placement (`Vm::reserve_in`). D36's first fit from the bottom of the range still applies inside each window. This amends D36's "without an address, placement is first fit from the bottom of the range" for i386 processes. Two examples are the TEB64 half of a thread's block, if it is ever split, and runtime bookkeeping kept in the guest range.

**Calls from 32-bit code.**
- A call from 32-bit code that places memory gets an implicit upper bound: the process's 32-bit limit. That covers `NtAllocateVirtualMemory`, `NtAllocateVirtualMemoryEx` and `NtMapViewOfSection`, and anything else that chooses an address. The bound is combined with the call's own zero-bits or address requirement, and the tighter of the two wins. So a 32-bit caller never receives an address above its limit. An explicit base above the limit is refused with the status the native probe shows.
- Any other result that carries an address too large for a 32-bit field gets the status the native probe shows. The exact rule for each such call is recorded when the call is converted (Decision B), not guessed here.

**Fixed pages.**
- `KUSER_SHARED_DATA` (`0x7FFE_0000`) and the fast-sync arena (`0x7FF0_0000`, `0xA_0000` bytes) keep their addresses. Both are below 2 GiB, so 32-bit code sees them where Windows puts them. The arena's contents are not changed by this entry.
- The gate page (`0x7FFD_0000`) stays, but 32-bit code does not call through it, because its entry word is a 64-bit address.
- A new fixed **transition page** goes below 2 GiB and outside the fast-sync arena, for example at `0x7FFC_0000`. The runtime writes and maps it, read and execute, before 32-bit code runs. It holds the stubs that switch between 32-bit and 64-bit code, because a far jump from 32-bit code can only reach a 64-bit target below 4 GiB. Its exact address and contents are Decision B's, written into `docs/abi.md` once Decisions A to C are recorded (D876).

**64-bit DLLs.** A process whose exe is i386 loads no 64-bit guest DLLs: neither our 64-bit ntdll nor any other DLL at the `0x3FF8_…` bases. This holds if Decision B's thunks do not need them. If Decision B chooses thunks that run as 64-bit guest code, the entry recording B amends this paragraph. Windows maps its 64-bit ntdll and the wow64 DLLs in such a process. A program can observe that only through 64-bit queries. None of the target programs is known to look, so minwine does not map them.

**Why.**
- **No change for 64-bit processes.** Every existing 64-bit process, conformance golden and benchmark keeps D36's placement.
- **Low memory is kept for 32-bit code.** Runtime-only data above 4 GiB uses none of the 2 or 4 GiB a 32-bit program has.
- **The tools exist.** The VA manager already supports ranged placement (`reserve_in`, `zero_bits_limit`, `local::allocate_ex`). Host mappings are top-down from near the top of the address space, so they do not compete for low memory.

**Rules out.**
- **Top-down placement of 64-bit allocations in every process.** It was offered and not chosen: it changes addresses existing 64-bit programs see, and Windows places them bottom-up.
- **Reserving the low 4 GiB at process start.** It was offered and not chosen, because it would go against D26 ("nothing reserved up front"). It can come back as an amending entry if a host library that maps below 4 GiB (`MAP_32BIT`) is ever found competing with 32-bit code.
- Returning an address above the limit to 32-bit code, truncated or otherwise.

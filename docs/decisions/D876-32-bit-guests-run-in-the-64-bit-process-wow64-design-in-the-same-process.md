# D876. 32-bit guests run in the same process as the 64-bit runtime (WoW64 design)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** 32-bit guest code runs inside the same process as the 64-bit runtime, as Windows' WoW64 does. Its calls reach the 64-bit NT layer through thunks, and it shares the process's handle table and guest memory. A 32-bit program launched directly by `minwine run` is loaded into this process. A 32-bit application child, started by `CreateProcess`, is its own minwine process, as every child is (D278). The user chose this design on 2026-12-14, when asked to choose between it and a separate 32-bit process per program.

**Why.**
- **No isolation to buy.** minwine is not a sandbox (D89). A separate process would add IPC on every call and no security boundary.
- **Handles stay one table.** Handles are integers into one handle table (CLAUDE.md, invariant 3). In one process a 32-bit call uses the same table as a 64-bit one. Separate processes would turn each handle operation into IPC or force a shared table.
- **The Windows model.** WoW64 runs both kinds of code in one process, through thunks. This is design reference only; no Wine code is read for it (D1).
- **Children are already separate.** The one case that wants a second process, a 32-bit child, is already a separate minwine process under D278, so it needs no new mechanism.

**What the design requires, to be recorded before any code.** This entry settles the shape of the design. It does not settle the details. Each of these needs its own decision entry, recorded and approved before the code that depends on it:

1. **Low memory.** A 32-bit image, its heap and its stacks must fit below 4 GiB, and the 64-bit allocator must stay out of that range. The fixed addresses in `docs/abi.md` that a 32-bit program can see need a 32-bit view: `KUSER_SHARED_DATA` at `0x7FFE_0000` and the gate page at `0x7FFD_0000`. Most other fixed bases sit above 4 GiB (`0x3FF8_…`), so they do not conflict. The exact reserved ranges and the 32-bit view of the two pages are open.
2. **Mode switch and thunks.** How 32-bit code enters the 64-bit NT layer, how 32-bit calling conventions (cdecl, stdcall, fastcall) map onto the 64-bit dispatch, and how arguments, results and callee-saved registers are converted. The gate ABI section of `docs/abi.md` is written when this is decided.
3. **32-bit guest DLLs.** The guest DLLs are built only for x86-64 today (83 of them in `target/guest/system32`). A 32-bit set, starting with ntdll, kernelbase, kernel32, ucrtbase and msvcrt, is built for i686 with llvm-mingw. Its size and its build are open. Its tiers and targets go into `api/scope.txt` when the work starts.

**Consequences.**
- No code is written for WoW64 until the entries for items 1 to 3 are recorded and approved.
- The first slice (D875) is the smallest 32-bit program that runs to its own exit under this design.
- If item 1 or item 2 proves unworkable in the same process, the fallback is a separate 32-bit process for the directly launched program. That needs a superseding entry, not an edit to this one.

**Rules out.**
- Running any 32-bit program under minwine before items 1 to 3 are recorded.
- A separate 32-bit process for the directly launched program, unless the fallback above is recorded.
- Copying any Wine WoW64 code (D1).

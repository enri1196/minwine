# D1354. M11: imm32 is typed, and gives one whole composition string

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** imm32.dll is converted as rpcrt4 was (D1353): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. The user approved the conversion on 2026-12-27. The input contexts are still the host's (D410, D417), and the rules of the native probe are unchanged.

**Types.** An `HImc` is an input context, and what can be done with one are its methods: `ctx.lock()`, `ctx.associate(window, mode)`, `ctx.string(index)`. An `Hkl` is a keyboard layout. A host operation gives a `Result` with the Win32 error, where it gave a pair of numbers. The answers of `SendMessageW` are of the program's width, as D1345 asks.

**No lock of its own.** imm32 has no state. The host keeps the contexts and writes `ImmLockIMC`'s block under the one lock that also gives the block up, so it never writes to one that was freed. This was checked in the code of the runtime and nt-layer, and nothing changed there.

**What programs see.**
- A 32-bit program could not set or get the composition font with a `LOGFONTW` above 2 GB: the address was widened with a sign, and the call failed with `ERROR_NOACCESS`. The exports named the two font pointers as handles are named.
- `ImmGetCompositionStringA` asked the host for the size and then for the string, and answered with the first size. If the composition changed between the two, the string was cut off or had NULs at its end that are not part of it. It gives one whole string now.
- Out of memory, `ImmGetCompositionStringA` sets `ERROR_NOT_ENOUGH_MEMORY`. It left 0.

**What it rules out.** No export takes an address as an `SPtr`, which is for handles. No answer is put together from two host operations without a check that they belong together.

**Checks.** Cases `m11_imm` and `m11_wow64_imm` have 33 checks. With the old DLL five fail in the 32-bit program, all of them for the font. With the new one all pass. The string that changes was tested with a throwaway host whose composition differs at each question: the old DLL gave two bytes of nine, and eight bytes for a string of three; the new one gave the string each time. No case does that, because a program cannot start a composition without an input method. The lack of memory was not tested. There is no run on Windows yet. A throwaway program called every export with good, missing, destroyed and wrong arguments: 3371 lines of results in both widths, the same from the old and the new DLLs.

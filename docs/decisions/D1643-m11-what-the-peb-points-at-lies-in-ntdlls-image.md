# D1643. M11: what the PEB points at lies in ntdll's image

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** `PEB.Ldr`, `PEB.FastPebLock`, `PEB.TlsBitmap`, `PEB.TlsExpansionBitmap` and
`PEB.LoaderLock` point at variables of ntdll's own, in 64-bit and 32-bit processes. The two locks
and the two bitmaps were blocks of the process heap, and the `PEB_LDR_DATA` was in a region of the
loader's.

**Why.** On Windows the five are variables of ntdll (`PebLdr`, `FastPebLock`, `TlsBitMap`,
`TlsExpansionBitMap`, `LdrpLoaderLock`: known from its public symbols, not from a native run of
ours). So a program can take one of these addresses, which every process has in its PEB, and search
down from it, 64 KB at a time, for the header of ntdll. In minwine that search left the heap,
crossed other blocks and ended at memory that is reserved and not committed.

**What was seen.** Crimson Desert ended with such a read. In its registers was an address with the
offset that `FastPebLock` had in the process heap, and the address it read was the guard page of the
main thread's raw-syscall stack (D977). Both places come from a program of ours with the same
imports and stack size, not from the game's process, so that the search started at `FastPebLock` is
inferred.

**How.** `guest_common::ptr::OwnData` is a variable of a DLL whose address the program gets. ntdll's
private data export `minwine_ldr_data` is the `PEB_LDR_DATA`: the runtime moves the list heads there
when ntdll is loaded, before guest code runs. The modules' entries stay in the loader's region, as
Windows has them in a heap. The process heap has three blocks less at the start.

**The other pointers of the PEB and the TEB.** None that minwine sets lies where a Windows program
would look for a module: the process parameters, the activation contexts, the TLS and FLS blocks and
the stacks are memory of their own on both. These are set on Windows and NULL in minwine (known from
its public symbols; only `ApiSetMap` from a native run, `peb-api-set-map`): `Mutant`,
`KernelCallbackTable` (user32's), `ApiSetMap`, the shared and the code page tables, `ProcessHeaps`
with its counts (ntdll's), `GdiSharedHandleTable`, and in each module's entry the load graph and the
hash links' heads (ntdll's). They stay as they are until a program needs one.

Cases `m11_peb_ntdll` and `m11_wow64_peb_ntdll`.

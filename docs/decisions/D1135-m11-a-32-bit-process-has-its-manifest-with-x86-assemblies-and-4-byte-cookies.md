# D1135. M11: a 32-bit process has its manifest, with x86 assemblies and 4-byte cookies (amends D314, D315, D316)

- **Status:** active
- **Recorded:** 2026-12-24
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The manifest of a 32-bit program works as that of a 64-bit one (D314 to D316). Three things kept it from doing so:

- **The PEB.** The runtime named the compiled contexts in the PEB64 alone, so 32-bit ntdll and kernelbase saw none: no UTF-8 code page, no Windows 10 version answer, no Common Controls 6. The PEB32 now names the same two blobs (`ActivationContextData` at 0x1F8, `SystemDefaultActivationContextData` at 0x200).
- **The architecture.** The built-in store had amd64 assemblies only. A 32-bit program whose manifest asks for Common Controls 6 with `processorArchitecture="x86"`, the line Visual Studio writes, was refused with error 14001. The store now has 6.0 and 5.82 for x86 as well, in files whose names start with `x86_`. A process finds the assemblies of its own architecture, by that name or by `*`, and not the other's. Their files are in `C:\Windows\System32`, which is SysWOW64 to a 32-bit process. The system default context of a 32-bit process is the x86 5.82 one.
- **The cookie.** `ActivateActCtx`'s cookie is a `ULONG_PTR`, and the upper half with the stack's id was cut off in 32-bit code. `DeactivateActCtx` then knew no cookie and raised `STATUS_INVALID_PARAMETER`, in every program that activates a context. In 32-bit code a cookie is now `0x10000000`, 12 bits of the stack's id from bit 16, and 16 bits of the sequence.

Two smaller ones: `INVALID_HANDLE_VALUE` as a context handle is `0xFFFFFFFF` in 32-bit code, and the smallest `ACTCTX_SECTION_KEYED_DATA` accepted there is 0x24 bytes.

**What is inferred.** The layout of the 32-bit cookie and the two PEB32 rules have no native run of their own. The marker in the top four bits and the sequence in the low half are those of the 64-bit cookie (native run r2 of D315). A program only gives a cookie back.

**Ruled out for now.** A 64-bit program that asks for an x86 assembly through `CreateActCtx`, or a 32-bit one that asks for an amd64 one, finds none.

**How it was found.** Master's case `m10_box_text_selfcheck` starts a copy of itself with a UTF-8 manifest; its 32-bit twin failed.

**Checks.** Case `m11_wow64_actctx` is `m9_actctx`, whose values come from native runs, in a 32-bit process. Case `m11_wow64_box_text_selfcheck` has the UTF-8 program. Unit tests in the manifest crate and the runtime cover both widths of the store (`a_process_finds_the_common_controls_of_its_width`).

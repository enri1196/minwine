# D1108. M11 WoW64 guest DLLs: the 32-bit set is the same crates built for i686, placed in SysWOW64 (amends D15)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1109
- **Superseded by:** —

**Decision.** This is item 3 of D876. The 32-bit guest DLLs are built from the same crates as the 64-bit ones, for a second target, `i686-pc-windows-gnu`, with llvm-mingw's i686 tools. Where a Windows layout differs between the two architectures, the code uses `cfg(target_pointer_width)` or a pointer-width type alias. The 32-bit DLLs live in a SysWOW64 folder beside System32. On 2026-12-16 the user chose this (C1) over separate i686 crates (C2).

**Toolchain (amends D15).**
- `rust-toolchain.toml` gains the `i686-pc-windows-gnu` target, and CI installs it. This is done in the first slice that builds a 32-bit DLL, with its row in `docs/dependencies.md` §1.
- The pinned llvm-mingw (20261006) already ships `i686-w64-mingw32-clang`, `-dlltool`, `-windres` and `-ld`. It was checked on 2026-12-16, by downloading the release CI uses into scratch space. No new pin is needed.

**What a test link showed.** A throwaway `no_std` cdylib was linked in scratch space for `i686-pc-windows-gnu`, with D16's empty `libgcc.a` and `libgcc_eh.a`:
- `___register_frame_info` and `___deregister_frame_info` were undefined. The target's `rsbegin.o` registers DWARF frames, so guest-common's `intrinsics.rs` provides both as no-ops in `global_asm!` (D11). Guest DLLs are built with `panic = "abort"` and never unwind with them.
- `memset` became an import of `api-ms-win-crt-string-l1-1-0.dll`. As on x64 (D11), guest-common provides i686 versions of its `global_asm!` intrinsics (`memcpy`, `memmove`, `memset`, `memcmp`, `bcmp`, `strlen`), so ntdll imports nothing.
- The i686 stack probe `__alloca` and the 64-bit division helpers (`___udivdi3` and the others) came from compiler_builtins and were not exported, so nothing is written for them.
- `stdcall` functions were exported undecorated (`Div64`, not `_Div64@16`), as Windows' 32-bit system DLLs export them.

So D16's empty archives carry over to i686 unchanged. An undefined symbol from libgcc still means a real libgcc dependency crept in.

**Exports.**
- Each DLL's `exports.def` serves both targets, with the undecorated names Windows' 32-bit DLLs export. Forwarders keep D12's `.drectve` form.
- An export that exists on one architecture only is marked in `exports.def` and in `api/status.txt`. The exact syntax is fixed in the slice that first needs it.
- The calling convention of each export follows its Windows declaration (`WINAPI` = `stdcall`, `cdecl` for the CRT and varargs). On x64 Rust treats both as the Windows x64 convention.
- `check-guest-binaries` checks both sets against their `.def` files, and `check-guest-unsafe` applies the same rules to both (CLAUDE.md, invariant 4).

**Layouts.**
- `nt-types` gives each Windows structure whose layout differs an explicit 32-bit type and a 64-bit type (D1107). The guest crates use an alias that names the native one.
- The `RawCall` and minwine's own host structures keep their `u64` fields on both targets. These are the structures that D1107 calls *same*.
- Guest code that turns a `u64` address into a pointer (guest-common's `ptr.rs`) is checked for i686 in the first slice. Every such address is below 4 GiB in a 32-bit process (D1106).
- Code that reads the TEB through `gs:` reads it through `fs:` on i686: `fs:[0x18]` is the TEB32's `Self`, and `fs:[0x30]` is the PEB32.

**Order of the set.** Each step's import lists are checked with `cargo xtask api-status --corpus` on the real 32-bit binaries, fetched to scratch space at test time (D874). The corpus tool reads PE32 through goblin.
1. ntdll, kernelbase and kernel32 (slice 1, D875).
2. ucrtbase, msvcrt and vcruntime140.
3. What the NSIS and Inno Setup stubs import (D874), expected to be user32, gdi32, advapi32, shell32, comctl32, ole32, oleaut32, version and shlwapi.
4. What Burn imports (D936). It is expected to include msi, crypt32, wintrust, cabinet and rpcrt4. Whether Burn loads a 32-bit `msi.dll` in its own process is verified before it is relied on. 32-bit custom-action DLLs (D931) are covered then too.

**Preferred bases.** The 32-bit DLLs' preferred bases are slots of `0x40_0000` (4 MiB) from `0x7000_0000` up, below the fast-sync arena (`0x7FF0_0000`) and the transition page (D1106). A DLL whose image is larger than one slot takes the next ones. If more slots are needed, they continue downward from `0x7000_0000`. The table goes in `docs/abi.md` once D1106 to D1108 are in force (D876). Every guest DLL stays relocatable. The range does not meet a 32-bit exe's usual base (`0x40_0000`) or the default DLL base (`0x1000_0000`).

**Folders.**
- `cargo xtask guest-dlls` builds the 32-bit set into `target/guest/syswow64`, beside `target/guest/system32`, with its own marker as the 64-bit set has.
- The prefix gets `drive_c/Windows/SysWOW64`.
- A 32-bit process loads its DLLs from the application's folder, then from `C:\Windows\SysWOW64`. File access from 32-bit code to `C:\Windows\System32` is redirected to SysWOW64 as Windows does, with the exempt folders and the `Sysnative` alias the native probe shows.
- The `--system32` overlay (D928) gets a SysWOW64 counterpart under the same rules.
- `Wow64DisableWow64FsRedirection` and registry redirection (`WOW6432Node`) are taken up when a target program needs them, each with its own entry if the probe leaves a choice.

**Test programs.** `cargo xtask guest-progs` gains an `// arch: x86` header. It builds the program with `i686-w64-mingw32-clang` and the i686 import libraries. Its absence means x64, as now. Conformance cases for 32-bit programs record their goldens under Wine's WoW64 through `cargo xtask oracle`. Where Wine differs from Windows, the case is self-checking (D49).

**Bookkeeping.**
- A function built from shared source has one line in `api/status.txt` covering both architectures.
- A separate x86 status is written only where the architectures differ.
- `api/scope.txt` tiers the 32-bit DLLs as their 64-bit twins are tiered, and the tier lines are added when the work on each DLL starts (D876).

**Why C1.** The DLLs implement the same API over the same ntdll exports, and most of their code has no pointer-width dependency. Sharing the crates keeps one implementation and one set of host tests, with one fix for both architectures. The places that differ (layouts, TEB access, intrinsics, the entry convention) are few, and the compiler finds each of them.

**Rules out.**
- Separate i686 crates (C2), which were offered and not chosen.
- Decorated (`_Name@N`) export names.
- 32-bit DLLs in `System32`.
- Linking a real libgcc for i686.

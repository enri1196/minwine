# D1129. M11 WoW64: the SysWOW64 build, its checks, and the import rules of a partly ported set (amends D1127)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1134, D1139, D1143, D1149, D1150, D1151, D1154, D1175
- **Superseded by:** —

**Decision.** `cargo xtask guest-dlls` also builds ntdll, kernelbase and kernel32 for `i686-pc-windows-gnu` and copies them to `target/guest/syswow64`. Five rules make a partly ported 32-bit set link only what it has, and `check-guest-binaries` checks the result:
- what each DLL's i686 build leaves out is computed from its source;
- imports go only to what is there;
- the import libraries carry stdcall decorations;
- the SDK import libraries cannot stand in for ours;
- every export of our own has the decoration Windows' SDK gives it.

This was decided autonomously while the user was away, under their instruction of 2026-12-16 to keep going until WoW64 slice 1 is finished. It is flagged for review in the pull request.

## What the i686 build of a crate leaves out

Under D1127 a module enters the i686 build only once it is ported. guest-build (`x86_absent`) works out, from the crate's source, the names the 32-bit DLL will not have:
- every `fn` and `.globl` label of a module the crate root declares right after `#[cfg(not(target_arch = "x86"))]`;
- every `fn` such a line marks on its own (**item-level gating**), past other attributes and comments;
- every `exports.def` name a gated module mentions that no ported module defines, which catches exports a macro defines (kernelbase's `local_family!(GlobalAlloc, …)`);
- every alias (`lstrcat = lstrcatA`, `DebugBreak = kb_DebugBreak`) of a name left out;
- less every `fn` of a module only the i686 build has (`#[cfg(target_arch = "x86")]`, ntdll's `wow64`).

The marker line may carry a trailing comment. Item-level gating is used where a ported module holds a few functions that need an unported one. Each such line says what is missing and where it lives:

```
#[cfg(not(target_arch = "x86"))] // needs kernelbase's OpenProcess (`create`), not yet in its i686 build (D1129)
```

## Imports go only to what is there

On i686, guest-build uses the imported DLL's left-out set in three places:
- **Import library.** The import library made from the DLL's `exports.def` leaves those names out. A Rust `imports!` call to one is then a link error, as an import missing from `exports.def` is on x64.
- **Import entries.** kernel32's import entries (`Name = k32_Name`, D860) of those names are dropped, both from `forwarders.s` and from `entries.s`. The 32-bit kernel32 then lacks those exports rather than jumping to an import that does not resolve.
- **Callers.** Where a ported function calls such an import, the function is gated item by item, as above. Slice 1 needed nine of these in kernel32's root module.

`check-guest-binaries` checks that every import of a SysWOW64 DLL is exported by the 32-bit DLL it names, and that only the SysWOW64 set is imported.

## Decorated import libraries, and the SDK's shadowed

rustc refers to an i686 `extern "system"` import as `__imp__Name@N`. An import library made from `exports.def` has only the undecorated `__imp__Name`, which lld binds only through `--enable-stdcall-fixup`.

The i686 target also always links `-luser32 -lkernel32`. Their SDK import libraries define `__imp__Name@N` exactly, so lld bound kernel32's own `imports!` calls to Windows' `KERNEL32.dll`, a self-import, instead of to our kernelbase. The new check found nine of these.

So on i686:
- **Decorated entries.** The import library also gets a `Name@N` entry for each function the importing crate's `imports!` blocks declare. N counts 8 for a `u64`, `i64` or `f64` parameter and 4 for any other.
- **Undecorated import names.** `llvm-dlltool -k` keeps the DLL's import name undecorated, as Windows' DLLs export it.
- **No stdcall fixup.** `--enable-stdcall-fixup` is not passed, so nothing binds by fixup.
- **SDK shadowed.** Empty `libkernel32.a` and `libuser32.a` in the build script's output directory, first on the search path, shadow the SDK's, like the empty libgcc archives of D16.

An `imports!` declaration whose parameter types disagree with the export would link and then pop the wrong number of bytes. The decoration check below catches that on the export side for every SDK function. A minwine-only import is not checked against its export yet.

## The stdcall check

For each export a SysWOW64 DLL defines itself (not a forwarder), the check compares:
- the decoration of its symbol in the image's COFF symbol table (`_Name@N`, or `_Name` for cdecl), which both debug and release builds keep (`strip = "debuginfo"`);
- with the decoration llvm-mingw's i686 import library gives `__imp__Name`.

The import library used is `lib<dll>.a`, and kernel32's for kernelbase, which has none of its own. An alias export without a symbol of its own (`ZwX = NtX`) takes the decoration of the symbol at its address. An import entry (`jmp [__imp__Name]`, starting `FF 25`) is skipped, because it pops nothing; the export it reaches is checked in its own DLL.

The check also verifies, for each DLL:
- it is PE32;
- its base is the 32-bit base (below);
- its imports follow its x64 import direction;
- its exports are a subset of `exports.def`, with the `.def`'s forwarders.

It prints how many `.def` names each DLL still lacks. At this decision: ntdll 302 of 701, kernelbase 141 of 954, kernel32 189 of 936.

## 32-bit bases

Each DLL's preferred base comes from its x64 base. The x64 bases are 16 MiB slots from `0x3FF8_0000_0000`. Slot k becomes:
- `0x7000_0000 + k × 4 MiB` while that stays below `0x7FC0_0000`, so up to slot 62;
- `0x7000_0000 − (k − 62) × 4 MiB` from slot 63 on, downward.

Every guest DLL is relocatable, so a 32-bit DLL larger than 4 MiB costs a relocation, not a failure. guest-build's `x86_image_base` and xtask's are the same rule, each with a test. xtask's test also checks that no two DLLs share a base.

## ntdll's `wow64` module

kernelbase's and kernel32's ported modules import eight ntdll functions whose modules are not ported (`process`, `misc`, `heap`, `strings`, `path`). An i686-only module `wow64` defines them until those modules are ported:
- **Same rule as x64, over the TEB32:**
  - `RtlNtStatusToDosError`;
  - `RtlGetThreadErrorMode` and `RtlSetThreadErrorMode`;
  - `RtlExitUserProcess`, which follows x64's order (terminate the other threads, `LdrShutdownProcess`, terminate the process). It skips x64's loader, PEB and heap locks: they guard against other threads, and a 32-bit process has only its first thread so far.
- **Visible failure.** `RtlAllocateHeap`, `RtlFreeHeap`, `RtlFreeUnicodeString` and `RtlDosPathNameToNtPathName_U_WithStatus` log `ntdll: … is not in the 32-bit ntdll yet (D1129)` and fail as their callers expect:
  - `RtlAllocateHeap` returns NULL, with the no-memory status and error;
  - `RtlFreeHeap` returns FALSE, except for NULL, which succeeds as on Windows;
  - `RtlDosPathNameToNtPathName_U_WithStatus` returns `STATUS_NOT_IMPLEMENTED`;
  - `RtlFreeUnicodeString` has nothing of ours to free and only logs.

  This is invariant 5's visible failure, not a success stub. Each is replaced by the real function when its module is ported.

`rtl` is again a dependency of ntdll on both targets: its `error` module builds for i686.

## Toolchain

`rust-toolchain.toml` adds the target `i686-pc-windows-gnu`, so `rustup toolchain install` in CI installs it. `docs/dependencies.md` has its row. CI clippies the three i686 crates with `-D warnings`.

The SysWOW64 folder has no D821 marker yet, so no release run or package takes it. The CLI does not install it into a prefix either. Both follow once a 32-bit program runs (D1126's later slices).

## Rules out

- Binding i686 imports by lld's stdcall fixup.
- Letting the SDK import libraries resolve any import of a guest DLL.
- A 32-bit export whose stack cleanup differs from the SDK's declaration.
- An import entry or an import that the imported DLL's i686 build cannot satisfy.
- Silent success from a function of the 32-bit ntdll that is not ported.

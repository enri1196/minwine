# D855. M11: the Visual C++ runtime key, and version resources at the redistributable's 14.52.37025.0 (amends D852)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D902
- **Superseded by:** —

minwine's registry seeds `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64`
as the Visual C++ v14 x64 redistributable's installer writes it, in both
registry views (the native key and
`SOFTWARE\Wow6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\X64`):
`Version` = `v14.52.37025.00` (REG_SZ), `Installed` = 1, `Major` = 14,
`Minor` = 52, `Bld` = 37025, `Rbld` = 0 (REG_DWORD). minwine's own
`msvcp140.dll`, `vcruntime140.dll` and `vcruntime140_1.dll` gain a
`VS_VERSIONINFO` resource with the same version, 14.52.37025.0, so the key
and the DLLs agree. The user made both calls on 2026-12-13: the key as the
installer writes it, its version from our DLLs' version resources, and,
as those had none, a real current redistributable's version rather than an
invented one.

## Context

Hogwarts Legacy's UE4 bootstrap reports the Visual C++ runtime missing
unless the key opens and its `Major.Minor.Bld.Rbld` is at least
14.24.28127.4 (D852, observed). D852 left the key to the user. Other
installers and launchers read the same key or the DLLs' file version to
decide whether to run `VC_redist.x64.exe`.

## The version and where it comes from

Microsoft Learn's "Latest Supported Visual C++ Redistributable Downloads"
gives no v14 version number and says to read the download's file version.
Its x64 permalink (`https://aka.ms/vc14/vc_redist.x64.exe`) served
`VC_redist.x64.exe` 14.52.37025.0 on 2026-12-13. It was unpacked, not run;
its bundle, its MSI packages and every x64 runtime DLL in them carry
14.52.37025.0. The hashes, the decoded Registry and Component table rows
and the method are in `docs/m11-evidence/vc-redist/observation.txt`.

The version is one constant, `nt_types::redist::VC_RUNTIME`. The seed
(`crates/registry`, `vc_runtime_entries`) and the guest DLLs' build scripts
(`guest_build::vc_runtime_version`, a `.rc` compiled with
`llvm-windres --no-preprocess`) both read it, so the two cannot drift.
Moving to a later redistributable is a change of that constant, with new
evidence filed.

## What is seeded, and how

- **Both views.** The MSI writes the key from two components:
  `C_x64_Runtime_Detection` (attributes 0x4, the 32-bit view, which on a
  64-bit Windows is `Wow6432Node`) and `C_x64_64bit_Runtime_Detection`
  (0x104, `msidbComponentAttributes64bit`, the native view). Both are
  seeded, so a reader with `KEY_WOW64_32KEY` finds it too.
- **Values in the Registry table's order**: `Version`, `Installed`,
  `Major`, `Minor`, `Bld`, `Rbld`. The order Windows Installer writes them
  in, and so a Windows machine's enumeration order, is inferred, not
  observed.
- **Not seeded:** `Runtimes\X86` (the x86 redistributable writes it; 32-bit
  guests are a non-goal) and the MSI's
  `SOFTWARE\Microsoft\DevDiv\VC\Servicing\14.0` keys (no target reads
  them).
- **Existing prefixes.** The seed level becomes 15. A store at a lower
  level gains the two keys when it next opens, and an existing key or value
  is never overwritten (the seed rule), so a program's own later write
  stays.
- **The DLLs' strings.** `FileVersion` and `ProductVersion` are
  14.52.37025.0; `CompanyName` and `ProductName` are "minwine" and
  `FileDescription` names minwine's library, not Microsoft's strings. The
  fixed fields follow Microsoft's DLLs (`FileFlagsMask` 0x3F, `FileOS` 0x4,
  `VOS__WINDOWS32`, `FileType` `VFT_DLL`, string table 040904B0).

## Consequences

- `GetFileVersionInfoW` of System32's `msvcp140.dll`, `vcruntime140.dll`
  and `vcruntime140_1.dll` answers 14.52.37025.0, and the key matches it.
  `tests/guest-progs/m11_xinput_redist.c` checks both views against the
  DLLs (case `m11_xinput_redist`, self-checking, D49).
- A program that ships an older redistributable and compares versions
  finds the runtime present and newer, and does not run its installer.
- A program that ships a newer `msvcp140.dll` beside its exe still loads
  its own copy (application directory first); the key keeps naming
  minwine's.

## Rules out

- Running or unpacking the user's `VC_redist.x64.exe` at run time; minwine's
  own runtime DLLs stay the system's (D444's item 2 still governs loading
  Microsoft's redistributable DLLs, which this does not do).
- A version without evidence, or a key that disagrees with the DLLs.
- Copying Microsoft's company, product or copyright strings into minwine's
  DLLs.

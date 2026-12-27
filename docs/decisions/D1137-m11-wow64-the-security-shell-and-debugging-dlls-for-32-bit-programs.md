# D1137. M11 WoW64: the security, shell and debugging DLLs for 32-bit programs

- **Status:** active
- **Recorded:** 2026-12-23
- **Milestone:** M11
- **Amended by:** D1193, D1442
- **Superseded by:** —

**Decision.** The 32-bit set grows from 16 to 29 DLLs: bcrypt, crypt32, wintrust, wininet, uxtheme, imm32, dwmapi, shlwapi, sensapi, msimg32, version and dbghelp, ported by D1134's rules, and a new `mpr.dll`, which both widths get. These are what the Notepad++ 8.9.9 and WinMerge 2.16.44 installers import beyond the first set. Decided while continuing the WoW64 work the user asked for on 2026-12-23, and flagged for review with it.

## The ports

- **One structure, two layouts.** The certificate, CNG, trust, input method, WinINet, Uniscribe and GDI+ structures in `nt-types` have both layouts, checked against the Windows SDK's headers with clang. `certs::layout` and the CNG blocks in `cng` compute their sizes and offsets from them.
- **CNG providers.** bcrypt calls providers through their function tables. An x86 callee pops its own arguments, so each call site passes exactly the documented count.
- **dbghelp on x86.** 32-bit code has no function tables. `StackWalk64` for `IMAGE_FILE_MACHINE_I386` follows the chain of saved EBPs, and a slot that cannot be read ends the walk. A function compiled without a frame pointer is skipped: minwine reads neither FPO data nor a PDB. `SymFunctionTableAccess64` returns NULL. `MiniDumpWriteDump` returns FALSE with `ERROR_NOT_SUPPORTED`, because its writer produces x64 streams only.

## mpr.dll

minwine redirects no drive and enumerates no network, so the five exports give their documented answers for that: `WNetGetConnectionW` is `ERROR_NOT_CONNECTED` for a drive and `ERROR_BAD_DEVICE` for another name, `WNetGetUniversalNameW` is `ERROR_NOT_CONNECTED`, `WNetOpenEnumW` is `ERROR_NO_NETWORK`, and the calls on an enumeration handle are `ERROR_INVALID_HANDLE`. Its base is `0x3FF8_4C00_0000`.

## Coverage

- Case `m11_wow64_crypto`: published SHA-256, HMAC and AES vectors, AES-GCM, crypt32 names and dates, an unsigned file, and one documented answer from each of the other DLLs, dbghelp's walk included.
- Cases `m11_wow64_certs` and `m11_wow64_message`: `m11_cert_stores` and `m11_crypt_verify_message` built for x86.
- All are self-checking against documentation. No native run was made.

## Rules out

- A minidump with x64 streams for a 32-bit process.
- A network enumeration that succeeds with no entries, which a program would take for a network without computers.

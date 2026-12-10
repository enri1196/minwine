# D769. M10: Windows' KnownDLLs come from System32, and normaliz and wldap32 are absent DLLs

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D778
- **Superseded by:** —

**Decision.** A DLL named without a path that is one of Windows'
KnownDLLs is loaded from System32 only, never from the application's
directory or a DLL directory. `docs/known-dlls.txt` gains a `knowndll`
flag beside its `synth` flag (D54); the runtime's `host_name` treats a
`knowndll` name as it treats an API set's host, a System32-only search.
`normaliz.dll` and `wldap32.dll` become absent DLLs (D735).

## Why (observed: The Witcher 3's folder and imports)

The game's `bin/x64_dx12` folder ships Microsoft's own `Wldap32.dll` and
`normaliz.dll` beside `libcurl.dll`, which imports them. On Windows both
are KnownDLLs, so Windows never loads those copies: the loader maps the
section object from `\KnownDlls` instead. minwine searched the
application's directory first, so it would load the game's `Wldap32.dll`,
which has about 46 imports minwine does not export, among them 17
`api-ms-win-crt-private` `_o_*` functions its own CRT start-up calls from
`DllMain` (observed: `cargo xtask api-status --corpus` over the folder).
The fix is Windows' rule, not a special case for one game.

## The list (inferred)

The `knowndll` names are the value names of
`HKLM\SYSTEM\CurrentControlSet\Control\Session Manager\KnownDLLs` on
Windows 11 10.0.26100 as remembered, without the WOW64 and ARM64
emulation entries: advapi32, clbcatq, combase, comdlg32, coml2, difxapi,
gdi32, gdiplus, imagehlp, imm32, kernel32, msctf, msvcrt, normaliz, nsi,
ole32, oleaut32, psapi, rpcrt4, sechost, setupapi, shcore, shell32,
shlwapi, user32, wldap32 and ws2_32. The list is not documented on Learn;
`m10_witcher_imports` prints the key's names on the native run
(`.github/workflows/m10-witcher-windows.yml`). ntdll, kernelbase and the
API sets were already System32-only.

## normaliz and wldap32

minwine does not implement either. Making them absent DLLs (an
export-less image in System32, D735) lets `libcurl.dll` load; a call into
either ends the process through its fail-closed thunk. libcurl calls
`IdnToAscii` (normaliz) only for a host name that is not ASCII, and the
`ldap_*` functions (wldap32) only for an `ldap://` URL (inferred from
libcurl's source, which converts only a host name that is not ASCII and
reaches LDAP only for that scheme; the import table shows only that both
are imported). Neither is on the game's path as far as the launches
reached. A thin normaliz forwarding to kernel32's `IdnToAscii` is
the next step if a target needs it; minwine has no `Idn*` functions yet.

## What the program checks

`m10_witcher_imports` copies `sensapi.dll` from System32 beside itself as
`normaliz.dll` and as `m10wk_probe.dll`, loads each by bare name and
compares `GetModuleFileNameW`: the first must be System32's
`normaliz.dll`, the second the copy. Under minwine (2026-12-10) both hold;
the key does not exist in minwine's registry (observed as error 2).

## Rules out

- A second, parallel list: `docs/known-dlls.txt` already names DLLs with
  a loader rule.
- Loading the game's copies of Microsoft's DLLs: Windows never does.

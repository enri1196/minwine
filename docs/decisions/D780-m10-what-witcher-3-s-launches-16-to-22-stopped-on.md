# D780. M10: what Witcher 3's launches 16 to 22 stopped on

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M10
- **Amended by:** D784
- **Superseded by:** —

**Decision.** Seven launches of The Witcher 3's DX12 build each ended at
a function minwine did not export (a fail-closed import thunk,
`STATUS_NOT_IMPLEMENTED`). Each function is added through its documented
contract. Launch 23 then ran its full 150 seconds: the game created its
window and its 3840 x 2160 swap chain, compiled pipelines and presented
frames until the timeout ended it.

| Launch | Stop | Imported by |
| --- | --- | --- |
| 16 | `wininet!InternetGetConnectedState` | witcher3.exe, REDGalaxy64.dll |
| 17 | `kernel32!GetPhysicallyInstalledSystemMemory` | witcher3.exe |
| 18 | `ole32!CoInitializeSecurity` | witcher3.exe |
| 19 | `kernel32!GetUserDefaultLocaleName` | witcher3.exe |
| 20 | `ucrtbase!_splitpath_s` | libxess.dll, libxell.dll, libxess_fg.dll, igxess.dll, XeFX.dll |
| 21 | `ucrtbase!_dupenv_s` | libxess.dll, libxell.dll, libxess_fg.dll |
| 22 | `ucrtbase!_wgetenv_s` | libxess.dll, libxell.dll, libxess_fg.dll, nvperf_grfx_host.dll |

## The functions

**InternetGetConnectedState** (wininet). TRUE with
`INTERNET_CONNECTION_LAN` when the host has a network interface that is
up, running and not a loopback; FALSE with no flags otherwise. It is the
test sensapi's `IsNetworkAlive` makes (D737), through the same
window-bridge operation, so the two always agree. Nothing is sent on the
network. Learn names no error. Which other flags Windows sets is
inferred; m10_witcher_imports prints Windows' answer and flags. The
launches run in a network namespace with only a down loopback (D779), so
the game sees FALSE.

**GetPhysicallyInstalledSystemMemory** (kernelbase, forwarded by
kernel32). Learn: the memory installed, in KiB, read from the SMBIOS
tables; it is at least `GlobalMemoryStatusEx`'s `ullTotalPhys`; NULL is
`ERROR_INVALID_PARAMETER`. minwine has no SMBIOS tables, and the host's
are readable only by root. So the answer is `ullTotalPhys` rounded up to
a whole GiB. That installed memory comes in whole GiB is inferred; the
native run prints whether Windows' answer is whole MiB or GiB and within
1 GiB of `ullTotalPhys`, never the size itself.

**CoInitializeSecurity** (combase, forwarded by ole32). Learn: once per
process; `RPC_E_TOO_LATE` after that, and after the first interface is
marshaled or unmarshaled, since COM then sets the security itself.
minwine's COM calls stay in the process and are not authenticated (D320),
so the settings change nothing. A thread with no apartment gets
`CO_E_NOTINITIALIZED` (inferred; observed by the native run). The
arguments are not checked (inferred).

**The locale names** (kernelbase, forwarded by kernel32):
`GetUserDefaultLocaleName`, `GetSystemDefaultLocaleName`,
`LocaleNameToLCID`, `LCIDToLocaleName` and `IsValidLocaleName`. They
name D107's only locale, English (United States): "en-US" for 0x409 and
the default LCIDs, "" for `LOCALE_INVARIANT`. Learn's buffer rules hold:
too small is `ERROR_INSUFFICIENT_BUFFER`, and `LCIDToLocaleName` with
`cchName` 0 returns the size. A name or LCID of another locale is 0 with
`ERROR_INVALID_PARAMETER`. This differs from Windows, which knows every
locale it ships; that is D107's limit, not a new one. Only
`GetUserDefaultLocaleName` stopped a launch; the other four come with it
because witcher3.exe's CRT looks them up, and a name the user's locale
call returns must map back to its LCID. `GetDateFormatEx`,
`GetTimeFormatEx`, `CompareStringEx` and `EnumSystemLocalesEx` are still
looked up and missing; the CRT falls back to the LCID forms.

**_splitpath_s, _wsplitpath_s, _splitpath, _wsplitpath** (ucrtbase).
Learn's error table: a NULL path, a buffer with a zero size or a size
with no buffer are `EINVAL` through the invalid-parameter handler; a
buffer too small clears every buffer and is `ERANGE`. The component rules
Learn does not spell out are inferred: the drive is the first two units
when the second is a colon; the directory runs to the last `\` or `/`;
the extension starts at the last `.` after it. The narrow forms split
bytes, which is safe because minwine's ANSI code page has no double-byte
characters (D107). The rules live in `crt::splitpath`.

**_dupenv_s, _wdupenv_s, _wgetenv_s** (ucrtbase). `_dupenv_s` copies
the value into a `malloc` block the caller frees; a variable not found is
NULL, 0 and success; a NULL buffer or name is `EINVAL` (Learn). The count
is in elements with the terminator (inferred; the native run prints it).
`_wgetenv_s` is `getenv_s` in wide characters.

## Checks and observations

m10_witcher_imports gains five checks, each holding on Windows and under
minwine:
- `I-wininet`: the flags are written, a LAN or modem flag goes with TRUE,
  and two calls agree;
- `I-mem`: the installed memory is at least `ullTotalPhys`, and NULL is
  error 87;
- `I-com`: `CoInitializeSecurity` succeeds once, then `RPC_E_TOO_LATE`;
- `I-locale`: the user's locale name, its LCID and the name back agree,
  with Learn's buffer, invariant and unknown-name answers;
- `I-split` and `I-dupenv`: Learn's components, errors and clearing.

The observe lines are the wininet answer and flags, the installed
memory's relations, `CoInitializeSecurity` with no apartment, an unknown
locale name's LCID and error, `IsValidLocaleName(NULL)`, and
`_dupenv_s`'s count.

## Launch 23

Launch 23 is the first that the timeout ended. The game wrote its
settings under the prefix's Documents and created a 3840 x 2160 swap
chain, and vkd3d-proton built and cached pipelines. Lookups still missing
are logged and not fatal: `GetLogicalProcessorInformation`,
`GetCurrentPackageId`, `CreateSymbolicLinkW`, iphlpapi's `if_nametoindex`
(an absent DLL), `D3DKMTEnumAdapters`, `D3DKMTEnumAdapters2` and
`D3DKMTQueryAdapterInfo`, setupapi's `SetupDiGetDeviceRegistryPropertyW`
and `SetupGetInfDriverStoreLocationW`, the four locale calls above, and
`AmdExtD3DCreateInterface`. The SDL audio driver stays the dummy one, so
nothing plays.

## Rules out

- SMBIOS data from the host, which needs root.
- More locales than D107's.
- Sending anything on the network to decide the connection state.

# D738. M9 Task 46 step 2: the functions the runs reach, and oleaut32's error-info recursion

- **Status:** active
- **Recorded:** 2026-12-07
- **Milestone:** M9
- **Amended by:** D747, D794, D798, D828, D832, D1138, D1300, D1309, D1402, D1467
- **Superseded by:** —

**Decision.** Task 46 step 2 runs each failing target and corpus program,
implements the function it stops at, and runs it again, until the program
passes, reaches ws2_32 or another absent DLL (D735), reaches something
that needs the user's decision, or has had about eight rounds. The
functions implemented, and the rules for each, are listed below. Where a
cheap, closely related function is imported by the same programs, it is
implemented with the one reached. oleaut32's `GetErrorInfo`,
`SetErrorInfo` and `CreateErrorInfo` called themselves (OpenTTD's stack
overflow); they now jump through oleaut32's import of combase's, and
`cargo xtask check-guest-binaries` refuses a guest DLL whose own export
has the name of one of its imports. This entry amends D119 (msvcrt's
subset, item 9), D307 (advapi32's cryptography, item 6) and D543 (the
token's groups, item 12).

Sources. "doc" means a Microsoft Learn page (retrieved 2026-12-07: the
page of each function named). "inferred" means a reading of how Windows
is built or behaves that no native run has shown, kept as minwine's
choice until a run checks it. No Wine or ReactOS code was read. No native
run was made (none is authorised for this step). The rounds, with each
program's stop before and after, are in
`docs/m9-evidence/task46-step2/README.md`.

### 1. oleaut32's error-info entries (OpenTTD's crash)

oleaut32 exports `GetErrorInfo` (200), `SetErrorInfo` (201) and
`CreateErrorInfo` (202) at Windows' ordinals (D321) as assembly labels of
those names, and called combase's through Rust import wrappers of the same
names. The linker resolves an import's symbol to a definition in the DLL's
own objects before the import library, so each wrapper called the label,
which called the wrapper: oleaut32 imported nothing from combase, and the
first call recursed until the stack overflowed (0xC00000FD, OpenTTD at
startup). The entries now use `own_entry!`'s import form (`Name =
oleaut32_Name @N`, a label that jumps through `__imp_Name`), as shlwapi
and advapi32 already do for their entries of the same kind.

The regression check is in `check-guest-binaries`: for every guest DLL,
a name its `exports.def` exports as its own entry (no `=`) must not also
be a function of one of its `imports!` blocks. The conformance case
`t46_step2` calls the three ordinals through `GetProcAddress` and checks
that the error object goes in and comes back out.

### 2. ucrtbase: `wctype`

`wctype_t wctype(const char *property)` (doc): the twelve C names give
the masks `iswctype` takes, UCRT's table bits as the `isw*` functions
combine them: `alnum` 0x107, `alpha` 0x103, `blank` 0x40, `cntrl` 0x20,
`digit` 0x4, `graph` 0x117, `lower` 0x2, `print` 0x157, `punct` 0x10,
`space` 0x8, `upper` 0x1, `xdigit` 0x80. Any other name, compared with
case, is 0 (doc: "zero if property is not a valid name"). A NULL name
faults (inferred). The table is `crt::classification::wctype`.

### 3. kernel32: `IsDBCSLeadByte`

`IsDBCSLeadByteEx(CP_ACP, b)` (doc: "the system default Windows ANSI code
page"). minwine's ANSI pages are single-byte or UTF-8, so it is FALSE for
every byte (D210's table), with the last error unchanged.

### 4. shlwapi: `PathIsNetworkPathA/W`

shlwapi's own (Windows' kernelbase has no copy). Learn names two kinds of
network path: one that begins with `\\` (a UNC path), and a drive letter
that is a mounted network drive. minwine mounts no network drive
(`GetDriveType` is never `DRIVE_REMOTE`), so the answer is
`PathIsUNCA/W`'s, D327's rules included for `\\?\` paths (inferred). NULL
is FALSE (inferred).

### 5. kernel32: `GetProcessAffinityMask`

`BOOL GetProcessAffinityMask(HANDLE hProcess, PDWORD_PTR lpProcessAffinityMask,
PDWORD_PTR lpSystemAffinityMask)` (doc): the process mask is
`PROCESS_BASIC_INFORMATION.AffinityMask` and the system mask is
`SYSTEM_BASIC_INFORMATION.ActiveProcessorsAffinityMask`, both the host's
processor count as a mask (inferred: how kernelbase gets them). The handle
needs `PROCESS_QUERY_INFORMATION` or `PROCESS_QUERY_LIMITED_INFORMATION`
(doc); a failed query sets its error. Both pointers are written; a bad one
faults (inferred).

### 6. advapi32: random numbers through CryptoAPI and `RtlGenRandom`

D179 put busybox's `CryptAcquireContextA` in M9 ("advapi32 breadth") and
`RtlGenRandom` (`SystemFunction036`) with it; hashing stays M11. This
step exports the random-number part of the legacy CryptoAPI, which amends
D307 (advapi32's cryptography was not exported):

- `CryptAcquireContextA/W(phProv, pszContainer, pszProvider, dwProvType,
  dwFlags)`: types `PROV_RSA_FULL` (1) and `PROV_RSA_AES` (24). A NULL
  provider name is the type's default; a non-NULL one must be, without
  regard to case, "Microsoft Base Cryptographic Provider v1.0", "Microsoft
  Enhanced Cryptographic Provider v1.0" or "Microsoft Strong Cryptographic
  Provider" (type 1) or "Microsoft Enhanced RSA and AES Cryptographic
  Provider" (type 24) (doc: the names of the Microsoft providers). A known
  name of the other type fails with `NTE_PROV_TYPE_NO_MATCH` (doc), an
  unknown name with `NTE_KEYSET_NOT_DEF` (doc: "the requested provider
  does not exist"), another type with `NTE_PROV_TYPE_NOT_DEF` (doc; on
  Windows the DSS and Schannel types exist: `limit crypt-types`). Flags
  other than `CRYPT_VERIFYCONTEXT`, `CRYPT_NEWKEYSET`,
  `CRYPT_DELETEKEYSET`, `CRYPT_MACHINE_KEYSET`, `CRYPT_SILENT` and
  `CRYPT_DEFAULT_CONTAINER_OPTIONAL` fail with `NTE_BAD_FLAGS` (doc), and
  so does `CRYPT_VERIFYCONTEXT` with `CRYPT_NEWKEYSET` or
  `CRYPT_DELETEKEYSET` (inferred). A NULL `phProv` fails with
  `ERROR_INVALID_PARAMETER` (doc).
- `CRYPT_VERIFYCONTEXT` gives a context with no key container (doc), and
  the container name must be NULL (doc); a name fails with
  `NTE_BAD_KEYSET_PARAM` (inferred).
- minwine has no key containers: without `CRYPT_VERIFYCONTEXT`, opening
  or deleting a container fails with `NTE_BAD_KEYSET` (doc: the container
  does not exist), and creating one (`CRYPT_NEWKEYSET`) fails with
  `ERROR_NOT_SUPPORTED` (`limit crypt-keysets`). No key is ever stored.
- A context is a slot in a process table of 1024 (more fail with
  `NTE_NO_MEMORY`, inferred); the handle is a number, never a pointer.
- `CryptReleaseContext(hProv, dwFlags)`: a handle that is not a live
  context fails with `NTE_BAD_UID` (doc's table); nonzero flags release
  the context and fail with `NTE_BAD_FLAGS` (doc).
- `CryptGenRandom(hProv, dwLen, pbBuffer)`: `NTE_BAD_UID` for a handle that
  is not a live context (doc's table); otherwise `dwLen` bytes from
  bcryptprimitives' `ProcessPrng` (D737: `\Device\CNG`), TRUE. Windows'
  provider generates from a kernel-seeded generator (inferred).
- `BOOLEAN SystemFunction036(PVOID RandomBuffer, ULONG RandomBufferLength)`
  (`RtlGenRandom`, doc): TRUE, the bytes from `ProcessPrng`. On Windows
  advapi32 forwards it to cryptbase (inferred); minwine has no cryptbase
  and exports advapi32's own.

advapi32 now imports bcryptprimitives (its import direction in xtask's
`GUEST_DLLS` gains `bcryptprimitives.dll`).

### 7. kernel32: `QueryInformationJobObject`

kernel32's own code, as on Windows: `api-ms-win-core-job-l2` is hosted
by kernel32 in the 26100 schema (`api/apiset.txt`), so kernelbase does not
export it (the placement rule of D346). minwine has no job objects (D179: job objects are the user's decision; no
`CreateJobObject`), so no process is in a job and no handle is a job's.
`QueryInformationJobObject` therefore fails with `ERROR_INVALID_HANDLE`
for every handle: NULL with the process in no job (doc: NULL means the
calling process's job "if the calling process is associated with a job";
the error is inferred), a bad handle, or a handle of another type
(`STATUS_OBJECT_TYPE_MISMATCH`, inferred). Nothing is written. ninja asks
for `JobObjectCpuRateControlInformation` and uses its processor count when
the call fails.

### 8. kernel32: Toolhelp module snapshots

`CreateToolhelp32Snapshot`, `Module32FirstW` and `Module32NextW`, kernel32's
own code (`api-ms-win-core-toolhelp` is hosted by kernel32). SumatraPDF
lists its own modules at startup (`TH32CS_SNAPMODULE`, its own process
id).

- A snapshot is a pagefile-backed section (inferred: how Windows keeps
  one): a 16-byte header (the entry count, the next entry's index), then
  one `MODULEENTRY32W` (1080 bytes) per module of the process in load
  order, copied under the loader lock. The handle is the section's, so
  `CloseHandle` frees it; `TH32CS_INHERIT` makes it inheritable (doc).
- An entry (doc): `th32ModuleID` 1 ("no longer used, and is always set to
  one"), `GlblcntUsage` and `ProccntUsage` 0xFFFF ("usually"), the base
  and `SizeOfImage`, `hModule` the base, `szModule` the base name and
  `szExePath` the full name, each truncated with a NUL.
- `th32ProcessID` 0 or the caller's id is the current process (doc). Without
  `TH32CS_SNAPMODULE` the snapshot is empty.
- minwine has no list of the system's processes and threads and does not
  read another process's loader list: `TH32CS_SNAPPROCESS`,
  `TH32CS_SNAPTHREAD`, `TH32CS_SNAPHEAPLIST`, or modules of another
  process fail with `ERROR_NOT_SUPPORTED` and `INVALID_HANDLE_VALUE`
  (`limit toolhelp-system`). Implementing them needs a process list
  (`SystemProcessInformation`), which is the user's decision.
- `Module32FirstW` restarts the enumeration, `Module32NextW` continues it;
  past the last entry FALSE with `ERROR_NO_MORE_FILES` (doc). A `dwSize`
  below 1080 fails (doc: "If you do not initialize dwSize ... fails"; the
  error `ERROR_BAD_LENGTH` is inferred). A handle that is not a section
  fails with the mapping's error.

### 9. msvcrt: busybox's string compares and conversions

D119 kept msvcrt to a subset; busybox (an msvcrt program, `needs=M9`)
reaches more. Added, in the "C" locale as ucrtbase's (D106, D107):
`_stricmp`, `_strnicmp`, `_wcsnicmp` (ASCII folding; -1, 0 or 1 as the
subset's `strcmp`), `strtok` (the position per thread in the existing
`Ptd.strtok`), `strtol`, `strtoul`, `_strtoi64`, `_strtoui64`, `atoi` and
`atof` (over `crt::strto`). msvcrt has no invalid-parameter handler ABI
(D177): a NULL string or a bad base sets `EINVAL` and returns 0, or
`_NLSCMPERROR` for the compares.

### 10. kernel32: `WerGetFlags` and `WerSetFlags`

gojq (`needs=M11`, informational) reaches `WerGetFlags`; the Go runtime
reads the flags and sets them with `WER_FAULT_REPORTING_NO_UI`. Both are
kernelbase's (`api-ms-win-core-windowserrorreporting` is hosted by
kernelbase). `WerSetFlags` keeps any value in kernelbase for the process,
as `SetErrorMode`'s mode is kept, and returns `S_OK`; minwine has no error
reporting, so the flags change nothing else (inferred). `WerGetFlags`
returns this process's flags (0 until set). A NULL `pdwFlags` is
`E_INVALIDARG`, a handle that is not a process's the query's error as an
HRESULT (inferred), and another process's flags, which live in that
process, `HRESULT_FROM_WIN32(ERROR_NOT_SUPPORTED)` (`limit
wer-other-process`).

### 11. shlwapi: `ColorRGBToHLS`, `ColorHLSToRGB`, `ColorAdjustLuma`

Notepad++ reaches `ColorRGBToHLS`; it imports the other two. Hue,
luminance and saturation run from 0 to 240 (doc). The integer formulas
are those of Microsoft's published sample for converting between RGB and
HLS (Knowledge Base article 29240): a grey has hue 160 and saturation 0.
That Windows computes these exact values is inferred. `ColorHLSToRGB`
clamps each channel to 0..255 (inferred). `ColorAdjustLuma(clr, n,
fScale)`: `n` is in units of 0.1 percent of the range (doc); with
`fScale` it is added to the colour's luminance, without it it is the
luminance, clamped to 0..240 (doc); `fScale` with `n` 0 returns the colour
unchanged (inferred). `ColorRGBToHLS` does not write through a NULL
pointer (inferred). The formulas are `shell::color`.

### 12. kernelbase: `AllocateAndInitializeSid`, `FreeSid`, `CheckTokenMembership`

Notepad++ reaches `AllocateAndInitializeSid` and calls `CheckTokenMembership`
and `FreeSid` with it (its administrator check). All three are
kernelbase's on Windows (`api-ms-win-security-base` is hosted by
kernelbase); advapi32 forwards them. This amends D543, whose token had
only its integrity level.

- `AllocateAndInitializeSid(pIdentifierAuthority, nSubAuthorityCount,
  nSubAuthority0..7, pSid)` (doc): revision 1, the authority, the first
  `nSubAuthorityCount` values, in a process-heap block. More than 8 fails
  with `ERROR_INVALID_SID` (inferred: what `RtlAllocateAndInitializeSid`'s
  status maps to); no memory with `ERROR_NOT_ENOUGH_MEMORY`. A count of 0
  is accepted (inferred).
- `FreeSid(pSid)` (doc): frees the block and returns NULL. A pointer that
  is not a process-heap block is the heap's error, as for any free (D682);
  the SID is not handed back as Learn's failure return (`limit
  freesid-failure`).
- `CheckTokenMembership(TokenHandle, SidToCheck, IsMember)` (doc): with
  NULL, the thread's token, which in minwine is always a copy of the
  process's primary token (no impersonation). The SID is a member when it
  is one of the groups that token has enabled, `rtl::sid::ENABLED_GROUPS`:
  Everyone (S-1-1-0), LOCAL (S-1-2-0), CONSOLE LOGON (S-1-2-1),
  INTERACTIVE (S-1-5-4), Authenticated Users (S-1-5-11), This
  Organization (S-1-5-15) and BUILTIN\Users (S-1-5-32-545), the groups of
  an interactive logon (inferred: no native token was read).
  BUILTIN\Administrators (S-1-5-32-544) is not enabled: every minwine
  process runs at the medium integrity level (D543), where Windows'
  filtered token has it deny-only or not at all, so the answer is FALSE
  (doc: Learn's `IsUserAdmin` example on the function's page). The
  token's user SID and logon SID are not modelled and answer FALSE (`limit
  token-user`).
- A non-NULL handle must be an impersonation token (doc). minwine's tokens
  are all primary (`OpenProcessToken`), so a token handle fails with
  `ERROR_NO_IMPERSONATION_TOKEN` (inferred), and a handle that is not a
  token with the token query's error (`ERROR_INVALID_HANDLE`). A SID whose
  revision is not 1 or that has more than 15 sub-authorities fails with
  `ERROR_INVALID_SID` (inferred). A bad pointer faults (inferred).

### Where the programs end

The rounds are in `docs/m9-evidence/task46-step2/README.md`. Chocolate
Doom's timedemo passes (with the release engine: the debug engine does not
finish within the script's 300 s); 7za, busybox64u and ninja equal their
goldens; SumatraPDF stops at `crypt32.dll!CryptQueryObject` and Notepad++
at `wintrust.dll!WinVerifyTrust`, both absent DLLs (D735); OpenTTD stops
at `ws2_32.dll!#115` (`WSAStartup`), ws2_32 being the maintainer's. gojq
(`needs=M11`) stops at `kernel32.dll!SetProcessPriorityBoost`, which was
not implemented here: the process's priority boost is kernel state
(`NtSetInformationProcess(ProcessPriorityBoost)`), and minwine has no
`NtSetInformationProcess` yet, so it needs a new system call for an M11
program (left for the user to place).

### What this rules out

Success stubs for any of these functions. Key containers, CryptoAPI
hashing (M11) and the other CryptoAPI provider types in this step. Job
objects: implementing them needs the user's decision (D179).

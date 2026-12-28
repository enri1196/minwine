# D909. M11: Clair Obscur's second Win32 gaps: thread tokens and AccessCheck, processor counts, PathMatchSpecA, compartments, setupapi device lists (amends D798)

- **Status:** active
- **Recorded:** 2026-12-16
- **Milestone:** M11
- **Amended by:** D1282, D1300, D1401, D1442, D1467
- **Superseded by:** —

minwine implements the second set of Win32 functions Clair Obscur:
Expedition 33's DLLs import (target/clair-work/gap/win32-2.txt), other
than msvcp140's (D911), crypt32's and ncrypt's (D910), ws2_32's (D914) and
ucrtbase's and vcruntime140's (D913). Threads get real impersonation
tokens, with four new NT calls (178 `NtOpenThreadToken`, 179
`NtOpenThreadTokenEx`, 180 `NtImpersonateThread`, 181 `NtAccessCheck`)
and `ThreadImpersonationToken` (class 5) of `NtSetInformationThread`,
rather than `OpenThreadToken` answering `ERROR_NO_TOKEN` always: the
game's dbghelp.dll runs the folder check `ImpersonateSelf`,
`OpenThreadToken`, `GetFileSecurityW`, `AccessCheck`, `RevertToSelf`, and
it needs a token and a verdict. This amends D798 item 5, where
`ImpersonateSelf` changed nothing.

## What is implemented

1. **Thread tokens.** The NT layer keeps, per thread, the impersonation
   level of its impersonation token, if it has one. A token handle now
   says what it names: the process's primary token (D543) or a thread's
   impersonation token at a level.
   - `NtImpersonateThread` gives the server thread (`THREAD_IMPERSONATE`)
     a token at the quality of service's level, at most the client's
     (`THREAD_DIRECT_IMPERSONATION`) own when the client impersonates.
     Every thread of a process is the process's user, so the identity is
     the process's. kernelbase's `ImpersonateSelf` calls it with the
     current thread as both, which gives what Windows' duplicate of the
     process token set on the thread gives (inferred).
   - `ThreadImpersonationToken` (`THREAD_SET_THREAD_TOKEN`) sets the token
     from a handle with `TOKEN_IMPERSONATE`, or removes it for NULL;
     `RevertToSelf` uses it. A primary token is `STATUS_BAD_TOKEN_TYPE`.
   - `NtOpenThreadToken(Ex)` opens it: `STATUS_NO_TOKEN` without one,
     `STATUS_CANT_OPEN_ANONYMOUS` at the anonymous level (Learn's
     `OpenThreadToken`). Any token right is granted, as the default DACL
     gives the user `GENERIC_ALL` (D802). The thread handle needs
     `THREAD_QUERY_LIMITED_INFORMATION` (inferred). `OpenAsSelf` changes
     nothing: the thread and the process are one user.
   - `NtQueryInformationToken` answers `TokenType` and, for an
     impersonation token, `TokenImpersonationLevel`.
     `NtAdjustPrivilegesToken` on an impersonation token is
     `STATUS_NOT_IMPLEMENTED` (`limit impersonation-privileges`).
2. **`NtAccessCheck` and `AccessCheck`.** The decision is
   `rtl::access::check`, host-tested in crates/rtl: generic rights in the
   request are `STATUS_GENERIC_NOT_MAPPED`; the descriptor needs an owner
   and a group; no DACL or a NULL DACL grants everything; the owner gets
   `READ_CONTROL | WRITE_DAC` unless an `OWNER RIGHTS` entry is present;
   allow and deny entries are walked in order, inherit-only ones skipped,
   their masks mapped; `MAXIMUM_ALLOWED` grants what the walk allows;
   `ACCESS_SYSTEM_SECURITY` is `STATUS_PRIVILEGE_NOT_HELD` (no privilege
   is used). These are Learn's "How DACLs control access to an object"
   rules. The token's SIDs are the prefix's user SID (D794) and the
   enabled groups of `rtl::sid`. The call needs an impersonation token
   (`STATUS_NO_IMPERSONATION_TOKEN`), `TOKEN_QUERY`, and the
   identification level or above. A privilege set shorter than 20 bytes
   is `STATUS_BUFFER_TOO_SMALL` with 20 written back; the set written is
   empty. kernelbase's `AccessCheck` is FALSE when the call fails, and
   TRUE with `*AccessStatus` FALSE and the denial as last error when the
   check denies (Learn).
3. **`GetFileSecurityW`** opens the file or directory for `READ_CONTROL`
   (and `ACCESS_SYSTEM_SECURITY` for the SACL), with backup intent so a
   directory opens, and returns `NtQuerySecurityObject`'s self-relative
   descriptor (D844); a short buffer is `ERROR_INSUFFICIENT_BUFFER` with
   the size.
4. **kernel32.** `GetMaximumProcessorCount` and
   `GetMaximumProcessorGroupCount` are kernel32's own code, as native run
   49113584341 of m11_exports_probe shows
   (docs/m11-evidence/three-games/run-49113584341/), and answer the
   active counts: one group (D179) and no processor hot-add (inferred).
   `OpenThreadToken` is a forwarder to kernelbase, as that run shows; the
   mingw-w64 reference lacks it, so `api/scope.txt` gives it a `ref` line
   (D120). advapi32 forwards `OpenThreadToken`, `AccessCheck` and
   `GetFileSecurityW` to kernelbase.
5. **version.** `GetFileVersionInfoExW` and `GetFileVersionInfoSizeExW`
   forward to kernelbase's (D181, D902), like version's other functions.
6. **shlwapi `PathMatchSpecA`** converts both strings through `CP_ACP`
   and uses `PathMatchSpecW`'s matcher (D740). A string longer than 4095
   units is FALSE (`limit path-match-spec-a-length`).
7. **iphlpapi.** `GetCurrentThreadCompartmentId` is 1
   (`NET_IF_COMPARTMENT_ID_PRIMARY`), the only compartment without
   containers. `SetCurrentThreadCompartmentId(1)` is `NO_ERROR`, any other
   id `ERROR_INVALID_PARAMETER` (inferred). msquic.dll calls them.
8. **setupapi.** `CM_Get_Device_ID_List_SizeW`, `CM_Get_Device_ID_ListW`
   and `CM_Locate_DevNodeW` are setupapi's own, over the same monitor
   devices and device node numbers as its `CM_Get_Device_IDW` (D825,
   D907), not forwarders to cfgmgr32, whose numbering differs (`limit
   devinst-namespaces`). The list filters take enumerator, service
   (`monitor`), setup class and present; a relations filter gives an
   empty list for a known device. `CM_Locate_DevNodeW` of NULL or "" is
   the root, `HTREE\ROOT\0`, which `CM_Get_Device_IDW` now names.
   `SetupGetInfDriverStoreLocationW` is a `stub`: minwine's driver store
   holds no INF, so every name is `ERROR_FILE_NOT_FOUND` (inferred);
   XeSS and XeLL call it to find Intel's driver and take their no-driver
   path.

## Observed and inferred

Observed: where each kernel32 and kernelbase export lives (run
49113584341). From Learn: the token, access check and file security
errors named above, the list and locate return codes, and the root's id.
Inferred and printed as "observe" lines in m11_clair_gaps2 for a native
run: the processor counts' equality, the compartment answers, the driver
store's error, the error for an impersonation level past delegation, and
the privilege-set length written back. The NT-level rights the thread
handles need (`THREAD_QUERY_LIMITED_INFORMATION` for
`NtOpenThreadToken`) and the order of the NT checks are inferred from
phnt's prototypes and Learn, not observed.

## Limits

- `impersonation-privileges`: an impersonation token has the process's
  privileges and cannot adjust its own.
- `NtAccessCheck` ignores object-type, callback, conditional and
  mandatory-label entries, and uses no privilege (`SeSecurityPrivilege`,
  `SeTakeOwnershipPrivilege`).
- Impersonating another process's thread or a client of a pipe is not
  available.
- `path-match-spec-a-length` and `devinst-namespaces` as above.

## Tests

crates/rtl `access` tests, crates/nt-layer
`tests::m6::impersonation_thread_tokens_and_access_checks`, and the
self-checking case m11_clair_gaps2 (`oracle = no`: Wine lacks several of
these).

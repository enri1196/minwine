# D1417. Debugging, security, crypto, services and the typed DLLs corrected by the second native run

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1421, D1429
- **Superseded by:** —

What native run 52106714478 (Windows Server 2025, build 26100,
`docs/m11-evidence/base-api-waves/r2`) shows of packages P02, P05, P08, P09 and P18,
and of dbghelp, msi, rpcrt4, winhttp, wininet and wintrust, replaces the rules that
the amended decisions inferred, took from Learn or knew only from Wine. Decided by
the agent that compared the run, and flagged for review in the pull request.

The sources are the probes `m11_waves_debug_probe`, `m11_waves_token_probe` and
`m11_waves_open_probe`, and the programs of the packages, in both widths.
*Inferred* marks what the run does not show. The runner's token was an elevated
administrator's of a server. What follows from that is not copied: minwine's programs
run as a desktop user of Windows 11. A program that crashed on Windows confirms only
what it printed before.

## Debugging (amends D771, D778, D988, D1326, D1411)

- **An attach reports** the process, ntdll, the threads, the other DLLs, the thread
  that breaks in, its breakpoint and its exit. A thread there already has no start
  address. A suspended process is reported at once. One made with `CREATE_SUSPENDED`
  and a debug flag reports nothing before it is resumed. All of D1411's order is
  confirmed but the 32-bit break-in: its exception is `STATUS_BREAKPOINT`, also to a
  64-bit debugger.
- **A debuggee whose debugger ends** ends with `STATUS_DEBUGGER_INACTIVE`
  (0xC0000354), unless a code to end with is there already. The first code of two
  `TerminateProcess` calls stays; the second call fails.
- **Errors:** a second debugger, and an unknown process, 87; the own process, one that
  has ended and pid 4, 5; no debug object, 6; stopping a process that is no debuggee,
  5; a 32-bit debugger of a 64-bit process, 50.
- `DBG_TERMINATE_THREAD` and `DBG_TERMINATE_PROCESS` continue as `DBG_CONTINUE` does.
- `ResumeThread` tells one more than the count while an event holds the debuggee.
- A 64-bit `NtWaitForDebugEvent` whose buffer cannot be written leaves the event. A
  32-bit one and `WaitForDebugEvent` lose it.
- A cleared `PEB.BeingDebugged` keeps `RaiseException` from a 64-bit debugger, not from
  a 32-bit one.
- **`DbgPrint` has 512 bytes** with the NUL; a cut text ends in a line end. The default
  filters show errors alone. Component 101 and -1 are not filtered in `DbgPrintEx`.
  `DbgPrompt` runs into a breakpoint: that is where both `m11_b_p18_print` ended.
- The timer's profile interval is 10000. `NtSystemDebugControl` is
  `STATUS_NOT_IMPLEMENTED` to a 32-bit program. `RtlQueryModuleInformation` with an
  entry size it does not know is `STATUS_NOT_SUPPORTED`.
- **Snapshots:** the flags 0x8000 to 0x04000000 that name nothing are 87; the flags for
  details without their main flag are taken. A snapshot freed through the handle of
  another process is 299. A walk of the memory lists free regions, and ends with 259.
  `NtPssCaptureVaSpaceBulk` has the statuses the probe printed.
- **`NtReadVirtualMemory` copies what it can write.** A destination that ends early
  takes what fits, with `STATUS_PARTIAL_COPY` and the count. The source is read in
  pieces of 64 KiB: one that does not read whole gives none of its bytes.
  `ReadProcessMemory` counts so too.

## Tokens, SIDs and descriptors (amends D1273, D1274, D1281, D1401)

- An object's inherited entry that reached the type it names becomes a plain entry. One
  that names an object type too keeps that (inferred).
- `RtlConvertToAutoInheritSecurityObject` puts the parent's entries, whole, after the
  object's own.
- A default DACL of the token is not marked as a default. Unknown `SEF_*` flags are
  ignored.
- `RtlAcquirePrivilege` gives a state with what this call turned on, and releasing it
  turns that off, whoever else acquired it (replaces D1274's last holder). Of several
  privileges those the token lacks are left out.
- `RtlSelfRelativeToAbsoluteSD2` needs a multiple of an address's size.
  `RtlReplaceSidInSd` writes as many bytes as the old SID has.
- An access filter needs a condition, which is not looked at, and refuses the flag for
  trust-protected ones. A claim that names a binary is `STATUS_INVALID_PARAMETER`. A
  resource attribute without room is `STATUS_ALLOTTED_SPACE_EXCEEDED`, 1344 from
  `AddResourceAttributeAce`. `RtlSetInformationAcl` takes any revision.
- `EntrySize` in a boundary counts a SID's padding and not a name's. A label may be any
  SID.
- D1401's list of elevated RIDs holds from 480 to 600. Windows finds others outside,
  and the run does not tell which.

## NT calls (amends D1300, D1301, D1327)

- The access checks with an audit alarm are `STATUS_NO_IMPERSONATION_TOKEN`
  (0xC000005C) for a thread without a client, before the privilege.
- `NtOpenKeyTransacted` with a handle that is no transaction is
  `STATUS_INVALID_HANDLE`. Read flag 1 of `NtReadVirtualMemoryEx` reads as none does.
  Unknown flush flags are ignored. A 64-bit `NtQuerySecurityAttributesToken` with a
  buffer of length 0 is `STATUS_INVALID_PARAMETER`.
- A process that a state change object holds is held apart from its thread's suspend
  count: the count does not show it, and `ResumeThread` does not undo it. An unknown
  action on a process is `STATUS_INVALID_INFO_CLASS`.
- An atom's name of length 0 is `STATUS_OBJECT_NAME_INVALID`. `NtQueryInformationAtom`
  has Windows' sizes, `STATUS_BUFFER_TOO_SMALL` and
  `STATUS_DATATYPE_MISALIGNMENT`.
- Setting a symbolic link needs its right to be set. A section not made larger tells the
  size asked for. The groups and privileges of a token count its user's SID first.
- 32-bit `NtDuplicateToken` and `NtFilterToken` store 0 when they fail. Whether other
  32-bit calls do is not known.
- `CreatePrivateNamespace` leaves the last error alone when it succeeds, and refuses
  attributes to inherit with 87.

## Security calls of advapi32 (amends D1281, D1282)

- `TreeSetNamedSecurityInfoA`, `TreeResetNamedSecurityInfoA` and
  `GetInheritanceSourceA` are `ERROR_CALL_NOT_IMPLEMENTED`.
- A tree call its caller cancels is `ERROR_ACCESS_DENIED`. On x86 the progress function
  may be stdcall or cdecl.
- `LookupSecurityDescriptorParts` gives the entries' trustees by SID.
  `IsTokenUntrusted` is TRUE for a handle that cannot be duplicated.
- A symbolic link's own descriptor stays `ERROR_NOT_SUPPORTED` (D1282, D1401).

## CryptoAPI, services, tracing (amends D1308, D1309)

- `CryptAcquireContext` leaves the last error 0 when it succeeds.
- Generated and derived DES keys have odd parity in each byte. The run shows the bytes;
  that parity is their reason is inferred.
- OFB and an unknown mode are `ERROR_INTERNAL_ERROR`. Hashing data into an HMAC without
  its algorithm is `NTE_BAD_ALGID`. A short blob is `NTE_BAD_LEN`, a private blob whose
  numbers do not fit 87. A destroyed key's handle is 87, 0 is `NTE_BAD_KEY`.
  `CryptSignHash` without a pair is `NTE_BAD_KEYSET`.
- Unknown database 123 and names over 256 characters or buffers over 8 KiB 1783, before
  any access is checked. Two services may have one display name. A dependency on a group
  makes neither a dependent nor a circle. `SetServiceStatus` is 6 from a program that is
  no service. A second dispatcher is 1056.
- `AbortSystemShutdown` is 5, `InitiateShutdown` for another computer 1722, an unknown
  kind of logon 87. `DecryptFile` succeeds on a file that is not encrypted, read-only
  too.
- A trace controller with an id and no name is 6. Opening no trace is 3, a file that is
  no trace 1392. `EventAccessRemove` without a descriptor is 2.

## wintrust, dbghelp, HTTP, msi, rpcrt4 (amends D739, D835, D1352, D1358, D1362)

- wintrust: a file handle that cannot be read, and no path, `TRUST_E_SUBJECT_FORM_UNKNOWN`;
  a path that does not open, `CRYPT_E_FILE_ERROR`; a handle for overlapped I/O,
  `TRUST_E_BAD_DIGEST`. `fOpenedFile` stays FALSE.
- `MiniDumpWriteDump` fails into a file opened for overlapped I/O. D1358 made it wait.
  The last error it leaves is inferred.
- wininet: a request may be sent again before its body was read, and an option for a
  timeout is taken while a request runs. A body cut short reads as if it had ended. That
  the first read after the cut does so too is inferred. D1352 refused all three. The
  winhttp functions stay as they were.
- msi, kept against Windows: there a row is given to two threads that fetch from one
  view, and an install fails while a session is open on another thread. minwine gives a
  row once and installs.
- rpcrt4: two listening rules and those of a foreign binding and of a leaked call are
  confirmed. The other calls failed with 1783 on Windows because the test's format
  strings lacked their sizes. They have them now, and no run covers them.
- `SymFunctionTableAccess64` finds functions of a process whose modules were not loaded.
  Windows does not; minwine keeps it.

## Kept or not followed

- `NtCreateProfile` stays `STATUS_NOT_SUPPORTED` (Windows makes one), the clone of a
  process and another process's snapshot too. Page guards are D36's.
- Windows starts threads of its own in a debuggee, and gives the events of wow64's
  64-bit DLLs. minwine has neither.

## Not confirmed

The programs ended on Windows before they came to these:

- `m11_b_p09_credentials`, `m11_b_p09_eventlog` (0xC0000005) and `m11_b_p09_lsa`
  (0xC0000374) printed nothing: every rule of theirs is unconfirmed, and which call ended
  them is not known.
- `m11_b_p09_services` after the launch-protected service, which nothing could change
  again, and all of it in 32 bits, where that service was still there.
- `m11_b_p08_tree` after `null-dacl`, and all of it in 32 bits.
- `m11_b_p18_snapshot`, which printed nothing, `m11_trust_edges` after the first NULL,
  `m11_dbghelp_edges` after two dumps at once (they block each other on Windows),
  `m11_rpc_threads` after its third check of `unregister`, `m11_wininet_threads` after
  the user agent, which Windows reads to its NUL.
- `m11_winhttp_threads`: whether an asynchronous read stores its count.

The runs also leave open: the status an ordinary token gets from
`NtSystemDebugControl` and from setting a filter; the order and numbers of the module
list; why `RtlFindAceByType` finds nothing in a 64-bit program; the status for an owner
set without a token; the time in `NtAllocateUuids`; whether a private namespace's
descriptor is applied; whether a private key that cannot be imported replaces the pair.

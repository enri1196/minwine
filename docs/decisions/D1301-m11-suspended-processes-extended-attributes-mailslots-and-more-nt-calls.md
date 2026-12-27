# D1301. Suspended processes, extended attributes, mailslots and more NT calls

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1326, D1327, D1401, D1417
- **Superseded by:** —

The second half of package P05 of the base API plan: NT calls 238 to 251, and
the calls ntdll makes of others without a number. Decided by the agent building
the package, and flagged for review in the pull request. It amends D274, D347, D349,
D1257, D1281, D1282 and D1300.

## Sources

Prototypes and structures are phnt's, with its remarks; behaviour is Microsoft
Learn's (`ZwQueryEaFile`, `ZwSetEaFile`, `IoCheckEaBufferValidity`,
`NtCreateFile`, `CreateMailslotW`, "About Mailslots", `ReadFile`), MS-FSCC
2.4.16 and 2.4.17 for the attribute lists, and the native runs
`docs/m9-evidence/task07-apc-ex-probe-r1` to `r3` for APC reserves. No Wine or
ReactOS source was opened. What these do not say is marked *inferred* in the
code; the programs `m11_b_p05_*` print what can be seen of it as `observe`
lines, for a native run.

## What was decided

- **Suspended processes.** `NtSuspendProcess` reaches this process and a child
  whose first thread has not started; another running one is refused
  (`limit suspend-running-child`). A state change object takes its suspensions
  back when its last handle goes.
- **Global atoms** are `GlobalAddAtom`'s table.
- **Access checks** (amends D1300). An entry that would grant or deny and whose
  SID cannot be read spoils the list (`STATUS_INVALID_ACL`), and a deny entry
  that cannot be evaluated denies: P08's two rules, here also for the typed
  entries. An inherit-only `OWNER RIGHTS` entry leaves the owner its rights. That
  `NtCompareTokens` ignores the order is Learn's; that groups and privileges with
  other attributes make two tokens different is inferred.
- **Integrity** (amends D1300). The access check asks for it before the DACL
  (Learn, "Mandatory Integrity Control"; [MS-DTYP] 2.5.3.3): a token below the
  object's label gets the read and execute rights of the call's mapping only, by
  the label's policy, and an object without a label is a medium one. So nothing
  changes for a medium token and what is not labelled higher. Only the
  `AccessCheck` family has a security descriptor at hand: opening an object,
  file, key or process looks at neither its DACL nor its label, whatever the
  token (`limit integrity-at-open`). Inferred: a label whose policy forbids
  nothing leaves everything; one that cannot be read is none.
- **Extended attributes** are kept in the xattr `user.minwine.ea` of the file,
  whose host file system bounds them (`limit ea-size`). Names are kept in upper
  case; `EaSize` is 4 and each entry's name, NUL, value and 4 bytes (inferred).
  A file made with a list that cannot be stored is deleted again. An overlay
  file refuses them, copying a file does not copy them, and a directory's
  listing says 0.
- **Reserve objects** exist (amends D349, which said that none can): the native
  runs show both types made, an APC reserve used again after its APC ran, and an
  object of another type refused with `STATUS_OBJECT_TYPE_MISMATCH`. For
  completion packets the same is inferred. With a port that processes share a
  reserve is never in use (`limit reserve-shared-port`). A reserve takes no name:
  `STATUS_OBJECT_NAME_INVALID` (known only from Wine).
- **`NtQueryInformationAtom`** cuts a name the buffer has no room for: it
  succeeds, with the bytes returned as `NameLength`. Only a buffer without room
  for one character is `STATUS_BUFFER_TOO_SMALL`, with the name's whole length in
  the structure. Both are known only from Wine; that the return length stays that
  of the whole name is inferred.
- **Inherited handles** (amends D274). A child also gets directories, links,
  private namespaces, the `\KnownDlls` objects, sessions, activity references,
  mailslots and tokens; `\Device\Null` and the CNG device keep their identity.
  A token crosses as it is at that moment: a later change through one handle does
  not reach the other process (`limit token-inherit`). A state change object or
  reserve acts on threads, processes and queues of the process that made it, so an
  inheritable one still ends the creation with `STATUS_NOT_SUPPORTED` (`limit
  inherit-process-state`), as job, key, keyed event, process, thread and shared
  GPU handles did before. The child bootstrap is version 9.
- **`PEB.SessionId`** is 1, the session every other answer gives, and so are a
  named pipe's session ids (amends D347, which had 0 for both).
- **A create that loses a race** for a name to another process (amends D1257). What
  D1257 decided for events, mutants, semaphores and sections holds for
  directories and links as well. A section takes its reference to the winner's
  under the lock that shows the name is taken, so it does not look again.
- **`NtExtendSection`** makes a file's section, and the file, larger. What the
  disk has no room for is `STATUS_DISK_FULL`, as for a file made longer. The
  pagefile's is `STATUS_SECTION_NOT_EXTENDED` (inferred). A child that inherited
  the section keeps the size it had (`limit extend-section-inherited`).
- **The session** is `\KernelObjects\Session1`, which a user looks at and does
  not change (inferred). **An activity reference** holds nothing, because minwine
  suspends no process for its lack of activity.
- **A mailslot** is a datagram socket in the named pipes' directory (D284), so
  processes of one prefix share it. A message is read whole; one longer than the
  buffer is `STATUS_BUFFER_TOO_SMALL` and stays (Learn). A read that waited its
  time ends with `STATUS_IO_TIMEOUT`, on the reactor too. Inferred: a NULL
  `ReadTimeout` waits without bound, a positive one is an invalid parameter, as
  are a message above the maximum and the wrong direction, and a write to a
  mailslot that is closed is `STATUS_FILE_CLOSED`. At most 4,096 messages wait,
  or fewer if the host's socket holds less: a write past that is
  `STATUS_INSUFFICIENT_RESOURCES` (`limit mailslot-queue`). A client's query
  succeeds (known only from Wine) with what the server's gives (inferred); it
  cannot set the timeout (inferred).
- **advapi32's token functions** (amends D1281, which left them to this package).
  `DuplicateToken`, `DuplicateTokenEx`, `SetTokenInformation`, `PrivilegeCheck`,
  `AdjustTokenGroups`, `CreateRestrictedToken`, `ImpersonateAnonymousToken`,
  `AccessCheckByType` and `AccessCheckByTypeResultList` are in kernelbase
  (`tokens.rs`) over D1300's calls, and advapi32 forwards them. Inferred:
  `AdjustTokenGroups` leaves the last error `ERROR_NOT_ALL_ASSIGNED` or 0 on
  success, as Learn says of `AdjustTokenPrivileges`; the statuses in
  `AccessStatusList` are Win32 errors; `RtlNtStatusToDosError`'s answers for
  `STATUS_CANT_DISABLE_MANDATORY`, `STATUS_CANT_ENABLE_DENY_ONLY` and
  `STATUS_INVALID_LABEL` are the errors of the same names.
- **What else D1281 left open.** `ImpersonateLoggedOnUser` duplicates a primary
  token, so a restricted one stays restricted. D1300 grants a program
  `TOKEN_ALL_ACCESS` to its own token. `ImpersonateNamedPipeClient` gives a copy
  of the user's token, not of the client thread's (`limit pipe-client-token`).
- **`TokenGroupsAndPrivileges`** is translated for a 32-bit program (amends
  D1282, which refused it).
- **Refusals.** The audit calls, `NtCreateToken` and `NtLockRegistryKey` answer
  `STATUS_PRIVILEGE_NOT_HELD`, since no user's token has the privilege; the
  transacted opens fail as no transaction can exist (D307).
- **A read tried from the page cache** (D392) is a regular file's only. A HID
  collection's asynchronous read without an offset ended the process with a host
  panic before.

## Left out

Each with its `Zw` name:

- `NtCreateProcess`, `NtCreateProcessEx`: a process is made by
  `NtCreateUserProcess`'s path only; one from a bare section has no launcher.
- `NtSaveMergedKeys`: needs two hives merged into one file.
- `NtGetNlsSectionPtr`, `NtInitializeNlsFiles`: minwine has no NLS files to map.
- `NtTranslateFilePath`: ARC and EFI paths of boot entries, which do not exist.
- `NtQuerySecurityPolicy`: its classes and values are not documented.
- `FSCTL_MAILSLOT_PEEK`: its use of the two buffers is not documented.

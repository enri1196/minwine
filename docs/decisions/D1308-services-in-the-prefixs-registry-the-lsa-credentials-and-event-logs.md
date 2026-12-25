# D1308. The service database, the LSA's policy, credentials, event logs and tracing are advapi32's own work over the prefix (amends D880)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine has no service control manager, no LSA process, no event log service
and no trace sessions. advapi32 does what those processes keep in storage
itself, in the prefix, and what needs a running process fails with an error
Learn documents. Nothing here acts on the host. Decided by the agent that
built the package P09, and flagged for review in the pull request. Where a
rule says *inferred*, no source states it and a native run should settle it.

## Services

The database is `HKLM\SYSTEM\CurrentControlSet\Services` with the values
Learn's `CreateServiceW` lists. D880's rule that no service exists
(`limit services-none`) no longer applies.

- A program can create, open, configure, list, secure and delete services.
  Accounts' passwords are neither stored nor checked.
- **Nothing starts a service.** `StartService` checks for a disabled service
  and a missing dependency, then fails with `ERROR_SERVICE_NO_THREAD` and a
  log line. Every service is stopped, and automatic starts and failure
  actions do not happen. To run services in the background needs a process
  that lives as long as the prefix is in use, a channel to it and a rule for
  who starts it; that is its own design and is not proposed here.
- `StartServiceCtrlDispatcher` is
  `ERROR_FAILED_SERVICE_CONTROLLER_CONNECT`, the answer Learn gives for a
  program run from a console.
- Security descriptors are stored and read. Nothing is checked against them
  (D89); a handle still has only the access it was opened with.

| limit | what is missing |
|---|---|
| `services-start` | no service runs, so none has a status handle |
| `services-handles` | at most 512 open handles in a process |
| `services-config2` | triggers and the preferred node: `ERROR_INVALID_LEVEL` |
| `services-delete` | the key goes at once; only this process knows that the name is marked for deletion |
| `services-notify` | only this process's changes are told |

Inferred: another computer is `RPC_S_SERVER_UNAVAILABLE`; the queried path has
its variables expanded; a tag without a group is `ERROR_INVALID_PARAMETER`;
`NotifyServiceStatusChange` without a suffix is the W form; `WaitServiceState`,
which has no Learn page, returns `ERROR_TIMEOUT` and `ERROR_CANCELLED`; a
launch protection is refused with `ERROR_INVALID_IMAGE_HASH`; the layout of
the `FailureActions` value.

`CreateServiceEx` and `EnumServiceGroupW` are left out: no header or Learn
page gives their parameters.

## The LSA

The policy database is kept under `HKLM\SOFTWARE\minwine\LSA`: `Accounts`
has a key for each SID, `Secrets` one for each private data name (the SHA-256
of the name in upper case), `Policy` the policy's descriptor. The prototypes
Learn does not have come from phnt's `ntlsa.h`. Names, SIDs and privileges are
those the `Lookup*` functions already know.

**Private data is encrypted by the prefix's own DPAPI (D959), whose keys lie
in the same prefix.** Whoever can read the prefix can read it. Windows
protects it with a key that only the system can read.

| limit | what is missing |
|---|---|
| `lsa-accounts` | Windows' default accounts and their rights: the database starts empty |
| `lsa-rights` | a right given to an account changes no token and no logon; a privilege's attributes are not stored |
| `lsa-handles` | at most 256 open handles in a process |
| `lsa-names` | no domains, no other computer |
| `lsa-mappings` | `LsaManageSidNameMapping`: `STATUS_INVALID_PARAMETER`, its failure on Learn |
| `lsa-classes` | the obsolete policy classes, and every change but the server role: `STATUS_NOT_IMPLEMENTED` |

Inferred: another computer is `RPC_NT_SERVER_UNAVAILABLE`; a NULL pointer or
a counted string of an odd length is `STATUS_INVALID_PARAMETER`; a domain's
relative id is all ones; an unknown SID of this computer's domain is named by
eight hexadecimal digits; the case of a private data name does not matter;
`LsaDelete` closes the handle; the default descriptors; `LsaOpenPolicySce` is
`LsaOpenPolicy`; the workgroup is `WORKGROUP`; the EFS and Kerberos policies
are `STATUS_OBJECT_NAME_NOT_FOUND`; an undefined system access bit is refused;
`LsaNtStatusToWinError` gives the Win32 error of the same name for the six
statuses it did not know.

`LsaProfileDeleted` and `LsaValidateProcUniqueLuid` are left out: no header or
Learn page gives their parameters.

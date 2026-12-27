# D1308. The service database, the LSA's policy, credentials, event logs and tracing are advapi32's own work over the prefix (amends D880)

- **Status:** active
- **Recorded:** 2026-12-25
- **Milestone:** M11
- **Amended by:** D1417, D1421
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

`SERVICE_TYPE_ALL` is 0x3FF, as in the SDK's `winnt.h`, so a program may list
with `SERVICE_PKG_SERVICE` (0x200). Windows run 51923981536 takes 0x30, 0x3F,
0xFF, 0x33F and 0x3FF, and refuses 0, 0x400, 0x7FF, 0x800 and 0xFFFFFFFF with
`ERROR_INVALID_PARAMETER`
(`docs/m11-evidence/base-api-waves/r1/probes/m11_waves_token_probe-stdout.txt`,
section `services`), as minwine does. No service has the type 0x200 here, and
`CreateService` refuses it (inferred: its page does not have it).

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

## Credentials

The user's credentials are kept under `HKCU\Software\minwine\Credentials`,
one value each. Nothing reaches the host's keyring, and nothing signs in
anywhere with them.

**What is stored, and how.** The secret of a credential is encrypted by the
prefix's own DPAPI (D959). Its keys lie in the same prefix, so whoever can
read the prefix can read the secret; Windows protects it with the user's
password. The names, comments and attributes are in clear text. The PIN of a
certificate credential is not stored at all.

- `CRED_PERSIST_SESSION` credentials are in a volatile key. minwine has no
  logon session, so they are visible to all programs of the prefix and stay
  until the computer starts again.
- A domain credential is read without its secret, which Learn keeps for the
  authentication packages.
- The text forms of `CredMarshalCredential` and `CredProtect` are minwine's
  own: `@@`, a letter and base64url. Learn calls them opaque and does not
  document them. A text made on Windows is not read here, nor the reverse.
- advapi32 wipes its own copies of a decrypted secret, an LSA secret's too,
  before their memory is free. The copy the program gets is the program's.

| limit | what is missing |
|---|---|
| `credentials-session` | the end of a logon session |
| `credentials-best` | `CredFindBestCredential` takes only the very name; Learn does not say how others rank |
| `credentials-extended` | domain functions do not look for `CRED_TYPE_DOMAIN_EXTENDED` |
| `credentials-resolve` | `CRED_ALLOW_NAME_RESOLUTION` resolves nothing |
| `credentials-text` | Windows' own text forms |

Inferred: a secret longer than 2560 bytes is `RPC_X_BAD_STUB_DATA`, which
programs report; an undefined flag, or `CRED_FLAGS_USERNAME_TARGET` for a
type without it, is `ERROR_INVALID_FLAGS`; other bad members, NULL pointers
and unknown types are `ERROR_INVALID_PARAMETER`; a user name without a domain
is taken for a domain credential; the namespaces are `LegacyGeneric:target=`
and `Domain:target=`, and reading and deleting take a name with its
namespace; a filter without an asterisk is the name itself; the counts that
`CredProtect` and `CredUnprotect` give on success.

## Event logs

`ReportEvent` writes the event to a log of the prefix, and `ReadEventLog`,
`BackupEventLog` and the rest read it. This replaces D880's rule that an
event is only a line of minwine's log; that line is still written. There is
no service, so advapi32 keeps the files: `Windows\minwine\EventLog\<log>.evt`
(a hash for a name with other characters than letters, digits, `-`, `_` and
spaces), in the event log file format that Learn documents. The program that
reads or writes a log has `<log>.lock` beside it open alone, which is the
lock. The times a log was cleared or started again are counted in
`HKLM\SOFTWARE\minwine\EventLog\<log>`: a handle from before the last time
cannot read it.

**What a program that ends midway leaves.** Clearing a log, dropping its
oldest events and starting it again write `<log>.new`, flush it and rename it
over the log, so the old log or the new one is there. An event is added in
place, the record first and the header last, so the log has it or does not.
An added event is not flushed: after a power loss the log may be damaged.

**A damaged log is started again** by the next event, with a line in minwine's
log. The whole log is checked before an event is added: the header, the
chain of records and what each record's offsets and lengths point at.

A source belongs to the log under `Services\EventLog` that has its key, else
to the Application log, as Learn says.

| limit | what is missing |
|---|---|
| `eventlog-size` | a log has 1 MB and drops its oldest events; `MaxSize` and `Retention` in the registry are not looked at |
| `eventlog-notify` | `NotifyChangeEventLog` is told of this process's events only, for 32 handles |
| `eventlog-handles` | 64 handles in a process |

Backups are in the documented format too. What Windows writes since Vista
(`.evtx`) is another, and is not read.

Inferred: another computer is `RPC_S_SERVER_UNAVAILABLE`; an unknown event
type and NULL strings that are counted are `ERROR_INVALID_PARAMETER`, and one
NULL string is an empty one; an event's strings together are at most 128 KB,
else `RPC_S_INVALID_BOUND`; the Security log and a backup cannot be written,
`ERROR_ACCESS_DENIED`; a record to seek that is not there is
`ERROR_INVALID_PARAMETER`; reading on in the other direction gives the last
record again; the oldest record of an empty log is 0; a log read after it was
cleared is `ERROR_EVENTLOG_FILE_CHANGED`, and its numbers start at 1 again; a
backup over a file that is there is `ERROR_ALREADY_EXISTS`; a damaged file is
`ERROR_EVENTLOG_FILE_CORRUPT`; an event written with a log's own handle has the log for
its source; reading without a direction goes forwards; no privilege is
checked.

## Event tracing

No trace session exists (D771, D1277). A provider's functions are ntdll's,
which advapi32 forwards to. The others:

- `StartTrace` checks its arguments and is refused with
  `ERROR_NO_SYSTEM_RESOURCES`, what Learn has for a system with no room for
  another session.
- `ControlTrace` and its older forms say `ERROR_WMI_INSTANCE_NOT_FOUND`: the
  session is not running. `QueryAllTraces` succeeds with none.
- `OpenTrace` gives a handle for a session's name, and `ProcessTrace` says
  that the session is not running, where Learn has that error.
- `TraceEvent` and `TraceEventInstance` check the event and say
  `ERROR_INVALID_HANDLE`.

| limit | what is missing |
|---|---|
| `tracing-sessions` | sessions, so nothing enables a provider (`EnableTrace*`) |
| `tracing-files` | reading `.etl` files, whose format Learn does not document: `ERROR_BAD_PATHNAME` |
| `tracing-providers` | the computer's providers (`EnumerateTraceGuids*`): `ERROR_NOT_SUPPORTED`, which Learn does not list |
| `tracing-rights` | rights to a provider or session (`EventAccess*`): nothing would obey them, so none are kept, `ERROR_ACCESS_DENIED` |

Inferred: `EnableTrace*` says `ERROR_INVALID_PARAMETER` for every session id,
as Learn has it for 0; an unknown control code is `ERROR_INVALID_PARAMETER`;
`OpenTrace` does not ask whether the session runs.

## Logons, shutdowns, encrypted files

Nothing here acts on the host: no password is checked, nothing shuts down or
locks the computer, and no file is encrypted.

- `LogonUser*` and `CreateProcessWithLogonW` do not read the password. The
  prefix's user has none, and Windows' default policy refuses such an account
  every logon but the console's: `ERROR_ACCOUNT_RESTRICTION`. Any other
  account is `ERROR_LOGON_FAILURE`. `LOGON32_LOGON_NEW_CREDENTIALS`, which
  checks nothing on Windows, is refused too: nothing would use the
  credentials.
- `CreateProcessAsUser` and `CreateProcessWithTokenW` start a process when the
  token is a primary one of the prefix's user at the same integrity level, or
  (the first) NULL, else `ERROR_PRIVILEGE_NOT_HELD`. `limit process-token`:
  the new process has the usual token, so groups and privileges that were
  taken from the one given are there again. A handle with `TOKEN_QUERY` is
  enough: a program gets no other rights to a token yet (D543), so today it
  can only give its own.
- `InitiateShutdown` is `ERROR_ACCESS_DENIED`, as `InitiateSystemShutdown`
  (D1230), and `AbortSystemShutdown` finds no shutdown in progress.
- The volume's file system has no encryption, as `GetVolumeInformation` says:
  `FileEncryptionStatus` answers `FILE_SYSTEM_NOT_SUPPORT`, `EncryptFile` is
  `ERROR_VOLUME_NOT_SUPPORT_EFS`, and `DecryptFile` succeeds, as Learn has it
  for a file that is not encrypted.
- `GetCurrentHwProfile` gives one undocked profile, whose GUID is made at
  random once in a prefix and kept under `Control\IDConfigDB`, where Windows
  keeps it.

Inferred: the errors of `LogonUser*` and `AbortSystemShutdown`;
`ERROR_INVALID_LOGON_TYPE` for an unknown type; a read-only file is found
before the file system is; the profile's name, "Undocked Profile".

## Left out

`EventWriteStartScenario`, `EventWriteEndScenario`, `CreateServiceEx`,
`EnumServiceGroupW`, `LsaProfileDeleted` and `LsaValidateProcUniqueLuid` have
no declaration in Learn, the SDK's headers or phnt. No Wine or ReactOS file
was opened.

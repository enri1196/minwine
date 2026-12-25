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

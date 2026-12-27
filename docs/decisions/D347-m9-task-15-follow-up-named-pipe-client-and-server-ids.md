# D347. M9 Task 15 follow-up: named-pipe client and server ids

- **Status:** active
- **Recorded:** 2026-11-17
- **Milestone:** M9
- **Amended by:** D1121, D1301
- **Superseded by:** —

**Decision.** kernel32 exports `GetNamedPipeClientProcessId`,
`GetNamedPipeClientSessionId`, `GetNamedPipeServerProcessId` and
`GetNamedPipeServerSessionId` as its own code (Windows' kernelbase does not
export them: npipe-id probe run r1). The client's ids come from
`FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE` with the names `ClientProcessId` and
`ClientSessionId`, which `NtFsControlFile` answers on a pipe end as Windows
does. The server's ids come from a private request,
`FSCTL_MINWINE_PIPE_SERVER_ATTRIBUTE` (0x00112000, names `ServerProcessId`
and `ServerSessionId`, `docs/abi.md`): on Windows neither of the public
attribute requests answers them to a program (`FSCTL_PIPE_GET_PIPE_ATTRIBUTE`
is `STATUS_ACCESS_DENIED`, the connection and handle attributes
`STATUS_NOT_FOUND`), so how Windows' kernel32 reaches them is not
observable, and minwine does not invent a public answer the native runs
contradict. The user asked on 2026-11-17 for these Task 15 rows to be
implemented; targets stay `later` (D224).

**Evidence.** `m9_npipe_id_probe`, workflow `m9-inherit-windows`, Windows
Server 2025 24H2 build 10.0.26100.33674: r1 44077468717 (no hashes), r2
44079918869 (the fixture's expectations),
`docs/m9-evidence/task15-npipe-id-probe-r{1,2}-windows`.

**Rules from the runs.**
- The server's id is the process that created the instance, at once (also
  while listening). The client's is the process that opened the client end,
  from the connection until the server disconnects or listens again; with
  none, the client functions fail with `ERROR_NOT_FOUND`. An inherited or
  duplicated client handle does not change it (run r2 inherit: the opener).
  A client end sees the server's id; a child's ids are its Windows process
  id (the family ids, D272).
- An anonymous pipe's both ends report its creating process for both ids.
- A file or a console handle: `ERROR_INVALID_FUNCTION`; an event, a bad or
  closed handle: `ERROR_INVALID_HANDLE`. A NULL process-id output is
  `ERROR_INSUFFICIENT_BUFFER` (the request gets no room); a NULL session-id
  output faults.
- `FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE`: the name must end with its NUL
  (else `STATUS_INVALID_PARAMETER`), is matched exactly
  (`STATUS_NOT_FOUND`), and the output needs 4 bytes
  (`STATUS_BUFFER_TOO_SMALL`); `Information` is 4. A refusal completes the
  request: the `IO_STATUS_BLOCK` holds it. `FSCTL_PIPE_GET_PIPE_ATTRIBUTE`
  answers the client attribute names with success and no data and every
  other name with `STATUS_ACCESS_DENIED`; `FSCTL_PIPE_GET_HANDLE_ATTRIBUTE`
  knows none.

**Where the ids live.** An end keeps the ids it knows (`PipeState::ids`);
a named pipe's slot record in its `lock` file (D284) gains the server's and
the client's Windows process ids (offsets 20 and 24 of the 32-byte record),
written by the server at creation and by the client at its connection, the
client's cleared at a disconnect or a new listen. So a server end in one
process sees a client in another.

**Differences kept.**
- *Sessions.* minwine's session id is 0, the PEB's `SessionId` (which
  minwine leaves 0, and which `ProcessIdToSessionId`, a post-M9 row, would
  report); Windows reports the logon session (2 on the runner).
- *Pending.* On an overlapped handle Windows returns `STATUS_PENDING` and
  completes the attribute request later; minwine completes it at once.
- *Received ends.* An end that came to a process by inheritance or
  duplication does not carry the ids (the transfer format, D271, has no
  field for them): its own queries are `ERROR_NOT_FOUND`. The server end's
  view of such a client, kept in the slot record, is right.
- *A peer outside the family* (another root launch in the same prefix):
  its process id is from its own family's numbering, so it may equal one in
  this family; the session is 0 for both.
- A reconnected server end asked before its overlapped listen completed
  reports the new client here; Windows reports none yet (run r2
  ids-server-reconnected).

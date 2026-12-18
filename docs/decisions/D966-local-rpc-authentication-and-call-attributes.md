# D966. Local RPC authentication and call attributes: the documented local services accepted, no credential checked

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

`RpcBindingSetAuthInfo(Ex)` and `RpcServerRegisterAuthInfo` accept the
authentication services an ncalrpc binding can use on Windows:
`RPC_C_AUTHN_NONE` (0), `RPC_C_AUTHN_GSS_NEGOTIATE` (9),
`RPC_C_AUTHN_WINNT` (10), `RPC_C_AUTHN_GSS_KERBEROS` (16) and
`RPC_C_AUTHN_DEFAULT` (taken as WINNT). Any other service is
`RPC_S_UNKNOWN_AUTHN_SERVICE`, Learn's error, not a fake success. No
credential is exchanged or checked: minwine has no security boundary
(D89); both ends are the same user's processes.

## Rules

- A client's service, level (`RPC_C_AUTHN_LEVEL_DEFAULT` is packet
  privacy, inferred for ncalrpc) and its QOS impersonation level travel in
  the bind's `sec_trailer` with a 4-byte `auth_value`; the server records
  them per connection. A level above 6 is `RPC_S_UNKNOWN_AUTHN_LEVEL`; an
  authorization service other than none, name, DCE or default
  `RPC_S_UNKNOWN_AUTHZ_SERVICE`. A bind naming a service the server does
  not accept gets a bind_nak (reason 8), which the client reports as
  `RPC_S_UNKNOWN_AUTHN_SERVICE`.
- `RPC_IF_ALLOW_SECURE_ONLY` refuses calls below
  `RPC_C_AUTHN_LEVEL_CONNECT` with `RPC_S_ACCESS_DENIED`. An interface's
  security callback runs once per connection and interface; a status
  other than `RPC_S_OK` refuses the call with `RPC_S_ACCESS_DENIED`.
- `RpcServerInqCallAttributes(A/W)` fills `RPC_CALL_ATTRIBUTES` V1 to V3
  for the call in progress (its handle, or NULL on the calling thread):
  level, service, `IsClientLocal` = `rcclLocal`, `ProtocolSequence` =
  `rpcpsLrpc`, `OpNum`, `InterfaceUuid`, and with `RPC_QUERY_CLIENT_PID`
  the client's process id from the pipe (`FSCTL_PIPE_GET_CONNECTION_ATTRIBUTE`
  "ClientProcessId"). `CallStatus` = in progress and `CallType` = normal
  are inferred. An unauthenticated call is `RPC_S_BINDING_HAS_NO_AUTH`
  unless `RPC_QUERY_NO_AUTH_REQUIRED` (Learn). The server and client
  principal names, the local address and the client identifier are not
  implemented: asking for them is `RPC_S_CANNOT_SUPPORT`.
- Not implemented, failing with `RPC_S_CANNOT_SUPPORT`: type managers by
  object type (a non-nil `MgrTypeUuid`), and `RpcMgmtStopServerListening`
  through a binding (stopping another process's server).

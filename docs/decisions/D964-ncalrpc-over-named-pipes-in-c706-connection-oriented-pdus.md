# D964. ncalrpc over named pipes in C706's connection-oriented PDUs: endpoint names, connections, faults, listening

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

An ncalrpc endpoint is the named pipe `\\.\pipe\minwine-lrpc\<port>`,
where `<port>` is the endpoint without a leading `\RPC Control\` (ASCII
case ignored). A connection carries the connection-oriented PDUs of C706
chapter 12 (MS-RPCE 2.2.2): bind, bind_ack, bind_nak, alter_context,
alter_context_resp, request, response, fault, with fragments. This is
minwine's own wire between its own processes; Windows carries ncalrpc on
ALPC ports in `\RPC Control`, which minwine does not model (D963).

## The transport

- **Endpoint.** `RpcServerUseProtseqEp` creates the first pipe instance
  with `FILE_FLAG_FIRST_PIPE_INSTANCE`; a pipe that already exists (this
  process or another) is `RPC_S_DUPLICATE_ENDPOINT`, as a second server on
  an ALPC port name is on Windows (inferred). A port of `\RPC Control\name`
  and of `name` is the same one (inferred: Windows' ncalrpc endpoints are
  port names in that directory). An empty endpoint, one with a NUL, or one
  too long for a pipe name (234 characters) is
  `RPC_S_INVALID_ENDPOINT_FORMAT`.
- **Threads.** Each endpoint has a listening thread from
  `RpcServerUseProtseqEp` on; each connection has a worker thread that
  reads its PDUs and runs its calls one after another.
- **Framing.** Byte-mode pipes. A fragment is read as its 16-byte header,
  then the rest of `frag_length`. Fragments are at most 4280 bytes (the
  bind offers 4280 each way, a server's answer is clamped to 1432..4280);
  a call's stub data is at most 64 MiB in all.
- **Client connections.** A binding keeps idle connections and reuses one
  for the next call; a connection that broke is closed. A new connection
  binds; another interface on a connection uses alter_context.
- **Negotiation.** A server takes NDR64 when the client offers it and the
  interface has it, else NDR 2.0 (the x64 runtime's preference). An
  interface matches by UUID and major version, its minor version at least
  the client's (C706).
- **Authentication** travels in the bind's `sec_trailer` (D966).

## Calls and faults

- A request names its context, opnum and, with `PFC_OBJECT_UUID`, the
  binding's object UUID. The server dispatches through the interface's
  dispatch table with an `RPC_MESSAGE` as Windows' runtime fills it
  (`Handle`, `Buffer`, `BufferLength`, `ProcNum`, `TransferSyntax`,
  `RpcInterfaceInformation`, `ManagerEpv`).
- The runtime's own errors travel as C706's NCA codes and the client
  reports their Win32 codes: an unknown interface `nca_s_unk_if` →
  `RPC_S_UNKNOWN_IF`, an opnum past the dispatch table
  `nca_s_op_rng_error` → `RPC_S_PROCNUM_OUT_OF_RANGE`. An exception in the
  stub or the manager faults with its exception code, which the client
  raises (D967).
- A client that cannot reach the pipe gets `RPC_S_SERVER_UNAVAILABLE`; a
  connection broken during a call is `RPC_S_CALL_FAILED` (after sending)
  or `RPC_S_CALL_FAILED_DNE` (before).
- `RpcMgmtIsServerListening(binding)` calls the DCE management interface
  (`afa8bd80-7d8a-11c9-bef4-08002b102989` v1.0, opnum 2,
  `rpc__mgmt_is_server_listening`) on the server, which answers from its
  own state. A server that cannot be reached is `RPC_S_NOT_LISTENING`
  (inferred; the SDK only loops until `RPC_S_OK`). With NULL it answers
  for this process.
- Before `RpcServerListen`, or after `RpcMgmtStopServerListening`, calls
  to an interface without `RPC_IF_AUTOLISTEN` fault with
  `RPC_S_NOT_LISTENING` (inferred).
- The first 64 successful calls of a process, and every failed one, write
  a `rpcrt4: call <interface> op <n> status <code>` log line; endpoints
  and interfaces are logged when registered.

## Rules out

- Cancels, `ORPHANED`, multiplexed connections and shutdown PDUs are read
  and ignored or end the connection; a client never sends them.
- `MaxCalls` and the endpoint security descriptor are not applied (D89).

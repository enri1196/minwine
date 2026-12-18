# D963. A local RPC runtime in rpcrt4: ncalrpc between minwine processes, MIDL's interpreted stubs, logic in crates/rpc (amends D808)

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

minwine's rpcrt4.dll gets a full local RPC runtime: the `ncalrpc`
protocol sequence between minwine processes (D964), MIDL's interpreted
client and server stubs in NDR 2.0 and NDR64 (`NdrClientCall2`,
`NdrClientCall3`, `NdrServerCall2`, `NdrServerCallAll`, D965), local
authentication (D966), and the UUID, string-binding, binding, server and
management functions God of War Ragnarök's `PsPcSdk.dll` and its helper
processes import. The user made this call on 2026-12-18 ("Full local RPC
runtime"), over the smaller choices of failing visibly or answering only
the start-up calls.

## Context

- Run `target/gowr-work/runs/write1` stopped at
  `rpcrt4.dll!UuidToStringA is not implemented`. rpcrt4 exported only
  `UuidCreate` (D808).
- `PsPcSdk.dll` (the client) imports `NdrClientCall3`, `RpcBindingFree`,
  `RpcBindingFromStringBindingA`, `RpcBindingSetAuthInfoExA`,
  `RpcBindingSetObject`, `RpcMgmtIsServerListening`,
  `RpcStringBindingComposeA`, `RpcStringFreeA`, `UuidCreate` and
  `UuidToStringA`. The SDK's servers (`PsPcSdkUI.exe`, `VoiceChat`,
  `WebView`, `UpdateChecker`, `SttTts`) add `NdrServerCall2`,
  `NdrServerCallAll`, `RpcBindingInqObject`, `RpcMgmtStopServerListening`,
  `RpcServerInqCallAttributesA`, `RpcServerListen`,
  `RpcServerRegisterAuthInfoA`, `RpcServerRegisterIf2`,
  `RpcServerUnregisterIf` and `RpcServerUseProtseqEpA`. Other DLLs of the
  game import `UuidToStringW`, `UuidFromStringW` and `RpcStringFreeW`.
- All 470 procedures of the Sony binaries' interfaces (both transfer
  syntaxes) parse with the interpreter of D965 (a scratch harness over the
  images' format strings; not filed).

## Decision

- The PDU format, string bindings, UUID text and the NDR engine live in
  `crates/rpc`: `no_std` with `alloc`, generic over the allocator,
  host-tested. It touches no guest address: the guest supplies memory,
  allocation and the transport through a trait.
- `guest-dlls/rpcrt4` holds the exports: binding handles, the pipe
  transport, the server's threads, and the stub entry points. It imports
  ntdll, kernelbase and bcryptprimitives (`xtask/src/checks.rs` lists the
  direction).
- UUID text is the 36-character form, lower case out, either case in, no
  braces; `UuidFromString(NULL)` is the nil UUID (Learn). The ANSI forms
  carry one byte per character and round-trip other bytes unchanged.
- Strings rpcrt4 returns come from the process heap; `RpcStringFree`
  frees them and sets the pointer NULL.

## What it rules out

- ALPC is not modelled: the `NtAlpc*` calls stay
  `STATUS_NOT_IMPLEMENTED`. ncalrpc is carried on named pipes (D964).
- No other protocol sequence (`ncacn_ip_tcp`, `ncacn_np`, `ncacn_http`
  and the others Learn names): they are `RPC_S_PROTSEQ_NOT_SUPPORTED`.
- No DCOM: the WinUI proxy-stub entry points (`CStdStubBuffer_*`,
  `NdrDllGetClassObject`, `IUnknown_*_Proxy`, `NdrOle*`) stay absent, and
  object procedures (`Oi_OBJECT_PROC`) fail visibly (D965).
- No endpoint mapper, no dynamic endpoints, no asynchronous RPC, no pipes
  (`[pipe]` parameters).

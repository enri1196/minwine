# D967. RPC exceptions and rpcrt4's own assembly: the variadic client entries and the guarded call live in rpcrt4's ptr.rs

- **Status:** active
- **Recorded:** 2026-12-18
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

rpcrt4's three pieces of assembly live in `guest-dlls/rpcrt4/src/ptr.rs`,
its one `unsafe` file, not in guest-common:

- `NdrClientCall2` and `NdrClientCall3` are variadic. Their entries store
  the register arguments into the caller's home slots, so the procedure's
  arguments lie in memory in order (a float argument of a variadic call is
  in its integer register too, Win64), and call the Rust halves with the
  address of the first one, in a frame with unwind data, so an exception
  raised in the Rust half unwinds through them to the program's
  `RpcTryExcept`. They are exported through a `.drectve` directive beside
  them (exports.def lists them).
- `minwine_rpc_invoke` calls a routine with an argument area (the first
  four slots also in XMM0 to XMM3, for float parameters) in a frame whose
  language handler catches every exception: it unwinds to the frame with
  `RtlUnwindEx`, and the call returns the exception code.

No other DLL needs either; guest-common keeps only what several DLLs
share (D682), and the guarded call's handler needs rpcrt4's import of
`RtlUnwindEx`.

## Exceptions

- A failed client call raises its status as a noncontinuable exception
  (`RpcRaiseException`), as stubs without `[comm_status]` or
  `[fault_status]` do (Learn: "RpcRaiseException"); the status comes from
  the transport, the server's fault, or the stub.
- On the server, the call to the manager routine runs in the guarded
  call: an exception there frees the call's memory and re-raises; the
  dispatch of the whole stub runs in a guarded call too, so any exception
  in the stub or the manager becomes a fault PDU with the exception code,
  and the server goes on. Windows' runtime maps some exception codes to
  NCA codes on the wire (for example a divide by zero); minwine sends
  every code unchanged (inferred; not observed).

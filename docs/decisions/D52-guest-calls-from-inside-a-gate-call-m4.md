# D52. Guest calls from inside a gate call (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** —
- **Superseded by:** —

`DllMain`, TLS callbacks and FLS callbacks are guest code that the runtime calls while it handles a gate call (`LdrLoadDll`, `LdrUnloadDll`, `LdrShutdownProcess`, process start). D39's gate allowed nested `call_entry`; M4 uses it:

- `sys::gate::call_nested(entry, args)` runs `entry` on the guest stack, below the frame of the guest's own call (the guest `rsp` is passed to the dispatcher), and re-arms the gate's host-stack slot below the current host frame, so the callee can make gate calls of its own. The slot is restored on return.
- Depth is bounded by `MAX_NESTING` (16), and each level needs `NESTED_STACK_RESERVE` (48 KiB) of host stack left. Past either, the call fails instead of overflowing.
- A callee that exits the process (`ExitProcess` from `DllMain`) unwinds every level: the exit propagates as `GuestReturn::Exited`.
- Outside a gate call (process start), the runtime enters the guest as for the entry point. Both paths are behind the runtime's `GuestCaller` trait, so dispatcher tests use a mock.

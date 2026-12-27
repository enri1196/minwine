# D1353. M11: rpcrt4 is typed, and a server that stops waits for its calls

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** rpcrt4.dll is converted as wininet was (D1352): its exports, its imports and its own functions say in their types what a pointer or a handle is, where they took a `u64`. The user approved the conversion on 2026-12-27. The runtime is still the one of D963 to D967: the same pipes, PDUs, formats and statuses.

**Types.** A `BindingHandle` is an `RPC_BINDING_HANDLE`, and no kernel `Handle`. An `IfSpec` points to an interface. The program's functions that rpcrt4 calls, `DispatchRoutine`, `ManagerRoutine`, `SecurityCallback`, `Allocate` and `Free`, are types with a `call` that has their arguments. A `Pipe` closes when it is dropped, and so do a connection and an event.

**Client bindings.** `BINDINGS.lock()` gives the live handles, with a lookup for each kind: `client(h)`, `call(h)`. A binding has a serial number that is never given again. A call takes a connection out of its binding and gives it back after, only if the handle still names the same binding, with the same authentication. Otherwise the connection closes.

**The server.** What was in several spin locks is one `Server` in one lock. A call is admitted in the same step that looks whether the server listens and the interface is registered, and it is in progress until its reply is sent. Threads that wait for calls have an event each, and are woken when what they wait for holds. No lock is held while the program's memory is read.

**What programs see.**
- `RpcServerListen` and `RpcMgmtWaitServerListen` returned as soon as the server was stopped. A program that then ended lost the replies of the calls that still ran. They wait for those calls now (Learn).
- `RpcServerUnregisterIf` did not wait for the interface's calls when it was asked to. With a NULL interface it also took out the auto-listen ones, which Learn says stay. A bad pointer raised an exception while a spin lock was held, and every later RPC call of the process then waited without end.
- A second thread in `RpcMgmtWaitServerListen` gets `RPC_S_ALREADY_LISTENING` (Learn).
- A binding freed during a call could pass its connection, to another server, on to a new binding that got the same address. A connection with the old authentication was used again after `RpcBindingSetAuthInfo` during a call. Learn forbids both to programs; other bindings and later calls are right now all the same.
- A client that came just as another left could find no server, because the endpoint had no pipe instance for a moment.
- Each client call that failed with an exception left memory behind.
- A 32-bit program's binding handles above 2 GB were refused.
- An endpoint whose listening thread cannot start is not left registered. Out of memory, rpcrt4's own allocations fail the call with `RPC_S_OUT_OF_MEMORY`; those inside `crates/rpc` still end the process.

**Left as it was.** An idle connection to a server that was started again fails one call before a new one is made. `RpcServerUnregisterIf` does not look at the manager type.

**What it rules out.** No function keeps an `RPC_BINDING_HANDLE` alone from one lock of the table to the next where it matters which binding it is. Nothing raises an RPC exception but the exported function itself, after what it made is dropped.

**Checks.** Case `m11_rpc_threads` has 21 checks and `m11_wow64_rpc_high` has seven. With the old DLL 13 and five of them fail; with the new one all pass, in 15 runs of the first program and ten of the second. One of the 13, a client that finds no server, fails in about one run of three. A thread that cannot start, a pipe instance that cannot be made and the lack of memory were not tested. There is no run on Windows yet. Throwaway programs called the exports with good, missing, wrong and freed arguments: 1112 lines of results in 64-bit and 1057 in 32-bit programs, the same from the old and the new DLLs. A call takes as long as before (41 µs against 42 µs, medians of 50), and so does a new connection (736 µs against 748 µs).

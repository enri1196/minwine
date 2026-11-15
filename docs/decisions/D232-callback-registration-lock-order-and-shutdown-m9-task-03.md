# D232. Callback registration, lock order and shutdown (M9 Task 03)

- **Status:** active
- **Recorded:** 2026-11-08
- **Milestone:** M9
- **Amended by:** D310
- **Superseded by:** —

Recorded 2026-11-08 before implementation. Callback contexts bind an entry,
module lease, Windows thread identity and registration generation. Invoke only
on the attached registered guest thread through its GuestCaller. Detach rejects
future calls; active invocations retain their module. A native SDL/audio callback
may enqueue owned work only. APC scheduling/alertability is Task 07; window
owner queues Task 04; audio worker creation and COM adapters Tasks 21/34.

Queue/registration mutexes protect only state transitions: release them before
SDL, guest calls or waiting. Never hold NT, VM, module-table or service locks
across a platform round trip. Existing reentrant loader serialization for DLL
notifications is preserved (D73); consumers register callbacks outside it.
Shutdown: Running -> Stopping (reject new work, cancel queued completions and
wake all waiters) -> WorkersDetached (invalidate callback admission, park guest
workers using existing D72/D95 semantics) -> ObjectsDestroyed (SDL owner quits
its subsystems) -> Stopped (release service). Blocked native I/O workers remain
parked/logically detached until one-run process exit as in D95; never join an
indefinitely blocked guest. Native quit events are input for later window policy,
not implicit ExitProcess. Test canceled waiters, stale generations, saturation,
timeout and simultaneous pending work/process termination.

### D232 implementation refinement: registration module lifetime

Before callback registration implementation: Task 03 registrations pin their
containing loaded PE module for the process lifetime using the existing loader
pin operation. Context detach immediately revokes invocation; it does not unpin
code that may still be referenced by queued callbacks. This is an explicit
conservative lifetime contract for the private bridge, not a change to public
FreeLibrary or an implementation of COM unload accounting. Tasks 04/07/34 must
retain that contract or introduce separately tested reference retirement before
allowing unloadable registrations. Register only an entry within the named
loaded image; unmapped/JIT callbacks need a later explicit owned-code lease.

### D230 validation refinements

The pre-existing lookup test's first unknown number moves from 81 to 83,
with positive assertions for both appended calls and unchanged retired-slot
checks. This follows append-only numbering, not a Windows behavior change.
The existing D79 host exception boundary remains: handled nested SEH resumes
inside the callback; an unhandled callback exception ends the process with its
full code. Neither Rust unwinding nor guest longjmp crosses a host frame.

### D231 generated report update required by the appended private calls

The first non-math CI run passed tests and strict API validation, then failed
STATUS.md freshness because its generated gateway table ends at 80. Task 03
instruction 2 appends 81–82; the common definition of done requires regenerated
reports as needed. Therefore regenerate api/STATUS.md with api-status --write.
Only its two private gateway rows may change: no API implementation status,
scope, reference data or export is promoted or hand-edited.

### D232 registration versus unload

Registration must serialize its loaded-range check and pin with the existing
reentrant loader lock, then take the module-table lock (loader -> modules).
Release both before invocation or platform waits. Otherwise a registration
could pin between release()'s unload plan and finish_unload()'s unmap. This is
part of the code-lifetime contract, not permission to hold the loader lock
across ordinary callbacks.

### D231 decoder-validation lockfile

The decoder fuzz workspace has its own lockfile. Running its required campaign
materializes the already selected D227 sys dependencies there (SDL3, rustix,
io-uring and their transitive dependencies); it introduces no new provider or
version choice. Retain the generated fuzz/Cargo.lock so the tested decoder
build is reproducible with --locked as well.

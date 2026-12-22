# D1077. A DLL freed while the process exits stays loaded (amends D55)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Once process shutdown has begun (`LdrShutdownProcess`),
`LdrUnloadDll`, and so `FreeLibrary`, of a loaded module returns success and
does nothing else: no reference is dropped, no module is detached and none is
unmapped. The shutdown's own list gives every module its one
`DLL_PROCESS_DETACH`. A handle that names no loaded module is still
`STATUS_DLL_NOT_FOUND`. Before shutdown D55's rule stands: the last reference
detaches and unloads.

**Context.** A DLL may hold a reference to itself and drop it at exit: GCC's
libstdc++ does so for the destructor of a `thread_local` object. The call then
comes from the DLL's own TLS callback or `DllMain`, and minwine unmapped the
code that was running: 0xC0000005, exit code 5. Freeing another DLL whose
detach was still to come left the shutdown's list pointing at unmapped memory.

**What is known, and from where.**
- Observed under the oracle (Wine 11.23), case `m11_exit_unload`: the calls
  succeed for the calling DLL, for one not detached yet and for one detached
  already; all stay loaded, and each detaches once.
- Inferred: that Windows answers the same. No native run has looked at it.
- Not looked at anywhere: a handle to no loaded module during shutdown.

**Rules out.** Deferring the unload to the end of the shutdown: the process
is about to go, and its memory with it.

# D1078. A DLL detaches once, whatever its detach does (amends D55)

- **Status:** active
- **Recorded:** 2026-12-22
- **Milestone:** M11
- **Amended by:** D1428
- **Superseded by:** —

**Decision.** A module's `DLL_PROCESS_DETACH` counts as given when it starts,
before its TLS callbacks run, and is never given again. A module that
`LdrUnloadDll` is unloading is not given up a second time: a reference its
detach takes and drops changes nothing.

**Context.** A DLL could be detached twice in two ways. A `DllMain` that called
`ExitProcess` while `FreeLibrary` was unloading its DLL was called again by the
shutdown. One that took a reference to its own DLL and dropped it was unloaded
again from inside its detach, without end, until the nested calls ran out:
0xC0000005. The user asked for the fix on 2026-12-22.

**Consequences.**
- A dependency whose turn had not come when the process ended still detaches,
  in the shutdown, with `lpReserved` set.
- If a TLS callback ends the process, its module's `DllMain` gets no detach.

**What is known, and from where.**
- Observed under the oracle (Wine 11.23), case `m11_unload_exit`: both
  situations from a `DllMain`, and the dependency's detach.
- Inferred: that Windows does the same, and what follows an exit from a TLS
  callback. No native run has looked at either.

**Rules out.** Counting the detach as given once it returns: a detach that
ends the process never returns.

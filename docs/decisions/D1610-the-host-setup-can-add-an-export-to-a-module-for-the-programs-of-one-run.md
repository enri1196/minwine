# D1610. The host setup can add an export to a module for the programs of one run

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** The host setup (D837) carries *added exports* beside the export
redirects of D790. Each names a module's file, an export name, the DOS path of
a target DLL and an export of that DLL. When `GetProcAddress` asks the module
for exactly that name and the module has no such export, the loader loads the
target and gives the address of the target's export. Children inherit the added
exports through their bootstrap (version 11). The runtime does not know what
they are for: the embedder names them.

**Context.** Valve's install-script program asks kernel32 for a function that
Windows does not have (D1611). An ordinary export would show the name to every
program, and programs ask for such names to find out what they run on. An export
redirect (D790) cannot help: it replaces exports that a module has.

**Rules.**
- Only a lookup by name that misses is changed. A module's own export always
  wins, and ordinals, static imports, other modules and names in another
  spelling stay as they were. The module's export table is not touched, so a
  program that reads it sees nothing.
- The target's `DllMain` has run before the call returns.
- A target that does not load, or lacks the export, leaves the plain miss
  (`ERROR_PROC_NOT_FOUND`) and a line in the log. A 32-bit process cannot load a
  64-bit target, so there the name stays missing.
- A setup holds 64 at most. A bootstrap with more, or with a name that is not
  UTF-16, is refused.

**Ruled out.** The name in `kernel32`'s `exports.def`; a test for the program's
name in the loader, or any other knowledge of Steam outside its own components
(D837).

The format is in `docs/abi.md`, "Host extensions" and "The child bootstrap".

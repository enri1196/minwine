# D1625. A DLL finds its imports, and is entered, by its own manifest (amends D314, D1195, D1198)

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** A DLL whose resources have a manifest under ID 2
(`ISOLATIONAWARE_MANIFEST_RESOURCE_ID`) is loaded with the activation context of
that manifest: its static imports are looked up through it, and it is the active
context while the DLL's entry point runs. Before, only the program's manifest
counted (D314, D1195, D1198), so a DLL built for the Visual C++ 2008 runtime found
it only in a program that names that runtime itself. The managed launcher of a game
does not, and its C++/CLI DLL does.

- A DLL without such a manifest that is brought in by one that has it gets the
  same context. **Inferred** from what is known of the loader's
  `EntryPointActivationContext`; not observed.
- ntdll has a private export for it, `minwine_module_context` (`docs/abi.md`),
  because the active context is the thread's own data, which ntdll keeps.
- When an assembly that a DLL's manifest names is not there, minwine writes the
  reason to the log and goes on without the context, so the DLL's import then
  fails by its name. **Windows differs**: it refuses the DLL with
  `ERROR_SXS_CANT_GEN_ACTCTX` (14001). Programs that ran before this decision with
  such a DLL still run.

The assembly itself has to be installed, as on Windows. For a game started by
Steam its own redistributable does that (D1611).

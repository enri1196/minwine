# D54. Fail-closed thunks and synthesized modules (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** —
- **Superseded by:** —

- A static import of a function a DLL does not export binds to a thunk: a 16-byte `mov ecx, id; jmp stub` in a runtime-owned region (64 KiB at a time, at most 65536 thunks), written while the page is read-write, then made read-execute. No page is ever writable and executable.
- The stub makes the `Local` call `MinwineFailClosedThunk` (22, a `Minwine*` name: it has no Windows counterpart, so `api-status --check` accepts it as `Local` and not exported). The runtime logs `minwine: <dll>!<name> is not implemented: terminating with STATUS_NOT_IMPLEMENTED` and terminates the process with that status.
- A missing statically imported DLL named in `docs/known-dlls.txt` (user32, gdi32 and the like) is synthesized: a header-only module with no exports, so every import from it is a thunk. `minwine` logs `<dll> is not available; its functions fail closed` once.
- `LdrLoadDll` and `LdrGetProcedureAddress` never produce either: a dynamic load of a missing DLL is `STATUS_DLL_NOT_FOUND`, and `GetProcAddress` of a missing function NULL with `ERROR_PROC_NOT_FOUND`, as programs test for.

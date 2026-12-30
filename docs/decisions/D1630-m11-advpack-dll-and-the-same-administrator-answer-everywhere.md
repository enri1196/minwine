# D1630. advpack.dll, and its administrator answer is everybody's

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine has its own `advpack.dll`: `IsNTAdmin`, `LaunchINFSection`,
`RunSetupCommand`, `DelNode` and `DelNodeRunDLL32`. INF sections go to
`setupapi.dll` (D1629).

- **`IsNTAdmin`** asks `CheckTokenMembership` about the Administrators group, as
  any program can. It gives the same answer as the token, `IsUserAnAdmin` and
  `shell32`: an elevated process (D1138). There is no answer of its own for setup
  programs.
- A section with a directive that is advpack's own (`RegisterOCXs`,
  `RunPreSetupCommands`, `CheckAdminRights` and nine more) fails with
  `ERROR_CALL_NOT_IMPLEMENTED` before anything is changed, and the log has
  `advpack-directives`.
- `DelNode` refuses a drive's root and, without its flag, a network path. Of a link
  to another folder it deletes the link and not what the link leads to.
- `RunSetupCommand` gives `S_ASYNCHRONOUS` with the process, or waits.

**Inferred, not observed on Windows:** `E_FAIL` for every failure of `DelNode`
(Learn names no other), and the exit code of a waited-for command as the answer.

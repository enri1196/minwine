# D921. The MSI engine (installer slice 3): msi.dll drives the install, the host reads the package through MinwineMsi

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** Slice 3 of D874 starts. The Windows Installer engine runs in the guest, in minwine's own `msi.dll`. It evaluates conditions and formatted text, keeps the properties, runs the action sequence, and writes files and registry values through ordinary NT calls. Reading the package is the host's job: a new Broker call, `176 MinwineMsi`, serves the tables, streams and file bytes from `crates/msi-package` (D920). `msiexec.exe` is minwine's own guest program over `msi.dll`. Slice 3 is done when two installs complete under `msiexec /i <package> /quiet`: a synthetic package that the tests build, and the Visual C++ runtime's `vc_runtimeMinimum_x64.msi`, taken from the user's own copy. The user made both choices on 2026-12-15. For the engine, the options were this split, an engine on the host, or an engine wholly in the guest. For the exit, the options were the synthetic package plus the Visual C++ runtime, the synthetic package only, or the PlayStation PC SDK runtime.

**Why this split.**
- **Windows semantics for what the install changes.** Files, registry keys and directories are written by the guest through `NtCreateFile`, `NtSetValueKey` and the other ordinary calls. An install then behaves as the same writes from any program would, with the same paths, prefix and redirection. A host engine would write behind the NT layer's back.
- **Custom actions stay in the guest.** EXE and DLL custom actions (slice 4) run as child processes and as loaded DLLs. An engine already in the guest needs no callback from the host into guest code to start them.
- **One reader.** Guest DLLs are `no_std` (CLAUDE.md, "Known pitfalls") and cannot use the `msi` crate. The host already reads packages and cabinets (D885, D920), so the guest asks it rather than carrying a second reader.
- **The precedent.** winhttp.dll is the same shape: a guest DLL over one Broker call (`158 MinwineHttp`, D750) into a host crate that `nt-layer` already depends on.

**The call.** `176 MinwineMsi(Handle, Operation, Input, InputLength, Output, OutputLength, ReturnLength)`, Broker class, 7 arguments, the shape and checks of `MinwineHttp`:
- `Handle` is a host package id, or 0 where an operation names none. It is never an NT handle.
- A package is opened from an NT file handle the guest opened. The host reads the file through that handle, so the guest's own access and path rules apply.
- The operations cover the summary flags, the table names, a table's columns, a table's rows (paged), a stream's bytes (paged), a file's bytes from a cabinet (paged; an external cabinet is named by another NT file handle the guest opened), and close.
- The operation numbers, records and limits go in `nt_types::msi`, and the ABI in `docs/abi.md`, when the call lands. The number 176 is the next free one and is appended (CLAUDE.md).

**Where the code goes.** Each part is placed so that its logic is tested on the host without the runtime:
- `nt_types::msi`: the operation numbers, records and limits.
- `crates/msi-package`, module `service`: the operations over open packages (ids, paging, cabinet files). It is host-tested, and it takes a package's bytes from its caller, never from a path.
- `crates/nt-layer`: a thin adapter. It reads the file behind an NT handle, copies guest buffers and keeps the per-process package ids. It has unit tests against `VecMemory` for the bad-argument cases (CLAUDE.md, "Definition of done").
- A new `no_std` host-tested crate, `crates/msi-engine`: conditions, formatted text, the property table, directory resolution and costing, and the order of the sequence tables. `guest-dlls/msi` uses it, as guest DLLs use `pe-core` and `rtl`.
- `guest-dlls/msi`: the database API (`MsiOpenDatabase`, views, records, summary information, `MsiCloseHandle`) and the install API (`MsiInstallProduct`, `MsiSetInternalUI`, `MsiEnableLog`, and the product-state queries the targets need). The exact export list is chosen from the targets' imports when that sub-slice starts. Every other export is absent (D54).
- `guest-dlls/msiexec`: `msiexec.exe`, a guest program, installed into System32 as the other guest binaries are.

**Sub-slices, in order.** Each one ends with its own tests passing.
1. **3a, the read service:** `nt_types::msi`, `msi-package`'s `service`, the `nt-layer` adapter, syscall 176 and the `docs/abi.md` section.
2. **3b, the engine core:** `crates/msi-engine`, its conditions, formatted text, properties, costing and sequence order, with tests built from Microsoft's documentation of each grammar.
3. **3c, the database API:** `guest-dlls/msi`'s database functions, an `api/scope.txt` tier for `msi.dll`, and a guest program plus conformance case over a synthetic package. Its golden comes from the Wine oracle where Wine agrees with Windows.
4. **3d, the install:**
   - `MsiInstallProduct` and `msiexec /i /quiet` (and `/qn`, `/l*v`);
   - the standard actions the two exit packages sequence;
   - product registration;
   - rollback of a failed install.

   The installed-product registry layout is taken from a native observation probe, run by a workflow only with the user's yes for that run (CLAUDE.md, "Observing Windows and native runs").
5. **3e, the exit:** the synthetic package installs in a conformance case, and `vc_runtimeMinimum_x64.msi` installs from the user's copy. That run's output is filed under `docs/m11-evidence/msi-engine/`.

**Rules the engine keeps.**
- **Fail visibly** (CLAUDE.md invariant 5). Every standard action the engine meets falls into one of three groups:
  - it is implemented;
  - it is recorded as having no effect under minwine, with the reason (for example, `ValidateProductID` without a PIDTemplate);
  - it fails the install with `ERROR_INSTALL_FAILURE` (1603) and a log line naming it.

  Custom actions of types 19 (error), 51 (set property) and 35 (set directory) are the engine's own and are in slice 3. Every other custom action type fails the install the same way until slice 4.
- **No Windows Installer service.** On Windows, installs run in the `msiserver` service. minwine runs them in the `msiexec` process, as one process with the user's privileges (D89). The observable results (files, registry, exit codes, log lines the targets read) follow Windows, and each difference found is recorded.
- **Standard folders** (`ProgramFiles64Folder`, `System64Folder`, `WindowsFolder` and the rest) are set from the prefix's known folders through kernelbase and shell32, the paths every other program sees.
- No Wine or ReactOS code (D1). The format and rules come from Microsoft's documentation and native observation, and inferred rules are marked as inferred.

**Open, decided when their sub-slice starts.**
- How the conformance case gets its synthetic `.msi`. `xtask` takes no new dependencies (D10), so the package is built either by a host binary of `msi-package` or by a committed generator script. That choice gets its own entry.
- The `msi.dll` export list and its `api/scope.txt` targets (3c).
- The registry layout of installed products, from the native probe (3d).

**Consequences.**
- D874's slice 3 starts now. Slices 4 (custom actions) and 5 (services) keep their order after it.
- D800's Ragnarök run stays parked. The PlayStation PC SDK runtime is not this slice's exit, and no native run of it happens without the user's yes.
- D859 kept running the Visual C++ installer out of scope for its MFC path. This entry does not change that path. It runs `vc_runtimeMinimum_x64.msi` only as slice 3's exit test, from the user's own copy, and minwine still ships and downloads no Microsoft package (D874).
- This container cannot build `crates/sys`: the pinned SDL3 and FAudio sources come from github.com, which this session's proxy refuses. So the `nt-layer` adapter and anything above it are checked by a manual CI run (`workflow_dispatch`), started with the user's yes, rather than here.

**Rules out.**
- An install engine on the host.
- A second package or cabinet reader in a guest crate.
- Silent success for an action or a custom action that did not run.
- Running any Microsoft installer natively for evidence without the user's yes for that run.

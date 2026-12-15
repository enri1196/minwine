# D874. Installers are in scope: NSIS, Inno Setup and MSI, in M11 (amends D800, D813)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** D875, D886, D887, D896
- **Superseded by:** —

**Decision.** Installer support is in scope: NSIS and Inno Setup installers, and Windows Installer packages (MSI) run by `msiexec`. The user chose this on 2026-12-14, when asked whether to plan NSIS and Inno Setup first or to include MSI. Installers leave the "Later (not scheduled)" list in `docs/plan.md` §5 and are scheduled in M11, under game compatibility. The milestone placement is this entry's reading, not a separate user choice: the installers that block the target games (D800's PlayStation PC SDK runtime, D813's Steam install-script redistributables) are the ones M11 has to run.

**Context.** Until now installers were "Later". D800 recorded that minwine could not run the PlayStation PC SDK runtime's `msiexec` step, and offered three choices: (a) Windows Installer in minwine, (b) an install outside the game, (c) stop. D813 skipped Steam's install-script step with status 0 because minwine cannot run the redistributable installers yet. D859 keeps running the Visual C++ installer and reading its MSI tables out of scope for the MFC140u path; this entry does not change that.

**Slices, in order.**

1. **NSIS and Inno Setup.** These are ordinary PE programs. They need file, registry and process calls, and a working `ShellExecuteW`/`ShellExecuteA`, which are stubs today (`guest-dlls/shell32/src/execute.rs`). Done first, because it needs no MSI engine. Its exit: a real NSIS and a real Inno Setup installer, each with a fixed test payload, run to completion under minwine.
2. **MSI reader.** An OLE compound-file reader, the MSI table reader, and CAB decompression for cabinets embedded in a package. Host-side, testable on the packages in `docs/m11-evidence/vc-redist/`. It is the first step of both paths: the engine below, and any host tool that unpacks a package (D800's choice b).
3. **MSI engine, `msi.dll` and `msiexec.exe`.** The install sequence, Component, Feature, File, Registry and Property actions, rollback, and the command-line behaviour of `msiexec /i /quiet`. `msiexec.exe` is minwine's own guest program. `msi.dll` is an API with no rows in `api/scope.txt`, `docs/m9-api-scope.tsv` or `api/status.txt` today, so it stays unplanned until this slice starts.
4. **Custom actions.** EXE and DLL custom actions run as child processes and loaded DLLs, on the child-process path that D278 already built.
5. **Services.** `ServiceInstall` needs a service-control layer minwine does not have. It is the last slice and may be split out as its own entry.

Each slice gets its own D entry when it starts, with its tests and its observation probe (CLAUDE.md, "Observing Windows and native runs").

**Consequences.**

- D800's "no msiexec work" is amended: msiexec work is scheduled. The Ragnarök run stays parked until the user says to start slice 3 for it. No native run of the game's installer happens without the user's yes for that run.
- D813's skip of Steam's install-script step stays in force until slice 3 can run the redistributable installers. D813's "Later" wording is superseded by this entry.
- No code from Wine or ReactOS is used for the MSI format or the engine (D1). The format is read from Microsoft's documentation and from native observation, and each inferred rule is labelled as inferred.
- `api/scope.txt` gets an `msi.dll` tier and targets when slice 2 starts, not now.
- Nothing in `docs/plan.md` is otherwise changed by this entry beyond the list move and the M11 area line.

**Rules out.** Scheduling installers in any milestone before M11. Running a Windows installer natively for evidence without the user's yes for that run. Shipping or downloading Microsoft installers or their packages from minwine itself.

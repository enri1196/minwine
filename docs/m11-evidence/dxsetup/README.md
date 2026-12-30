# DXSETUP.exe: what it needs, and a design (2026-12-25)

> **2026-12-30: the silent setup works** (D1626, D1629, D1630, D1634). Batman's
> `DXSetup.exe /silent` on a clean prefix ends with 0. Compared with the files in the
> setup's own cabinets, all 86 files it put in System32 and all 88 in SysWOW64 are
> identical, and 18 managed assemblies are in `C:\Windows\assembly`. The setup starts
> `infinst.exe` in both widths and `regsvr32.exe`. `rundll32.exe` was not asked for. These
> are minwine runs, not Windows runs.
>
> **Still open:** without `/silent`, as BioShock starts it, the setup calls
> `CreatePropertySheetPageA`, which minwine's comctl32 lacks, and ends with 0xC0000002.
>
> What follows is the state of 2026-12-25, kept as it was written.

BioShock and Batman: Arkham City ship Microsoft's DirectX setup. It does not
work under minwine, and the user left it for later. These notes come from the
imports and strings of the two games' copies and from their INF files. Nothing
here is a Windows run, and **no run got past the first stop** (D1187). What is
marked *inferred* follows from strings or documentation only.

## Where it stops

1. `DXSETUP.exe` looks up `IsNTAdmin` in `advpack.dll`. minwine has no such DLL,
   so the setup says the user is no administrator and ends. An `advpack.dll`
   whose `IsNTAdmin` only says yes is ruled out (D1187): the setup would then
   fail half way.
2. After that, still missing (from the files, so there may be more):

| who | needs |
|---|---|
| `DXSETUP.exe` | comctl32 `CreatePropertySheetPageA`, `PropertySheetA` (imports) |
| `dsetup32.dll` | shlwapi `SHDeleteKeyA` (import); setupapi by name: `SetupOpenInfFileA`, `SetupCloseInfFile`, `SetupGetInfInformationA`, `SetupOpenFileQueue`, `SetupCloseFileQueue`, `SetupDefaultQueueCallbackA`, `SetupInstallFromInfSectionA`, `SetupIterateCabinetA` |
| `dxupdate.dll` (from `dxupdate.cab`) | the same but `SetupGetInfInformationA`, and `SetupFindFirstLineA`, `SetupFindNextLine`, `SetupGetLineTextA`, `SetupCopyOEMInfA`, `SetupDiSetDeviceRegistryPropertyA` |
| `dxdllreg.exe` | the line functions above; advapi32 `CreateServiceA`, `StartServiceCtrlDispatcherA`, `RegisterServiceCtrlHandlerA`, `SetServiceStatus` |
| `infinst.exe` | **a 64-bit program** that a cabinet's INF names, for the 64-bit DLLs: the INF and queue functions, `SetupCopyOEMInfA`, `SetupDiSetDeviceRegistryPropertyA` |

`dsetup32.dll` and `dxupdate.dll` also look up `SetupQueryRegisteredOsComponent`,
`SetupRegisterOsComponent` and `SetupUnRegisterOsComponent`, which today's
Windows does not document. They would stay absent (*inferred*: the setup goes on
without them). `dsetup32.dll` holds the command lines
`rundll32.exe advpack.dll,DelNodeRunDLL32` and `…,LaunchINFSection` beside the
`RunOnce` key. minwine has no `rundll32.exe`; whether a silent install writes or
runs these lines is not known.

## Design

1. **`crates/inf`** (no_std, tested on the host): sections, lines, fields,
   `[Strings]`, directory numbers, where a file is copied from and to, copy flags.
   Written, 8 tests. Not in the tree, since nothing uses it: the patch of
   commit `bfd70a90` is in the task's worktree, `target/h-work/wip/`.
2. **Cabinets** through the host's msi service, which already reads them: three
   new operations in `crates/nt-types/src/msi.rs` (open a cabinet, next file, read
   it). `crates/redist/src/cab.rs` must also give a file's date, time and
   attributes.
3. **setupapi**, A and W: the INF functions above, the file queue with the
   default callback, `SetupInstallFromInfSection` (`CopyFiles`, `AddReg`,
   `DelReg`, `RegisterDlls`), `SetupIterateCabinet`, `SetupCopyOEMInf`. Errors are
   the documented 0xE0000000 to 0xE0000201; `INFCONTEXT` has 24 bytes on x64,
   16 on x86.
4. **`advpack.dll`**, new, both widths, with the INF functions behind it:
   `IsNTAdmin`, `RunSetupCommand`, `LaunchINFSection`, `DelNode`,
   `DelNodeRunDLL32`.
5. **comctl32's property sheets** and `SHDeleteKeyA`. The silent form shows no
   sheet, but the import must resolve (*inferred*: `/silent` never calls it).
6. **`rundll32.exe`**, only if a run asks for it.
7. Programs and conformance cases in both widths, decision D1225 (reserved), then
   `DXSETUP.exe /silent` in a throwaway prefix for each game. `infinst.exe` needs
   the 64-bit setupapi, so the port cannot be 32-bit only.

Catalogues: the setup checks its cabinets through `wintrust.dll`. Whether
`SetupCopyOEMInf` must check an INF's `.cat` is open; minwine keeps no catalogue
store.

An estimate for all of it is 1.5 to 2.5 hours of an agent's work, on a weak
basis: each stop shows only after the one before it is gone.

Until then a prefix needs the D3DX DLLs by hand. Batman starts with
`d3dx9_43.dll` and `d3dcompiler_43.dll` from the game's own cabinets in
`SysWOW64`.

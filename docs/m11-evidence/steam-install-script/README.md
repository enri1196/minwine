# Steam's install-script step (2026-12-29)

Runs of `minwine steam-compat run <client>/legacycompat/iscriptevaluator.exe
'legacycompat\evaluatorscript_<appid>.vdf'` for D1610 to D1614, with copies of
Valve's programs, of the two games' installers and of their scripts, each game
on a new prefix. Steam itself did not start them, and no game was started.
None of this is a Windows run.

| game | installer | first run | second run |
|---|---|---|---|
| BioShock (7670), its own script | `vcredist_x86.exe` | licence dialog, answered No: 0x800704C7 | not run |
| | `DXSETUP.exe` | message box, then 0xFFFFFFF1 | |
| BioShock, `/Q:A` added to the script | `vcredist_x86.exe /Q:A` | 0; vc80 8.0.50727.762 in WinSxS | not started again |
| | `DXSETUP.exe` | message box, then 0xFFFFFFF1 | the same |
| Batman: Arkham City (200260), its own script | `VCRedist_x86.exe` | 0; vc90 9.0.30729.1 in WinSxS | not started again |
| | `DotNetFx35.exe` | 0xC0000001, `urlmon.dll not found` | the same |
| | `DXSetup.exe /silent` | 0xFFFFFFF1 | the same |
| | `AMD_DCOptSetup.exe` | 0, but nothing installed | not started again |

`SteamService.exe` and `iscriptevaluator.exe` ended with 0 each time.

- **Not tried:** BioShock's own script with the licence accepted. Accepting it is
  the user's to do. The `/Q:A` run shows that the same setup installs.
- **The box of BioShock's `DXSETUP.exe`:** "Current logon user doesn't have the
  Administrator privilege. Please logon again as an Administrator or contact your
  PC Administrator." The step waits until it is closed. The cause is in
  `../dxsetup/README.md`.
- **`AMD_DCOptSetup.exe`:** a system-call trace shows `cabinet.dll` as the one DLL
  it looks for and does not find. Its code loads `CABINET` for `FDICreate`,
  `FDIIsCabinet`, `FDICopy` and `FDIDestroy`, and returns 0 when that fails. That
  this path is the one taken is read from the code. Valve's program counts the 0
  as success, so a prefix where this happened does not try it again.
- **`--get-current-step 7670` during a run:** status 1, no output, and the first
  run goes on.
- **A second evaluator for the same script during a run:** it cannot write
  `runasadmin.vdf` and ends with 1. The first run goes on.

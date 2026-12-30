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

## 2026-12-30, with D1626 to D1636

The same command and copies, each game on a new prefix, off the desktop. Again no
Windows run, and Steam did not start them.

| game | installer | first run | each later run |
|---|---|---|---|
| Batman: Arkham City (200260), its own script, 12.5 s | `VCRedist_x86.exe` | 0 | not started again |
| | `DotNetFx35.exe /q` | 5100 | the same |
| | `DXSetup.exe /silent` | 0 | not started again |
| | `AMD_DCOptSetup.exe /S /v/qn` | 1603 | the same |
| BioShock (7670), its own script | `vcredist_x86.exe` | licence dialog, answered No: 0x800704C7 | not run |
| | `DXSETUP.exe` | 0xC0000002, no message box | |

`SteamService.exe` and `iscriptevaluator.exe` ended with 0, and the step with status 0,
each time: an installer that fails does not stop the step.

- **5100** is the setup's own answer: a rule in its `setup.sdb`, `BlockFutureClientOS`,
  refuses the Windows version minwine reports. *Inferred*: it answers the same on
  Windows 10 and 11, which bring .NET 3.5 as a Windows feature.
- **1603** is a per-user package, which minwine's Windows Installer refuses (D926).
- **0xC0000002** is `comctl32.dll!CreatePropertySheetPageA`, a missing function.

**How long a later run of Batman's script takes:** 5.96, 5.97, 5.96 and 5.84 s on an
idle machine, 1.2 s of it processor time. `DotNetFx35.exe` has 3.6 s, `AMD_DCOptSetup.exe`
2.0 s, all else 0.3 s. A trace of the NT calls (D999) of one such run divides it:

- about 0.8 s in minwine's own calls, waits left out: 0.67 s of it are the 68,633 calls
  of `setup.exe`. The time that the trace adds is in this number. A small program starts
  and ends in 5 ms (64-bit) and 7 ms (32-bit);
- 2.0 s are two waits of one second each in `AMD_DCOptSetup.exe`, and four sleeps of
  0.5 s in the two .NET programs, partly at the same time as other work;
- the rest is the installers' own code, and one program waiting for the next.

## 2026-12-30: Batman's launcher and game after its script

The user allowed one hidden, silent start. A copy of the game's folder, the prefix as the
script had left it, no Steam.

1. `BmLauncher.exe` opened, and wrote `UserEngine.ini`, `UserInput.ini` and `UserGame.ini`.
2. Its button Play ended in "The directory name is invalid": D1636.
3. After D1636 it ended in "side-by-side configuration is incorrect". `BatmanAC.exe` names
   `Microsoft.VC80.CRT` 8.0.50727.762, and its `nvtt.dll` imports `MSVCR80.dll` and
   `MSVCP80.dll`. Nothing in the game's script brings them here. The packages of .NET
   2.0 inside `DotNetFx35.exe` hold that assembly. *Inferred*: a Windows 10 or 11 has it
   from the system or from its .NET 3.5 feature.

The game did not reach its window.

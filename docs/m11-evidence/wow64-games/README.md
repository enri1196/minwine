# BioShock and Batman: Arkham City under minwine (2026-12-24)

What the two 32-bit games of `docs/wow64-games-plan.md` section 10 did, step by
step, on one Linux machine. The one Windows run here, `run-51756426351/`, is of
minwine's own test programs and has no game in it; D1231 to D1267 say what was
taken from it. The games ran from copies, in a throwaway prefix for each, in a
private headless sway of 1920x1080 with no sound device or a private null sink,
first without Steam, then with `--steam` beside the real, running Steam client.
No picture, file or log of the games is in the repository.

| game | gets to | open |
|---|---|---|
| BioShock (7670) | its main menu, 62 frames a second | a fault while the game quits by itself; EXIT from the menu not tried |
| Batman: Arkham City GOTY (200260) | "Click to Start", 62 frames a second | not played further |

Both programs have a `.bind` section, Valve's wrapper, and files that look like
SecuROM's beside them (`paul.dll`, `dfe`, `lang.ini`). All of it ran as it is.
Neither game showed an activation dialog.

## What each start needed

Without Steam, both games ended where a DLL or an import was missing. The table
has what stopped a start and what made the next one go further.

| stopped by | came with |
|---|---|
| the Visual C++ 2005 and 2008 runtimes: `msvcp80.dll not found` (BioShock), the 2008 set in WinSxS (Batman) | the games' own `vcredist_x86.exe`, both of which end with 0 (D1195 to D1198) |
| imports of gdi32, user32, kernel32, dbghelp, ws2_32, shell32 | D1200 to D1204 |
| `faultrep.dll not found` (Batman) | D1202 |
| BioShock writes code into a data page and runs it | D1199: a program that is not marked NX compatible |

`d3dcompiler_43.dll` and `d3dx9_43.dll` (Batman) are what `DXSETUP.exe`
installs. It does not run yet (`docs/m11-evidence/dxsetup/README.md`); the starts had the two in the prefix's
`SysWOW64`, taken from the game's own cabinets.

### BioShock with Steam

1. **"Application load error 0x03".** The wrapper looks for `Steam.dll` in the
   folders above the game's own and asks `WinVerifyTrust` about the one it
   finds. The Linux client itself keeps `steamapps/common/Steam.dll`, a link to
   its `legacycompat/Steam.dll`, beside the installed games, so a game that is
   started where Steam installed it finds the file without any help from
   minwine. The core has no hook for it. The answer was
   `TRUST_E_TIME_STAMP`, because the file's time stamp of 2017 leads to a root
   that was not pinned; D1207 has the three parts that were needed.
2. **"Failed to create the GameExplorer object."** The game asks the Games
   Explorer whether the user may play it: `gameux.dll`, D1209.
3. **No window.** The game registers a window class for each C++ class it has a
   window for. The 65th, the one of its own window, failed: minwine's table had
   64. The game ignores the failure, played its opening films to nobody for
   46 seconds and quit. The table now has 4096 (D1226).
4. **The main menu:** NEW GAME, LOAD GAME, CREDITS, OPTIONS, EXIT.

**Open.** When the game quit by itself after step 3, it ended with
`0xC0000005` in its own code: `Bioshock.exe+0x3E9CA3`, on a worker thread, while
the main thread was ending the game (D1227 gave the report its stack). That the
worker uses what the main thread had already freed is a guess. Whether EXIT in
the menu ends well was not tried.

Lookups that failed without stopping it: `msvcrt.dll!_set_error_mode`,
`kernel32.dll!SetFileInformationByHandleW` and `GetFileInformationByHandleExW`
(names Windows does not have either) and `bioshock.exe!Steam_ReleaseThreadLocalMemory`.
`SystemParametersInfo` with the actions 0x32 to 0x35, 0x3A and 0x3B is not
provided (D343).

### Batman with Steam

1. **The launcher comes first.** The game reads
   `BmGame\Config\UserEngine.ini`, the user's copy under
   `Documents\WB Games\Batman Arkham City GOTY` before the one in its own folder.
   The one in its folder has no key `Language` in `[Engine.Engine]`. Without that
   key the game looked whether `BmLauncher.exe` exists and ended with 0 and no
   message, some seconds after it had made its Direct3D device. The launcher
   writes the user's copy; it is a .NET program, which minwine does not run. Its
   part was done by hand: the user's `UserEngine.ini`, `UserInput.ini` and
   `UserGame.ini`, with the values that the game's own `Launcher.ini` names, and
   the game went on. **A user whose prefix has never seen the launcher meets
   this.**
2. **The introduction film** filled the top left 1280x720 of the 1920x1080
   output, the rest black: a fullscreen Direct3D window had the output's size
   and not its mode's. D1205.
3. **"Click to Start"**, the picture filling the output.
4. **Another workspace and back.** The game minimizes its window when it loses
   the focus, as on Windows, and nothing brought it back: black and without
   input. D1206; after it the game came back with its picture.

The game calls `SendInput` once at its start. It was refused then; D1208 has the
function. No start of the game was made since.

## Import graphs (2026-12-25)

Every program and DLL in the two games' folders was walked with the DLLs it
imports, delay loads included: 69 files for Batman, 35 for BioShock, with the
Visual C++ runtimes and D3DX. After D1230 every import of the games, their
engines' DLLs, `paul.dll` and the runtimes resolves, except these:

| absent | asked by | |
|---|---|---|
| `d3d10.dll` | both games, `d3dx10_33.dll` | delay load or `LoadLibrary`; no start reached it |
| `nvcuda.dll` | Batman's PhysX and APEX DLLs | delay load; NVIDIA's driver brings it on Windows |
| `oleacc.dll` | `paul.dll` | delay load, two functions |
| `mscoree.dll` | `BmLauncher.exe`, `BmLauncherUtils.dll`, `msvcm90.dll` | .NET |

What else is missing is imported by files the games do not load as far as their
imports show: Batman's `wxmsw28u_*.dll` and `EasyHook32.dll`, and BioShock's
`unicows.dll`, the layer for Windows 95 to Me.

Names that only appear as text in the files, so perhaps loaded later, and that
minwine does not have: `ddraw.dll`, `atiadlxx.dll`, `atiadlxy.dll`,
`atimgpud.dll`, `nvcpl.dll` (Batman); `wmvcore.dll`, `ddraw.dll`, `nvcpl.dll`,
`openal32.dll`, `riched32.dll`, `wnaspi32.dll`, `d3dcompiler_33.dll`
(BioShock); `avicap32.dll`, `msvfw32.dll`, `oledlg.dll`, `rasapi32.dll`,
`security.dll`, `hhctrl.ocx` (`paul.dll`). No start stopped at one of them. The
games' own code is encrypted on disk, so the list may be incomplete.

## Saves

Batman keeps its save in Steam's cloud. Before and after every start the
save's two files were compared with a backup and the cloud's list with itself:
byte for byte the same, and Steam's log shows no upload. BioShock has nothing
there (0 files before and after).

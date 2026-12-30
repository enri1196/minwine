# D1611. Steam's install-script step runs Valve's program and the game's installers

- **Status:** active
- **Recorded:** 2026-12-29
- **Milestone:** M11
- **Amended by:** D1626, D1627, D1629, D1633
- **Superseded by:** —

**Decision.** `minwine steam-compat` no longer skips Steam's install-script
step. It runs Valve's own `iscriptevaluator.exe` in the game's prefix, and that
program starts the installers the game ships. The user decided this on
2026-12-29: "remove the skip let the installer go on". It replaces the skip of
D813.

**Context.** D813 answered the step with success and did nothing, because minwine
could not run installers then. It can since D874 and D1195 to D1198. With the
skip, BioShock ended with error 0x36B1 from Steam: its Microsoft.VC80.CRT was
never installed.

**What the program needs.** `steam-compat` starts it with
`minwine run --steam --steam-install-script --cwd .`:
- its script's path is relative to the directory Steam starts the tool in, so it
  gets that directory (D1612);
- it asks kernel32 for `wine_get_dos_file_name`, to turn the host path of the
  game's folder into a DOS path, and gives up without it. The name exists for
  this step and its children only, as an added export (D1610);
- the log follows its programs (D1614).

Games and every other program run without the three.

**The function.** `WCHAR *__cdecl minwine_dos_file_name(const char *unix_path)`
is an export of minwine's own `steamclient64.dll`, beside Valve's names. It asks
the Steam extension (operation 17, `DOS_PATH`), which uses the prefix's path map.
The result is a block of the process heap, which the caller frees with
`HeapFree`. A NULL, relative, overlong or non-UTF-8 path gives NULL. The
signature follows from how Valve's program calls it. No Wine code was used.
minwine's core holds none of this (D837).

**What Valve's program does** (observed, `docs/m11-evidence/steam-install-script/`):
- It writes `runasadmin.vdf` into the game's folder for the time of the step and
  starts `legacycompat\SteamService.exe /installscript`, which runs the script's
  installers in order. The outcome of one does not stop the next, and the step
  ends with status 0.
- It writes `installscriptevalutor_log.txt` and
  `standalone_installscript_progress_<appid>.vdf` into its current directory,
  Steam's client folder. These are writes of Valve's program, not of minwine. A
  log it wrote under Proton is in the same place.
- An installer that ends with success is marked under the script's `HasRunKey`
  and not started again. One that failed is started again at each step.
- `--get-current-step <appid>` ends with status 1 and prints nothing, also while a
  step runs. In this version of the program (read from its code) the function
  returns a field that nothing sets in a process started this way. minwine adds
  nothing to it.

**Dialogs.** An installer that its game starts without a quiet switch asks its
questions on the desktop, as on Windows. BioShock's Visual C++ 2005 setup asks
for its licence to be accepted. minwine does not answer for the user and adds no
switch.

**Ruled out.** Success for a step that did not run. A list of redistributables
to skip or to install ourselves (D1198).

**Still failing,** and said in the log: Microsoft's DirectX setup (deferred by
the user, `docs/m11-evidence/dxsetup/README.md`) and .NET Framework 3.5. The AMD
Dual-Core Optimizer that Batman: Arkham City ships ends with 0 and installs
nothing: it finds no `cabinet.dll`, which minwine does not have. Since it ends
with 0, Valve's program does not start it again in that prefix.

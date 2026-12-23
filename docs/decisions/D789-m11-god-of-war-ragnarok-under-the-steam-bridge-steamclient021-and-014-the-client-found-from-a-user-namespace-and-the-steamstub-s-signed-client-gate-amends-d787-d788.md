# D789. M11: God of War Ragnarok under the Steam bridge: SteamClient021 and 014, the client found from a user namespace, and the SteamStub's signed-client gate (amends D787, D788)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D790, D837, D1120
- **Superseded by:** —

**Decision.** Slice 3 of the Steam client bridge (D787 "Slices", item 3)
runs God of War Ragnarok (Steam app 2322010, D3D12) under `minwine run
--steam`. It is a Steam test game only; God of War (2018, 1593500) stays
the D3D11 target.

The game's SteamStub wrapper now runs through its whole Steam check
under minwine. It finds the host's Steam client through the registry,
loads minwine's `steamclient64.dll` and gets both interfaces it asks for.
It then rejects that DLL:

- **What is observed.** The wrapper reads the DLL file whole. It then
  reports status `3` and shows "Application load error 3:0000065432".
- **What is inferred.** The wrapper wants Valve's code signature on the
  client DLL; see "The gate" below.

minwine cannot meet that gate without a decision from the user, so the
slice stops there. The game's own code, `SteamAPI_Init` included, has not
run yet, and no frame of the game exists.

## What changes in D787 and D788

- **The description** (`api/steam/interfaces.txt`) gains two interfaces:
  - `SteamClient021` (39 slots). Its slots come from the flat exports of
    Ragnarok's `steam_api64.dll` (`docs/m11-evidence/steam-layer/gowr-flat-slots.txt`),
    and slot 32 from that DLL's init code (`0x13b406ed5`). Slots 20, 30
    and 31 have no flat export there and stay anonymous. 22 is
    `warning-hook` and 32 `callback-check`, as in SteamClient023. There
    are no overloads, so the Linux slots are the same.
  - `SteamClient014` (34 slots), all anonymous. The wrapper asks for it
    but calls none of its methods; a call would log its slot.
- **Finding the client** (D787 §3). `steam::discover` reads
  `/proc/<pid>/exe` of each host process. From inside a user namespace,
  as in a launch with a read-only game folder, that read is refused for
  host processes. When it fails, discovery takes the first word of
  `/proc/<pid>/cmdline` (`steam::command_path`), canonicalised, and keeps
  the D787 rule: it must be the Steam root's `ubuntu12_32/steam`.
- **The published registry** (D787 §3) gains the 32-bit view's
  `HKLM\SOFTWARE\Valve\Steam`, that is
  `HKLM\SOFTWARE\Wow6432Node\Valve\Steam`, with `InstallPath` =
  `C:\Program Files (x86)\Steam`. That is the folder where `--steam`
  installs minwine's client DLL. Where the value comes from:
  - **Observed under minwine.** The wrapper opens the key with
    `KEY_QUERY_VALUE | KEY_WOW64_32KEY`. Without the key it ends the
    process.
  - **Inferred.** The value name `InstallPath`, and the fact that Steam's
    32-bit Windows installer writes it. No native run shows them.
- **D788** is unchanged in behaviour. Its callback table gets no new
  struct, because the game never reached `SteamAPI_RunCallbacks`.

## What the SteamStub does (observed under minwine)

Everything below was observed by tracing the guest's system calls under
gdb, read-only, with a breakpoint on the runtime's dispatcher. The trace
is in `docs/m11-evidence/steam-layer/gowr-stub-trace.txt`. The wrapper's
code and the payload it decrypts were not dumped, patched or skipped.

1. **The entry point** (`0x14699d310`, in `.bind`) decrypts a 0xf0-byte
   header (signature `0xc0dec0df`). It loads `kernel32.dll` itself and
   looks up exports by walking the export table. A forwarded export, or
   any lookup that returns NULL, ends in `int3` at `0x1469a00ec`. Through
   `LoadLibraryA` and `GetProcAddress` it then takes `msvcrt`'s `calloc`,
   `free` and `vsprintf` and 16 kernel32 functions (the trace lists
   them). `msvcrt!vsprintf` was missing in minwine and ended the stub in
   that `int3`; minwine now exports it.
2. **It maps a payload** and resolves the payload's imports through
   `GetProcAddress`:
   - KERNEL32 (91 names);
   - ADVAPI32: `RegOpenKeyExA`, `RegOpenKeyExW`, `RegQueryValueExW` and
     `RegCloseKey`;
   - SHELL32: `ShellExecuteA` and `ShellExecuteW`.

   With `ShellExecuteA` missing, the box was "Application load error
   B:0000065559". The stub prints the payload's result plus 0xff98 (code
   at `0x1469a024d`), so the result was 127. Adding the export removed
   that box. That 127 is `ERROR_PROC_NOT_FOUND` from the payload's import
   loader is inferred.
3. **The client check.** The payload, in order:
   - reads `HKCU\Software\Valve\Steam\ActiveProcess`: `pid`, then
     `OpenProcess(PROCESS_QUERY_INFORMATION)` of it and its exit status,
     then `SteamClientDll`, then `SteamClientDll64`, then `pid` again with
     the same process check;
   - `LoadLibrary("C:\Program Files (x86)\Steam\steamclient64.dll")`;
   - `CreateInterface("SteamClient017")`, then
     `CreateInterface("SteamClient014")`. It looks up
     `Steam_ReleaseThreadLocalMemory` in the exe module, which gets NULL.
   - **With SteamClient014 NULL**, it looks for `appmanifest_2322010.acf`
     from the game folder upward and reads it (read-only, in the Steam
     library's `steamapps`). It reads the 32-bit `InstallPath` above, looks
     for `steam.exe` there, and ends with `NtTerminateProcess`, exit code
     53 (`'5'`), with no box.
   - **With both interfaces**, it looks `CreateInterface` up again and
     opens `steamclient64.dll` for reading:
     `NtCreateFile(GENERIC_READ)`, `NtQueryInformationFile`, one
     `NtReadFile`.
4. **The report.** Then:
   - `OpenEventA("Local\SteamStart_SharedMemLock")` and
     `OpenFileMappingA("Local\SteamStart_SharedMemFile")`, both
     `STATUS_OBJECT_NAME_NOT_FOUND`;
   - `MessageBoxA("Application load error 3:0000065432")`.

   The stub's code from `0x1469a03f4` (read in the file's `.bind`): when
   the event or the mapping is missing the result is `'5'`. Otherwise it
   waits up to 5 s on the event (`'G'` on failure), maps the view (`'H'`),
   and wants version 2 at offset 0x90 (`'I'`) and 0 at 0x94 (`'J'`).
   What it then writes, and that it ends the process either way, is the
   third-party reading cited below, not read here. The status letter
   (`'3'`) comes from the payload before any of this. So `SteamStart_*`
   reports a status to a running Windows Steam client; it does not decide
   it.

## The gate (inferred, and a blocker)

**What is observed.** minwine's `steamclient64.dll` is read whole right
before status `3`.

**What is inferred** from third-party measurements of the same wrapper
on another title (the macos-steam project's
`docs/research/steam-drm-shared-memory.md` on GitHub, read for behaviour
only), and not observed here: the payload verifies the client
DLL against Valve RSA-1024 keys built into the game. It looks for a
`VLV\0` block at file offset 0x40, followed by a version, a signed length
and a 128-byte signature.

**What the files show** (checked read-only):

- Valve's Windows `steamclient64.dll` in the user's Steam folder (linked
  from `legacycompat/`) carries that block: `VLV\0`, version 1.
- Ragnarok's own `steam_api64.dll` carries it too.
- minwine's DLL has the ordinary DOS stub at 0x40.

minwine will not:

- forge a signature;
- patch the wrapper, the game or Valve's files;
- skip the check.

Proton passes the gate in the open. Its loader maps Valve's genuine
signed `steamclient64.dll`, does not run its entry point, and points that
DLL's exports, in memory, at lsteamclient. The file the wrapper checks is
then Valve's own and verifies truthfully. minwine could do the same. That
needs the user's decision because it:

- uses the user's own copy of Valve's Windows client DLL as the module
  the game loads;
- writes jumps into that module's image in memory.

Until the user decides, a game wrapped by SteamStub stops at status `3`
under `--steam`.

## Fixes along the way (Windows behaviour, each in `api/status.txt`)

- `ucrtbase`:
  - `_lock_locales` and `_unlock_locales`: a recursive global lock, which
    `setlocale` now takes;
  - `__pctype_func`: the "C" or code page 1252 table, from the classes
    `isalpha` and the others use;
  - `___lc_locale_name_func`: NULL for a "C" category, `L"en-US"`
    otherwise.

  `dxcompiler.dll` imports these.
- `msvcrt!vsprintf`, for the stub.
- `shell32!ShellExecuteA` and `ShellExecuteW`. minwine's prefix
  associates no file type, protocol or verb, so every request returns
  `SE_ERR_NOASSOC` (31) with `ERROR_NO_ASSOCIATION`. Nothing is started:
  no program, no URL, no host handler.
- `imagehlp.dll` (statically imported by `GoWR.exe` for three certificate
  functions) gets the `synth` flag in `docs/known-dlls.txt`. A static
  import binds to fail-closed thunks, as for `rpcrt4.dll` and
  `wsock32.dll`. None of the three has been called yet.

## The launch, PSPC and crash reporting

- **The launch** is `target/gowr-work/launch-headless.sh`:
  - a nested headless sway, with grim taking the frames;
  - no PipeWire socket, and the SDL dummy audio driver;
  - the game folder bind-mounted read-only;
  - the host network kept;
  - the vkd3d-proton cache and logs in `target/gowr-work/out`;
  - `-disablePSPCSteam` on the command line.

  Whether that launch option is enough to skip the PlayStation PC runtime
  is not known yet: the game's code never ran.
- **Crash reporting.** Observed, statically: `GoWR.exe` imports
  `crs-client.dll!crs_start_handler` and `crs_notify_handler`.
  `crs-client.dll` is Crashpad's client. It names `crs-handler.exe`, and
  its `crashpad_client_win.cc` code starts the handler with
  `CreateProcessW`. `crs-handler.exe` holds Crashpad's upload thread,
  which skips reports when the database's settings disable uploads.

  Nothing was started in these runs. A proposal goes to the user before
  anything is implemented.

## Open gaps

- **The signed-client gate** (above): it needs the user's decision.
- **The game's code is not reached.** These are all unobserved:
  - `SteamAPI_Init` with SteamClient021;
  - the game's interfaces;
  - `ISteamUserStats`;
  - the PSPC runtime;
  - DX12;
  - frames.
- **SteamClient014's slots are unknown** (all anonymous).
- **`ShellExecute` is not faithful.** It starts nothing, where Windows
  would start an executable or the registered handler.

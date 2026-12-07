# M9 Task 46 step 3: crypt32 and wintrust, then the next stops

Runs of 2026-12-07 (UTC), on `master` with step 3's working tree: rounds
1 to 7 at `e5413740`, the SumatraPDF run and Notepad++'s round 8 at
`b979aaf2` (the main session's D741 commits landed in between; each run's
`metadata.json` names its commit). D739 records crypt32's subset and wintrust's Authenticode
verification; D740 the functions implemented after them. Targets were run
with `cargo xtask targets run <id> --engine minwine --release` (D733's
owned headless sway, null audio drivers), from fresh staging, after
`cargo xtask guest-dlls` (debug guest DLLs) and `cargo build --release -p
cli`. Each copied run has its `metadata.json`, `result.json` and each run's
`stdout` and `stderr`, unedited, under `targets/<id>/<run>/`.

A trap is the runtime's fail-closed thunk line, `<dll>!<function> is not
implemented: terminating with STATUS_NOT_IMPLEMENTED` (D54); the runner
then reports "ended 2".

## Rounds

| Program | Round | Stop before | Implemented | Stop after (copied run) |
|---|---|---|---|---|
| notepad-plus-plus `edit` | 1 | `wintrust.dll!WinVerifyTrust` (absent, D738) | crypt32's ten functions and wintrust's `WinVerifyTrust` (D739) | `version.dll!GetFileVersionInfoSizeW` (`20261207T131005Z-minwine`) |
| notepad-plus-plus | 2 | `version.dll!GetFileVersionInfoSizeW` | version.dll's `GetFileVersionInfoW`, `GetFileVersionInfoSizeW`, `VerQueryValueW` (D740 item 1) | `kernel32.dll!GetPrivateProfileSectionNamesW`, imported by the NppConverter plugin (`20261207T131259Z-minwine`) |
| notepad-plus-plus | 3 | `kernel32.dll!GetPrivateProfileSectionNamesW` | `GetPrivateProfileSectionNamesW`, `GetPrivateProfileIntW` (item 2) | `kernel32.dll!GetApplicationRestartSettings` (`20261207T131620Z-minwine`) |
| notepad-plus-plus | 4 | `kernel32.dll!GetApplicationRestartSettings` | the application-restart registration (item 3) | `shlwapi.dll!PathMatchSpecW` (`20261207T131808Z-minwine`) |
| notepad-plus-plus | 5 | `shlwapi.dll!PathMatchSpecW` | `PathMatchSpecW` (item 4) | `shlwapi.dll!AssocQueryStringW` (`20261207T131923Z-minwine`) |
| notepad-plus-plus | 6 | `shlwapi.dll!AssocQueryStringW` | `AssocQueryStringW`, `ASSOCSTR_COMMAND` (item 5) | `kernel32.dll!GetStringTypeExW`, after the window and the typed text (`20261207T132139Z-minwine`) |
| notepad-plus-plus | 7 | `kernel32.dll!GetStringTypeExW` | `GetStringTypeExW`, `GetStringTypeExA` (item 6) | every functional check passes (A saved as expected, session.xml lists A and B, the second instance exits 0); the first instance exits 70, not 0 (`20261207T132323Z-minwine`) |
| notepad-plus-plus | 8 | exit 70 | nothing: diagnosed only (below) | the same; stop: the Find dialog needs comctl32's `msctls_trackbar32` class (`20261207T135121Z-minwine`) |
| sumatrapdf `bench`, `gui` | 1 | `crypt32.dll!CryptQueryObject` (absent, D738) | crypt32 (D739) | both runs exit 1 before any output, after `InitCommonControlsEx`; read from the source (not instrumented): the delay-loaded `gdiplus.dll`, which minwine does not ship, fails and SumatraPDF's own crash handler ends the process; stop (`20261207T134455Z-minwine`) |

## Notepad++'s exit 70 (round 8)

Diagnosed with temporary log lines (in the runtime's dispatch, user32's
`GetMessageW` and `MessageBoxW`, and kernelbase's `ExitProcess`, removed
afterwards; their runs are not copied): the main thread's `GetMessageW`
returned WM_QUIT with wParam 0, yet `ExitProcess(0x46)` was called from
notepad++.exe's CRT start-up code (its `exit` after `wWinMain` returned).
The message boxes showed why: "In StaticDialog::create() CreateDialogParam()
return NULL", then "Recovery initiating" and "Recovery success". The Find
dialog (Ctrl+F) uses an `msctls_trackbar32` control (its transparency
slider; `python3 dlgclasses.py notepad++.exe` over the RT_DIALOG
templates: dialogs 1600, 2200, 6200, 6290, 6850 and 20000 use it), which
minwine's comctl32 does not register (the "no window class yet" line), so
`CreateDialogParam` fails, Notepad++ throws, catches the exception in
`wWinMain`, runs `doException` and returns the wParam of the message it
was dispatching (0x46). Two of the debug runs hung for the script's 120 s
after `NtTerminateProcess(0, 0x46)`, during DLL detach; the clean runs did
not. The trackbar class is comctl32 work of D372/D440's kind (a new
window class): the next step, for the user to place.

## SumatraPDF's exit 1

Read from SumatraPDF's source at tag 3.6.1rel; no diagnostic run was
made, so this is the likely cause, not an observed one. After
`GetExecutableSignerTemp` (crypt32, now answered), SumatraPDF's
`WinMain` calls `InitAllCommonControls()` (its log line is the only stderr
line) and then `ScopedGdiPlus`, whose `GdiplusStartup` is a delay-load
import of `gdiplus.dll`. minwine ships no gdiplus.dll and D735 left it off
the absent list (a delay load, not a load blocker), so the delay-load
helper raises its exception; SumatraPDF's crash handler (installed in step
3 for the first time, `InstallCrashHandler` having reached its end) ends
the process with `TerminateProcess(GetCurrentProcess(), 1)`
(`src/CrashHandler.cpp`, tag 3.6.1rel). GDI+ is a new DLL: the user's
decision.

## The real signatures inside minwine

`probe/probe.c` (a throwaway program, built with llvm-mingw) calls
`WinVerifyTrust` and the crypt32 calls SumatraPDF makes on the real files;
`probe/output.txt` is its unedited output with the files' SHA-256: all
three verify (0) and name their signers ("NOTEPAD++", "Krzysztof
Kowalczyk"). The host test `certs::tests::real` makes the same checks
with `MINWINE_SIGNED_SAMPLES` naming the unpacked targets:
`MINWINE_SIGNED_SAMPLES=/tmp/t46 cargo test -p certs real` passes (3
tests), checking Notepad++'s expected subject string, key identifier and
display name, the timestamp keeping an expired leaf valid, and the
lifetime flag ending that.

## Checks

`docs/m9-implementation-tasks.md`, Task 46's execution record (step 3),
lists the commands and their exit codes; their logs are in
`target/m9/task-46/step3/logs/`.

## Files

- `targets/<id>/<run>/`: `metadata.json`, `result.json`,
  `runs/<run>/{stdout,stderr}`.
- `probe/`: the probe's source and output, and `dlgclasses.py`, which
  lists the window classes of a PE's dialog templates.

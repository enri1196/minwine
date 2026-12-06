# minwine

minwine runs 64-bit Windows programs and games on Linux x86-64. It is a
runtime, not a Wine fork: it contains no Wine code. The Windows API layer
(ntdll, kernelbase, kernel32 and the C runtime) is written in Rust, and real
PE binaries load through our own loader against those DLLs.

## How it differs from Wine

- **No wineserver.** Wine sends many calls to a separate server process:
  handles, registry, process information, exception lookups. minwine runs the
  NT layer inside the process, so those calls are ordinary function calls. In
  our benchmarks this accounts for most of the gap on NT calls, file I/O and
  SEH.
- **In-process synchronization.** Events, semaphores, mutexes and critical
  sections use a sync engine modelled on Linux ntsync, inside the process.
- **Clock from the TSC.** `QueryPerformanceCounter` reads the time-stamp counter
  from user mode, without a system call (D109).
- **Own code, Wine as a reference only.** Wine is used to check behaviour and
  as a benchmark baseline (D1). Windows behaviour is the target, and where
  Wine differs from Windows, minwine follows Windows.
- **Not a sandbox.** A program runs with your user's privileges and can reach
  anything you can, as under Wine (D89). For isolation, run minwine inside a
  container or as a separate user.
- **Performance is measured.** Every "faster" claim comes from `cargo xtask
  bench`, which runs the same guest programs under minwine, the installed Wine
  and GE-Proton on one machine, and keeps the raw samples (D99, D101, D102).
- **Completeness is measured.** Programs and games are counted against a
  declared target set (plan §5.2). Graphics and audio are planned to reuse
  DXVK, vkd3d-proton, FAudio and SDL3.

Current milestone and status: [`docs/status.md`](docs/status.md).

- Plan: [`docs/plan.md`](docs/plan.md)
- Decisions: [`docs/decisions/README.md`](docs/decisions/README.md)
- Guest ABI: [`docs/abi.md`](docs/abi.md)
- API coverage: [`docs/api-coverage.md`](docs/api-coverage.md) and [`api/STATUS.md`](api/STATUS.md)

## Requirements

- Linux x86-64, kernel 7.3 or newer (D216; M9 adds io_uring as a required facility, D218).
- Rust via rustup. `rust-toolchain.toml` pins 1.100.1 and the
  `x86_64-pc-windows-gnu` target.
- To build the guest DLLs and test programs: [llvm-mingw](https://github.com/mstorsjo/llvm-mingw)
  (pinned version in `docs/decisions/README.md`) with its `bin/` on `PATH`.
- To record golden outputs: Wine (oracle only; CI never needs it).
- For benchmarks (from M8): the installed Wine (the CachyOS znver4 build is the
  reference, D102) and the pinned GE-Proton11-7 (`cargo xtask bench-engines`).
- For graphics (from M10): a Vulkan 1.3 driver.

## Quick start

```sh
cargo xtask ci                      # fmt, clippy, tests, lint + unsafe checks, API coverage --strict
cargo xtask api-status              # coverage summary against every known Windows API

cargo xtask guest-dlls              # build our ntdll/kernelbase/kernel32 into target/guest/system32
cargo xtask check-guest-binaries    # imports/exports of the built DLLs
cargo xtask guest-progs             # build tests/guest-progs/*.c
cargo xtask oracle hello            # record golden output under Wine

cargo run -p cli -- inspect target/guest-progs/hello.exe
cargo run -p cli -- run target/guest-progs/hello.exe
```

`cargo xtask help` lists every command.

`minwine run app.exe [args...]` is the sole run path. The retired
`--gateway`, `--unsandboxed` and `__guest` interfaces are rejected. Optional
`--status-fd N` reports the full terminal NTSTATUS on an inherited writable
nonblocking pipe (see the ABI). Normal runs add no stdout/stderr output.
The persistent prefix defaults to `$HOME/.local/share/minwine/prefix`;
select another with `--prefix DIR`. `C:\` maps to its `drive_c`, `Z:\` to
the host root. The executable's real directory is the initial guest current
directory. Host symlinks work normally, including outside the prefix.

Missing built DLLs are copied atomically into `C:\Windows\System32`.
Existing DLL names are retained, so rebuilds do not update installed copies.
Use `--system32 DIR` to select development DLLs explicitly. `--work-dir DIR`
keeps its C:\work mapping and selects that as the initial directory;
`--keep` is a deprecated no-op because prefixes always persist. Guest
environment defaults follow the prefix; `--env K=V` still overrides them.

A program's windows carry an app id for the desktop (taskbar grouping,
icon): `minwine.<exe name>` unless `--app-id ID` names one (D375, D400).
`minwine desktop-entry [--prefix DIR] [--app-id ID] [--output FILE] app.exe`
prints a `.desktop` file that runs the program through minwine with that
id, or writes it to FILE with the program's icon beside it as `ID.png`.
Nothing is installed: copying the file to `~/.local/share/applications` is
yours to do.
Sharing checks recognize C:/Z:/symlink and hard-link aliases. Share modes,
delete-on-close and byte-range locks coordinate across minwine processes in
one prefix, independent launches included, through `<prefix>/share-catalog`
and `<prefix>/byte-range-locks` (D289, D293, D295). The registry of a prefix
is kept in `<prefix>/registry/`: three hives (machine, user, user classes),
each a checkpoint plus a journal that every minwine process of the prefix
commits to under a file lock, with no registry server (D304,
[`docs/registry.md`](docs/registry.md)). Programs reach it through the NT key
calls (`NtCreateKey` to `NtQueryOpenSubKeysEx`, D305 to D308) and the `Reg*`
functions of kernelbase and a new `advapi32.dll` (registry functions only,
D307): predefined keys, `HKEY_CLASSES_ROOT`'s two halves, the 32-bit view,
change notification across processes, and Windows hive files (save, load,
restore, application hives).

COM is in-process (D318 to D322): new `combase.dll`, `ole32.dll` (which
forwards to it, as Windows 10's does) and `oleaut32.dll` (at Windows'
ordinals). Apartments and their counts, `CoCreateInstance` of in-process
servers found through registered class objects, an activation context or
`HKEY_CLASSES_ROOT`, with each threading model's apartment, unloading,
standard marshaling of IUnknown, IClassFactory and IStream between
apartments, `CoWaitForMultipleHandles`, BSTR, VARIANT, SAFEARRAY and error
objects. Out-of-process servers and DCOM are not supported.

Window messages (D329 to D334): `user32.dll` sends between threads
(SendMessage, SendMessageTimeout, notify and callback sends, ReplyMessage,
InSendMessageEx), with a waiting sender serving the sends it receives;
MsgWaitForMultipleObjects(Ex), WaitMessage and GetMessage wait on the
thread's queue in the sync engine without polling; window and thread
timers and WM_PAINT are generated in Windows' order; ANSI and Unicode
classes and window procedures convert text and character messages. Window
procedures are called by user32 itself, so exceptions behave as on
Windows. An STA's COM waits serve sent messages. Messages do not cross
processes.

DPI, monitors and window geometry (D339 to D343): `user32.dll` and a new
`shcore.dll` provide DPI awareness from manifests and the setters,
per-thread and per-window contexts, the system metrics, frames and
non-client metrics Windows reports at every DPI, the monitors of the
compositor as a Windows virtual desktop in each awareness's coordinates,
SetWindowPos, ShowWindow, minimize, maximize and placements with Windows'
messages, and WM_DPICHANGED when a per-monitor-aware window changes output
scale. A window covering its monitor becomes compositor fullscreen;
ChangeDisplaySettings modes are emulated for the process that asks (the
output's mode never changes). Wayland gives no global window positions:
minwine keeps the positions programs set.

Focus, the clipboard, cursors, menus and dialogs (D365 to D404):
activation, focus and capture follow Windows' message order per input
state, AttachThreadInput included. minwine keeps that state itself and
asks the compositor to raise the foreground window; a SetForegroundWindow
the user's desktop refuses returns FALSE and asks for attention, as
Windows' foreground lock does. Child windows are drawn inside their
top-level window, and menus and combo-box lists are SDL popups. The
clipboard exchanges text both ways with other Wayland clients
(`wl-copy`, `wl-paste`), with delayed rendering bounded so the desktop
never waits on a stuck program; minwine offers it once one of its windows
has the keyboard, and it ends with the owning process. Cursors, icons and
bitmaps are real objects (icon images as DIBs or PNG files, with
per-pixel alpha, D441); text is drawn with cosmic-text, and
EnumFontFamilies lists the installed font families. `user32.dll`
adds menus and TrackPopupMenu, the dialog manager, MessageBox and the
Button, Static, Edit, ListBox, ComboBox and ScrollBar controls, and
window hooks (SetWindowsHookExW for this process's threads: message,
CBT, filter, keyboard and mouse hooks, and low-level hooks that see the
process's own input, D442), GetDCEx, InvalidateRgn, window regions and
layered windows (constant alpha through the compositor's
wp_alpha_modifier_v1, colour keys and region shapes for windows created
layered) and ChangeWindowMessageFilterEx, which filters nothing without
integrity levels (D443); a new
`comctl32.dll` answers as version 5.82 or 6 with image lists, property
sheet pages, window subclassing, LoadIconWithScaleDown and task dialogs
(TaskDialogIndirect without progress bars, hyperlinks or page navigation),
exported at Windows' ordinals where Notepad++ and SumatraPDF import them
by ordinal, and the tab control, toolbar, tooltip, status bar and rebar
window classes in the classic look (D440); `uxtheme.dll` behaves as Windows with visual styles off (no
theme; DrawThemeParentBackground and buffered painting work, without
animations) and `dwmapi.dll` as Windows 11 24H2 with composition on, its
frame attributes accepted with no effect (D437, D599); `gdi32.dll` adds the DC
state, mapping modes, origins and world transforms, clipping, pens and
shapes, hatch and pattern brushes, alpha blending, palettes and the
display DC the targets import (D438), and private fonts
(AddFontResourceExW) with glyph indices, outlines and outline metrics
(D439); image sections (CreateFileMapping with SEC_IMAGE) map PE images
as Windows' memory manager does, and a new `dbghelp.dll` answers
ImageNtHeader (D445); `ole32.dll` adds DoDragDrop
within a thread. Where Wayland does not
allow what Windows does (absolute toplevel positions, a forced
foreground), the runtime logs one `restriction` line per kind (the
matrix: [D376](docs/decisions/D376-m9-task-26-the-wayland-restriction-matrix-for-focus-clipboard-cursor-popups-and-identity.md)).

Keyboard input, Unicode text and the IME (D405 to D420, D426, D427): keys
reach the focus window as Windows' WM_KEYDOWN, WM_SYSKEYDOWN and their
releases, with scan codes, repeats and key state. US, US-International and
Italian use Windows' own layout tables, chosen from the compositor's
keymap, so TranslateMessage's characters, dead keys and AltGr match
Windows; another layout types the characters the compositor gives.
Accelerators, the menu bar's keyboard loop, mnemonics and the controls'
keys work. A new `imm32.dll` carries input contexts: an input method such
as fcitx5 composes through SDL's text input, and the program gets
WM_IME_STARTCOMPOSITION, WM_IME_COMPOSITION and the result's characters,
surrogate pairs included. Caps Lock and Num Lock follow the compositor.
SendInput and keyboard hooks are post-M9.

Mouse input, raw input and relative mode (D428 to D432, D446 to D451): the
pointer reaches windows as Windows' mouse messages, with hit testing,
activation clicks, double clicks, capture, the wheel and TrackMouseEvent's
leave and hover. The menu bar, popup menus and their cascades, the
built-in controls and DoDragDrop work with the mouse. Raw input serves the
mouse and the keyboard: WM_INPUT, GetRawInputData and GetRawInputBuffer
with Windows' record lifetimes. A program that registers a raw mouse
without legacy messages, or hides the cursor and clips it to its window,
gets SDL relative mode: unaccelerated deltas and a virtual cursor, let go
when the window loses the focus. SetCursorPos warps only inside the
surface the pointer is over, ClipCursor confines inside the foreground
window, and raw input registered for the background arrives only while
the program has the focus; each logs a `restriction` line. SendInput and
mouse_event are post-M9.

Gamepads and XInput (D452 to D458): a new `xinput1_4.dll` with Windows'
exports and ordinals 100 and 108 serves every gamepad SDL has a mapping
for (SDL's table plus a pinned SDL_GameControllerDB) in slots 0 to 3, the
lowest free first: state with packet numbers, capabilities, battery,
keystrokes with repeats, XInputEnable, and rumble on both motors until the
program stops it. Pads work without a window and whatever the focus, as on
Windows. Checked on a DualSense and a Steam Controller together, with
hotplug (a DualSense on USB pulses about every 2 s while a rumble is held,
as the pinned SDL drives it, D458). xinput1_3 and xinput9_1_0 wait for a program that imports them.

DirectInput (D459 to D465): new `dinput8.dll` and the legacy `dinput.dll`
serve the keyboard, the mouse, every SDL-mapped pad (listed as Windows
lists an XInput pad, so SDL-based programs use XInput for it) and every
other joystick SDL reports, with buffered and immediate data, focus and
exclusive modes as native Windows runs show them. An exclusive mouse uses
the compositor's pointer lock; a non-exclusive one reports the pointer's
(accelerated) motion. No force feedback. SDL reports some non-controllers
as joysticks (a keyboard's system-control keys, say); hide one with
`SDL_JOYSTICK_BLACKLIST_DEVICES=0xVVVV/0xPPPP`.

Audio (D466 to D476): an audio service over the pinned SDL on PipeWire
lists playback and capture endpoints with stable GUIDs and runs streams
with bounded buffers, underflow and overflow counts and a position that
counts frames SDL took, never a guessed latency. A new `mmdevapi.dll`
(D477, D479 to D482) gives its endpoints to programs through COM:
MMDeviceEnumerator, the endpoint collection, IMMDevice and IMMEndpoint, a
read-only property store with the friendly name, and notification
registration. WASAPI's shared mode (D483 to D492) plays and records
through it: IAudioClient, IAudioClient2 and IAudioClient3 with a 48 kHz
float mix format, AUTOCONVERTPCM for other PCM formats, IAudioRenderClient
with event-driven refill, IAudioCaptureClient with event-driven capture,
IAudioClock/IAudioClock2, IAudioStreamVolume, and audio sessions with
their controls, session volumes and events. Device arrival, loss and
default changes reach IMMNotificationClient, and a removed device's
streams answer AUDCLNT_E_DEVICE_INVALIDATED. What the engine has read
still plays after Stop and Release, as on Windows: a released stream
keeps SDL's device buffer for up to 100 ms (D531), so a short sound is not
cut. The answers Microsoft's documentation leaves open were taken from
native Windows runs on a VB-CABLE endpoint (D507 to D528), and the
m9_mmdevice, m9_wasapi, m9_wasapi_activate, m9_wasapi_capture and
m9_wasapi_session cases pass on Windows as well. ActivateAudioInterfaceAsync
(D493, D494) completes on an MTA thread of its own and activates the audio
clients; through the default device interfaces it gives Windows 10's
automatic stream routing: the stream follows the default device when it
changes or goes. A client activated on an endpoint stays there when the
default changes, as on Windows, also under WirePlumber's follow-default
policy (D497: the pinned SDL is built with one small patch). Exclusive mode, loopback capture (process loopback
included), rate adjustment, the endpoint volume and session enumeration
are not provided. A new `xaudio2_9.dll` (D549 to D567) gives programs
XAudio2 2.9 over FAudio 26.11's unmodified core, pinned and built with
minwine's own platform layer: each engine's processing thread is an
event-driven WASAPI client of the same mmdevapi, so XAudio2 plays in the
process's audio session, and a default mastering voice follows the default
device. Source voices
(PCM, float and MS-ADPCM, buffers read in place as on Windows), submix
voices and sends, volumes, matrices, filters, frequency ratios, operation
sets, the engine and voice callbacks on the engine's thread, the 2.9 and
2.8 reverbs, the volume meter, FXEQ, FXMasteringLimiter, FXReverb and
FXEcho, and X3DAudio through F3DAudio are there; xWMA and a program's own
XAPO effects are not. The answers the documentation leaves open were taken
from native Windows runs r1 to r12 (D554 to D567), and the m9_xaudio2,
m9_xaudio2_stress and m9_xaudio2_freed cases pass on Windows as well;
m9_xaudio2_hotplug checks device loss and default changes. Where FAudio
differs from Windows (a buffer ends one pass later, FAudio's XAPOFX effects
pass audio through, F3DAudio's panning law) or a call Windows answers and
then crashes on is kept, the difference is recorded in `api/status.txt`. A new `winmm.dll` (D502, D505, D509) has the multimedia time
functions, answering as native Windows runs show: timeGetTime at 1 ms, the
period requests (which hold a timer resolution request, so
`timeBeginPeriod(1)` gives precise sleeps), and timeSetEvent/timeKillEvent
on one timer thread whose periods do not drift and which catches up missed
periods as Windows does. Its waveOut functions play through the same
mmdevapi (D513, D514): the render endpoints are its devices, WAVE_MAPPER
follows the default device, and the formats, header rules, the five
callback modes, loops, pause, reset, position and volume answer as a
native run with an audio device showed. PlaySound and sndPlaySound play
PCM WAVE data from memory, files, resources and registry aliases through
that waveOut, one sound at a time (D518); minwine has no sound scheme, so
system sounds stay silent. The answers the documentation leaves open, such
as how PlaySound stops, queues and reports a missing sound, were taken
from native Windows runs (D520, D523, D525), and the m9_winmm,
m9_winmm_nodevice, m9_waveout and m9_playsound cases pass on Windows as
well. Its midiOut and midiStream
functions answer as Windows does without a MIDI device (D510), so games
that try music go on without it; its other functions still fail closed.
`cargo xtask m9-check --profile audio-loopback` checks all of this in a PipeWire
instance of its own, with null sinks and a loopback microphone, never
in your session's PipeWire.

Random numbers and bcrypt's provider model (D568 to D576): a new
`bcrypt.dll` has BCryptGenRandom, reading the host kernel's random source
through a `\Device\CNG` device object and NtDeviceIoControlFile as
Windows' own bcrypt does (nothing is generated or buffered in the guest),
so python's `os.urandom` and hash randomization work and the python corpus
program runs. It also opens every algorithm of Windows 10's primitive
provider (39 of them), enumerates algorithms and providers, answers every
algorithm property and pseudo-handle as a native Windows run shows, takes
the chaining mode, message block and effective key lengths and 42 named
curves, and reports the prefix registry's FIPS policy (off). Hashing works too
(D579 to D593): BCryptCreateHash, BCryptHashData, BCryptFinishHash,
BCryptDuplicateHash, BCryptDestroyHash, BCryptHash and multi-hash objects
for every hash of Windows 11 24H2's provider (SHA-1, SHA-2, SHA-3, MD2, MD4,
MD5, their HMACs, AES-CMAC, AES-GMAC, SHAKE, cSHAKE and KMAC), and so does
key derivation: PBKDF2, BCryptDeriveKeyCapi and BCryptKeyDerivation over
the seven KDFs (SP 800-108, SP 800-56A, PBKDF2, CAPI, the TLS 1.0 to 1.2
PRFs, HKDF) on keys from BCryptGenerateSymmetricKey, all checked against a
native Windows run. Symmetric keys work for every cipher of that provider
(D608 to D615): BCryptGenerateSymmetricKey, BCryptImportKey,
BCryptExportKey (key data, opaque blobs, AES key wrap), BCryptDuplicateKey
and BCryptDestroyKey, and BCryptEncrypt/BCryptDecrypt for AES, DES, 3DES,
DESX and RC2 in CBC, ECB and CFB, RC4, XTS-AES, AES-GCM (also in chained
calls), AES-CCM and ChaCha20-Poly1305, with Windows' IV, padding, size and
tag rules as native runs show them.
Asymmetric keys work too (Task 38, D616 to D629): RSA, DH, DSA, ECDH and
ECDSA on 42 of Windows' 45 named curves, ML-KEM and Composite-ML-KEM (with
BCryptEncapsulate and BCryptDecapsulate), ML-DSA and Composite-ML-DSA keys,
generated, imported and exported in Windows' blob formats (the CryptoAPI ones
included); RSA PKCS#1 v1.5 and PSS signatures and raw, PKCS#1 v1.5 and OAEP
encryption, ECDSA and DSA, ML-DSA and composite verification, and
BCryptSecretAgreement with BCryptDeriveKey's HASH, HMAC, TLS_PRF,
SP800_56A_CONCAT and TRUNCATE, as native runs show them (ML-DSA signing fails
on Windows Server 2025 and on minwine alike). The m9_bcrypt_asym case passes
on Windows too, both ways: Windows accepts minwine's keys, signatures,
ciphertexts and secrets. The three NUMS curves are left out
(STATUS_NOT_IMPLEMENTED, the user's decision).
The CNG configuration works as well (Task 39, done, D630 to D648):
contexts, their functions, function providers and properties, provider
registration, resolution and change notification, kept in the prefix
registry where Windows keeps them and seeded with Windows' defaults;
BCryptOpenAlgorithmProvider and BCryptEnumProviders follow it, and a
registered third-party provider DLL is loaded from the system directory and
driven through its function tables as Windows' router does: the same calls in
the same order, with the same object buffers and handles, as four native runs
of a test provider show. The m9_bcrypt_config and m9_bcrypt_router cases pass
under minwine and on Windows.


Child processes from the C runtime work too (Task 42, done, D674 to D681):
the spawn and exec families, `_cwait`, `_pipe`, `_popen` and `system`, and
their `_o_` twins, as Windows Server 2025's UCRT behaves, with the CRT's
descriptors inherited through STARTUPINFO. No command interpreter ships, so
`system` and `_popen` run whatever program ComSpec names, never a Linux
shell. Three native probe rounds fixed the behaviour, and the three cases
built on them pass on Windows too.

UI languages and MUI work too (Task 41, done, D666 to D673): the thread,
process, user and system UI-language settings, MUI satellite files for
resources and strings, GetFileMUIPath and GetFileMUIInfo, indirect strings
(`@file,-id`), resource editing with BeginUpdateResource/UpdateResource/
EndUpdateResource, and delay-load resolution through ResolveDelayLoadedAPI.
Two native probe rounds on Windows Server 2025 fixed the behaviour, and the
six cases built on them pass on Windows too.

A real console works too (Task 40, done, D650 to D665): a program started on a
terminal gets a Windows console backed by it, with console handles and modes,
cooked and raw input with echo and Ctrl-C, output through code pages and VT,
a shadow screen buffer for the screen-buffer calls, control events,
AllocConsole/AttachConsole/FreeConsole and inheritance, CreatePseudoConsole,
and UCRT's conio (`_getch`, `_kbhit`, `_cgets_s`, `_cprintf` and the rest).
minwine changes the terminal's settings only once the program reads console
input, and restores them on exit. Four native probe runs fixed the behaviour,
and the m9_console case replays them under minwine and passes on Windows.

Known folders and the shell path helpers (D325 to D327): a new
`shell32.dll` answers `SHGetKnownFolderPath`, `SHGetFolderPath` and their
relatives from the prefix registry (User Shell Folders, `ProfileList`) and
the process environment, creates folders on request and redirects them
with `SHSetKnownFolderPath`; a new prefix has the folders of a new Windows
profile. kernelbase has shlwapi's `Path*` helpers and the `PathCch*`
functions, which reproduce a native Windows run case for case; a new
`shlwapi.dll` forwards to them. Folders also come as ID lists
(`SHGetFolderLocation`, `SHGetKnownFolderIDList`, with `ILFree`, `ILClone`,
`SHGetPathFromIDList` and their relatives) and as a minimal `IShellItem`
(`SHGetKnownFolderItem`) for file-system folders, This PC and the desktop
(D348). `CommandLineToArgvW`, the HDROP functions and DragAcceptFiles
are there too (D435), though a drop from another application does not
reach a program yet. File associations, shell execution, the rest of the
shell namespace and the desktop shell are not provided.

SetThreadExecutionState keeps the screen saver and display blanking off
while a program asks for the display (as SDL games do), and the screen
saver otherwise runs as on Windows; GetSystemPowerStatus reports the AC
line and the batteries Linux lists (D436).

Application manifests (an exe's `RT_MANIFEST` resource, else
`<exe>.manifest`) are read before any guest code runs (D313, D314): their
`supportedOS` decides what `GetVersionEx` and `VerifyVersionInfo` report,
`activeCodePage` UTF-8 makes the ANSI code page 65001, and a manifest Windows
would refuse stops the start, as `CreateProcess` reports it. Activation
contexts (`CreateActCtx`, `ActivateActCtx`, `FindActCtxSectionString` and
their `Rtl*` forms, D315) follow Windows' cookies, deactivation rules and
lookups, and resolve dependencies against a small assembly store in the
prefix (`C:\Windows\WinSxS\Manifests`, Common-Controls 6.0 and 5.82) and
private assemblies beside the exe (D316).

Write watches work (D729, D730): `VirtualAlloc` with `MEM_WRITE_WATCH`,
`GetWriteWatch` and `ResetWriteWatch` report the pages written by the
program, by the kernel and by minwine itself, through the host's
userfaultfd write-protection and `PAGEMAP_SCAN`, at a cost per scan below
Windows' on the same sizes. Pages that were only read are not reported.

Process-local events and semaphores have a guest-side fast path (D421):
`SetEvent`, `ResetEvent`, `ReleaseSemaphore` and non-alertable waits that
find nobody waiting change a state word shared with the sync engine with one
`lock cmpxchg` instead of a gateway call; everything else, and every object
another process can see, goes through the engine as before.
`MINWINE_FAST_SYNC=0` turns it off.

`cargo xtask bench` samples the common Windows workloads (startup, NT call,
file I/O, heap, locks, events, QPC, SEH) under minwine, the installed Wine and
GE-Proton (`cargo xtask bench-engines` fetches and verifies GE-Proton), and writes raw samples, medians, spread and ratios under
`target/bench/` (D99, D101). `cargo xtask bench-publish` commits a clean run to the `bench-results`
branch. `bench --smoke` is CI's protocol check under minwine; `bench --check`
validates the manifest. See [`tests/bench/README.md`](tests/bench/README.md).

## Layout

```text
crates/        host workspace: nt-types, nt-abi, guest-mem, pe, nt-layer,
               gateway, loader, runtime, registry, sys (unsafe, confined), cli
guest-dlls/    separate workspace for our PE DLLs (x86_64-pc-windows-gnu, no_std)
xtask/         automation: builds, checks, API coverage, Wine oracle
fuzz/          cargo-fuzz targets (separate workspace, pinned nightly)
api/           reference API lists (generated), scope, status, STATUS.md
tests/         guest-progs, conformance (golden), corpus, fixtures; targets from M8
docs/          plan, decisions, ABI, API coverage
```

# Status

This page tracks where the project stands. The milestone definitions and
exit criteria are in [`plan.md`](plan.md), and each decision is in
[`decisions/`](decisions/README.md).

## Milestones

- **M0 to M8: done.** The runtime runs in one process with guarded direct
  guest memory, typed startup and full-status reporting, with no ring
  transport.
- **M9 in progress.** Tasks 01 to 34 are done (the first real window, waits,
  APCs, timers, asynchronous I/O and completion ports, processes, pipes,
  directory notifications, the registry, manifests, COM, known folders, sent
  messages, painting, DPI, focus, the clipboard, menus and dialogs,
  keyboard input, layouts and the IME, mouse input, raw input and
  relative mode, gamepads and XInput, DirectInput, the PipeWire audio
  service, mmdevapi with WASAPI's shared mode, waveOut, PlaySound and
  the winmm timers, and XAudio2 over FAudio), and
  the ledger rows those tasks owned but had left missing are implemented,
  except `CancelSynchronousIo` (D258/D260) and the private bridge rows (Task
  47). Tasks 35 to 39 (bcrypt's provider model, hashes, symmetric and
  asymmetric keys, configuration and third-party providers) are done;
  Task 40 (a terminal-backed console and UCRT conio) is done;
  Task 41 (UI languages, MUI, resource updates and delay-load) is done;
  Task 42 (CRT process, pipe and interpreter wrappers) is done;
  Tasks 43 to 50 (targets and release work) are not started. Graphics
  (M10) has begun with D754: the surface contract and `vulkan-1.dll`,
  of which slices 1 to 3 are in: the generated command table, the host
  rules and the host loader's caller, then syscall 159 and the guest
  `vulkan-1.dll` (every Vulkan 1.0 to 1.3 command forwarded to the host's
  loader), then Win32 surfaces on the SDL window's `wl_surface` with
  Win32's extent, out-of-date and lost-surface rules, with the review's
  fixes for threads and failures (D761). The cases `m10_vulkan_headless`
  and `m10_vulkan_window` pass under minwine on lavapipe and RADV; the
  compositor inventory runs are still to do. Queue, command-buffer and
  device commands the gate would forward unchanged call the host driver
  directly from `vulkan-1.dll` (D827, D830). Game
  compatibility (M11) has begun with D787, the Steam client bridge: slice
  1 is in (syscall 162, the guest `steamclient64.dll` over the user's
  Linux `steamclient.so`, the Steam client's process object and registry
  values with `minwine run --steam`); `cargo xtask steam-check` passes
  `SteamAPI_InitFlat` as app 480 with a local game's `steam_api64.dll`.
  Slice 2 (D788) bridges the callbacks: `Steam_BGetCallback`,
  `Steam_FreeLastCallback` and `Steam_GetAPICallResult` with each struct
  converted to the Windows layout by callback id, and the warning hooks
  queued for the thread that asks for callbacks; steam-check gets a
  read-only request's callback and call result through
  `SteamAPI_RunCallbacks`. Slice 3 (D789) runs a target program:
  its SteamStub wrapper finds the client, loads the bridge and gets
  SteamClient017 and SteamClient014. It then rejects the bridge DLL with
  "Application load error 3", which by third-party measurements is
  Valve's code-signature check on the client DLL. Slice 4 (D790) takes
  the user's choice: `--steam` maps the user's own Valve-signed
  `steamclient64.dll` without running any of its code, its exports
  jumping to the bridge. The wrapper accepts it, and the game's own code
  runs through `SteamAPI_Init` and asks for its Steam interfaces
  (achievements are described for forwarding). It ends before its
  first window, at `Get`/`SetThreadContext` on threads it created
  suspended, which minwine served only for the calling thread (D78).
  Slice 5 serves them for a thread that has not started (D792,
  syscalls 163 and 164), points `PEB.LoaderLock` at a section that
  mirrors the loader lock (D791), and converts security descriptor
  strings (D793). It also runs a target program, the D3D11 target,
  past its SteamStub, `SteamAPI_Init` and DXVK's D3D11 start (D791,
  SteamClient020, SteamUser021, SteamInput005). Slice 6 makes the
  token's user the prefix's own user SID and implements
  `BuildSecurityDescriptorW` with ACL merging (D794), the fiber family
  (D795) and the CRT functions both games import (D796); both games now
  get past their crash client. target program reaches its D3D12 device through
  VKD3D and stops at `GetSystemFirmwareTable` (the SMBIOS table, a
  decision for the user). a target program still shows its "Windows 10"
  box until the native version probe (`m11-steam-windows.yml`) settles
  how Windows treats an exe whose subsystem version is 10 (D791).
  Slice 7 (D797 to D803) takes the reported version from the image's OS
  version, as native runs show, and adds SMBIOS, the games' Win32 gaps,
  wsock32, SDDL and tokens as Windows showed them, and hot keys that fire
  only for the focused window. Slice 8 puts Steam's environment back
  after each client call (D804), sizes thread stacks by Learn's rule
  (D805), applies native run 48735496584 (D806) and adds d3dcompiler_47's
  `D3DReflect`, rpcrt4 and iphlpapi (D807, D808): a target program
  renders its first screen through DXVK. Slice 9 finds the game drops
  the first raw key after an activation, and keeps the focus when the
  seat's last keyboard goes (D809). `cargo xtask keys` also clicks
  (D810), and the game runs from its menu into gameplay. Native run
  48747319914 shows none of six header fields explains Windows'
  subsystem-10 refusal; the question is parked (D809). D811 records
  M10's target-set games: a target program for D3D11 through DXVK
  3.2.1, in gameplay since d8b852e9 under `--steam`, and The target program
  for D3D12 through vkd3d-proton 3.2, in game since 2f2d4c3c (D782 to
  D785), both `selected` in `tests/targets/manifest.txt` as local-only
  Steam copies. a target program's frame times are compared against the
  user's Proton through `cargo xtask targets run` with MangoHud on both
  engines (D819). At the idle main menu both hold the game's 160 fps
  cap. D819's wider minwine spread came from debug guest DLLs in the
  run's System32. With release DLLs, minwine's p95 and p99 are within
  1 % of Proton's, its frame-time stdev is 0.217 ms against 0.153, and
  it uses slightly less CPU. `MINWINE_TRACE_WAITS` records waits for
  diagnosis (D820). Release runs, the bench and `compat-tool install`
  now refuse a debug or changed guest DLL set (D821). The heavier God of
  War comparison (launch, New Game, frame times) is parked by the user
  with no numbers claimed; its runner steps and the opening case are
  kept, and the game offers no uncapped measurement through its own
  settings (D822). The target program's comparison is still to do.
  minwine is now a Steam compatibility tool: `cargo xtask compat-tool
  install` copies the release build into
  `compatibilitytools.d/minwine` (D812), with the FFmpeg libraries it
  needs in `lib/` (D1082). `minwine steam-compat` maps
  Steam's verbs onto `minwine run --steam`, with the prefix in
  `compatdata/<appid>/minwine` beside Proton's untouched `pfx/` (D813).
  Steam's install-script step runs (D1611, below). Under Steam's launch the
  shader caches go to Steam's per-game folder and the Fossilize layer
  stays on (D814). A stand-in for Steam's launch took a target program
  to gameplay with its real compatdata. The prefix user is now
  `steamuser`, and its profile is Proton's `pfx/drive_c/users/steamuser`,
  linked rather than copied and backed up once first. So saves are
  shared with Proton and Steam Cloud, and a target program's main menu offers
  the Proton save. Nothing else of `pfx/` is used (D816). A game that never
  ran under Proton finds its Steam Cloud saves too, and its new ones reach
  the cloud (D1658). a target program
  plays its sound through minwine's WASAPI. `cargo xtask private-sink`
  records a test run's sound in D470's owned PipeWire instance, where
  nobody hears it (D815). With a gamepad, a target program reads XInput
  through minwine's xinput1_4, and a scripted SDL virtual pad, fed live
  through the test script's new `follow` line, took it from the menu to
  an axe swing. The bridge now carries SteamInput006 and
  SteamController008, struct returns through MSVC's hidden pointer
  (`sret-<n>`), SteamUtils010's GetIPCountry and
  IsSteamRunningOnSteamDeck, and three more callback layouts (D817). A
  guest `dsound.dll` over WASAPI gives Bink's videos their sound: the
  PlayStation Studios logo is no longer silent (D818). Steam's overlay
  layer attaches to minwine's Vulkan instance under Steam's launch, but
  draws nothing without Steam's overlay UI (D817, look only).
  The core no longer holds any Steam code (D837). The bridge reaches the
  host through the generic host-extension call (syscall 172; 162 is
  retired), which only the CLI's `--steam` enables. D790's signed-client
  mapping is an entry of a generic export-redirect table, which child
  processes inherit. `ActiveProcess` and `InstallPath` are written by a
  guest `steam.exe` helper, which the CLI runs with the game as its
  argument and which runs the game as its child. While the client runs,
  the helper also holds what a game may check to see a running client:
  the events `Steam3Master_SharedMemLock` and `Global\Valve_SteamIPC_Class`,
  a hidden `vguiPopupWindow` window titled "Steam", and the game's
  `HKCU\Software\Valve\Steam\Apps\<appid>` with `Running` 1 (D900).
  It holds them until the last process of the game has ended, so a game that
  its launcher starts before it ends finds a running client too (D1638).
  `cargo xtask package` builds a test build for outside testers,
  `target/package/minwine-<commit>-x86_64.tar.xz` with `SHA256SUMS`:
  the release build in compat-tool's layout, usable as a Steam tool or
  from the command line, behind a launcher that refuses an older glibc,
  with a README, minwine's MIT licence (D1123) and every third-party licence,
  built with its paths remapped and scanned for private values;
  `cargo xtask package-check` runs an extracted copy (D823), with a Vulkan
  and an OpenGL program on a headless display of its own, and names each check
  the host cannot show as SKIPPED (D1088). Pushing a
  new version tag (`v0.1.0`) builds, checks and publishes that package as
  a GitHub release (`.github/workflows/release.yml`, D1055).
  Each launch from Steam writes minwine's whole output, guest messages
  and crash reports included, to its own
  `compatdata/<appid>/minwine/logs/minwine-<UTC date-time>.log` (the 10
  newest kept, each at most 64 MiB) as well as to standard error, and
  vkd3d-proton logs to `logs/vkd3d-proton.log` beside DXVK's logs; the
  package README names these files as the ones to send (D866).
  A launch's own `DXVK_*`, `VKD3D_*` and Mesa variables (D1087; Steam launch
  options such as `DXVK_HUD=fps %command%`) reach the game and win over
  minwine's; with `DXVK_NVAPI_LOG_LEVEL=info`, DXVK-NVAPI writes
  `logs/nvapi64.log` (D1081).
  On a desktop with two monitors a target program now opens on the primary
  monitor (the one at the origin) and its borderless popup goes
  fullscreen on the output it covers, without decorations: the
  compositor's first placement of a window is no longer taken for a
  move (D824, `MINWINE_TRACE_WINDOWS`). Monitors are Plug and Play
  devices with the host's EDID (kept in memory), their device paths in
  the CCD target names and setupapi, the EDID's refresh rates in
  EnumDisplaySettings, and the display card's Vulkan device reports the
  adapter LUID, so DXVK ties the monitors to its adapter (D825). The
  heap's later segments double (to 256 MiB), so a free no longer walks
  hundreds of them: on the user's desktop a target program's menu now paces as
  under Proton (1% low 181.6 fps against 190.8; 141.2 before), measured
  through `targets run`'s `compositor = host`, `state-from` and
  `--package`; the Vulkan handle maps hash with a multiply-rotate hasher
  (D826).
  On KDE Plasma the primary monitor is the one KDE names primary, read
  from KWin's output order (`kde_output_order_v1`), wherever it sits; the
  other monitors are placed around it (D947). Elsewhere it is the primary
  the compositor gives Xwayland (X11's RandR primary: COSMIC's choice in its
  settings, Mutter's primary monitor), read while Xwayland runs (D950).

## Implemented

- Persistent `C:` and `Z:` prefixes, RWX memory and W+X images (D98).
- The benchmark runner against the installed Wine and GE-Proton (D99, D101,
  D102). Runs are local under `target/bench/`; the `bench-results` branch holds
  the runs published so far.
- Painting and GDI's clear/blit subset (M9 Task 24, D335 to D338): a new
  `gdi32.dll` over the host's object table (`crates/gdi`), user32's
  BeginPaint/EndPaint, update regions, window DCs and FillRect, and real
  pixels on screen: each window's frame is presented by the original-main
  SDL owner through SDL's window framebuffer. Text and fonts came with
  D385, pens, shapes, clipping, mapping and palettes with D438, private
  fonts and glyph data with D439.
- DPI, monitors, display modes and window geometry (M9 Task 25, D339 to
  D343): DPI awareness from manifests and setters, the metrics and frames
  Windows reports at every DPI (`crates/display`), monitors as a virtual
  desktop per awareness view, SetWindowPos/ShowWindow/placements with
  Windows' message order, compositor resizes and states taken as geometry
  work, WM_DPICHANGED, compositor fullscreen and per-process emulated
  display modes; a new `shcore.dll`.
- Focus, clipboard, cursors, menus, dialogs and desktop identity (M9 Task
  26, D365 to D387 and D394 to D404):
  - activation, focus and capture per input state with AttachThreadInput,
    in Windows' message order (native probe run r3), kept by minwine and
    asked of the compositor, never assumed;
  - child windows drawn inside their top-level window; window relations
    and properties;
  - the clipboard with delayed rendering, exchanged with other Wayland
    clients both ways;
  - cursors, icons, the caret and system bitmaps; text through
    cosmic-text (`crates/text`), and the installed font families through
    EnumFontFamiliesW, ExW and A;
  - menus with TrackPopupMenu on SDL popups, the dialog manager,
    MessageBox and six controls (`crates/controls`);
  - a new `comctl32.dll` (versions 5.82 and 6, image lists; the
    functions the targets import by ordinal: InitCommonControls, the
    subclass helpers, LoadIconWithScaleDown and a task dialog, D434;
    the tab control, toolbar, tooltip, status bar and rebar classes,
    D440);
  - DoDragDrop within a thread;
  - the app id, icon and `minwine desktop-entry`;
  - Wayland's restrictions logged as `restriction` lines (D376).

  Native fixture run r2 and the physical desktop pass
  (`docs/m9-evidence/task26-*`).
- Keyboard input, Unicode text and the IME (M9 Task 27, D405 to D420,
  D426 and D427):
  - physical keys from SDL become Windows' key messages, with set-1 scan
    codes, virtual keys from the thread's layout, Windows' lParam bits,
    repeats and per-input-state key state (D406);
  - Windows' own tables for US, US-International and Italian (native probe
    run r2, `crates/keyboard`), matched to the compositor's keymap; another
    layout gets SDL's characters (D407, D413, D419);
  - TranslateMessage, dead keys, ToUnicode and the layout functions;
    character messages convert through code page 1252 (D408, D420);
  - DefWindowProc's keys, the menu bar's keyboard loop, popup mnemonics,
    and the keys of the Edit, ListBox, ComboBox and dialogs (D411, D412,
    D415);
  - accelerator tables and TranslateAccelerator (D409, D416);
  - a new `imm32.dll` with input contexts; composition from the input
    method through text-input-v3 (D1654), with the candidate area at the caret
    (D410, D417, D418);
  - Caps Lock and Num Lock from the compositor, shared between threads as
    on Windows (D419);
  - frames presented once a redraw is finished, and text layouts kept
    (D426).

  The `m9_keyboard` fixture passes against native probe run r4 on Windows
  and under minwine; typing, menus, controls, layouts, Caps Lock and Pinyin
  through fcitx5 were checked on the physical desktop
  (`docs/m9-evidence/task27-*`). Hooks came with M9 Task 46 (D442), SendInput
  with M11 (D1208).
- Mouse input, raw input and relative-pointer capture (M9 Task 28, D428
  to D432, D446 to D451):
  - SDL's pointer events become Windows' mouse messages in the physical
    view, with D342's fullscreen fit, double clicks by Windows' time and
    rectangle, the wheel with its fractions carried and the cursor's
    point on input and posted messages (D429);
  - routing by WM_NCHITTEST, HTTRANSPARENT, WM_PARENTNOTIFY and the
    WM_MOUSEACTIVATE chain, activation clicks, capture, and
    TrackMouseEvent's leave and hover (D430);
  - menus by mouse: the bar's click, hover selection, cascades and the
    dismissing click given back (D446);
  - raw input for the seat's mouse and keyboard: registration, WM_INPUT,
    GetRawInputData and GetRawInputBuffer with generation-checked handles
    and Windows' lifetimes, RIDEV_NOLEGACY and RIDEV_DEVNOTIFY (D431);
  - GetCursorPos, SetCursorPos inside the pointer's surface, ClipCursor
    as confinement, and SDL relative mode with a virtual cursor for a raw
    mouse without legacy messages or a hidden cursor clipped to the
    client (D432); a cursor of which nothing can be seen is a hidden one,
    as SDL3 programs have it (D1653);
  - the controls and DoDragDrop by mouse as native run r5 shows (D449,
    D451);
  - `restriction` lines for a stale cursor position, a warp outside the
    pointer's surface, a clip beyond the surface and background raw
    input (D432).

  The `m9_mouse_raw` fixture passes against native probe run r5 on
  Windows and under minwine, as does the controls replay
  `m9_mouse_controls` (`docs/m9-evidence/task28-*`), and
  `m9_mouse_raw_nodisplay` passes without a display; clicks, capture
  drags, the wheel, relative mode, confinement and a warp were checked on
  the physical desktop. SendInput and mouse_event came with M11 (D1208).
- Gamepads and XInput (M9 Task 29, D452 to D458):
  - SDL's gamepad subsystem on the original main thread, started by a
    process's first XInput call, with no window needed and pad input
    whatever the focus; SDL's mapping table plus the pinned
    SDL_GameControllerDB's Linux mappings (`cargo xtask gamepad-db`, D455);
  - a new `xinput1_4.dll`: the seven documented functions at Windows'
    ordinals and the nameless ordinals 100 (XInputGetStateEx) and 108
    (XInputGetCapabilitiesEx), with native run r1's argument checks and
    disconnected answers (D453, D456);
  - slots 0 to 3 the lowest free first, state, packet numbers, VK_PAD_*
    keystrokes with repeats, capabilities, battery, XInputEnable and rumble
    on both motors until changed, stopped at disable, removal and exit;
    held rumble left to SDL, so a DualSense on USB pulses about every
    2 s (D454, D458);
  - the m9_xinput fixture against run r1 (on Windows and under minwine),
    43 scripted steps on SDL virtual pads, and a physical session with a
    DualSense and a Steam Controller (D457).
  - the DirectX redistributable's `xinput1_3.dll`, `xinput1_2.dll` and
    `xinput1_1.dll` (M11, D852), minwine's own over xinput1_4 at the real
    DLLs' names and ordinals, as `xinput9_1_0.dll` is (D770).
- The Visual C++ runtime as its redistributable installs it (M11, D855):
  `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64`, in both
  registry views, names 14.52.37025.0, the version that minwine's
  `msvcp140.dll`, `vcruntime140.dll` and `vcruntime140_1.dll` carry in their
  version resources (seed level 15, so existing prefixes gain it).
- Microsoft's MFC from Steam's copy of the Visual C++ redistributable (M11,
  D859): under `--steam`, minwine finds `VC_redist.x64.exe` in the Steam
  libraries' `Steamworks Shared/_CommonRedist/vcredist/<year>/`, unpacks
  its Burn containers and MSZIP cabinets in Rust, and puts
  `mfc140u.dll` (14.52.37025.0 today) in the prefix's System32, once per
  bundle. The prefix's System32 answers for the names minwine's DLL set
  lacks. Without Steam's copy, MFC stays missing. MFC's
  imports that minwine lacks are not implemented.
- DirectInput (M9 Task 30, D459 to D465):
  - new `dinput8.dll` (DirectInput8Create) and the legacy `dinput.dll`
    (DirectInputCreateA/W/Ex), from one guest crate, with their class
    factories and the four classes in the prefix registry, so
    `CoCreateInstance(CLSID_DirectInput8)` works (D460);
  - the system keyboard and mouse as native runs r1 to r3 show them:
    enumeration, the 127-key and mouse object lists, data formats with
    their two offsets, cooperative levels and properties (D461);
  - every SDL-mapped pad as Windows lists an XInput pad (`IG_` in its
    path, so SDL does not open it twice) and every unmapped SDL joystick
    as a HID joystick, with stable instance GUIDs and hotplug; no force
    feedback (D462, D464);
  - SDL reports some non-controllers as joysticks (a keyboard's
    system-control keys, say); hide one with
    `SDL_JOYSTICK_BLACKLIST_DEVICES=0xVVVV/0xPPPP` (D464);
  - immediate state and buffered records from the same events as window
    messages and raw input, one sequence counter, overflow, notification,
    focus loss, the exclusive keyboard and the exclusive mouse in
    relative mode; a non-exclusive mouse reports the compositor's
    accelerated pointer deltas (window-bridge operation 113, D463);
  - the m9_dinput fixture against run r3 (passing on Windows), 14
    scripted steps on SDL virtual pads and joysticks, and a physical
    session with the keyboard, the mouse, a DualSense and a Steam
    Controller (D465).
- The audio service (M9 Task 31, D466 to D476; since D1600 minwine's own
  PipeWire client through the `pipewire` crate, not SDL's), with no Windows
  export yet (the audio DLLs are Tasks 32 to 34):
  - playback and capture endpoints from PipeWire, with
    GUIDs that stay the same across lists and restarts, hotplug, default
    changes and device loss as notifications (D467, D472);
  - streams with a fixed format, a bounded capacity, writes accepted or
    refused whole, a position that counts frames PipeWire took (no latency
    figure is claimed), and underflow, overflow and discontinuity
    counters; Stop, Start and Reset with epochs (D468, D473, D474);
  - window-bridge operation 114 (`AUDIO`), with each stream's progress
    signalled to an event the guest supplies, so the audio DLLs' own
    threads feed and drain the streams (D469, D475);
  - the `audio-loopback` profile, which starts its own PipeWire and
    WirePlumber with null sinks and a loopback microphone, records the
    sink's monitor and injects tones (D470, D476), and the
    m9_audio_service fixture, which drives operation 114 there (D471).
- mmdevapi's device half (M9 Task 32 slice 3, D477, D479 to D482): a new
  `mmdevapi.dll` registered as `CLSID_MMDeviceEnumerator`, with
  IMMDeviceEnumerator (enumeration, the default of each role, GetDevice),
  IMMDeviceCollection, IMMDevice and IMMEndpoint over operation 114's
  endpoint table, a read-only IPropertyStore with PKEY_Device_FriendlyName,
  CoTaskMem-owned IDs and values, and notification registration with its
  worker thread. Only documented behaviour is claimed; the rest waits for
  the native probe. The m9_mmdevice case checks it in the `audio-loopback`
  profile.
- WASAPI's shared-mode render half (M9 Task 32 slice 4, D483 to D487):
  `IMMDevice::Activate` gives IAudioClient, IAudioClient2 and IAudioClient3
  on one object over an operation 114 stream: the state machine,
  Initialize's checks (exclusive mode refused, loopback and rate adjustment
  left out), the 48 kHz float mix format, IsFormatSupported with a built
  closest match, AUTOCONVERTPCM, periods and buffer sizes from SDL's device
  buffer, IAudioRenderClient's checkout sequencing and silent and partial
  releases, event-driven mode set by the stream's relay, IAudioClock and
  IAudioClock2 (bytes, STATUS's query time) and IAudioStreamVolume
  (per-channel factors). Services keep their client alive. Points the
  documentation leaves open are marked "to check" against the native probe.
  The m9_wasapi case checks it in the `audio-loopback` profile, with two
  tones captured independently.
- WASAPI's capture, sessions and device notifications (M9 Task 32 slice 5,
  D488 to D492): IAudioCaptureClient with packets of at most one engine
  period, GetCurrentPadding and GetNextPacketSize naming the next packet,
  discontinuity and timestamp-error flags, device positions that count
  discarded frames, and event-driven capture; audio sessions keyed by
  endpoint and session GUID, with IAudioSessionControl/2,
  ISimpleAudioVolume, IChannelAudioVolume and IAudioSessionManager/2, the
  session volumes applied to the samples (GAIN for render, the DLL's own
  copy for capture) and session events on the notification worker, with
  no callback after Unregister; IMMNotificationClient delivery of device
  arrival, loss, default and format changes, `OnSessionDisconnected` and
  AUDCLNT_E_DEVICE_INVALIDATED for a removed device; and
  PKEY_AudioEngine_DeviceFormat. The session enumerator and duck
  notifications answer E_NOTIMPL, logged. The m9_wasapi_capture,
  m9_wasapi_session and m9_wasapi_hotplug cases check them in the
  `audio-loopback` profile, whose new `audio-hotplug` case key adds and
  removes a sink inside its own PipeWire instance (D491).
- ActivateAudioInterfaceAsync (M9 Task 32 slice 6, D493 to D496): the
  export, its IActivateAudioInterfaceAsyncOperation and one completion per
  call on an MTA thread of its own; `DEVINTERFACE_AUDIO_RENDER` and
  `_CAPTURE` give following clients that move with the default device
  (automatic stream routing), an endpoint's `\\?\SWD#MMDEVAPI#...` path a
  fixed one; IAudioClient/2/3 only; process loopback and other paths,
  interfaces and parameters refused. The m9_wasapi_activate case checks it
  in the `audio-loopback` profile, whose new `audio-default` key moves the
  default sink inside its own PipeWire instance (D495); the WASAPI
  fixtures gained a native mode for the m9-inherit-windows workflow
  (D496), not run yet.
- Fixed audio clients stay on their endpoint (M9 Task 32, D497): a client
  from IMMDevice::Activate or an endpoint's SWD path keeps playing there
  when the default device changes. minwine sets `node.dont-reconnect` on
  its PipeWire streams to a specific node (D1600), so WirePlumber's
  `linking.follow-default-target` does not move them; following clients
  name no node, and WirePlumber moves them with the default. The m9_wasapi_fixed
  case checks it in the `audio-loopback` profile.
- mmdevapi as native runs r1 and r2 show Windows without an endpoint (M9
  Task 32 slice 7, D507): Windows' export ordinals, one enumerator per
  process that DllCanUnloadNow does not count, the class name and a
  REG_EXPAND_SZ server (seed level 6), Windows' argument answers of
  EnumAudioEndpoints, GetDefaultAudioEndpoint and GetDevice, and
  ActivateAudioInterfaceAsync's NULL and non-agile answers, its
  ERROR_FILE_NOT_FOUND for unknown paths, E_INVALIDARG for refused
  interfaces and the device checked before the parameters.
- mmdevapi as native run r3 shows it (M9 Task 32 slice 8, D512):
  DllCanUnloadNow counts only the objects a program holds besides the
  enumerator (Windows' own answer varies between runs), and
  ActivateAudioInterfaceAsync answers a NULL operation pointer with
  E_POINTER, an unknown IID with E_NOINTERFACE and a blob it cannot copy
  with STG_E_INVALIDPARAMETER; GetActivateResult faults on NULL pointers;
  the operation's IUnknown is its own pointer; the class's server is spelt
  `MMDevApi.dll`. The native runs now use VB-CABLE instead of Scream
  (D511), installed through SetupAPI.
- mmdevapi and WASAPI as native run r4 shows them with VB-CABLE's endpoints
  (M9 Task 32 slice 9, D516, D517): the property store opens in every mode
  and stays read-only (SetValue E_ACCESSDENIED, Commit S_OK); a NULL IID to
  IMMDevice::Activate faults; ActivateAudioInterfaceAsync does not judge
  parameters on a device path; DllCanUnloadNow counts the program's
  references to the enumerator; IsFormatSupported's closest match is the
  mix format and the mask is not compared; Initialize answers exclusive
  mode with AUDCLNT_E_UNSUPPORTED_FORMAT, an unknown flag with
  AUDCLNT_E_INVALID_STREAM_FLAG, SRC_DEFAULT_QUALITY alone and a negative
  duration with E_INVALIDARG, and rounds durations down; a second
  SetEventHandle is E_UNEXPECTED; GetBuffer(0) writes NULL; one render
  client per client; IAgileObject on the client; the clock's
  characteristics are 1 and its device position counts across Reset; an
  empty capture GetBuffer writes NULL data; a session without a stream is
  inactive, its grouping parameter is not GUID_NULL and NULL value pointers
  answer RPC_X_NULL_REF_POINTER. After native run r5 (slice 10, D519):
  Reset is S_OK on a stream already reset, the clock is one object while it
  lives, the first capture packet carries DATA_DISCONTINUITY, each session
  has its own grouping parameter and stays inactive after its last stream,
  and every session volume call raises an event.
- mmdevapi and WASAPI's shared mode complete (M9 Task 32 slices 11 to 18,
  D522, D524, D526 to D528, D531):
  - native runs r6 to r11 settled a second Initialize, which leaves the
    client half answering as Windows does, and DllCanUnloadNow's
    transient S_FALSE, which is observed only natively. m9_mmdevice,
    m9_wasapi, m9_wasapi_activate, m9_wasapi_capture and m9_wasapi_session
    claim their passing Windows runs.
  - A released render stream keeps SDL's device buffer for twice its
    length, at most 100 ms, before it is destroyed, so what the engine
    has read still plays (D531). Before this, releasing the last stream
    on an endpoint at padding 0 cut up to 24 ms.
  - m9_wasapi_physical checks this in the `audio-loopback` profile.
  - The physical-audio session is Task 48's (D530). The points the native
    runs left open are listed in Task 32's record, for Task 48's native
    matrix.
- winmm's time functions (M9 Task 33 slice 2, D502, D504 to D506): a new
  `winmm.dll` with timeGetTime (1 ms steps from process start, GetTickCount's
  base), timeGetSystemTime, timeGetDevCaps, timeBeginPeriod/timeEndPeriod
  (a count per value, holding one NtSetTimerResolution request at the
  smallest, so `timeBeginPeriod(1)` gives D391's timer slack), timeSetEvent
  and timeKillEvent (one TIME_CRITICAL timer thread on a high-resolution
  waitable timer, periods on a grid without drift, EVENT_SET and
  EVENT_PULSE, TIME_KILL_SYNCHRONOUS, kills from the callback) and
  mmsystemGetVersion. Any other winmm import still binds to a fail-closed
  thunk. The m9_winmm case checks it.
- winmm against native Windows, and MIDI and waveOut without a device (M9
  Task 33 slice 3, D509, D510): native runs r1 to r3 settled the time
  functions (timeGetSystemTime's TIMERR_STRUCT for NULL, period values past
  the maximum accepted, timeKillEvent's TIMERR_NOCANDO, a NULL function and
  SET with PULSE accepted, missed periods caught up, Windows' ID shape); the
  19 midiOut/midiStream functions the targets import and the 23 waveOut
  functions answer as Windows does with no device (counts of 0,
  MMSYSERR_BADDEVICEID opens, MMSYSERR_INVALHANDLE handle calls, header
  checks first, Windows' error texts), every export at Windows' ordinal. The
  m9_winmm_nodevice case checks them.
- waveOut with devices (M9 Task 33 slice 4, D513 to D515): the active
  render endpoints of mmdevapi as wave devices, WAVE_MAPPER (and
  WAVE_MAPPED) as a following client, device IDs as fixed clients, one MTA
  worker thread making every COM call; capabilities, the format matrix
  (compressed and beyond-the-audio-service formats refused with a logged
  restriction), the open flags and callback targets, the WAVEHDR rules,
  WOM_DONE only once played, loops and waveOutBreakLoop, pause, restart,
  reset, TIME_SAMPLES/TIME_BYTES positions, the session volume, pitch,
  rate, waveOutGetID and waveOutMessage, each as native run r4 showed. The
  m9_waveout case checks them with two tones and a default-device change
  in the audio-loopback profile.
- PlaySound and sndPlaySound (M9 Task 33 slice 5, D518): PCM and float
  WAVE data from memory, files, WAVE resources and HKCU\AppEvents\Schemes
  aliases (no scheme is seeded, so no default sound), played through
  winmm's own waveOut on WAVE_MAPPER, one sound at a time per process:
  SND_SYNC on the caller, SND_ASYNC on a thread of its own, SND_LOOP,
  SND_NOSTOP, SND_NODEFAULT and stops, each as native runs r1 to r5
  showed (slice 6, D520: the not-found code, stops that leave a
  synchronous sound or a sound not found, `.wav` added, the RIFF walk;
  slice 7, D523, native run r6: stops wait for a synchronous sound on
  another thread, a refused memory image stops the playing sound, the
  asynchronous not-found answers, a memory `data` chunk read to its own
  size);
  malformed and compressed data refused. The m9_playsound case checks them
  with two tones in the audio-loopback profile; m9_waveout passed natively
  in run r5.
- waveOut, PlaySound and winmm's timers complete (M9 Task 33 slices 6 to
  10 and the close-out, D520, D521, D523, D525, D529, D530):
  - native runs r5 to r7 settled how PlaySound stops, queues beside a
    synchronous sound on another thread and reports a missing sound.
    m9_winmm and m9_winmm_nodevice (r4), m9_waveout (r5) and m9_playsound
    (r7) claim their passing Windows runs.
  - waveOut was checked again after Task 32's drain (D531):
    m9_waveout_physical's tones are whole before and after it in the
    `audio-loopback` profile.
  - The physical-audio session is Task 48's (D530). The points the native
    runs left open are listed in Task 33's record, for Task 48's native
    matrix.
- XAudio2 over FAudio (M9 Task 34, D549 to D567):
  - a new `xaudio2_9.dll` (XAudio2 2.9 only, its eight documented exports
    at Windows' ordinals) with FAudio 26.11's unmodified, pinned core inside
    it, in 64-bit and 32-bit programs, over minwine's own platform layer
    (D1601); `cargo xtask faudio-check` checks its provenance and that no Wine
    or other XAudio2 DLL ships.
  - Each engine's processing thread is an event-driven WASAPI client of
    mmdevapi, and the callbacks run on it; source voices (PCM, float, MS-ADPCM; buffers read
    in place), submix voices, the voice graph, volumes, matrices, filters,
    ratios, operation sets, performance data, the effects (2.9 and 2.8
    reverbs, the volume meter, the four XAPOFX effects), effect chains and
    X3DAudio through F3DAudio.
  - A program's own effects (D1603): its `IXAPO` objects work in the chains of
    source, submix and mastering voices, in 64-bit and 32-bit programs, with
    parameters through `IXAPOParameters`. They are called in the order that
    Windows calls them (D1604).
  - xWMA (D1602): WMA v2 and WMA Pro source voices, with regions and loops,
    through FAudio's own decoder over our `wmadmod.dll`, whose
    `CWMADecMediaObject` a program can use as a Media Foundation transform
    too. The host decodes with FFmpeg. The last 11.6 ms of a WMA Pro
    sound are missing (D1604).
  - Device loss reaches OnCriticalError; a default-following engine moves
    with the default device; a freed queued buffer faults in the program,
    with STATUS_ACCESS_VIOLATION, as on Windows.
  - Native runs r1 to r12 settled the open answers. m9_xaudio2 (r12),
    m9_xaudio2_stress and m9_xaudio2_freed (r11) claim their passing
    Windows runs; m9_xaudio2_hotplug checks device loss and default
    changes in the `audio-loopback` profile.
  - Physical playback and the native points left open are Task 48's; the
    recorded differences are in Task 34's record and `api/status.txt`.
- bcrypt's provider model and random generation (M9 Task 35, D568 to
  D576; in progress):
  - `NtDeviceIoControlFile` (syscall 153) and a `\Device\CNG` device object
    answering `IOCTL_KSEC_RNG` and `IOCTL_KSEC_RNG_REKEY` from the host's
    getrandom, with the other KSEC codes and objects as native runs r1 and
    r2 show (D575).
  - A new `bcrypt.dll` with the nine Task 35 exports: algorithm objects in
    the process heap and Windows' pseudo-handles over `crates/cng`, whose
    tables are built from the frozen 19045 matrix `docs/m9-cng-matrix.tsv`
    (39 algorithms, every property, the open, enumeration and setting
    rules); `BCryptGenRandom` through `\Device\CNG`; the FIPS answer from
    the prefix registry (seed level 7, off).
  - m9_bcrypt_object replays every matrix record and r2's random, FIPS,
    close and device lines; the python corpus program now passes.
  - Hashes, keys, ciphers, signatures and provider configuration are Tasks
    36 to 39's; the six curves minwine models and the recorded differences
    are in D576 and `api/status.txt`.
- bcrypt's hash objects and key derivation (M9 Task 36 slices 2b and 2c,
  D579 to D593; the task is in progress until its native run):
  - `BCryptCreateHash`, `BCryptHashData`, `BCryptFinishHash`,
    `BCryptDuplicateHash`, `BCryptDestroyHash` and `BCryptHash`, and the
    hash handles' `BCryptGetProperty`/`BCryptSetProperty`, for the eighteen
    hash-interface algorithms of build 26100 over RustCrypto crates in
    `crates/cng` (KMAC and AES-GMAC composed), with XOF output sizes,
    `BCRYPT_HASH_DONT_RESET_FLAG`, cSHAKE's and KMAC's N and S, and
    Windows' buffer, reuse and duplicate rules.
  - `BCryptCreateMultiHash` and `BCryptProcessMultiOperations` (element
    states in one heap block, the operation array checked whole first),
    `BCryptDeriveKeyPBKDF2` (HMAC, AES-CMAC and KMAC PRFs),
    `BCryptDeriveKeyCapi`, `BCryptKeyDerivation` over SP800_108_CTR_HMAC,
    SP800_56A_CONCAT, PBKDF2, CAPI_KDF, TLS1_1_KDF, TLS1_2_KDF and HKDF
    with Windows' `BCryptBufferDesc` rules, and KDF keys through
    `BCryptGenerateSymmetricKey`/`BCryptDestroyKey` (the seven KDFs only;
    ciphers are Task 37's) with their properties and HKDF's settings.
  - m9_bcrypt_hash replays every family of the hash probe against native
    run r4; `crates/cng`'s host tests check published vectors (RFC 6070,
    7914, 5869, NIST CAVP KBKDF and TLS, ACVP one-step KDA among them) and
    r4's values.
- bcrypt's symmetric keys (M9 Task 37 slices 2a to 2c, D608 to D615; the
  task is in progress until its close-out):
  - One key dispatch for every key export (`guest-dlls/bcrypt/src/key.rs`,
    `crates/cng/src/key.rs`), KDF keys included: `BCryptGenerateSymmetricKey`,
    `BCryptImportKey`, `BCryptExportKey`, `BCryptDuplicateKey`,
    `BCryptDestroyKey`, `BCryptEncrypt`, `BCryptDecrypt` and the cipher-key
    answers of `BCryptGetProperty`/`BCryptSetProperty`, for the nine ciphers
    of build 26100 (`crates/cng/src/cipher.rs` and `aead.rs` over RustCrypto
    crates).
  - AES, DES, 3DES, 3DES_112, DESX and RC2 in CBC, ECB and CFB (8-bit and
    full-block), RC4 and XTS-AES; AES-GCM one-shot and chained (the chain's
    state in the caller's structure, MAC context and IV, as Windows keeps
    it), AES-CCM and ChaCha20-Poly1305 one-shot (26100 refuses their chained
    calls), tag mismatches without
    plaintext; Windows' IV write-back and key IV, PKCS #7 padding and its
    failure results, sizes and error order; the `KEY_DATA`, opaque and RFC
    3394 wrap blobs (the opaque blob with the key's IV, restored on import;
    the wrap in the key-encryption key's mode).
  - m9_bcrypt_key replays every family of the key probe against native run
    r3 (the probe differs from it only where D613 to D615 record it);
    `crates/cng`'s host tests check the published vectors (SP 800-38A, FIPS
    81, SP 800-67 Rev. 1, RFC 2268, 6229, 3394, 8439, the GCM specification,
    SP 800-38C, IEEE P1619/D16) and cross-check GCM and CCM against the
    `aes-gcm` and `ccm` crates.
- bcrypt's asymmetric keys, signatures and secret agreement (M9 Task 38,
  D616 to D629):
  - `BCryptGenerateKeyPair`, `BCryptFinalizeKeyPair`, `BCryptImportKeyPair`,
    `BCryptSignHash`, `BCryptVerifySignature`, `BCryptSecretAgreement`,
    `BCryptDeriveKey`, `BCryptDestroySecret`, `BCryptEncapsulate`,
    `BCryptDecapsulate`, and the asymmetric rows of the key dispatch
    (export, encryption, destruction, properties), in
    `guest-dlls/bcrypt/src/asym.rs` over `crates/cng/src/asym/`.
  - RSA and RSA_SIGN (the RSA and CAPI blobs as Windows writes them;
    PKCS#1 v1.5 signatures byte for byte as Windows, PSS; raw, PKCS#1 v1.5
    and OAEP encryption); ECDSA and ECDH on 42 curve names (the per-curve
    crates and `primefield`/`primeorder` curves from their published
    parameters); DH with RFC 7919 and FIPS 186 groups; DSA with FIPS
    186-2/186-3 parameters; ML-KEM and Composite-ML-KEM encapsulation,
    ML-DSA and Composite-ML-DSA keys and verification; secrets and
    `BCryptDeriveKey`'s HASH, HMAC, TLS_PRF, SP800_56A_CONCAT and TRUNCATE.
  - `crates/cng`'s host tests import native probe runs r1 to r4's keys,
    reproduce their deterministic outputs, verify or decrypt their
    randomized ones, and check the CAVP, RFC 7748/7919, Wycheproof and ACVP
    vectors; m9_bcrypt_asym replays the probe against runs r3 and r4 and
    checks Windows' outputs under minwine and minwine's for Windows, and
    passes natively (case run r2, `native-windows`, D629).
    The three NUMS curves are left out (the user's decision, D626).
- bcrypt's configuration and provider registration (M9 Task 39, done,
  D630 to D648): all 60 exports of 26100's bcrypt.dll, 47 `tested` and 13
  `partial` with their limits, the six Get*Interface names left out by
  the user's decision (D648);
  - The 20 configuration functions (contexts, their functions, function
    providers and properties, resolution, registration and its queries),
    change notification, and `BCryptSetAuditingInterface`, in
    `guest-dlls/bcrypt/src/config.rs` over `crates/cng/src/config/`. The
    configuration lives in the prefix registry where Windows keeps it, and
    a new prefix gets the Default context and the inbox provider
    registrations from native probe runs r1 and r2 (seed level 10,
    generated by `docs/m9-cng-config-seed.awk`).
  - Every query in its three sizing forms, in Windows' block layout, freed
    with `BCryptFreeBuffer`; writes serialized across the prefix's
    processes; notification signalled by changes from any process.
  - `BCryptOpenAlgorithmProvider` and `BCryptEnumProviders` follow the
    configuration: a registered provider's image is loaded from the system
    directory through ntdll's loader and driven through its
    `Get*Interface` tables (the router, slices 3 to 3d, D636, D641 to
    D645): the open-time property, object-buffer headers with handles in
    the caller's buffer, every applicable export routed to the provider's
    entry, the compositions (`BCryptHash`, `BCryptDeriveKeyCapi`), the
    deferred close, images kept loaded once the provider's open ran, and
    the unnamed open's order, stop and per-process choice, multi-hash,
    PBKDF2 and asymmetric signing through a provider, and registered
    providers in registration order, as native runs r1 to r4 of
    `m9_bcrypt_router_probe` with the test provider `m9_bcrypt_testprov`
    show. The `m9_bcrypt_router` case replays r4 under minwine (only the
    registry's per-key write times differ) and passed on Windows.
  - `BCryptGetProperty` answers `ParameterSetNameList` on a
    Composite-ML-DSA algorithm handle as Windows does.
  - The six `Get*Interface` names are out of scope: Windows 11 24H2 /
    Server 2025's `bcrypt.dll` does not export them (the user's answer,
    D639).
  - A program that asks to be told of configuration changes is told of every
    one that another process makes, also in the moment of its own write
    (D1342).
  - m9_bcrypt_config replays probe runs r1 and r2 under minwine and passed
    on Windows (case run r1).
- CRT process, pipe and interpreter wrappers (M9 Task 42, done, D674 to
  D681).
  - Spawn and exec in every form (the variadic forms through a thunk),
    `_cwait`, `_pipe`, `_loaddll`, `_unloaddll` and `_getdllprocaddr`, as
    26100 behaves: the unquoted join, the envp block with SystemRoot, the
    `.com .exe .bat .cmd` search, the five modes, and exec that flushes
    and ends the caller with 0.
  - `system`, `_wsystem`, `_popen`, `_wpopen` and `_pclose` run whatever
    ComSpec names; no command interpreter ships, and nothing reaches a
    host shell (the user's decision, D674 item 2).
  - The `_o_` twins on the OS CRT state with its own environment tables;
    UCRT's descriptor table reaches a child through `lpReserved2` and
    `RuntimeData` (a 144-byte MinwineCreateProcess request, bootstrap
    version 6).
  - Three native probe runs settled the behaviour; m9_crtproc (598 lines
    compared), m9_crtshell and m9_runtimedata pass under minwine and on
    Windows. 140 rows: 16 tested, 124 partial with named limits (batch
    files, no interpreter shipped, D681 item 4).
- UI languages, MUI, resource updates and delay-load (M9 Task 41, done,
  D666 to D673).
  - System, user, process and thread UI-language settings and lists, with
    the thread lists in the TEB at 26100's offsets, the Nt/Rtl and Win32
    functions at 26100's export placements, and an en-US MUI registry seed.
  - One resource language order for every lookup (FindResource,
    LoadString, RtlLoadString, LdrRes*), MUI satellites and alternate
    resource modules, GetFileMUIInfo/GetFileMUIPath/RtlGetFileMUIPath,
    SHLoadIndirectString and RegLoadMUIString.
  - Begin/Update/EndUpdateResource with an atomic same-directory commit
    and 26100's image layout; ResolveDelayLoadedAPI and
    ResolveDelayLoadsFromDll with their hooks; a guest call through NULL
    raises an access violation.
  - Native probe runs r1 and r2 settled the behaviour; six cases
    (m9_uilang, m9_mui, m9_resupdate, m9_rtlmuipath, m9_delayload,
    m9_known_folders) pass under minwine and on Windows. Eleven private
    ntdll helpers without authority and three names 26100 does not export
    are wontfix (the user's decisions, D667, D668).
- The console and UCRT conio (M9 Task 40, done, D650 to D665): a process
  started on a terminal has a console, shared by the processes attached to
  it; without a terminal it has none, as D57 had it.
  - Console handles, `CON`/`CONIN$`/`CONOUT$` and 26100's device-name
    rules; modes, code pages, titles and sizes; input records from the
    terminal's VT input; cooked and raw reads with echo, short reads and
    Ctrl-C; output through code pages, processed and VT output; a shadow
    screen buffer with the screen-buffer calls; control events, groups
    and the ignore flag; AllocConsole, AttachConsole, FreeConsole and
    inheritance; CreatePseudoConsole over an owned PTY; UCRT's 64 conio
    exports; ntdll's RtlConsoleMultiByteToUnicodeN.
  - minwine takes the terminal's termios only at the first console input
    and restores it on exit, on a fault and on a panic. New consoles have
    no window: headless unless `--new-console-terminal` names a terminal.
  - Four native probe runs (r1 to r4) settled the semantics. m9_console
    replays r4 (1,652 lines) under minwine through its own pseudoconsole
    and passed on Windows; m9_rtlconsole passed on Windows too; m9_conio
    checks conio without a terminal. The differences are listed in D665.
- Window state, text and parents (M9 Task 04 follow-up, D344): IsWindow,
  IsWindowVisible/Enabled, EnableWindow, GetParent/SetParent (the desktop
  only), GetWindowThreadProcessId, Get/SetWindowText(A/W) and
  GetWindowTextLength, which set the SDL window's title, and
  SetClassLong(Ptr)A/W.
- The remaining timer rows (M9 Task 08 follow-up, D345, D346):
  NtQueryTimer, NtSetTimerEx, the high-resolution timer2 calls,
  NtQuery/SetTimerResolution, the ANSI waitable-timer functions and the
  timer queues (CreateTimerQueue(Timer) and their relatives).
- Named-pipe client and server process and session ids (M9 Task 15
  follow-up, D347).
- Shell ID lists (M9 Task 22 follow-up, D348): SHGetFolderLocation,
  SHGetSpecialFolderLocation, SHGetKnownFolderIDList and
  SHGetKnownFolderItem with ILFree, ILGetSize, ILClone, ILIsEqual,
  SHGetPathFromIDListW/A/Ex and a minimal IShellItem.
- NtQueueApcThreadEx and NtAlertResumeThread (M9 Task 07 follow-up, D349;
  special user APCs and reserve objects are not supported).
- Cancelling synchronous I/O (D361, D362): a synchronous pipe read,
  `ConnectNamedPipe`, a directory change wait and a file's flush wait on the
  io_uring reactor once they would block, so `CancelSynchronousIo`,
  `NtCancelSynchronousIoFile` and `CancelIoEx` from another thread reach
  them. Regular-file reads and writes stay on the calling thread and are not
  cancellable: moving them to the reactor measured 3 to 25 times slower
  (D360). Natively compared (D363): the fixture's output under minwine is
  the same as Windows', which made a cancelled call write its status block
  and the last close wait for a synchronous call in progress.
- Long synchronous reads (M11, D983): a synchronous `ReadFile` or
  `NtReadFile` of a regular file without an event or APC returns every
  byte asked for up to the end of the file, in 64 MiB rounds, where it
  stopped at 64 MiB before (The Witcher 3's main menu movie).
- Long reads and writes on every path (M11, D985): reads with an event, an
  APC routine, a `Key` or a completion port, overlapped reads, and every
  write of a regular file move the caller's whole length in one call, in
  64 MiB rounds with one round staged; the request completes once. Pipes,
  sockets, consoles and devices keep their own rules (a read shortened to
  one round, a longer write refused).
- A guest-side fast path for process-local events and semaphores (D421):
  set, reset, release and non-alertable waits that need nobody woken and
  wait for nobody are one CAS on a state word shared with the sync engine;
  the rest takes the gateway. Validated without `/dev/ntsync` by an
  exhaustive interleaving checker, a differential test against the engine
  without the fast path, stress tests and `m9_fastsync_races`.
- The selected targets' left-out imports (M9 Task 46, D435, D436):
  CommandLineToArgvW (shcore's, shell32 forwards), the HDROP functions and
  DragAcceptFiles (the style only: drops from the host are not delivered
  yet), PropVariantClear, CompareStringA, the CRT's `_strrev`, `_strlwr`,
  `_strupr`, `_ismbblead`, `__p__acmdln`, `_wrename` and `_assert`, and
  SetThreadExecutionState (per thread; ES_DISPLAY_REQUIRED keeps the
  host's screen saver off) and GetSystemPowerStatus from
  `/sys/class/power_supply`.
- uxtheme and dwmapi, the functions Notepad++ and SumatraPDF import (M9
  Task 46, D437): uxtheme as Windows with visual styles off (OpenThemeData
  gives no theme, SetWindowTheme sends WM_THEMECHANGED,
  DrawThemeParentBackground has the parent paint through WM_ERASEBKGND and
  WM_PRINTCLIENT, the buffered animation draws its final state at once);
  dwmapi with composition on (DwmSetWindowAttribute validates 10.0.26100's
  attributes (D599), which have no effect under the compositor's frames and log
  D376 restriction lines; DwmGetColorizationColor's default theme colour, D606).
- gdi32's DC state, mapping, clipping, pens, shapes, palettes and the
  display DC, the functions the targets import (M9 Task 46, D438): SaveDC
  and RestoreDC, ROP2, stretch, fill and graphics modes, origins, map modes
  and the world transform (every drawing call, FillRect and text included,
  maps through them), clip regions met with the window's and BeginPaint's,
  cosmetic and wide pens, Rectangle, RoundRect, Ellipse, Polygon and
  Polyline, hatch and pattern brushes, GetPixel and SetPixel, SetDIBits,
  DIB colour tables, GdiAlphaBlend, palettes on a true-colour display, and
  CreateDCW of the display with an identity gamma ramp (SetDeviceGammaRamp
  fails: restriction `display-gamma`) and the sRGB profile. LAYOUT_RTL is
  not mirrored.
- gdi32's private fonts and glyph data, the text functions OpenTTD imports
  (M9 Task 46, D439): AddFontResourceExW adds a TrueType or OpenType file
  or collection for the process (FR_NOT_ENUM keeps it out of
  EnumFontFamilies; a face name finds an added face first);
  GetGlyphIndicesW; GetGlyphOutlineW's metrics, 1 bpp and gray bitmaps,
  GGO_NATIVE and GGO_BEZIER outlines under any MAT2; and
  GetOutlineTextMetricsW with its names. No simulated bold, and fonts are
  not scaled by the DC's mapping.
- comctl32's window classes Notepad++'s main window creates (M9 Task 46,
  D440): `SysTabControl32` (owner-drawn tabs, rows, scrolling, tooltips),
  `ToolbarWindow32` (image lists, drop-down buttons, check groups, custom
  draw, tooltips), `tooltips_class32` (shown as compositor tooltips,
  tracking tips), `msctls_statusbar32` (parts, owner-drawn parts, simple
  mode) and `ReBarWindow32` (bands, chevrons), in the classic look,
  registered by family as application global classes; user32's
  DefWindowProc handles WM_PRINT. No themed drawing, customization dialog
  or band dragging, and list view, tree view and the other classes are
  not built.
- PNG images in icon and cursor resources (M9 Task 46, D441): decoded on
  the host with `zune-png` after minwine's own checks (at most 256 pixels
  a side, ancillary chunks dropped), for CreateIconFromResource(Ex),
  LoadImage, LoadIcon, LoadCursor and LoadIconWithScaleDown; a PNG or
  32-bpp image keeps per-pixel alpha, and DrawIconEx blends it.
  LoadImage from a file is still not supported.
- Window hooks (M9 Task 46, D442): SetWindowsHookExW, UnhookWindowsHookEx,
  CallNextHookEx and NotifyWinEvent. Thread hooks of this process's threads
  and global hooks reaching every thread of the process (not other
  processes), chains newest first, CallNextHookEx from the calling thread's
  hook call; WH_CALLWNDPROC(RET) around sent messages, WH_GETMESSAGE,
  WH_KEYBOARD and WH_MOUSE at retrieval, WH_CBT's create, destroy,
  activate, focus, min/max, system-command and skipped codes with vetoes,
  WH_MSGFILTER and WH_SYSMSGFILTER in the dialog, menu and scroll loops,
  WH_FOREGROUNDIDLE; WH_KEYBOARD_LL and WH_MOUSE_LL in the installing
  thread, holding the process's own input until they answer (1000 ms).
  Journaling hooks fail as on Windows 11; WH_SHELL and WH_DEBUG are never
  called. SetWinEventHook came with D1316.
- Layered windows, window regions, GetDCEx and InvalidateRgn (M9 Task 46,
  D443): GetDCEx with every DCX_* flag (GetDC and GetWindowDC go through
  it; CS_PARENTDC honoured; the DCX_INTERSECTRGN/EXCLUDERGN region deleted
  at ReleaseDC), InvalidateRgn and ValidateRgn, SetWindowRgn with
  GetWindowRgn and GetWindowRgnBox (drawing clipped, hit testing through
  the region), SetLayeredWindowAttributes and GetLayeredWindowAttributes (a
  layered window shows nothing until its attributes; the alpha reaches the
  compositor through wp_alpha_modifier_v1; colour keys and region shapes
  only for windows created with WS_EX_LAYERED; the mouse passes through
  transparent parts within the process, not to other clients; a layered
  child's colour key or partial alpha is drawn opaque),
  ChangeWindowMessageFilterEx (answers per window, filters nothing: no
  integrity levels). No UpdateLayeredWindow.
- Image sections (M9 Task 46, D445): CreateFileMapping and NtCreateSection
  with SEC_IMAGE and SEC_IMAGE_NO_EXECUTE for i386, ARMNT, x86-64 and ARM64
  images, validated and laid out by the loader's own PE code; views mapped
  whole and copy-on-write with each section's protection (MEM_IMAGE), at
  the image base or elsewhere with STATUS_IMAGE_NOT_AT_BASE and no
  relocation, another machine's image with
  STATUS_IMAGE_MACHINE_TYPE_MISMATCH; NtQuerySection's basic, image and
  original-base classes; while a section or view lives, opens for write
  and deletes of the file are refused in every process of the prefix.
  No ASLR (Windows relocates dynamic-base images); image section handles
  are not inherited by children. dbghelp.dll exports ImageNtHeader,
  ImageRvaToVa and ImageDirectoryEntryToData (forwarders to ntdll).
  LoadLibraryExW searches the DLL's directory for its dependencies with
  LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, and the search flags now apply to the
  dependencies.
- Absent DLLs (M9 Task 46, D735): the DLLs of `docs/absent-dlls.txt`
  (then dsound, iphlpapi, opengl32, secur32, setupapi) are in System32 as files
  with no exports, so programs that import them load; each import is a
  fail-closed thunk named `dll!function`, LoadLibrary succeeds and
  GetProcAddress returns NULL (the name looked up is named in the
  lookup-miss log, D745). ws2_32 left the list with Task 46's Winsock
  (D749), winhttp with its HTTP client (D750), usp10 with Uniscribe
  (D752), comdlg32 and winspool.drv with the common dialogs (D753),
  opengl32 with Mesa's (D1087). A DLL that an installer puts into
  `C:\Windows\System32` is used even where minwine only has an empty
  stand-in for that name, such as DirectX's `x3daudio1_7.dll` and
  `xapofx1_5.dll` (D1215).
- A DLL named without a path is also searched in the directories of `PATH`,
  last, as Microsoft documents (D1210).
- With `--steam`, 32-bit games of the time before `steam_api.dll` get the
  `Steam.dll` of the user's own Steam client, unmodified and only with
  Valve's signature (D1184). `WinVerifyTrust` accepts it, and other files signed before
  2021 with the time stamps of that time (D1207).
- Small DLLs (M9 Task 46, D736, D737): msimg32.dll (AlphaBlend,
  TransparentBlt and GradientFill, forwarders to gdi32's new
  GdiTransparentBlt and GdiGradientFill; no dithering below 24 bpp),
  sensapi.dll (IsNetworkAlive from the host's network interfaces;
  IsDestinationReachableA/W are ERROR_CALL_NOT_IMPLEMENTED as on Vista and
  later), wininet.dll (InternetCrackUrlA/W; its HTTP client came with
  D835), userenv.dll
  (GetUserProfileDirectoryW: the prefix user's profile for every token) and
  bcryptprimitives.dll (ProcessPrng from `\Device\CNG`).
- The functions the targets and the corpus reached after the absent DLLs
  (M9 Task 46 step 2, D738): oleaut32's GetErrorInfo, SetErrorInfo and
  CreateErrorInfo no longer call themselves (OpenTTD's stack overflow);
  ucrtbase's wctype; IsDBCSLeadByte; PathIsNetworkPathA/W (UNC paths
  only); GetProcessAffinityMask; CryptAcquireContextA/W (verification
  contexts only, no key containers), CryptGenRandom, CryptReleaseContext
  and SystemFunction036; QueryInformationJobObject (no job objects:
  ERROR_INVALID_HANDLE); Toolhelp module snapshots of the current process
  (process, thread and heap snapshots ERROR_NOT_SUPPORTED); WerGetFlags
  and WerSetFlags; shlwapi's ColorRGBToHLS, ColorHLSToRGB and
  ColorAdjustLuma; msvcrt's _stricmp, _strnicmp, _wcsnicmp, strtok,
  strtol, strtoul, _strtoi64, _strtoui64, atoi and atof;
  AllocateAndInitializeSid, FreeSid and CheckTokenMembership (the
  medium-level token's groups: not an administrator). Chocolate Doom's
  timedemo, 7za, busybox64u and ninja now pass.
- crypt32 and wintrust (M9 Task 46 step 3, D739): crypt32.dll exports the
  ten functions SumatraPDF and Notepad++ import (CryptQueryObject for a
  signed file's embedded PKCS #7, CryptMsgGetParam, CryptMsgClose,
  CertFindCertificateInStore, CertFreeCertificateContext, CertCloseStore,
  CertNameToStrW, CertGetNameStringA/W, CertGetCertificateContextProperty)
  and wintrust.dll WinVerifyTrust with WINTRUST_ACTION_GENERIC_VERIFY_V2 on
  a file: the Authenticode PE digest, the signer, RFC 3161 or PKCS #9
  timestamps and the chain to four pinned public roots (the ones that
  anchor the selected programs) or the machine's root store in the
  registry, offline (revocation is never fetched). Notepad++'s and
  SumatraPDF's own signatures verify. Since D863 every root of the host's
  CA bundle is trusted too: `minwine run` copies the bundle into the
  prefix's `AuthRoot` store (again only when the bundle changes, D1061), so
  a target program's DigiCert-signed `steam_api64.dll` verifies. Then (D740): version.dll's
  GetFileVersionInfoW/SizeW and VerQueryValueW, GetPrivateProfileSectionNamesW
  and GetPrivateProfileIntW, the application-restart registration,
  PathMatchSpecW, AssocQueryStringW (the command string) and
  GetStringTypeExW/A. Notepad++'s scripted edit now passes every
  functional check; it exits 70 because its Find dialog needs the
  trackbar control. SumatraPDF stops, by its source, at GDI+ (gdiplus.dll,
  not shipped).
- Corpus (M9 Task 46, D742): fd, 7za, busybox64u, bat, lz4, ninja, python
  and rg each passed their approved cases three times from a fresh prefix
  and once in a retained one; the six `needs=M9` tags and rg's
  `needs=M11` are gone. 17 of the 19 corpus programs now run in
  `cargo xtask conformance --corpus`; gojq and curl stay `needs=M11`.
- comctl32's trackbar (M9 Task 46 step 4, D743): `msctls_trackbar32`,
  registered with ICC_BAR_CLASSES (now TRUE) and by InitCommonControls:
  the TBM_* range, position, line and page, tick mark, selection, slider,
  tooltip and buddy messages, WM_HSCROLL/WM_VSCROLL with the TB_* codes
  from the keys and the mouse (drag, channel clicks with repeat),
  TRBN_THUMBPOSCHANGING, NM_RELEASEDCAPTURE, NM_CUSTOMDRAW and the classic
  look; TBS_TRANSPARENTBKGND has the parent paint the background.
  Notepad++ 8.9.9's scripted edit now passes, the first instance exiting 0
  (three runs from fresh staging). gdiplus.dll is an absent DLL (D735):
  SumatraPDF 3.6.1 looks up `GdiplusStartup` there first and ends; GDI+
  itself is not implemented.
- gdiplus.dll (M9 Task 46 follow-up, D744): the 35 flat-API functions
  SumatraPDF 3.6.1's scripted runs reach. GdiplusStartup (with the
  notification hooks; no background thread) and GdiplusShutdown,
  GdipAlloc/GdipFree, bitmaps over a caller's buffer or GDI+'s own
  (24bppRGB and the 32 bpp formats) and copied from an HBITMAP, graphics on
  a bitmap or an HDC (the DC's surface, clip and mapping), solid fills,
  pens from a solid fill, fonts from a LOGFONTA, string formats; solid
  rectangles and pen lines anti-aliased on GDI+'s pixel grid with
  SourceOver or SourceCopy (straight, premultiplied or colour-only alpha),
  one-line DrawString with alignment, trimming and the ellipsis, clipped to
  its rectangle (multi-line and right-to-left text answer NotImplemented);
  the encoder list (PNG only) and GdipSaveImageToFile's PNG through
  zune-png. Every other gdiplus export is absent. gdi32's CreateDIBSection
  now takes a file mapping (`hSection`). SumatraPDF's `-bench` run passes;
  its GUI run stops at `GdipCreatePen1`, outside the 35, in its custom
  caption's menu button.
- gdiplus.dll's caption set (M9 Task 46 follow-up, D746): GdipCreatePen1,
  GdipScaleWorldTransform and GdipTranslateWorldTransform (prepended or
  appended; the world transform applies to every drawing and scales World
  pens), GdipFillEllipseI and GdipDrawRectangleI (the outline, the pen
  centred). SumatraPDF's GUI run now draws its caption and then ends at
  advapi32's CryptCreateHash (CryptoAPI hashing, post-M9).
- CryptoAPI hashing (M9 Task 46 follow-up, D747): CryptCreateHash,
  CryptHashData, CryptGetHashParam (HP_ALGID, HP_HASHSIZE, HP_HASHVAL) and
  CryptDestroyHash for CALG_MD5 and CALG_SHA1 on every verification
  context and CALG_SHA_256 on a PROV_RSA_AES one; other algorithms
  NTE_BAD_ALGID, keyed hashes NTE_BAD_KEY (no CryptoAPI keys). SumatraPDF's
  GUI run now names its thumbnails and then ends at shell32's
  SHAddToRecentDocs (post-M9).
- SHAddToRecentDocs (M9 Task 46 follow-up, D748): a real shell link
  ([MS-SHLLINK]: the header, a LinkInfo with the volume and the local path,
  Unicode when the code page cannot hold it, the working directory) named
  `<file>.lnk` in the user's Recent folder, for SHARD_PATHW, SHARD_PATHA,
  SHARD_PIDL, SHARD_APPIDINFOIDLIST and shell32's own shell items; no link
  for a missing file, an .exe, a drive root or a network path; a NULL item
  deletes the folder's shell links. No ID list, extra data or Jump List.
  SumatraPDF 3.6.1's scripted GUI run now passes (both files in its
  settings, page 3 for the first; three runs from fresh staging).
- The lookup-miss log (D745): with `MINWINE_LOOKUP_MISSES=FILE`, every
  failed GetProcAddress or delay-load lookup is named `dll!name` or
  `dll!#ordinal` in FILE, once per process; unset, nothing is written.
  Target runs keep it in each run's directory.
- The NT call trace (D999): with `MINWINE_TRACE_CALLS=FILE`, every call
  through the gate is a line in `FILE.<pid>` (sequence, time, host and
  guest tid, NT name or unknown number, information class, result,
  elapsed), flushed every 250 ms and at exit, at most 2,000,000 lines;
  `FILE.<pid>.summary` counts calls per result with the failures first,
  the last 200 failing calls and the guest log lines.
- Guest diagnostics (D851): `minwine[guest]:` lines are printed once per
  distinct text, at most 4096 per process; `MINWINE_GUEST_LOG_LIMIT=<n>`
  sets the limit, `0` removes it. The Steam layer names the host variables
  the client changed in one line per call (D804).
- The crash stack (D843): a guest fault that ends the process (a fast
  fail, a stack overflow, a bad stack, or an exception nothing handled)
  logs the thread's registers and its guest call stack on stderr, one
  ` #N module+0xOFFSET (0xADDRESS)` line per frame (at most 64), how the
  walk ended and, when unwinding failed, a heuristic scan of the stack for
  words pointing into loaded code. Always on; the exit status is unchanged.
- The exit stack (D853): with `MINWINE_EXIT_STACK=1`, a process that ends
  itself with a non-zero status (ExitProcess, RtlExitUserProcess, or
  TerminateProcess/NtTerminateProcess of itself) logs
  `process exits with status 0x........ (MINWINE_EXIT_STACK, D853):` and
  the exiting thread's call stack from the exit's caller on, in D843's
  frame lines plus ` module!Export+0xN` for a frame whose function has an
  export at or before it, before any DLL is detached. Status 0 and ending
  another process log nothing; off by default.
- The filter report (D854): with `MINWINE_EXIT_STACK=1`, an exception that
  reaches `UnhandledExceptionFilter` logs
  `exception 0x........ reaches UnhandledExceptionFilter (MINWINE_EXIT_STACK, D854):`,
  its flags, address and parameters, then D843's registers and call stack
  of its context, before the program's top-level filter runs (a filter that
  ends the process, as a crash reporter does, no longer hides the fault).
  Once per process; off by default.
- Winsock (M9 Task 46, D749): ws2_32.dll exports 51 functions at their
  Windows ordinals (BSD sockets, select, WSAPoll, WSAEventSelect and the
  WSA event calls, WSAIoctl's FIONBIO, FIONREAD and
  SIO_GET_INTERFACE_LIST, WSADuplicateSocketW within the process,
  getaddrinfo/getnameinfo and their W forms, gethost*, inet_*), TCP and
  UDP over IPv4 and IPv6. A SOCKET is an NT handle to a socket object
  backed by one non-blocking host socket; every call is one private
  syscall (157 `MinwineSocket`), and blocking calls wait through the
  io_uring reactor and the sync engine, off the NT-layer lock, ending on
  readiness, timeout or `closesocket` (WSAEINTR). Sockets are inherited by
  children. The resolver is glibc's; `gethostname` is "MINWINE".
  `WSARecv`, `WSASend` and `WSAGetOverlappedResult` (M11, D914) scatter and
  gather, and complete overlapped calls by event or completion routine
  (an APC) through a worker thread. `WSAConnect` (M11, D979) is `connect`
  for a socket without connection data or quality of service.
  `getprotobyname`, `getprotobynumber`, `getservbyname` and
  `getservbyport` (M11, D1074; Hogwarts Legacy's online SDK) answer from
  compiled-in tables of the usual protocols and services.
  `WSAAddressToStringW` and `WSAStringToAddressW` (M11, D1075) turn IPv4
  and IPv6 socket addresses into text and back. Not
  implemented: completion ports, AcceptEx/ConnectEx,
  WSAAsyncSelect, raw sockets, cross-process WSADuplicateSocket, port
  stealing, ReadFile/WriteFile on a socket; every other export is absent
  and fails closed. No native run yet.
- WinHTTP (M9 Task 46 follow-up, D750, D751): winhttp.dll exports the twelve
  functions OpenTTD 15.3 imports (WinHttpOpen, Connect, OpenRequest,
  SendRequest, ReceiveResponse, QueryDataAvailable, ReadData,
  QueryHeaders, SetStatusCallback, SetTimeouts, CrackUrl, CloseHandle),
  with real HTTP/1.1 and HTTPS: hyper's client and rustls (aws-lc-rs) run
  in the host on the io_uring reactor, one private syscall (158
  `MinwineHttp`) away; chunked and Content-Length bodies, redirects
  (Windows' default policy), timeouts, the host's proxy variables or a
  named proxy (CONNECT for HTTPS), the host's CA bundle plus the prefix's
  machine root store. Every operation is a future on the io_uring
  reactor (D751); asynchronous sessions get their completions through a
  per-process completion queue and run their callbacks on one callback
  thread per process, with no thread per request. M11 added
  WinHttpAddRequestHeaders, WinHttpSetOption, WinHttpCheckPlatform and the
  two proxy queries (D835), and WinHttpWriteData (D962). Not implemented:
  chunked request bodies, most options, authentication, WebSockets, connection reuse across requests,
  the informational callbacks (resolving, connecting, sending); every
  other export is absent and fails closed. No native run yet.
- Uniscribe (M9 Task 46 follow-up, D752): usp10.dll exports the seven
  functions OpenTTD 15.3 calls (ScriptItemize, ScriptShape, ScriptPlace,
  ScriptLayout, ScriptBreak, ScriptGetLogicalWidths, ScriptFreeCache).
  The script cache is a process-heap block with the DC font's LOGFONTW;
  itemizing, shaping and placing run in the host (window-bridge
  operation 117): UAX #9 levels, UAX #24 scripts in minwine's own
  `eScript` numbering, harfrust shaping in the cache's font alone
  (ligatures, kerning, mark positioning; USP_E_SCRIPT_NOT_IN_FONT for a
  script the font lacks, as Windows has no fallback either), grapheme and
  ligature clusters, UAX #14 and #29 breaks, UAX #9 L2 layout. Not
  implemented: digit substitution, `fInhibitSymSwap`, justification
  classes beyond blanks, dictionary breaks for Thai, Lao, Khmer and
  Myanmar, measuring a DC that is not one to one other than in pixels;
  every other export (the ScriptString* family included) is absent and
  fails closed. No native run yet. OpenTTD 15.3 now draws its text through
  usp10 and its target run stops at its "Missing graphics" window: `minwine
  run` makes the exe's folder the current directory, so the case's
  `-c openttd.cfg` and staged OpenGFX are not found; with `--work-dir` on
  the app directory (a diagnostic run) it passes every check of the case.
- Common dialogs (M9 Task 46 follow-up, D753): comdlg32.dll exports
  GetOpenFileNameA/W, GetSaveFileNameA/W, ChooseColorA/W, ChooseFontA/W,
  PrintDlgA/W, PrintDlgExW, CommDlgExtendedError and the class object of
  CLSID_FileOpenDialog and CLSID_FileSaveDialog (IFileDialog with
  IFileDialogCustomize and the events). The dialogs are built from
  user32's controls in templates of minwine's own, with dlgs.h's and
  colordlg.h's control IDs so hooks and `CDM_*` find them; the
  Explorer-style hook, `COLOROKSTRING`, `SETRGBSTRING` and
  `WM_CHOOSEFONT_GETLOGFONT` work. winspool.drv answers as a machine with
  no printer, so the print dialogs fail with `PDERR_NODEFAULTPRN`.
  shell32 adds SHCreateItemFromParsingName. Not implemented: dialog
  templates, the old-style file hook, resizing, dragging in the colour
  spectrum, FindText, ReplaceText, PageSetupDlg and every other export.
  No native run yet.
- Write watches (M9 Task 52, D729, D730): `MEM_WRITE_WATCH` with
  `MEM_RESERVE`, GetWriteWatch, ResetWriteWatch and their Nt/Zw calls, with
  the argument checks, order and answers of native runs r1 to r3. A watched
  reservation is registered with the process's userfaultfd in async
  write-protect mode and read or reset with `PAGEMAP_SCAN`, so writes by
  guest code, by the kernel and by the runtime's copies are recorded, and
  a scan with reset never loses a racing write; decommit and `MEM_RESET`
  clear a page's bit, protection changes keep it. Unlike Windows, a read
  that first touches a page and the untouched rest of a read request's
  buffer are not reported (D730); the current process only.
- Images of any file size (M11, D831, D840): exes and DLLs past 256 MiB
  load (a target program's exe is 368 MiB). As native run 48995863837
  shows, `SizeOfImage` 0x7FFFF000 and above is `STATUS_INVALID_IMAGE_FORMAT`
  (193), and an image file of 4 GiB or more is
  `STATUS_INVALID_FILE_FOR_SECTION` (193), neither read.
- minwine's own DLLs mapped from their files (M11, D1064): the DLLs of the
  System32 overlay go in copy-on-write, and only the pages the loader
  changes are copied. A process start takes about a third less time.
- Process start and `CreateProcess` in half the time (M11, D1064 to D1070):
  against the build before D1064, `minwine run` of a small program takes
  1.67 ms instead of 3.47 ms, and a child process 1.52 ms instead of
  3.29 ms. Export names lie in one text and are found by the import's hint,
  the system default activation context is compiled at build time, the
  prefix's shared tables are walked only as far as they are used, a complete
  prefix is recognised by one look per directory, and a path spelled as on
  the host is walked in one open, which also makes a file open and close
  nine directories deep three times faster.
- `ReOpenFile` and symbolic links (M11, D833), from native run 48995863837:
  a reopen through the handle with Windows' sharing and error answers;
  `CreateSymbolicLinkW`/`A` make `IO_REPARSE_TAG_SYMLINK` links (marked
  host symlinks) that read back, list, open through and delete as Windows'
  do. minwine's token has no `SeCreateSymbolicLinkPrivilege`, so links need
  `SYMBOLIC_LINK_FLAG_ALLOW_UNPRIVILEGED_CREATE` and developer mode
  (`AllowDevelopmentWithoutDevLicense`) on, as for a standard Windows user.
- Processor records, process lists and performance counts (M11, D832), as
  native run 48995863837 shows them: `GetLogicalProcessorInformation` over
  the Ex records, `FlushProcessWriteBuffers` (host `membarrier`), toolhelp
  process and thread snapshots (`Process32First/Next[W]`,
  `Thread32First/Next`) over `SystemProcessInformation` (idle, System and
  the prefix's processes; other processes' threads not listed),
  `K32GetPerformanceInfo` and a new psapi.dll, the NUMA processor
  functions, `K32EnumProcessModulesEx`, `K32GetModuleFileNameExA`,
  `GetProcessHandleCount`, the package functions (no package), and
  kernel32's own `Reg*` entries.
- Version resources of files of any size (M11, D834):
  `GetFileVersionInfo*` and its size functions read only an image's
  headers and the raw data of its resource section, as Windows maps the
  file as a data file, so images past 256 MiB and files with overlays past
  4 GiB answer their version (a target program's 368 MiB exe); a file with
  no resource directory is `ERROR_RESOURCE_TYPE_NOT_FOUND`. Observed in
  native run 48995863837.
- wininet's HTTP client and five more winhttp functions (M11, D835), for
  a target program Part I, a target program and a target program:
  `InternetOpen`, `InternetConnect`, `HttpOpenRequest`, `HttpSendRequest`,
  `HttpQueryInfo` (A and W), `HttpAddRequestHeadersW`, `InternetReadFile`,
  `InternetSetOptionA/W`, `InternetQueryOptionA`, `InternetCloseHandle`,
  `InternetCreateUrlW` and `InternetTimeToSystemTimeW`, a synchronous
  layer over winhttp's HTTP stack (the same `MinwineHttp` operations,
  plus a per-request redirect policy); `WinHttpAddRequestHeaders`,
  `WinHttpSetOption`, `WinHttpCheckPlatform` and the two proxy queries (no
  proxy). Asynchronous wininet, FTP, certificate-ignoring flags and body
  decoding are not implemented. Not observed natively.
- Thread description results (M11, D836): `SetThreadDescription` and
  `GetThreadDescription` return `HRESULT_FROM_NT` of their status, success
  included (`0x10000000`, not `S_OK`). a target program Part I asserts the
  result nonzero when it creates a thread. Inferred from the game and the
  SDK's definition, not observed natively; Wine agrees.
- Locale numbers, currencies and geo data (M11, D838), from native run
  48995863837, for en-US and the invariant locale: `GetNumberFormat*`,
  `GetCurrencyFormat*`, `GetDateFormatEx`, `GetTimeFormatEx` (and the
  invariant locale's date and time pictures in the W functions),
  `EnumSystemLocalesEx`, `CompareStringEx`, `ResolveLocaleName`,
  `GetUserGeoID`, `GetUserDefaultGeoName`, `GetGeoInfoW`/`Ex`. Other
  locales are `ERROR_INVALID_PARAMETER`.
- `NtAllocateVirtualMemoryEx` (syscall 173), `VirtualAlloc2` and
  `VirtualAlloc2FromApp` (M11, D838): address requirements, a NUMA node,
  zero attribute flags, with the run's errors; placeholders are
  `ERROR_NOT_SUPPORTED`.
- Hard links (M11, D839): `CreateHardLinkW`/`A` over
  `FileLinkInformation` and host hard links. Not observed natively; the
  golden is Wine's.
- Security descriptors of files and keys (M11, D844):
  `NtQuerySecurityObject`/`NtSetSecurityObject` (syscalls 174, 175),
  `GetNamedSecurityInfoW`/`A`, `GetSecurityInfo`, `SetNamedSecurityInfoW`/`A`,
  `SetSecurityInfo` and `SetEntriesInAclW`/`A`. A file's descriptor is an
  xattr of its host inode, inherited down by Learn's ACE inheritance rules
  where none is stored; a filesystem without user xattrs is
  `ERROR_NOT_SUPPORTED`. A descriptor the filesystem refuses as too large
  for an xattr (`ENOSPC`, `E2BIG`) is kept in
  `<prefix>/security-descriptors/` by its SHA-256, with a reference in the
  xattr (D937). Records only, no access checks (D89). Not observed
  natively; the case is self-checking, as Wine differs.
- `minwine run` waits for every guest process of the run and exits with
  the first one's code or signal (M11, D841), through a supervisor that
  is a child subreaper.
- The Steam bridge forwards SteamUtils010's `GetSteamUILanguage` and
  SteamUser021's `GetAuthSessionTicket` (M11, D842).
- The Steam bridge carries SteamRemoteStorage016 (Steam Cloud),
  SteamMatchMaking009, SteamMatchMakingServers002 and SteamNetworking006,
  every method, with their callback layouts. The server browser's response objects are the game's:
  the client calls host objects, whose calls run on the game's objects on
  the thread that next asks for a callback (M11, D915).
- Hogwarts Legacy's Steam set (M11, D1028):
  - The bridge carries SteamUtils011, SteamClient015 and
    STEAMAPPS_INTERFACE_VERSION006.
  - SteamUser017's encrypted app ticket comes from the user's own Linux
    client.
  - The `steam.exe` helper writes `SteamPath` and `SteamExe` while the
    client runs.
  - The game passes `SteamAPI_Init` and gets its ticket and DLC data. It
    then faults in its own code after shutting down its Steam pipe.
- The Steam bridge carries Steamworks v165's STEAMAPPS_INTERFACE_VERSION009,
  SteamFriends018 (with the overlay calls and rich presence, but no
  invites or messages), STEAMUSERSTATS_INTERFACE_VERSION013 and
  SteamMatchMakingServers003, and SteamUtils007's `GetIPCountry`. The
  Witcher 3 plays its intro under `--steam` (M11, D1036).
- The Steam bridge carries SteamInput007, and SteamInput006 and 007 forward
  `SetDualSenseTriggerEffect`. Steam Input's callbacks (2801 to 2804) are
  converted to the Windows layout. `cargo xtask steam-check --bridge` asks
  the running client for every described interface through the bridge
  itself (M11, D1039).
- The Steam bridge forwards every method of SteamUser, SteamUtils,
  SteamApps, SteamFriends and SteamClient that needs no conversion and no
  choice of the user's, in every version it carries, with 35 more callback
  layouts. Voice, text input, invites and the calls that write to the
  account still wait. `bool`, 8-bit and 16-bit arguments reach the client
  with their own width (M11, D1040).
- `ISteamUtils::GetAPICallResult` gives a game its call results in the
  Windows layout, as `Steam_GetAPICallResult` does, in every SteamUtils
  version the bridge carries (M11, D1041).
- The Steam bridge passes `float` and `double` arguments: a game's float stats
  and average rates reach Steam (`SetStat`, `UpdateAvgRateStat`) in every
  ISteamUserStats version it carries (M11, D1042).
- The Steam bridge converts file paths both ways: a game's names reach Steam as
  the host files they name (a file's signature or details, an action manifest,
  a workshop download), and Steam's paths reach the game as DOS paths in the
  form of its own module names (the install folder, the user data folder,
  button pictures, changed cloud files) (M11, D1043).
- Steam Input's action events reach the game: the function given to
  `EnableActionEventCallbacks` runs from `RunFrame`, on the calling thread, in
  every SteamInput version the bridge carries (M11, D1044).
- Leaderboard entries reach a game: `GetDownloadedLeaderboardEntry` works in
  every ISteamUserStats version the bridge carries, and the results of all of
  that interface's calls arrive in the Windows layout. A stick's or trigger's
  data (`GetAnalogActionData`) no longer overwrites the three bytes behind it
  (M11, D1045).
- Games reach Steam's social and account features through the bridge: invites,
  chat rooms, friend messages, rich presence, voice, advertised servers,
  leaderboards, DLC installs, text input and the controller binding panel, in
  every interface version it carries. Each method that reaches other people is
  named once in the log, without what was sent (M11, D1046).
- The Steam bridge carries the small interfaces: screenshots for the user's
  Steam library, game recording's timeline, Steam's music player, parental
  settings, broadcasts and videos, the app list and the music remote. For the
  last two Steam itself answers "nothing" and "no" (M11, D1047).
- The Steam bridge carries ISteamHTTP, Steam's HTTP client for games, versions
  002 and 003, with streamed answers and cookies: the user's Steam client makes the
  requests (M11, D1048).
- Games can use the Steam Workshop through the bridge: ISteamUGC 010, 015, 016, 020
  and 021, with queries, subscriptions, downloads, installed items' folders and
  playtime. A game built with an older Steam SDK gets each call result in its own
  size (M11, D1049).
- The Steam bridge carries ISteamInventory V002 and V003: a game reads, grants, uses
  up, exchanges and trades the user's Steam items and starts purchases as on Windows
  (M11, D1050).
- The Steam bridge refuses no call for what it does. A game can publish, change and
  delete Workshop items, vote, keep favourites, clear achievements and stats, change
  the beta branch, mark the installed files corrupt and rename the user, as on
  Windows. What stays out is deprecated by Valve or would break the bridge itself
  (M11, D1051).
- The Steam bridge carries ISteamNetworkingUtils 004: ping locations, relay status,
  timestamps, addresses and identities as text, and the networking options with a
  game's own callback functions and debug output (M11, D1052).
- The Steam bridge carries ISteamNetworkingSockets 011, 012 and 013,
  ISteamNetworkingMessages 002 and fake UDP ports: listen sockets, connections by
  address and by Steam ID, lanes, poll groups and relayed traffic, with the client's
  own messages and no copy of what is received. A game's own signaling for a
  peer-to-peer connection is not carried (M11, D1053).
- The Steam bridge carries game servers: ISteamGameServer 012, 014 and 015 and
  ISteamGameServerStats 001, with every method forwarded, a secure server and the
  public server list included. A server has its own pipe beside the game's, and may
  start and stop for as long as the game runs (M11, D1054).
- The Steam bridge carries ISteamHTMLSurface 004 and 005: the browser of the user's
  Steam client drawn into a game's own textures, with keyboard and mouse, script
  dialogs, cookies and file choices (M11, D1057).
- The Steam bridge carries ISteamParties 002, ISteamRemotePlay 001 to 004,
  ISteamGameSearch 001 (which does nothing in the Steam client itself) and the server
  browser's question for friends on a server: beacons and joining a party, Remote Play
  sessions, invites, their input and mouse cursors (M11, D1058).
- Steam for 32-bit games (M11, D1180, D1181, D1183): under `--steam`, a 32-bit game's
  `steam_api.dll` reaches the user's Steam client through a 32-bit `steamclient.dll`,
  with everything the 64-bit bridge forwards.
- Steam interfaces of old games (M11, D1182): 192 interface versions, back to
  SteamClient006 of 2007, in both widths.
- The display driver identity (M11, D845 to D849): each AMD card, and
  each NVIDIA card under NVIDIA's own driver, has an in-memory, read-only
  display class key (`Control\Class\{4d36e968-...}\NNNN`) with its name,
  PCI ids, location, memory size and driver version: Adrenalin 26.11.2
  (`32.0.32029.2010`, chosen, D846) for AMD, the host driver's version in
  its Windows forms for NVIDIA (D847), overridable under
  `HKLM\SOFTWARE\minwine\DisplayDriver\VEN_xxxx`. `atiadlxx.dll` gives
  AMD GPU Services 6.1 its adapters, memory and versions (ASIC, Overdrive
  and display functions answer `ADL_ERR_NOT_SUPPORTED`); `nvapi64.dll`
  is DXVK-NVAPI's (below). Each DLL is in `System32` only when its vendor's card
  is present. gdi32's `D3DKMTEnumAdapters`, `D3DKMTEnumAdapters2` and
  `D3DKMTQueryAdapterInfo` list the same cards in LUID order and answer ten
  query types (address, type, driver model and versions, PCI ids, segment
  sizes; D849). Not observed natively (no AMD or NVIDIA Windows runner); the
  cases are self-checking. Where `nvapi64.dll` is present the guest
  environment holds `DXVK_ENABLE_NVAPI=1`, so DXVK reports an NVIDIA card
  as NVIDIA (D856).
- NVIDIA's NVAPI through DXVK-NVAPI 0.9.3 (M11, D1080): its unmodified
  `nvapi64.dll` over DXVK and vkd3d-proton, in `System32` only with an NVIDIA
  card under NVIDIA's own driver (D848). Tried on an AMD card with
  DXVK-NVAPI's test overrides (case `m11_nvapi_d3d`: a Direct3D 11 and a
  Direct3D 12 device, a ray-tracing build, clean exits); not yet on an NVIDIA
  card. Its own unit tests pass under minwine (`cargo xtask nvapi-check`).
- DLSS on NVIDIA cards (M11, D1269): each run links the host driver's
  `_nvngx.dll` and `nvngx.dll` into the prefix's `System32`, beside
  DXVK-NVAPI's `nvofapi64.dll` (optical flow), with the `NGXCore` registry key
  NVIDIA's loaders read. `D3DKMTQueryAdapterInfo` says hardware scheduling is on
  for an NVIDIA card. All of it only under NVIDIA's own driver;
  `MINWINE_DLSS=0` hides it for a run. Not tested by minwine on NVIDIA
  hardware: one contributor reports DLSS working on theirs. Cases
  `m11_gpu_driver` and `m11_gpu_driver_dlss_off`, with invented cards.
- kernel32's export table as Windows' (M11, D860), from native run
  49113584341: each name it shares with Windows' kernel32 is code where
  Windows' is code (an entry jumping to kernelbase's or ntdll's function,
  generated from `exports.def`) and a forwarder where Windows' forwards,
  with Windows' `NTDLL.` targets; API-set forwarders go to kernelbase.
  `GetProcessMitigationPolicy` (D861) answers Windows' defaults for a
  default process; minwine enforces no mitigation.
- AMD's D3D12 driver for AMD GPU Services (M11, D857): on an AMD card,
  gdi32's `D3DKMTQueryAdapterInfo` answers `KMTQAITYPE_UMDRIVERNAME` for
  D3D12 with `System32\amdxc64.dll`, and that DLL (present only with an
  AMD card) exports `AmdExtD3DCreateInterface`, which offers no extension
  (`E_NOINTERFACE`). AGS 6.1's `agsDriverExtensionsDX12_CreateDevice` then
  creates a plain D3D12 device with no AMD extensions;
  `agsDriverExtensionsDX12_CreateFromDevice` still reports no driver.
- FSR through AMD's driver provider (M11, D1021, D1022, D1024): `amdxc64.dll`
  answers `IAmdExtFfxApi` and passes `UpdateFfxApiProvider` to AMD's FSR 4
  provider `System32\amdxcffx64.dll`, and asks the D3D12 device for
  `IAmdExtAntiLagApi`; `vulkan-1.dll` loads `amdxc64.dll` when a device is
  created on an AMD GPU, so the FidelityFX API loader finds it.
  `D3DKMTQueryAdapterInfo(KMTQAITYPE_UMDRIVERPRIVATE)` answers AMD's
  record with the card's GPU family and revision from amdgpu (0x98/0x51 on
  an RX 9070 XT). `minwine fsr4 install` downloads the pinned 4.1.1 xz
  file through minwine's HTTP client, checks its SHA-256, unpacks it with
  lzma-rs and checks the DLL's SHA-256 (D1024); `--from FILE` installs a
  local copy under the same DLL hash. Under `--steam` on an AMD host,
  a run without it installs the copy in the user's own Proton
  Experimental or Hotfix, under that hash too (D1056). Each run links it into the
  prefix's `System32`, shown only on an AMD host;
  `MINWINE_FSR_UPGRADE=0` hides it for a run. `cargo xtask
  package` and the compatibility tool refuse to stage the DLL.
- a target program's main exe loads (M11, D858): `wtsapi32.dll` registers
  windows for session notifications (TRUE; no `WM_WTSSESSION_CHANGE` is
  ever sent, since the session never changes) and `uiautomationcore.dll`
  answers as Windows does with no UI Automation client
  (`UiaClientsAreListening` FALSE, the raise calls S_OK; no host provider
  objects, E_NOTIMPL). `mfplat.dll`, `mf.dll` and `mfreadwrite.dll` are
  absent DLLs (D735).
- mfc140u's missing KERNEL32 imports (M11, D862): the win.ini profile
  functions (`GetProfileInt`, `GetProfileString`, `GetProfileSection`,
  `WriteProfileString`, `WriteProfileSection`) over the private-profile
  ones; local and global atom tables (`AddAtom`, `FindAtom`, `DeleteAtom`,
  `GetAtomName` and their `Global` forms), the global one shared with
  window property names (D378) and kept per process; and
  `GetThreadLocale`/`SetThreadLocale` over the TEB's `CurrentLocale`
  (0x409, en-US only).
- mfc140u's missing CRT imports (M11, D865): `_recalloc`, `_expand` (in
  place only), `_resetstkoflw`, the wide string functions (`wcsspn`,
  `wcscspn`, `wcspbrk`, `_wcsrev`, `_wcsicoll`, `_wcslwr_s`, `_wcsupr_s`,
  `wmemcpy_s`), `fgetws`, `fputws`, `clearerr_s`, `_itow_s`, `_ltow_s`,
  `_ultow_s`, `_wtol`, `_wmakepath_s`, and the `_mbs` functions mfc140u
  calls by characters of the ANSI code page (`_mbsspn`, `_mbscspn`,
  `_mbspbrk`, `_mbsrchr`, `_mbsstr`, `_mbscmp`, `_mbsicmp`, `_mbscoll`,
  `_mbsicoll`, `_mbsrev`, `_mbslwr_s`, `_mbsupr_s`, `_mbsinc`,
  `_ismbcspace`). Case changes cover single-byte characters; collation is
  the C locale's.
- `_putenv_s` (M11, D883), the narrow `_wputenv_s`: both set, replace and
  remove (empty value) a variable in both CRT tables and the OS block
  (D211); a NULL name or value is `EINVAL`.
- The OS-mode on-exit twins (M11, D886) Cyberpunk 2077 imports:
  `_o__initialize_onexit_table` (an alias) and
  `_o__register_onexit_function`, whose failed table growth sets the OS
  `errno` instead of the application's (D154).
- 136 more OS-mode CRT twins (M11, D887): 13 aliases of functions that
  touch no CRT state (`_o_free`, `_o_memset`, `_o_wcscpy`, ...) and 123
  adapters over the plain function's code for the integer conversions,
  the bounded string copies, `_strdup`, sorting and searching, path
  splitting, pure time, heap queries, the invalid-parameter entries, thread
  start, descriptors, wide file names and the calls on a `FILE`. Each
  reports its errors in the OS CRT state: the OS `errno` and `_doserrno`
  and the OS invalid-parameter handler, never the application's (D154).
  The wide ctype functions, the case-insensitive compares and the
  floating-point conversions, which read the OS state's own locale, have
  no twin yet.
- 22 OS-mode CRT twins over the state both CRT states share (M11, D888,
  native run 49624938243): `argv`, `__argc`, `__wargv`, `_acmdln` and the
  narrow WinMain command line (the same pointers; `_o__configure_wide_argv`
  replaces the table the application sees), `_commode`, the app type, the
  heap handle, `_umask`, the stream table (`_o___acrt_iob_func`, `_o_puts`,
  `_o_putchar`, `_o_getchar`, `_o_fflush`, `_o__flushall`, `_o_fclose`,
  `_o__fcloseall`) and the exit paths (`_o_exit` and `_o__cexit` run the
  application's `atexit` functions and flush its streams, `_o__exit` runs
  neither, `_o__crt_atexit` registers into the table `exit` runs). Errors go
  to the OS `errno` and invalid-parameter handler (D154).
  `_o__configure_narrow_argv` waits for the OS locale.
- 38 OS-mode CRT twins over the OS CRT state's own copies (M11, D888,
  native run 49624938243): its new mode and handler (`_o__set_new_mode`,
  `_o__set_new_handler`, `_o__callnewh`, and the heap family from
  `_o_malloc` to `_o__aligned_offset_recalloc`, which retry under them
  only), the `rand` seed, the `strtok` and `wcstok` positions, the
  `_gmtime64`, `asctime` and `_wasctime` buffers, the terminate handler
  (`_o_set_terminate`, `_o__get_terminate`, `_o_terminate`), a signal
  table at the defaults (`_o_abort`, `_o_raise`, `_o__seh_filter_exe` run
  no handler the application set) and `_fmode`, starting `_O_TEXT`
  (`_o___p__fmode`, `_o__get_fmode`, `_o__set_fmode`, and the opens
  `_o__wfopen`, `_o__wfopen_s`, `_o__wfsopen`, `_o__wfreopen`,
  `_o__wsopen_s`, `_o__open_osfhandle`, `_o__fdopen`). `_o_strerror`
  returns the plain function's constant text. `_o__set_abort_behavior` and
  the narrow-name opens are still missing.
- 28 OS-mode CRT twins over the OS CRT state's own environment tables and
  time zone (M11, D888, native runs 49624938243 and 47080069744). The OS
  narrow table is a copy of the environment at startup and the OS wide one
  is made from the process environment on first use; `_o__putenv`,
  `_o__wputenv` and their `_s` forms change them and the process
  environment, never the application's tables, which never reach them
  either (`_o_getenv`, `_o__wgetenv`, their `_s` and `_dupenv_s` forms,
  `_o___p__environ`, `_o___p__wenviron` and the initializers; the initial
  table is one for both). The OS zone (`_o__tzset`, `_o___timezone`,
  `_o___daylight`, `_o___dstbias`, `_o___tzname`, the `_o__get_*` forms,
  `_o__localtime64`, `_o__localtime64_s`, `_o__mktime64`) starts with the
  application's defaults and reads `TZ` from the OS table. `_o_strftime`
  reads the OS locale too (D890).
- 59 OS-mode CRT twins over the OS CRT state's own locale (M11, D888,
  D889, native run 49624938243): `_o_setlocale` sets and queries a copy
  that starts "C" and that the application's `setlocale` never reaches
  (nor the twin the application's), with the same names accepted;
  `_o_localeconv`, `_o____lc_codepage_func`, `_o____lc_locale_name_func`,
  `_o____mb_cur_max_func` and `_o___pctype_func` read it, and so do the
  narrow and wide class and case twins (`_o_isalpha` and the others,
  `_o__isctype`, `_o_tolower`, `_o_toupper`, `_o__strlwr`, `_o__strupr`,
  the twelve `_o_isw*`, `_o_towlower`, `_o_towupper`, `_o__wcsupr`,
  `_o__wcslwr_s`, `_o__wcsupr_s`), the compares (`_o__stricmp`,
  `_o__strnicmp`, `_o__wcsicmp`, `_o__wcsnicmp`, `_o__wcsicoll`,
  `_o_wcscoll`), the floating conversions (`_o_strtod`, `_o_strtof`,
  `_o_atof`, `_o_wcstod`, `_o__wtof`) and the multibyte conversions over
  the locale code page (`_o_mbtowc`, `_o_wctomb`, `_o_mbstowcs(_s)`,
  `_o_wcstombs(_s)`, `_o_wcrtomb`, `_o_wcsrtombs`). `_o_strcoll` is a twin
  instead of an alias. `towlower` and `towupper` map only A to Z in the
  "C" locale, as Windows does (D889). `_o__configthreadlocale` is still
  missing (r1 does not show whether the OS state has a per-thread mode).
- The rest of the M11 OS-mode CRT twins whose state native run 49624938243
  settles (D888, D890): 59 new twins and seven aliases made twins. The
  OS state has its own multibyte code page (`_setmbcp` and `_getmbcp` are
  exported now, both states start single-byte), read by `_o__ismbblead`
  and fifteen `_o__mbs*` twins; `_o_mbrtowc`, `_o_mbrlen` and
  `_o_mbsrtowcs` share the plain functions' internal `mbstate_t`, as
  Windows does, and convert in the OS locale. The fourteen
  `_o___stdio_common_v*printf*` and four `_o___stdio_common_v*scanf`
  twins, the wide stream twins (`_o_fputwc`, `_o_putwc`, `_o_fputws`,
  `_o_getwc`, `_o_fgetwc`, `_o_fgetws`, `_o_ungetwc`), the narrow-name
  file calls and opens (`_o_fopen`, `_o_fopen_s`, `_o__fsopen`,
  `_o_freopen`, `_o_freopen_s`, `_o__sopen_s`, `_o__access`, `_o__chmod`,
  `_o__mkdir`, `_o_remove`, `_o__unlink`, `_o__stat64`, `_o__fullpath`,
  `_o__findfirst64i32`, `_o__findnext64i32`, `_o__utime64`,
  `_o__mktemp_s`), `_o_strftime`, `_o_wcsftime` and
  `_o__configure_narrow_argv` read the OS locale, `_fmode` and time zone;
  a refused `%n` goes to the OS handler, and `_set_printf_count_output` is
  shared. `_o__set_abort_behavior`, `_o__endthread` and
  `_o__configthreadlocale` are still missing.
- The last three M11 OS-mode twins, from native run 49664228817 (D891):
  `_o__set_abort_behavior` (an alias: both states set one abort
  behaviour), `_o__endthread` and `_o__endthreadex` (they end the thread
  and close no handle; `_o__endthreadex` was an alias) and
  `_o__configthreadlocale` (the OS state's own per-thread locale mode,
  under which `_o_setlocale` changes only the thread's OS locale). Two
  plain fixes: `_endthreadex` closes a `_beginthread` thread's handle, and
  buffered streams reach their files at ucrtbase's detach after `_exit`,
  `_Exit`, `quick_exit` and `_o__exit` too, as after `ExitProcess`.
- The last 17 M11 OS-mode twins, from native run 49779783655 (D897):
  ucrtbase now exports all 1029 `_o_` names. The `tmpnam_s` and
  `_wtmpnam_s` twins share the plain functions' name counter (one per
  width, from 0). `_Getdays`, `_Getmonths`, `_Gettnames`, `_Strftime` and
  their wide forms are new, plain and twin, with `_Gettnames`' block laid
  out as Windows lays it out. `__std_type_info_name` is new in ucrtbase and
  vcruntime140, over a new name undecorator. The `mbrtoc16` and `mbrtoc32`
  twins share the plain functions' internal state. `_mbbtombc` and
  `_mbctombb` (and their `_l` forms and twins) use code page 932's tables.
  Plain fixes: the double-byte `_ismbc*` classes on code page 932,
  `_mbsnccnt` at a lead byte, `_mbsbtype` on page 0, the 936 and 949 trail
  bytes, the 1361 lead bytes, code page 1252's `_SBLOW` bytes, and
  `_stat32i64`'s `EINVAL` past 2038.
- Slice 3 group 5 of the M11 OS twins (D896): the mbcs family, 175
  ucrtbase functions that were missing and their 173 `_o_` twins. They cover
  the `_ismbb*` and `_ismbc*` classes, `_ismbslead`/`_ismbstrail`,
  `_mbbtype`/`_mbsbtype`, `_mbclen`, `_mbccpy(_s)`, the code page 932
  conversions (`_mbcjistojms`, `_mbcjmstojis`, `_mbctohira`, `_mbctokata`)
  and ranges (`_ismbchira`, `_ismbcl0` to `_ismbcl2`, ...),
  `__p__mbctype`/`__p__mbcasemap` (per state, rebuilt at `_setmbcp`), the
  `_mbs*` lengths, counts, steps, bounded compares, fills, copies and
  concatenations, `_mbstok(_s)` and `_mbsdup`, and the `_l` form of each.
  Each reads the passed `_locale_t`'s code page, else the calling state's
  `_setmbcp` page; `_mbstok` keeps a position per state. `_mbbtombc` and
  `_mbctombb` stay absent until a native run gives code page 932's tables.
- Slice 3 group 4 of the M11 OS twins (D895): the 66 `_l` locale variants
  ucrtbase lacked and their 66 `_o_` twins. Each runs its plain function's
  code with the `_locale_t` from `_create_locale`, or with the calling
  state's locale when it is NULL. The class and case functions
  (`_isctype_l`, `_tolower_l`, `_towupper_l`, `_strlwr_l`, `_wcsupr_s_l`,
  ...), the multibyte conversions (`_mbtowc_l`, `_wcstombs_s_l`, ...),
  `_wcsxfrm_l` and `_strftime_l`/`_wcsftime_l` read the passed locale. The
  number conversions, compares and collations read none, as their plain
  functions read none. The twins with NULL follow the OS locale.
- Slice 3 group 3 of the M11 OS twins (D894): 100 ucrtbase functions that
  were missing and 98 `_o_` twins. They cover the `_nolock` stream calls,
  `fread_s`, `_getw`/`_putw`, `gets`, `gets_s`, `_getws`, `_getws_s`,
  `_fgetchar`, `getwchar`, `putwchar`, `_putws`; `_strerror`, `_wcserror`
  and their forms; `_stricoll`, `_strncoll`, `_strnicoll` and the wide
  forms; the `_strset`/`_wcsset` families' `_s` forms, `_strlwr_s`,
  `_strupr_s`, `_wcslwr`, `_swab`, `memcpy_s`, `wmemmove_s`; `_ecvt`,
  `_fcvt`, `_gcvt` and their `_s` forms (Learn's examples); `_atodbl`,
  `_atoflt`, `_atoldbl`, `wcstof`, `_wtoll` and the `_ltoa_s`/`_ltow`
  integer forms; `btowc`, `wctob`, `mblen`, `mbrtoc16`, `mbrtoc32` and the
  restartable `_s` conversions; `_wsetlocale`; `_lfind`, `_lsearch` and
  their `_s` forms, `bsearch_s`; `_get_pgmptr`, `_get_wpgmptr` and the
  `__p__` startup pointers; `_sleep`, `_seterrormode`; and
  `__std_exception_copy`/`_destroy`, now shared with vcruntime140. Eleven
  twins are aliases; the strerror and `_ecvt`/`_fcvt` twins use the OS
  state's own buffers, the locale ones the OS locale, and the stream ones
  the one stream table. `mbrtoc16` and `mbrtoc32` have no twin yet, and
  `__std_type_info_name` is still missing.
- Slice 3 group 2 of the M11 OS twins (D893): 85 ucrtbase functions of the
  file, directory and time families that were missing, and 83 `_o_` twins.
  They cover the 32-bit time forms (`_gmtime32`, `_localtime32`,
  `_mktime32`, `_mkgmtime32`, `_ctime32_s`, `_wctime*`, `_ftime32`,
  `_timespec32_get`) ending at January 18, 2038, `_strdate`/`_strtime` and
  their forms, `_getsystime` and `_setsystime` (refused with
  `ERROR_PRIVILEGE_NOT_HELD`), `_tell`, `_eof`, `_filelength`, the
  `_stat32`/`_fstat32` forms, the 14 `_findfirst*`/`_findnext*` forms,
  `_sopen`, `_wcreat`, `_umask_s`, `_access_s`, `_chdir`, `_chdrive`,
  `_getdcwd`, `_getdrives`, `_getdiskfree`, `_rmdir`, `_mktemp`,
  `_makepath`, `_searchenv`, `_wfdopen`, `_wfreopen_s`, `tmpfile_s`,
  `_rmtmp`, `tmpnam_s`, `_wperror` and `_wcreate_locale`. The twin of
  `_getdrives` is an alias. The other twins report in the OS state; the
  narrow-name ones read the OS locale, the time-zone ones the OS zone, the
  open ones the OS `_fmode` and `_searchenv` the OS environment.
- Slice 3 group 1 of the M11 OS twins (D892): 22 ucrtbase functions that
  were missing and their `_o_` twins. They are `rename`, `_stat64i32`,
  `_stat32i64`, `_fstat64i32`, `_wtoi64`, `_heapchk`, `_ftime64`,
  `_getcwd`, `_creat`, `_create_locale`, `_free_locale`, `_strtod_l`,
  `_strtof_l`, `_strtol_l`, `_chsize`, `_wsopen_dispatch`, `_wgetdcwd`,
  `__std_type_info_destroy_list`, `_purecall`, `_itow`, `_mbstrlen` and
  `_memicmp`. A `_locale_t` carries the public locale data that the SDK's
  inline ctype functions read. The twins of `_heapchk`, `_free_locale` and
  `__std_type_info_destroy_list` are aliases. The other twins report in
  the OS state, and the narrow-name ones and `_mbstrlen` read the OS
  locale.
- `imagehlp.dll` (M11, D884), a guest DLL with the attribute certificate
  table functions: `ImageEnumerateCertificates` (count and indices per
  type filter), `ImageGetCertificateHeader` and `ImageGetCertificateData`
  (the entry's bytes, with the `ERROR_INSUFFICIENT_BUFFER` size protocol),
  with the errors Windows gave in native runs 48995863837 and 49113584341
  (a table that does not end the file is `ERROR_BAD_EXE_FORMAT`). The rest
  of imagehlp is absent.
- `msi.dll` (M11, installer slice 3c, D921, D923, D924), a guest DLL with
  the read-only database API over `MinwineMsi`: `MsiOpenDatabase`
  (`MSIDBOPEN_READONLY`; write modes `ERROR_CALL_NOT_IMPLEMENTED`), views
  (`MsiDatabaseOpenView`, `MsiViewExecute` with `?` markers,
  `MsiViewFetch`, `MsiViewClose`, `MsiViewGetColumnInfo`) over Microsoft's
  documented SELECT form, parsed by `sqlparser` and run on the host (joins,
  WHERE, DISTINCT, ORDER BY), records (integers, strings with the
  `ERROR_MORE_DATA` protocol, streams read in parts), primary keys and
  summary information, W and A. Self-checking case `m11_msi_database` on
  a package `cargo test -p msi-package fixtures` builds.
- The Windows Installer install (M11, installer slice 3d, D925, D926,
  D927): `msi-install` runs the execute sequence's standard actions as a
  script with rollback, in the calling process; msi.dll exports
  `MsiInstallProduct`, `MsiConfigureProduct(Ex)`, `MsiSetInternalUI`,
  `MsiEnableLog`, `MsiQueryProductState`, `MsiGetProductInfo`,
  `MsiEnumProducts` and `MsiEnumRelatedProducts`, W and A; minwine's
  `msiexec.exe` takes `/i`, `/x`, the UI and log options and properties.
  Per-machine registration in the layout native run 49606840429 shows.
  Self-checking case `m11_msi_install`, with `msiexec /i ... /quiet`. No UI,
  per-user installs, patches or custom-action DLLs.
- The MSI engine's exit (M11, installer slice 3e, D929): the Visual C++
  runtime's `vc_runtimeMinimum_x64.msi` installs, repeats and uninstalls
  under `msiexec /quiet` (`NOVSUI=1`, as its bundle passes; the uninstall
  needs `IGNOREDEPENDENCIES=ALL` while DLL custom actions do not run).
  Hand run with 84 checks, `docs/m11-evidence/msi-engine/`. Under the
  System32 overlay, writes to `C:\Windows\System32` go to the prefix's own
  System32 (D928). Registry seed level 16: the system environment's
  `PROCESSOR_ARCHITECTURE`.
- DLL custom actions (M11, installer slice 4a, D930, D931): types 1 and 17
  run in the installing process with a session handle (`MsiGetProperty`,
  `MsiSetProperty`, `MsiGetMode`, `MsiGetLanguage`, `MsiGetActiveDatabase`,
  `MsiProcessMessage`, `MsiFormatRecord`, `MsiEvaluateCondition`), and
  their return codes map as documented. msi.dll exports every function at
  Windows' ordinal (run 49670324904). Self-checking case
  `m11_msi_custom_action`, on our own 64-bit DLL. A DLL of the other width
  than the installing process runs in the `msiexec.exe` of its own (D1151), as
  the Visual C++ package's 32-bit WixDependencyCheck does. Case
  `m11_msi_custom_action_dll32`.
- EXE custom actions (M11, installer slice 4b, D932): types 2, 18, 34 and 50
  run as child processes through `CreateProcessW`. A nonzero exit code fails
  the install unless Continue is set. Types 2, 18 and 50 run in System32, as on
  Windows (D933). Async actions are waited for when their sequence ends, with
  their exit codes ignored (D933). Async with Continue is not waited for. Case
  `m11_msi_custom_action` runs our own 64-bit EXE through types 2, 34 and 50.
  Type 18 is covered by unit tests only.
- In-script custom actions (M11, installer slice 4c, D934, D935): deferred,
  rollback and commit actions of the DLL and EXE types are queued in the
  install script with the `CustomActionData` and command line of their
  scheduling. Deferred ones run in script order in `InstallFinalize`.
  Rollback ones run in reverse order when the script, or a commit action,
  fails. Commit ones run after the script succeeds. Their session gives
  only `CustomActionData`, `ProductCode` (not to commit actions) and
  `UserSID`, and `MsiGetMode` answers SCHEDULED, ROLLBACK or COMMIT;
  `MsiSetProperty` fails there. `ERROR_NO_MORE_ITEMS` ends the script, and
  an asynchronous deferred EXE is waited for when it ends. `UserSID` is a
  system property in every session. Native run 49816191734 settled what
  Learn does not say, and run 49822832112 passes all 52 checks of case
  `m11_msi_custom_action`, which checks the same under minwine.
- `icacls.exe` (M11, D951): minwine's own, in System32 (`guest-dlls/icacls`,
  its logic in `crates/acl-text`): the display, `/grant[:r]`, `/deny`,
  `/remove[:g|:d]`, `/inheritance:e|d|r`, `/setintegritylevel`, `/setowner`,
  `/findsid`, `/verify`, `/reset`, `/save`, `/restore` with `/substitute`,
  wildcards, `/t`, `/c`, `/q`, with the texts and exit codes of native run
  50122810967. advapi32 adds `LookupAccountSidW`, `LookupAccountNameW`,
  `ConvertSidToStringSidW`, `ConvertStringSidToSidW` and
  `ConvertSecurityDescriptorToStringSecurityDescriptorW`; files keep a
  mandatory label (`LABEL_SECURITY_INFORMATION`). The PlayStation PC SDK
  runtime's `SetWritePermissions` returns 0. Self-checking case `m11_icacls`;
  `cargo test -p acl-text` replays 271 of the run's cases. `/l` does nothing;
  children with their own descriptor are not updated (D844).
- Raw `syscall` instructions (M11, D953): each guest thread runs with
  Linux Syscall User Dispatch on (Linux 5.11, `minwine doctor`'s optional
  `syscall.user_dispatch`). The allowed region is the host range, so there
  is no selector byte. A guest `syscall` resumes in ntdll's private
  `minwine_raw_syscall`, which runs the `Zw*` export the number names, by
  address order of ntdll's `Zw*` exports as the PlayStation PC SDK's packer
  numbers them. Unknown numbers return `STATUS_INVALID_SYSTEM_SERVICE`.
  `\SystemRoot` resolves to `C:\Windows`, and every prefix has the empty
  system catalog folder `System32\CatRoot\{F750E6C3-...}`. The SDK's
  `CreateAntiTamperCatcache` returns 0, and both SDK MSIs install.
  Self-checking case `m11_raw_syscall`. `MINWINE_RAW_SYSCALLS=0` turns
  dispatch off. Windows' own service numbers are not provided.
- ntdll's system call exports have Windows' stub shape (M11, D1029): each
  `Nt*` export with a `Zw*` alias is a 32-byte stub, `mov r10, rcx;
  mov eax, N`, where `N` is its raw-syscall number (D953), then a jump to
  the Rust function, with `syscall; ret` at +0x12 as on Windows. Programs
  that read the number from the stub (Hogwarts Legacy's Denuvo) get one
  that a raw `syscall` answers. No `syscall` runs on the normal path.
  Self-checking case `m11_syscall_stub`.
- `NtQuerySystemInformation(SystemFirmwareTableInformation)` takes the
  room for the table from the buffer length, not from the caller's
  `TableBufferLength`, which Hogwarts Legacy leaves uninitialized
  (M11, D1030). ucrtbase has `_time32` and `_ctime32`. With D1029, Hogwarts
  Legacy reaches its first-launch menu.
- Keyed events (M11, D978): `NtCreateKeyedEvent`, `NtOpenKeyedEvent`,
  `NtWaitForKeyedEvent` and `NtReleaseKeyedEvent`, with the check order,
  statuses and pairing of native run 50316184658 (Windows 26100). A NULL
  handle is the system keyed event, `\KernelObjects\CritSecOutOfMemoryEvent`,
  one per process. Waits block, time out and honour `Alertable`. Keyed
  events are not inherited by child processes. Self-checking case
  `m11_keyed_event`.
- Image views mapped during start-up (M11, D981), as native runs
  50464881772 and 50465955894 show:
  - `NtMapViewOfSection` with `MEM_DIFFERENT_IMAGE_BASE_OK` returns
    `STATUS_IMAGE_AT_DIFFERENT_BASE` away from the preferred base.
  - Until the main thread enters `RtlUserThreadStart`, the function lookup
    and `RtlPcToFileHeader` find a view `NtMapViewOfSection` mapped, so its
    handlers run.
  - An exception a `DLL_THREAD_ATTACH` TLS callback does not handle ends
    that callback.
  - Self-checking case `m11_mapdll`.
- `\KnownDlls` (M11, D984): `NtOpenDirectoryObject`,
  `NtQueryDirectoryObject`, `NtOpenSymbolicLinkObject`,
  `NtQuerySymbolicLinkObject`, and `NtOpenSection` of `\KnownDlls\<name>`,
  as native run 50474286286 (Windows 26100) shows them. The directory
  holds image sections of the run's DLL names that minwine's System32
  holds (28 of 43; no WOW64 DLLs), and `KnownDllPath` leads to
  `C:\Windows\System32`. Other object directories are not modelled. ntdll
  exports `_snwprintf_s`. Self-checking case `m11_knowndlls`.
- Process parameter blocks (M11, D986): `RtlCreateProcessParametersEx`,
  `RtlCreateProcessParameters`, `RtlDestroyProcessParameters`,
  `RtlNormalizeProcessParams` and `RtlDeNormalizeProcessParams`. A block
  is one process-heap allocation holding the structure, its strings and a
  copy of the environment, with the calling process's values for a NULL
  `DllPath`, `CurrentDirectory` or `Environment`. The defaults and the
  layout are inferred, not observed. Self-checking case `m11_procparams`.
- The PS PC SDK packer's four NT calls (M11, D988 to D991), as native run
  50495258775 (Windows 26100) shows them:
  - `NtReadVirtualMemory` of the current process: the whole range, or
    nothing with `STATUS_PARTIAL_COPY`;
  - `NtGetNextThread`: the current process's live threads in creation
    order, then `STATUS_NO_MORE_ENTRIES`;
  - `NtSetInformationProcess` with `ProcessInstrumentationCallback`: the
    callback then runs at every return from an ntdll `Nt*` stub and from a
    raw `syscall`. Exception dispatch, context restores, APC delivery and
    a new thread's start do not go through it yet. Other classes are not
    implemented;
  - `NtCreateUserProcess`: a child started as `CreateProcess` starts one,
    with a DLL allowed as the image. The DLL's entry is the initial
    thread's start. Unlike Windows, a `version.dll` child does not outlive
    its thread.

  Self-checking case `m11_pspc_ntcalls`.
- Signed messages and WinTrust's provider data (M11, D954), for God of War
  Ragnarök's checks of the PS PC SDK runtime's signature:
  - `CryptVerifyMessageSignature` checks the signer's signature with its
    certificate's key and returns the content in the size protocol and the
    signer's context. It does not check the chain, as on Windows.
  - `CryptDecodeObject` decodes `PKCS_UTC_TIME` and `szOID_RSA_signingTime`.
    Other types are `ERROR_NOT_SUPPORTED`, with a log line.
  - `CertVerifyTimeValidity`, `CryptMemAlloc`, `CryptMemFree`, and
    `CertAddStoreToCollection` with siblings ordered by priority.
  - `WinVerifyTrust`'s `WTD_STATEACTION_VERIFY` keeps a
    `CRYPT_PROVIDER_DATA` with the signer, its chain and its RFC 3161 or
    PKCS #9 timestamp as countersigner 0.
  - `WTHelperProvDataFromStateData`, `WTHelperGetProvSignerFromChain` and
    `WTHelperGetProvCertFromChain` read that block. `psPfns`, `pPDSip` and
    `pChainContext` are NULL.
  - The file is read once, through the program's `hFile` if it gives one, so
    the state is always of the file that was verified (D1362).
  - Self-checking case `m11_crypt_verify_message`.
- Nested signatures and the strong signature policy (M11, D1015, D1012),
  for NVIDIA Streamline's check of its plug-ins in God of War Ragnarök:
  - `WinVerifyTrust` reads `WINTRUST_SIGNATURE_SETTINGS`: the number of
    secondary (`szOID_NESTED_SIGNATURE`) signatures, a specific signature
    by index, and the `szOID_CERT_STRONG_SIGN_OS_1` and
    `szOID_CERT_STRONG_KEY_OS_1` policies. A serialized policy and
    `WSS_VERIFY_SEALING` are not supported.
  - `CryptMsgOpenToDecode` and `CryptMsgUpdate` decode a signed message
    whose type its header gives; streaming and detached messages are not
    supported.
  - `CertOpenStore`'s `CERT_STORE_PROV_PKCS7` holds a signed message's
    certificates.
  - `CryptDecodeObjectEx` decodes `CryptDecodeObject`'s types and
    `CNG_RSA_PUBLIC_KEY_BLOB`, with `CRYPT_DECODE_ALLOC_FLAG`.
  - Entrust.net Certification Authority (2048) is a pinned root, for
    NVIDIA's RFC 3161 timestamps.
  - The five Streamline plug-ins the game ships pass Streamline's checks
    in the host test `streamline_plugins_verify_with_their_nested_nvidia_key`;
    the game itself was not run for this change.
  - `CertGetIssuerCertificateFromStore` finds a certificate's issuer in a
    store, with the signature and time checks; it looks for no CRL. A
    certificate is never its own issuer (D1268).
  - Self-checking case `m11_nested_signature`.
- Authenticode checks of a `WIN_CERTIFICATE` blob (M11, D1027), for
  Hogwarts Legacy's check of `steam_api64.dll`:
  - `CryptQueryObject` takes a PKCS #7 SignedData
    (`CERT_QUERY_CONTENT_FLAG_PKCS7_SIGNED`) as well as a PE's embedded
    signature, from a `CRYPT_DATA_BLOB` as well as a file, with trailing
    padding ignored.
  - `CryptMsgGetParam` answers `CMSG_CONTENT_PARAM` and
    `CMSG_INNER_CONTENT_TYPE_PARAM`.
  - `CryptMsgControl` checks a signer with `CMSG_CTRL_VERIFY_SIGNATURE` and
    `CMSG_CTRL_VERIFY_SIGNATURE_EX`, given a public key, a certificate or a
    chain. Its other control types are not supported.
  - `CryptDecodeObject(Ex)` decodes `SPC_INDIRECT_DATA_OBJID` into a
    `SIP_INDIRECT_DATA`.
  - New: `CertFindExtension` and `CryptHashCertificate2`.
  - Not observed natively. Self-checking case `m11_authenticode_blob`.
  - The game passes the check and loads `steam_api64.dll`; its Steam set
    is D1028.
- tbs.dll over the host's TPM 2.0 (M11, D955): `Tbsi_Context_Create`,
  `Tbsi_GetDeviceInfo`, `Tbsi_Get_TCG_Log`, `Tbsip_Submit_Command` and
  `Tbsip_Context_Close` over minwine's `\Device\TPM`, which opens
  `/dev/tpmrm0` and the firmware's event log.
  - Without a usable host TPM (none, or not open to this user) every call
    that needs it is `TBS_E_TPM_NOT_FOUND`, as on a PC without a TPM. One
    informational log line says so; `minwine doctor`'s optional
    `tpm.device` check names the optional group (usually `tss`).
  - Commands go to the chip as they are; the log's and the response's size
    protocols are Learn's.
  - Self-checking case `m11_tbs_ntdsapi`, which passes with and without a
    TPM.
- ntdsapi.dll's SPN functions (M11, D956): `DsMakeSpnA` as Windows answered
  the recorded cases, `DsGetSpnA` on instance names or the computer's
  NetBIOS or DNS name, `DsFreeSpnArrayA`.
- mfplat.dll and mfreadwrite.dll (M11, D1002, D1005, D1006): MFStartup,
  attribute stores, media types (with IMFAudioMediaType), the DXGI device
  manager, async results and MFInvokeCallback, MFllMulDiv, strides,
  MFCopyImage, samples, memory and DXGI surface buffers, their rules from
  native runs (D1006); MFCreateSourceReaderFromByteStream reads ASF and MP4
  (WMV2, WMA v2, H.264, AAC) through the host's pinned FFmpeg 9.1 (D1004),
  to uncompressed video or PCM, or to Direct3D 11 textures with a D3D
  manager. NieR Replicant's attract movie plays. A program may read a
  stream's media type on one thread while another sets it (D1331), and a
  sample's buffers while another adds and removes them (D1333). The reader's
  callback and D3D manager may be any interface of their objects, not only
  the first. Large pictures are decoded on up to 6 threads (D1660).
- The Media Engine, `mfmediaengine.dll` (M11, D1660), in both widths: `IMFMediaEngine` and
  `IMFMediaEngineEx` play a file or a byte stream, with sound, and copy each picture into a
  Direct3D 11 texture at its time; events, seeking, loops, rates and volume work. 4K at 60
  pictures a second plays without a lost one. No window or visual, no effects, no protected
  content: such a call is `E_NOTIMPL` and logged. Crimson Desert's logos and its menu's
  background show. Cases `m11_media_engine` and `m11_wow64_media_engine`.
- `LoadLibraryExW` with `LOAD_WITH_ALTERED_SEARCH_PATH` (M11, D957): for a
  path, the DLL's static imports are searched in its own directory, in the
  application directory's place, then in System32. God of War Ragnarök's PS
  PC SDK loads its `libcurl.dll` this way, which needs the SDK folder's
  `zlib1.dll`.
- God of War Ragnarök's PS PC SDK start-up gaps (M11, D958): `_sopen_s`
  takes `_SH_SECURE`; `SetupDiClassGuidsFromNameA/W` know Learn's 24
  system-defined setup classes; iphlpapi's `GetIfTable2(Ex)`,
  `GetIfEntry2` and `FreeMibTable` answer for a machine that lists no
  interface (D808's limit); every prefix has its own random
  `HKLM\SOFTWARE\Microsoft\Cryptography\MachineGuid` (seed level 17).
  Self-checking case `m11_pspc_gaps`.
- DPAPI in Windows' layout (M11, D959 to D961), for God of War Ragnarök's
  PS PC SDK, over the new `crates/dpapi`:
  - `CryptProtectData` and `CryptUnprotectData` write and read Windows'
    blob (AES-256, SHA-512) under a master key in
    `%APPDATA%\Microsoft\Protect\<SID>\<GUID>` with its `Preferred` file,
    made once per user and prefix; `CRYPTPROTECT_LOCAL_MACHINE` uses
    `System32\Microsoft\Protect\S-1-5-18`, wrapped under a `DPAPI_SYSTEM`
    secret in the prefix registry. Known-answer tests against real Windows
    blobs and hashcat's master key sample.
  - `CryptProtectMemory` and `CryptUnprotectMemory` in each scope, the
    per-boot key in a volatile registry key.
  - A DPAPI prompt is `ERROR_NOT_SUPPORTED`; the error codes are inferred.
    No dpapi.dll. Self-checking case `m11_dpapi`.
- PS PC SDK requests (M11, D962), for God of War Ragnarök's `PsPcSdk.dll`:
  `WinHttpWriteData` gives the request body that `WinHttpSendRequest`'s
  `dwTotalLength` declared past its optional data, synchronous and
  asynchronous (one `WRITE_COMPLETE` per call), through a new
  `MinwineHttp` WRITE operation that streams into hyper's body;
  shlwapi's `PathStripPathA/W` and `UrlEscapeW` (every Learn flag; Wine's
  golden except `URL_ESCAPE_ASCII_URI_COMPONENT`, where Wine departs from
  Learn). Not observed natively.
- Asynchronous WinHTTP reads complete inline when ready (M11, D1025,
  amending D1017), for God of War Ragnarök's account sign-in: an
  asynchronous `WinHttpQueryDataAvailable` or `WinHttpReadData` whose
  answer is already buffered completes inside the call, the count written
  to the caller's pointer and `DATA_AVAILABLE` or `READ_COMPLETE` run on
  the calling thread before it returns; one that is not ready returns at
  once and completes on the callback thread. The calling thread never
  waits; at most four completions nest inline per request (minwine's
  bound), past which a ready one goes to the callback thread. A request
  closed on the callback thread while such a callback runs on another
  thread gets `HANDLE_CLOSING` when the last callback returns (D1059). Not
  observed natively. Self-checking case `m11_winhttp_inline`.
- A local RPC runtime in rpcrt4 (M11, D963 to D967), for God of War
  Ragnarök's PS PC SDK and its helper processes, over the new `crates/rpc`:
  - `ncalrpc` endpoints are named pipes `\\.\pipe\minwine-lrpc\<port>`
    carrying C706's connection-oriented PDUs (bind, alter_context,
    request, response, fault, fragments); NDR64 is preferred in the
    negotiation; ALPC is not modelled (D964);
  - `NdrClientCall2`, `NdrClientCall3`, `NdrServerCall2` and
    `NdrServerCallAll` interpret `/Oicf` and NDR64 formats; codes outside
    D965's list fail with `RPC_S_INTERNAL_ERROR` and a log line;
  - binding, string-binding and UUID functions, `RpcServerUseProtseqEp`,
    `RpcServerRegisterIf(2/Ex)`, `RpcServerListen`,
    `RpcMgmtIsServerListening`/`StopServerListening`,
    `RpcServerInqCallAttributes` with the client's PID; the local
    authentication services are accepted, no credential checked (D966);
  - client failures raise their status; a server exception becomes a fault
    with its code (D967). No DCOM, no other protocol sequence. Self-checking
    case `m11_rpc` (two processes); not observed natively.
- The PS PC SDK's packed helpers, `PsPcSdkAppMgr.exe`, `PsPcSdkCore.exe` and
  `PsPcSdkTelemetry.exe`, and their `preloader.dll` (M11, D968 to D975):
  - TLS callbacks are read from the mapped image as they are called, so an
    array in the import table calls the bound import (D968, case
    `m11_tls_iat`);
  - export names that are no names are left out, not refused (D969); an
    entry point may lie outside executable sections (D970);
  - ntdll's `MD5Init`, `MD5Update`, `MD5Final` over the caller's `MD5_CTX`,
    with `md-5`'s block function (D971); `__chkstk`, `memcmp`, `memset`
    (D972); ntdll's version resource 10.0.26100.8037 (D973);
  - `NtMapViewOfSection` accepts and ignores `MEM_DIFFERENT_IMAGE_BASE_OK`
    (D974);
  - a raw `syscall` returns with RCX, R11 and RFLAGS as `SYSRET` leaves them
    (D975, case `m11_raw_syscall`);
  - a raw `syscall` executed with the trap flag single-steps as one
    instruction, the step at the next instruction with RAX the status, and
    a guest's single stepping never traps in host code (D982, native run
    50469788426, case `m11_tfsyscall`).
  `PsPcSdkAppMgr.exe` now gets past the packer's single-stepped raw
  `syscall` (D982) and stops at a raw `ZwOpenSection` of
  `\KnownDlls\ntdll.dll`, which minwine answers
  `STATUS_OBJECT_PATH_NOT_FOUND`; `preloader.dll`'s error report then
  needs ntdll's `_snwprintf_s`, which minwine lacks.
- `GetFileVersionInfo*` of a bare file name (M11, D902) searches as
  LoadLibrary does: the application directory, System32, the Windows
  directory, the current directory, then `PATH` (the application directory
  first, observed in native run 49818248262), so a check of
  `msvcp140_2.dll` by bare name finds System32's. `msvcp140_2.dll` is a
  guest DLL with no exports carrying D855's 14.52.37025.0 version resource.
- `__initialize_lconv_for_unsigned_char` (M11, D903), the CRT startup call
  of an MSVC `/J` program such as Clair Obscur: the "C" locale's lconv char
  fields become 255 in every thread and in both CRT states.
- Clair Obscur's 85 missing msvcp140 names (M11, D906):
  - the `wchar_t` streambuf, ios and ostream, and
    `codecvt<wchar_t, char, _Mbstatet>`;
  - the `basic_istream<char>` extractors and `getline`;
  - `exception_ptr`, which copies and rethrows thrown objects;
  - `future_error`, `regex_error` and `_XGetLastError`'s `system_error`;
  - `_New_Locimp` and `_Locimp_Addfac`, `_Strcoll` and `_Strxfrm`;
  - `_Execute_once`, the at-thread-exit registrations and the
    shared_ptr spin lock;
  - eight vftables exported as data.

  msvcp140 now imports from kernelbase too.
- Clair Obscur's second list of 39 msvcp140 names (M11, D911):
  - the Concurrency runtime's thread-pool chores (`_Schedule_chore`,
    `_Release_chore`), `task_continuation_context`, `_ContextCallback`,
    the task event logger, `ReportUnhandledError`, and
    `_ReportUnobservedException`, which fast-fails;
  - `_Exp`, `_Cosh`, `_Sinh`, `_Dtest` and their `float` forms;
  - `basic_ios(streambuf *)`, `rdbuf(streambuf *)`, `copyfmt`,
    `ios_base::Init`, `_Locimp::_Addfac`, `ctype<char>::widen`,
    `codecvt<wchar_t>`'s `_Getcat` and `out`, `_Xoverflow_error`;
  - `_Mtx_init`/`_Mtx_destroy`, `_Cnd_init`/`_Cnd_destroy`, `_Thrd_start`
    and `_Thrd_hardware_concurrency`.
- Clair Obscur's other missing Win32 imports (M11, D904, D905, D907):
  - advapi32's CryptoAPI provider and key queries, crypt32's system and
    memory certificate stores and key-usage calls (D904);
  - user32's window station, touch, display-affinity, cursor-file and
    `DrawStateW` calls, gdi32's `PtInRegion` and pixel-format calls over
    opengl32's WGL, dwmapi's composition and timing, imm32's W names
    (D905);
  - kernel32's `IsProcessInJob` (a new NT call, 176), `GetThreadTimes`
    (`ThreadTimes`), `SetThreadGroupAffinity`, the memory resource
    notifications and `WerRegisterRuntimeExceptionModule`; ole32's
    `PropVariantCopy`, shell32's `ShellExecuteExW`, ws2_32's `InetNtopW`,
    vcruntime140's `__RTtypeid`, setupapi's `SetupDiGetClassDevsExW`,
    `SetupDiGetDevicePropertyW` and `CM_Get_Device_IDW`, iphlpapi's ICMP
    handle calls (`IcmpSendEcho` sends nothing) (D907).

  opengl32's `wgl*` are Mesa's (D1087).
- `SetDllDirectoryW/A` and `GetDllDirectoryW/A` (M11, D908): the DLL
  directory is searched after the application directory and before
  System32 by `LoadLibrary(Ex)` without search flags, delay loads and the
  static imports of DLLs loaded later (Clair Obscur's XeLL plugin and its
  delay-loaded `libxell.dll`), and by `LOAD_LIBRARY_SEARCH_USER_DIRS` and
  `_DEFAULT_DIRS`. ntdll keeps it (`LdrSetDllDirectory`,
  `LdrGetDllDirectory`) and passes it to the loader as `LdrLoadDll`'s
  search path string. The current directory is searched after System32
  while no DLL directory is set or after `SetDllDirectory(NULL)`, not after
  "" or with a directory set (D912). Observed in native run 49848658812.
- crypt32's certificate chains and writable memory stores, and ncrypt.dll
  (M11, D910), for Clair Obscur's msquic.dll:
  - chain engines and `CertGetCertificateChain`, with per-element trust
    bits;
  - the base and SSL policies of `CertVerifyCertificateChainPolicy`, with
    the server-name check;
  - `CertCreateContext`, `CertAddCertificateContextToStore` and
    `CertSetCertificateContextProperty` on memory stores;
  - `CryptAcquireCertificatePrivateKey` and `PFXExportCertStoreEx` find no
    key;
  - ncrypt's `NCryptFreeObject` and `NCryptGetProperty` answer
    `NTE_INVALID_HANDLE`.
- WASAPI's shared-mode engine period is Windows' 10 ms (M11, D939):
  minwine asks SDL for 480-frame device buffers, so GetDevicePeriod
  answers 100000 and the buffer event comes every 10 ms, as on Windows.
  Clair Obscur's XAudio2 no longer runs bursts of three passes per event,
  which made Unreal Engine's mixer insert 512 frames of silence six times
  a second (the crackle).

  Revocation is never checked: it reports offline. From Microsoft's
  documentation; not observed yet.
- Clair Obscur's ucrtbase and vcruntime140 gaps (M11, D913): ucrtbase's
  own `_CxxThrowException`, `__CxxFrameHandler3` and
  `__uncaught_exception` (instances of vcruntime140's, their thread state
  in ucrtbase's), the name undecorator `__unDName` and `__unDNameEx` over
  whole decorated names, `nexttoward`, `nexttowardf` and `tmpfile`; and
  vcruntime140's no-op `__telemetry_main_invoke_trigger` and
  `__telemetry_main_return_trigger`. The undecorated texts are
  Microsoft's documented forms, not observed yet.
- Clair Obscur's second Win32 gaps (M11, D909):
  - thread impersonation tokens: `ImpersonateSelf` gives the thread a
    token of the process's identity, `OpenThreadToken` opens it,
    `RevertToSelf` removes it, and `AccessCheck` walks a descriptor's DACL
    for the token's user and groups (new NT calls 177 to 180 and
    `ThreadImpersonationToken`); `GetFileSecurityW` reads a file's
    descriptor. Together they make its dbghelp's folder access check work;
  - kernel32's `GetMaximumProcessorCount` and
    `GetMaximumProcessorGroupCount`, version's `GetFileVersionInfoExW` and
    `GetFileVersionInfoSizeExW` (forwarders to kernelbase), shlwapi's
    `PathMatchSpecA`, iphlpapi's thread compartment (only the primary
    one);
  - setupapi's `CM_Get_Device_ID_List(_Size)W` and `CM_Locate_DevNodeW`
    over its monitor devices, and `SetupGetInfDriverStoreLocationW`, which
    finds no INF (XeSS's driver lookup).

  Error orders and the compartment and driver-store answers are inferred,
  not observed yet.
- Vulkan's Win32 external handles (M11, D938): `VK_KHR_external_memory_win32`,
  `VK_KHR_external_semaphore_win32` and `VK_KHR_external_fence_win32` are
  offered when the host driver has the matching `_fd` extension and served
  over it. Every Win32 handle type a Windows driver shares through one
  payload (opaque, KMT, D3D11 texture, D3D12 heap, resource and fence) is
  the host's `OPAQUE_FD`; a D3D12 fence is a timeline semaphore. An NT
  handle is a shared GPU object in the handle table that owns the host
  descriptor (`CloseHandle`, `DuplicateHandle`, names in the session's
  namespace); a KMT handle is a per-process value. vkd3d-proton 3.2
  called `vkGetMemoryWin32HandleKHR`
  through a NULL pointer for a shared heap before this. Case
  `m11_vulkan_win32_handles` passes on RADV.
- Textures shared between Direct3D devices (M11, D1661), in both widths: a texture of a
  Direct3D 12 or 11 device is opened by another one, by NT handle or by the older global one,
  with its keyed mutex; fences too. A child process can inherit a texture's handle, unless it
  has a keyed mutex. Cases `m11_shared_texture` and `m11_wow64_shared_texture`.
- Three rules of `vulkan-1.dll` for every program (M10, D1086):
  `VK_EXT_debug_utils` is always offered, as by the Khronos loader (names and
  labels reach the host's tools; a messenger never fires);
  `VK_PRESENT_MODE_IMMEDIATE_KHR` is always offered on a Win32 surface, with
  `MAILBOX` or `FIFO` behind it when the host lacks it; the display's graphics
  card is the first physical device. With them Mesa 26.3.2's Zink, put beside
  the program by hand, passes `m10_gl_zink` on RADV and lavapipe (OpenGL 4.6,
  compatibility and core). Cases `m10_vulkan_headless` and `m10_vulkan_window`.
  NVIDIA and Intel are not tested.
- One Vulkan swapchain per window (M11, D949): a second swapchain on a
  window that has one, from any instance or surface, is
  `VK_ERROR_NATIVE_WINDOW_IN_USE_KHR` before the host driver sees it, as
  the Vulkan specification has it; `oldSwapchain` hands the window over.
  Before this a second swapchain reached SDL's `wl_surface` and the
  compositor closed the connection over its second
  `wp_linux_drm_syncobj_surface_v1`. Case `m11_vulkan_shared_window`
  passes on RADV under COSMIC.
- GDI before Vulkan on NVIDIA Wayland (M11, D1026, superseded by D1033):
  NVIDIA's EGL with explicit sync kept a `wp_linux_drm_syncobj_surface_v1`
  on the window's `wl_surface` for SDL's GLES framebuffer, and the first
  swapchain ended the connection ("surface already exists"). A patch to
  the pinned SDL released that EGL surface (pull request 31: Clair Obscur:
  Expedition 33 ran on NVIDIA under KWin with explicit sync on, by the
  contributor's report). Since D1031 GDI frames make no EGL surface at
  all, so D1033 removed the patch and builds SDL without OpenGL ES; the
  NVIDIA run on the new path is still to be made.
- GDI frames through minwine's own `wl_shm` presenter (M11, D1031,
  D1032): a window's GDI frame is copied into one of up to three sealed
  shared-memory buffers and attached, damaged and committed on SDL's
  `wl_surface` by the SDL owner thread, over the wayland-rs client crates
  on SDL's `wl_display` with a private event queue. No window gets an EGL
  surface for GDI any more, so a Vulkan swapchain never meets one (the
  D949 and D1026 cases), and a GDI -> Vulkan -> GDI round trip keeps one
  `wl_surface`. Opaque windows are XRGB8888, transparent ones ARGB8888;
  scaling (`fit` included) is SDL's nearest-pixel mapping. A present with
  every buffer still the compositor's is deferred to the next pump. A
  Vulkan surface destroyed before its swapchain keeps the window from GDI
  until the swapchain goes. Pixels are identical to the SDL texture path
  under headless sway (`docs/m11-evidence/shm-presenter/`).
  Commits follow the window's frame callbacks, at most one per
  compositor frame and never more than 50 ms apart (SDL's own GLES swap
  wait), without blocking the program: `gdi-window-present` went from
  129 to 68 us per operation, faster than the old GLES path (D1034).
- HID passthrough (M11, D940 to D944): every `/dev/hidraw*` node the user
  can open for reading is a set of HID top-level collections, parsed from
  its report descriptor by the new `hid-descriptor` crate (D941):
  - setupapi lists them as `GUID_DEVINTERFACE_HID` interfaces, `HIDClass`
    devices and among all classes, with Windows-shaped device paths,
    instance ids, hardware ids, descriptions, class and manufacturer
    (inferred forms, D942); `CM_Get_Device_IDW` gives their instance ids;
  - `CreateFile` on a device path opens a collection (keyboards and mice
    refuse read and write access, as on Windows); `ReadFile` gives one
    input report and waits on the reactor, cancellable; `WriteFile` sends
    an output report; the `IOCTL_HID_*` codes serve attributes, preparsed
    data, feature, input and output reports, strings and the input buffer
    count (syscall 182 `MinwineHidDevice` lists the records, D942);
  - hid.dll's `HidD_` functions over those codes and `HidP_` caps, button,
    value and link-node functions over the preparsed data, media keys and
    key codes over 127 included (D1361);
  - the XInput twin rule (D943): a pad reads disconnected in XInput while
    its HID collection is open for reading, and returns when the last such
    handle closes; one diagnostic line each way;
  - `MINWINE_TEST_HID` scripted devices for tests (D944); case
    `m11_hid_scripted` passes, the twin rule included.

  The device names, the statuses Learn does not give and the report
  padding are inferred, not observed yet.
- Child processes report the host's processor layout, as the first process
  does (cores, SMT, caches, CPU sets, clock rates): every process reads it at
  its first query (D1072, case `m11_child_topology`).
- Large allocations and views without an address find room past host
  mappings that lie far inside the candidate range, such as a graphics
  driver's (M11): Cyberpunk 2077's 4 GiB `VirtualAlloc` no longer fails with
  `STATUS_NO_MEMORY`.
- A DLL that frees itself or another DLL while the process exits stays
  loaded (D1077, case `m11_exit_unload`): `FreeLibrary` succeeds and unmaps
  nothing. DLLs built with GCC that have a `thread_local` object with a
  destructor do this, and ended the program with 0xC0000005.
- Each DLL gets `DLL_PROCESS_DETACH` once (D1078, case `m11_unload_exit`),
  also when its detach ends the process or takes and drops a reference to
  itself.
- The heap releases nothing once process exit has begun (D1079, case
  `m11_exit_heap`), so a DLL whose destructors free a block twice, as
  DXVK-NVAPI's do after D3D11 use, no longer ends the program with
  0xC0000005.
- Plain `minwine run` has the whole DLL set (M10, D1084): without `--system32`,
  the `guest/system32` folder beside the binary is the program's
  `C:\Windows\System32`, over the prefix's own, as for games started from
  Steam. Before, a prefix got copies of six DLLs, so Vulkan and Direct3D
  programs needed `--system32`, and an old prefix kept its old DLLs. A small
  program starts in 1.7 ms instead of 4.0 ms.
- The functions Mesa's OpenGL DLLs need from the other DLLs (M10, D1085):
  SetWindowsHookExA, whose hook procedures see window names, WM_SETTEXT, the
  strings of control messages and characters in the ANSI code page; HeapWalk,
  over every region, block and uncommitted range of a heap; GetGlyphOutlineA.
  All three follow a native run (D1093). A global hook needs the module of a DLL, as on
  Windows: with the exe's it is refused with ERROR_HOOK_NEEDS_HMOD (D1094). Also DescribePixelFormat and
  GetPixelFormat, which ask `opengl32.dll` as ChoosePixelFormat does (D905).
  Also ChangeDisplaySettingsA and ChangeDisplaySettingsExA, which old
  full-screen games use.
- OpenGL (M10, D1087): `System32` has Mesa 26.3.2's `opengl32.dll` and
  `libgallium_wgl.dll`, unmodified, staged by `cargo xtask mesa-stage`. OpenGL
  is drawn by Mesa's Zink on the host's Vulkan driver, with nothing to set. On
  a host without a hardware Vulkan driver it is drawn on the processor by
  Mesa's llvmpipe, and minwine says so in one line. `GALLIUM_DRIVER` from
  `--env`, a Steam launch option or the program itself wins; `GALLIUM_*`,
  `MESA_*`, `LIBGL_*`, `ZINK_*` and `WGL_*` of a Steam launch reach the game.
  `m10_gl_zink` passes on RADV and lavapipe (OpenGL 4.6, compatibility and
  core); cases `m10_gl_fallback` and `m10_gl_llvmpipe` cover llvmpipe, and
  `m10_gl_zink_lavapipe` Zink on a software Vulkan driver. The package and the
  Steam compatibility tool have the DLLs with their licences (D1088). NVIDIA
  and Intel are not tested, OpenGL in a child window is not there, and
  `glu32.dll` is missing.
- OpenGL speed (M10): frames where the graphics card is the limit take as long as
  under Wine with the host's radeonsi. Many small draws are slower, 797 ns each
  where Wine has 475; Wine with the same Zink has 805. Measured on one RX 9070 XT
  ([`speed.md`](m10-evidence/opengl/speed.md)); workloads `gl-draws` and `gl-frame`.
- OpenTTD 15.3 plays with its default video driver, which is OpenGL (M10): it loads a
  save, plays a month and saves, as with its GDI driver
  (`tests/targets/openttd/opengl.txt`).
- A window that changes size while a program makes its Vulkan swapchain (M10, D1096):
  the swapchain is made and is out of date at its first acquire, where the creation
  failed before. OpenGL programs could crash in Mesa on that: 7 of 359 runs of
  `m10_gl_contexts` before, 0 of 358 after.
- A program that swaps on one thread while its window changes size on another no
  longer ends, rarely, with a panic of minwine's own (exit 229, "host panic"; M10, D1099):
  the frame callback's event was read while the window's thread dropped the callback.
  A host panic's place and message now follow that line on stderr.
- A display that changes its mode while a program runs no longer ends the program under
  sway (M10, D1100): SDL read an output that was already released. Seen with OpenGL and
  Direct3D 11 programs; fixed by a second patch to the pinned SDL.
- Class information and ANSI controls (M10, D1103, D1104): `GetClassInfoA/W`, which ended
  the program before, and their Ex forms give a class's procedure and menu name in the
  caller's character set, so an ANSI program can build its own class around Edit or
  Button. `EM_REPLACESEL`, `EM_GETLINE` and `EM_SETPASSWORDCHAR` are converted between
  ANSI and Unicode senders and procedures. Control messages with pointers cannot be
  posted (`ERROR_MESSAGE_SYNC_ONLY`). Cases `m10_class_info` and `m10_edit_text`, each
  with a self-checking one.
- A Direct3D window keeps drawing while the compositor resizes it (M10, D1102). It could
  stand still for up to 1.8 s before: a wait for a present now ends when the window has
  changed its size.
- Known limit (M10): OpenGL through Mesa's Zink can lose the first frame of a rendering
  thread when another thread resizes the window at that moment. It is a bug in Mesa
  ([`zink-lost-first-frame.md`](m10-evidence/opengl/zink-lost-first-frame.md)).
- A shown window takes the size the compositor gives it from the first report on (M10,
  D1101). OpenTTD drew 960x600 in a larger sway tile and left the rest black, also after
  the display changed its size. A client that fills an output without a compositor frame
  is no longer 19 rows short. A tiled window that is hidden, sized and shown again fills
  its tile (D1105, a third patch to the pinned SDL).
- Vsync for OpenGL (M10, D1089): at a swap interval of 1, the default,
  `SwapBuffers` goes at the pace of the display, by the compositor's frame
  callback instead of Mesa's sleep: 16.06 ms a frame at 60 Hz with a deviation
  of 0.06, where it was 30 ms and nothing by turns. At interval 0 nothing
  waits, and frames may tear where the compositor allows it. Intervals of 2 and
  up, and programs that call `opengl32.dll`'s `wglSwapBuffers` themselves, keep
  Mesa's uneven wait.
  Cases `m10_gl_swap_interval` and `m10_gl_swap_bracket`.
- Direct3D 11 and 12 at `Present(1)`, and a program's own Vulkan with FIFO, go
  on while the window is hidden, covered or on another workspace, on compositors
  without `wp_fifo_v1` (M10, D1090). They froze, message loop and all. A visible
  window keeps the driver's own FIFO with the same frame times. When a visible
  window is covered, one frame takes half a second. A present to a destroyed
  window signals its fence, so that Direct3D 11 no longer hangs when it releases
  its swap chain. Cases `m10_d3d11_present_hidden`, `m10_d3d12_present_hidden`
  and `m10_vulkan_fifo_hidden`.
- Windows that are not drawn go at the pace of their display, as Windows' flip
  model does, for Direct3D, Vulkan with FIFO and OpenGL at interval 1 (M10, D1091);
  60 Hz when the rate is not known. Just after a show, frames are no faster than
  that either, where up to 300 went in 1.5 seconds. Case `m10_gl_swap_interval` and
  the three above.
- gdi32's pixel-format functions and SwapBuffers answer as Windows does for a DC
  that is none, a bad index and a second SetPixelFormat: the same format again is
  TRUE, another is ERROR_INVALID_PIXEL_FORMAT (M10, D1092). Case
  `m10_gl_pixel_formats`.
- Hiding or showing a window while its frames are presented no longer ends the
  display connection, for OpenGL, Direct3D and Vulkan (M10, D1089): a present and
  a hide or show of the same window take turns.
- List box and combo box strings through the ANSI API (M10): `SendMessageA` with
  LB_ADDSTRING, LB_FINDSTRING, LB_GETTEXT and their relatives, and the CB_* ones,
  converts between the program's code page and Unicode, as do SendDlgItemMessageA,
  SendMessageTimeoutA and CallWindowProcA. ANSI and Unicode subclasses each see
  their own characters. The bytes were taken as UTF-16 before. An owner-drawn box
  without strings keeps the program's values (D1098). Cases `m10_box_text` and
  `m10_box_text_selfcheck`.
- A global hook whose module is not loaded is refused with 126 (M10, D1097), as a native
  run shows.
- 32-bit programs, WoW64 slice 1 (M11, D875, D1124 to D1130): an i386 exe
  runs in the same host process and thread, its code under selector `0x23`
  with an LDT FS whose base is the TEB32, entering the host through the
  transition page at `0x7FFD_0000` (D1125, D1128). The VA manager keeps the
  process below its 32-bit limit; the loader's WoW64 mode loads PE32 DLLs
  from `Windows\SysWOW64` with 4-byte IAT slots; the PEB32, TEB32 and
  32-bit process parameters follow native run 49924811442 (D1128). The
  i686 ntdll, kernelbase and kernel32 are the same crates, partly ported
  (D1126, D1127, D1129). Converted calls: `NtClose`, `NtTerminateProcess`,
  `NtTerminateThread`, `NtYieldExecution`, `LdrShutdownProcess`,
  `MinwineLog`, and synchronous `NtWriteFile` / `NtReadFile` with a 32-bit
  `IO_STATUS_BLOCK`. Case `m11_wow64_hello` (golden from Wine 11.21's own
  WoW64).
- 32-bit programs, WoW64 slice 2 (M11, D1131, D1132): every call the i686
  ntdll, kernelbase and kernel32 make goes through nt-abi's widening thunks
  into the x64 handlers, with the information classes that differ converted
  one by one. 32-bit threads (`RtlUserThreadStart`), the default thread pool,
  SEH (vectored handlers and `fs:[0]` frames, faults delivered as x86 frames),
  static TLS with its callbacks, 32-bit child processes, System32 to
  SysWOW64 redirection with `Wow64DisableWow64FsRedirection`, the registry's
  32-bit view by default (seed level 18's `Wow6432Node` `CurrentVersion`
  keys), the WoW64 environment and system information. Case
  `m11_wow64_kernel32` checks them against native runs 49922160311 and
  49924811442. `IsWow64Process` answers for every process of the prefix, in
  both widths (D1152, case `m11_environment_width`).
- 32-bit programs, WoW64 slice 4 (M11, D1133, D1134): the DLLs installers
  import before a CRT. bcryptprimitives, advapi32, gdi32, user32, combase,
  ole32, oleaut32, shell32, comctl32, comdlg32, shcore and winspool are built
  for i686 too, and window, menu, cursor, drawing, raw input and `WM_COPYDATA`
  calls convert the x86 structures. user32 also exports `wsprintfA` and
  `wvsprintfA` in both widths. Case `m11_wow64_user32`. `EnumWindows`,
  `EnumThreadWindows` and `EnumProps` call a 32-bit program's procedure with
  exactly its own arguments. Cases `m11_enum_callbacks`, `m11_enum_windows`
  and their `m11_wow64_` builds.
- 32-bit programs, overlapped I/O and real installers' stubs (M11, D1135): a
  request that pends writes the program's own 8-byte `IO_STATUS_BLOCK`,
  `CancelIoEx` finds it, job limits and the processor records have their x86
  layouts, a missing export binds to a fail-closed thunk, and an exe without
  relocations always gets its base. Case `m11_wow64_async`.
- What installers call first (M11, D1136), in both widths: `SHFileOperationA/W`
  (deletions are permanent: there is no Recycle Bin), `SHGetFileInfoA/W`
  without icons, `CharNext`/`CharPrev`, `CreateBrushIndirect`,
  `EnumCalendarInfoW` and shfolder.dll; kernel32's Interlocked functions for
  32-bit programs. A crash in a 32-bit program ends it with the exception's
  code. The Notepad++ 8.9.9 installer (NSIS, 32-bit) installs with `/S`.
  Cases `m11_shell_files` and `m11_wow64_shell`.
- 32-bit programs, WoW64 slice 5 (M11, D1137): bcrypt, crypt32, wintrust,
  wininet, uxtheme, imm32, dwmapi, shlwapi, sensapi, msimg32, version and
  dbghelp for i686, and mpr.dll, which knows no network, in both widths. A
  32-bit stack walk follows saved EBPs. Cases `m11_wow64_crypto`, `m11_wow64_certs` and `m11_wow64_message`.
- `ShellExecute` starts programs (M11, D1138), and `runas` or a
  `requireAdministrator` manifest runs them elevated, which only their token
  shows; no document, URL or registered file type opens. `CreateProcess`
  passes `wShowWindow` on. Cases `m11_shell_execute` and
  `m11_wow64_execute`.
- What installers ask for while they set up (M11, D1139): WinMerge's Inno
  Setup installer and its uninstaller run to completion silently. Shell links
  (`CLSID_ShellLink`, saved and loaded as `.lnk` files, which
  `ShellExecute` follows); minwine's own `regsvr32.exe` in System32 and
  SysWOW64; icons from files (`ExtractIcon(Ex)`, `PrivateExtractIcons`,
  `LoadImage` with `LR_LOADFROMFILE`); gdi32's arcs, region painting, flood
  fills and `MaskBlt`; uxtheme's whole theme API with visual styles off.
  `CreateProcess` from 32-bit code follows the System32 redirection. Type
  libraries are missing, so a DLL that registers one fails to register.
  Cases `m11_gdi_areas`, `m11_setup_calls`, `m11_shell_link`,
  `m11_regsvr32`, `m11_wow64_gdi`, `m11_wow64_setup`, `m11_wow64_link` and
  `m11_wow64_regsvr32`.
- What an installer's pages show (M11, D1141, D1142): the Notepad++ (NSIS)
  installer runs from its language box to its last page with the mouse.
  Buttons and dialogs keep the fonts they are given, statics show bitmaps,
  group boxes leave the controls in them alone, `RedrawWindow` and
  `UpdateWindow` paint children, and a hidden page draws nothing. comctl32
  has the list view, header, tree view and progress bar; label editing,
  groups and tiles are missing. Cases `m11_dialog_look`, `m11_list_tree` and
  their `m11_wow64_` twins.
- 32-bit programs, what the project's own tests found built for x86 (M11,
  D1143): user APCs (`QueueUserAPC`, I/O completion routines, timers),
  Toolhelp's process list, a child's handle list, image views,
  `CryptGenRandom`, `CopyFile2`'s callbacks and the crash report's call
  stack. `check-guest-binaries` compares what the 32-bit DLLs pass each other
  with what they take. Cases `m11_process_calls`, and `m11_wow64_process_calls`,
  `_pipes`, `_copyfile`, `_iocp`, `_dirnotify`, `_timer` and `_dpapi`.
- RichEdit (M11, D1144): riched20.dll and msftedit.dll in both widths, a text
  control in one font and colour that reads plain text and the text of RTF
  documents. The licence and information pages of NSIS and Inno Setup
  installers show and scroll. No formatted runs, links or objects. Cases
  `m11_richedit` and `m11_wow64_richedit`.
- `SHBrowseForFolder` (M11, D1145), the Browse button of NSIS installers: a tree of
  This PC, its drives and folders, with the program's callback and root, a
  name box and "Make New Folder". `SHParseDisplayName` and
  `ILCreateFromPath`. Cases `m11_browse` and `m11_wow64_browse`.
- File dialogs (M11, D1345, D1346): choosing a file in the list of an Open or
  Save dialog no longer ends a 32-bit program, and an event sink may remove
  itself or another one during an event. Cases `m11_dialog_events` and
  `m11_wow64_dialog_events`.
- 32-bit programs, sockets and the small system DLLs (M11, D1146): ws2_32,
  wsock32, iphlpapi, psapi, powrprof, userenv, wtsapi32, secur32, ncrypt,
  imagehlp, cfgmgr32 and cryptsp, each with what its 64-bit build has. Cases
  `m11_wow64_winsock`, `_wsa_overlapped`, `_winsock_database`,
  `_winsock_address_text` and `m11_wow64_small_dlls`.
- 32-bit programs, sound (M11, D1147): winmm (the time functions, waveOut and
  PlaySound) and mmdevapi (WASAPI's shared mode). Cases `m11_wow64_winmm`, `_winmm_nodevice`, `_waveout`,
  `_playsound`, `_mmdevice` and `m11_wow64_wasapi*`.
- 32-bit programs, XAudio2 and video (M11, D1185 to D1188): XAudio2 2.9 with
  X3DAudio and the built-in effects, and Media Foundation's attributes, samples
  and source reader over a program's own byte stream. Microsoft's own 32-bit
  XAudio2 2.7, X3DAudio and XAPOFX from the DirectX redistributable load and
  play. In both widths DirectSound can be created through `CoCreateInstance`, and
  user32 has `CharUpperA`, `CharLowerA`, `CharUpperBuffA` and `CharLowerBuffA`.
  Cases `m11_wow64_xaudio2*`, `m11_wow64_dsound*`, `m11_mf_reader`,
  `m11_char_case_a` and their `m11_wow64_` twins.
- msacm32.dll and the rest of winmm (M11, D1189), in both widths: conversion between
  8 and 16-bit PCM formats, while compressed formats are refused, since there is no ACM
  codec; the multimedia file functions (`mmioOpen` and the rest) on disk files, memory
  and a program's own I/O procedures. `waveIn` reports no recording device and
  `mciSendCommand` no MCI driver. Microsoft's own XAudio2 2.7 runs in 64-bit programs
  too. Cases `m11_mmio`, `m11_msacm`, `m11_msvcrt_xaudio`, `m11_winmm_nocapture` and
  their `m11_wow64_` twins.
- 32-bit programs, five more DLLs (M11, D1148): usp10, setupapi, winhttp and
  gdiplus with what their 64-bit builds have, and rpcrt4's UUID, string and
  binding functions (its server and MIDL stubs are 64-bit only). Cases
  `m11_wow64_usp10`, `_setupapi`, `_winhttp*`, `_gdiplus` and `_rpc`.
- 32-bit programs, OpenGL (M11, D1149, D1173): Mesa's x86 `opengl32.dll`, with
  Zink on the graphics card as in 64-bit programs, and llvmpipe on a host without
  hardware Vulkan. The package and the Steam compatibility tool hold the 32-bit
  DLLs. A child of the other width gets its own `PROCESSOR_ARCHITECTURE` and
  `ProgramFiles`. Cases `m11_wow64_gl*` and `m11_environment_width`.
- 32-bit programs, Vulkan (M11, D1155, D1160 to D1169, D1179): an i686 `vulkan-1.dll`
  whose calls the host converts for its 64-bit driver, with tables generated from
  the Vulkan registry. Device memory is mapped below 4 GiB, with
  `VK_EXT_map_memory_placed` or `VK_EXT_external_memory_host`; a driver with
  neither fails device creation with a log line, and one with only the second has
  no sparse memory (D1179). Win32 surfaces and swapchains work. Commands that need no conversion reach the driver without the gate. A
  32-bit program's commands are never deferred. Video extensions are not offered,
  and AMD work graphs are not converted. Cases `m11_wow64_vulkan_headless`,
  `_memory`, `_threads`, `_window` and `_fifo_hidden`.
- 32-bit programs, Direct3D 8 to 11 (M11, D1170 to D1172): DXVK's x86 `d3d8`,
  `d3d9`, `d3d10core`, `d3d11` and `dxgi`, and DXVK-NVAPI's `nvapi.dll`, over the
  32-bit Vulkan. gdi32's D3DKMT functions and `d3dcompiler_47.dll` work in 32-bit
  programs. There is no 32-bit Direct3D 12 (D1155). Cases `m11_wow64_d3d*`,
  `_dxgi_factory`, `_dxvk_imports`, `_nvapi_d3d`, `_gpu_driver*` and
  `_d3dreflect`; `m11_d3d8_triangle` is Direct3D 8 in 64-bit.
- 32-bit programs, the C++ library (M11, D1175, D1176): `msvcp140.dll` and
  `msvcp140_2.dll`, with the names and object layouts of Microsoft's x86 build.
  Five answers follow Microsoft's DLL in both widths (D1177). A program that ships
  only Microsoft's `msvcp140.dll` runs on minwine's runtime below it, which has
  `__AdjustPointer`, `__strncnt` and `lgammal` (D1178). Cases `m11_wow64_msvcp*` and
  `m11_wow64_mfc_crt*`.
- C++ streams whose `exceptions()` make them throw (M11, D1349), in both widths: the
  stream's buffer is unlocked when a read, a write or a flush throws, so other threads
  can go on using the stream. Before, they waited without end.
- Windows Installer in programs with several threads (M11, D1350), in both widths:
  threads that share a view or a stream each get their own rows and parts,
  `MsiCloseAllHandles` leaves other threads' handles open, and an install keeps its
  package whatever other threads or a custom action's leaked handles do. Cases
  `m11_msi_threads` and `m11_wow64_msi_threads`.
- WinHTTP in programs with several threads (M11, D1351), in both widths: a call that is
  refused because the request is busy changes nothing of the running one, headers and
  timeouts set by several threads are all kept, and a new request hears nothing of the
  closed one whose handle it got. 32-bit programs can use handles above 2 GB. Cases
  `m11_winhttp_threads`, `m11_wow64_winhttp_threads` and `m11_wow64_winhttp_high`.
- WinINet in programs with several threads (M11, D1352), in both widths: a download that
  is cut off looks complete, as on Windows (D1417), a request can be sent again before
  its response was read, headers and timeouts set by several threads are all kept, and two
  threads that read one request neither lose bytes nor wait without end, the last for
  WinHTTP too. Cases `m11_wininet_threads` and `m11_wow64_wininet_threads`.
- Local RPC in programs with several threads (M11, D1353): a server that stops, or
  unregisters an interface, waits for the calls that still run and their replies, a call
  that fails leaves nothing behind, and a freed or changed binding does not pass its
  connection on. 32-bit programs can use binding handles above 2 GB. Cases
  `m11_rpc_threads` and `m11_wow64_rpc_high`.
- Input contexts (M11, D1354): a 32-bit program can set and get the composition font with
  a `LOGFONT` above 2 GB, and `ImmGetCompositionStringA` gives one whole string also when
  the composition changes meanwhile. Cases `m11_imm` and `m11_wow64_imm`.
- RichEdit (M11, D1355): `EM_GETLINE` no longer writes past a buffer that the line fills,
  a position behind the text no longer ends the program in `EM_POSFROMCHAR`, and a
  32-bit program gets -1 for a line that is not there. Cases `m11_richedit_edges` and
  `m11_wow64_richedit_edges`.
- `gdiplus.dll` (M11, D1356): two threads that change different settings of one
  graphics, or of one string format, no longer undo each other's change. A line,
  an ellipse or a turned rectangle that goes to the end of the coordinates is
  drawn right and at once, where it could stop the program for more than a
  minute. Cases `m11_gdiplus_edges` and `m11_wow64_gdiplus_edges`.
- `uxtheme.dll` (M11, D1357): a 32-bit program no longer loses its buffered
  animations after it began 8,388,607 of them, a wholly transparent blend function
  leaves the target as it is, and a target rectangle too high for a bitmap gets no
  buffer. Cases `m11_uxtheme_edges`, `m11_wow64_uxtheme_edges` and
  `m11_wow64_ux_selfcheck`.
- `dbghelp.dll` (M11, D1358): a crash report gets written where it failed before:
  with a thread whose stack pointer points nowhere, from two threads at once, while
  modules are loaded and freed, while a thread in a `DllMain` waits for it, without
  exception pointers, and into a file for overlapped I/O. `StackWalk64` walks other
  threads of a 64-bit program, and ends on a broken stack. Cases
  `m11_dbghelp_edges` and `m11_wow64_dbghelp_edges`.
- Device information sets that stay as they were made (D1359): a set of
  `SetupDiGetClassDevs` keeps its monitors and HID collections when one is
  plugged in or out, a device keeps its number, the enumerator chooses among
  the devices, and a program can have more than 64 sets. Cases
  `m11_setupapi_edges` and `m11_wow64_setupapi_edges`.
- 32-bit programs, the C runtimes (M11, D1150): `ucrtbase.dll`,
  `vcruntime140.dll` and `msvcrt.dll`, the last with the names Visual C++ 6
  programs import. The x86 compilers' `__try` and C++ exceptions, the x87
  control word and `_CI*` functions, and descriptors inherited by a 32-bit
  child work. Cases `m11_wow64_crt_*`,
  `_msvcrt_*`, `_cxxeh*`, `_seh`, `_seh4` and `_math_smoke`.
- 32-bit programs, the last DLLs installers use (M11, D1151): msi and
  `msiexec.exe`, so that a 32-bit setup program installs 32-bit and 64-bit
  packages, with custom actions of either width; DirectInput, XInput, HID,
  DirectSound, avrt, tbs and ntdsapi. The Visual C++ x64 runtime package
  uninstalls without `IGNOREDEPENDENCIES=ALL`. Programs of both widths read the
  version of a 32-bit file, and `MsiGetFeatureState` and
  `MsiGetComponentState` answer. Cases `m11_wow64_msi_*`,
  `_dinput_scripted`, `_xinput_*`, `_hid_scripted`, `_dsound*`,
  `_tbs_ntdsapi` and `_delayload`. 32-bit `GetWriteWatch` works too (D1152).
  A 32-bit program's manifest counts as a 64-bit one's does: Common Controls 6 for
  x86, the UTF-8 code page, the version answer and activation contexts (D1153, case
  `m11_wow64_actctx`).
- 32-bit programs, kernel32's newer functions (M11, D1154): what D1106 to
  D1122 added works in 32-bit programs too, except another thread's registers
  and the XSTATE functions. A 32-bit thread can be suspended and ended from
  another. Cases `m11_wow64_k32_*` and `m11_wow64_suspend`.
- CPU sets, processor groups and cycle times (M11, D1107): the CPU sets of a
  thread and of the process are recorded and read back; threads stay where Linux
  puts them. `QueryThreadCycleTime` and its relatives count CPU time at the
  time-stamp counter's rate. Cases `m11_k32_cpu_sets` and `m11_k32_cycles`.
- The missing kernel32 functions of loading and files (M11, D1119 to D1122):
  - `LoadLibraryEx` with the data-file and image-resource flags maps files of
    any machine for their resources, behind handles the resource functions
    take (D1119); `SetSearchPathMode`;
  - `OpenFileById` for ids the process was given, `CreateFile3`,
    `CreateDirectory2`, `RemoveDirectory2`, `DeleteFile2` and
    `GetFileInformationByName` (D1120, D1261);
  - `GetNamedPipeAttribute` and `SetNamedPipeAttribute`, with the attributes a
    program sets (D1261), and `GetNamedPipeHandleStateA` (D1121);
  - `ReleasePseudoConsole`, `Beep` over winmm, and Toolhelp's heap lists and
    ANSI module lists of the process itself (D1122);
  - the 16-bit file functions (`_lopen` ...), the profile structures,
    `GlobalAddAtomEx`, `SetEnvironmentStringsA`,
    `RegisterWaitForSingleObjectEx`, `SetTimerQueueTimer` and
    `CancelTimerQueueTimer`.
- Processes and memory of kernel32 (M11, D1110 to D1113): CreateProcess takes a parent
  process and a job list, checks the scheduling hints, and accepts the policies launchers
  and Chromium pass, which are not enforced and never reported as on
  (`SetProcessMitigationPolicy` the same; D1110). `VirtualLock` locks within the working set
  minimum, `WriteProcessMemory` writes this process's memory, code included, and
  `DiscardVirtualMemory`, `OfferVirtualMemory`, `ReclaimVirtualMemory` and
  `PrefetchVirtualMemory` act on the host's pages (D1111). `GetProcessInformation` and
  its relatives keep and answer a process's settings; system times, file cache, registry quota,
  machine types and NUMA memory are answered (D1112). `TerminateJobObject` ends a job's
  processes and their children, and `WinExec` starts a program (D1113). Another process's
  memory is still out of reach (D988). Cases `m11_k32_process`, `m11_k32_memory` and
  `m11_k32_create`. The answers follow native run 51620172278 (D1156, D1157):
  `WriteProcessMemory` writes and counts what comes before the first page it cannot write,
  and offered pages are inaccessible until they are reclaimed. Files, data files, profile
  structures, `_lopen` and a wait on a bad handle answer as in that run (D1158), as do
  `FormatMessage` for languages without texts, size estimates of `NormalizeString`, IDN
  e-mail addresses, folding and text searches (D1159). Where 32-bit Windows answers
  differently, run 51756426351 is followed (D1260 to D1262).
- Error texts (M11, D1115): `FormatMessageA/W` reads a module's message table
  (`FORMAT_MESSAGE_FROM_HMODULE`) and gives the system's messages
  (`FORMAT_MESSAGE_FROM_SYSTEM`) in English, from Microsoft's documentation (CC BY 4.0,
  `docs/third-party/win32-messages/`). A text can differ from the one Windows prints, and
  codes the pages do not have, NTSTATUS values among them, have none.
- Unicode text (M11, D1116, D1117): `NormalizeString`, `IsNormalizedString`,
  `IdnToAscii`, `IdnToNameprepUnicode`, `IdnToUnicode` (IDNA2003) and ntdll's five
  functions under them; `FindNLSString`, `FindNLSStringEx`, `FindStringOrdinal`,
  `FoldStringA/W`, `ConvertDefaultLocale` and the default language identifiers.
- Process status (M11, D1118): `K32QueryWorkingSet` and `K32QueryWorkingSetEx` from the
  host's page map, `K32GetMappedFileNameA/W` and `K32GetProcessImageFileNameA/W` as device
  paths, `Toolhelp32ReadProcessMemory`. No drivers, page files or working-set watch: those
  functions say so with an error, or list nothing.
- Threads stopped from outside (M11, D1106): `SuspendThread`, `TerminateThread`,
  `GetThreadContext` and `SetThreadContext` work on running threads. A thread in host code
  stops before its next guest instruction, never inside a host lock. The Vulkan commands
  that wait for the GPU take the gate again. An exit no longer hangs on a lock whose owner
  was ended or is suspended; it then skips the DLLs' detach.
- Hardware breakpoints (M11, D1656), in both widths: a thread's debug registers, set and read with
  `SetThreadContext` and `GetThreadContext` or in an exception handler, stop it on execution,
  writes and accesses, for programs that set them for themselves and for debuggers. They need
  `kernel.perf_event_paranoid` 2 or lower on the host; above it, setting one is refused and the
  log says so.
- ntdll's security functions (M11, D1273), in both widths: SIDs, access control lists,
  security descriptors in both forms, the descriptors of a program's own objects
  (`RtlNewSecurityObject` and its kin), boundary descriptors, `RtlAdjustPrivilege` and
  token membership. An impersonation token's privileges cannot be changed, so
  `RtlAcquirePrivilege` enables them for the whole process.
- kernel32's calendars and locale functions (M11, D1279, D1280), in both widths: dates of the
  Gregorian, Japanese, Taiwanese, Korean, Thai, Hijri and Hebrew calendars, calendar
  information, the enumerations of date and time formats, durations, the scripts of a string
  and NLS versions. `SetLocaleInfo`, `SetCalendarInfo` and `SetUserGeoID` keep the user's
  changes in the registry, and the date, time, number and currency formats follow them, as do
  oleaut32's dates as text. The locales are still English (United States) and the invariant one; Um Al Qura is missing.
- Setup programs of 2005 to 2011 (M11, D1195 to D1198): Microsoft's Visual C++ 2005 and
  2008 redistributables install, and programs load what they install from
  `C:\Windows\WinSxS` through their manifest and the publisher policy. Cabinets
  compressed with LZX are read. A program can open an MSI package and run its actions
  itself, and a custom action can add temporary rows. The animation control plays clips.
- Steam's install-script step (M11, D1610 to D1614): before a game's first start under Steam,
  Valve's own evaluator runs the installers the game ships, in the game's prefix. BioShock
  gets its Visual C++ 2005 runtime this way and Batman: Arkham City its 2008 one. An installer
  without a quiet switch asks on the desktop, as on Windows: BioShock's shows a licence to
  accept. The run's log has a line for each installer with its exit code. Microsoft's silent
  DirectX setup installs (D1629, D1634), so Batman's D3DX DLLs are in `SysWOW64` with no step by
  hand. Installers that end without success are tried again at each step, without stopping the
  game: see "Open". Runs and times:
  [`m11-evidence/steam-install-script/README.md`](m11-evidence/steam-install-script/README.md).
  `minwine run --cwd DIR` starts a program in a directory of the host.
- What setup programs ask of Windows (M11, D1626 to D1635), in both widths: the registry keys
  and `mscoree.dll` functions by which they see .NET Framework 2.0 to 4.8 (D1626); `cabinet.dll`
  takes files out of cabinets (D1627); `urlmon.dll` downloads a URL to a file (D1628);
  `setupapi.dll` reads INF files, keeps a file queue and installs a section (D1629);
  `advpack.dll`, and one answer everywhere to "is this an administrator" (D1630); `sfc.dll`
  (D1632); Windows Installer's costs and valid states (D1633); `fusion.dll` puts .NET
  assemblies in the global cache, and the DirectX version keys (D1634); signed
  cabinets are verified (D1631), and certificates that Microsoft distrusts are refused (D1635). Cases `m11_cabinet`, `m11_urlmon`, `m11_setup_inf`,
  `m11_sfc`, `m11_fusion`, `m11_dotnet_detect` and their 32-bit twins.
- The Visual C++ 2005 runtime for 32-bit programs (M11, D1637): the assembly
  `Microsoft.VC80.CRT` is there without its redistributable, with a small `msvcr80.dll`
  and `msvcp80.dll` that mostly forward to `msvcrt.dll`; an installed one of Microsoft's
  wins. Batman: Arkham City, which names it and does not ship it, loads all its DLLs
  and runs up to its check for Steam; it has not been started from Steam since. Case
  `m11_wow64_vc80_crt`.
- The information classes of the system, process and thread queries (M11, D1645), in both
  widths: every class of Windows 11 24H2 has its lengths, its order of checks and its status, from
  a native run. Those minwine has true values for answer; the others are
  `STATUS_NOT_IMPLEMENTED`, and the log names them. Cases `m11_ntclasses`,
  `m11_wow64_ntclasses`.
- Performance counters (M11, D1639): `pdh.dll` has the processors' times, this process's times
  and counts, and the numbers of processes and threads; every other counter is refused. Cases
  `m11_pdh`, `m11_wow64_pdh`.
- Exports that Direct3D 12 games import (M11, D1640, D1641): a Media Foundation byte stream on an
  `IStream`, `SymFromAddrW`, the Visual C++ runtime's `__vcrt_` functions, the Windows
  Runtime's activation (which finds no class), and 40 forwarders of `kernel32.dll` and
  `cryptsp.dll`. Cases `m11_loader_gaps`, `m11_wow64_loader_gaps`.
- `ShellExecute` starts a program in the current directory when the working directory it is
  given does not exist (M11, D1636, inferred).
- 32-bit programs from before data execution prevention (M11, D1199): a program whose
  exe is not marked NX compatible runs code from its data pages, stack and heap, as
  Windows allows by default. BioShock's exe starts that way.
- Fullscreen programs in a smaller display mode (M11, D1205): the picture of a Direct3D,
  Vulkan or OpenGL window has the mode's size and fills the screen, its shape kept, and
  the mouse follows it. Before, only GDI pictures were scaled. A picture of another
  shape than the screen is in the middle of it, on black, on KWin (not tested) and sway
  too, which leave it at the edge (M11, D1228); other compositors centre it themselves.
- A minimized window comes back when the focus returns to it (M11, D1206), so a fullscreen
  Direct3D 9 game is no longer black after switching away and back.
- What old games and their setups import (M11, D1200 to D1204), in both widths:
  gdi32's window and viewport extents with their scaling, character placement and the
  ANSI font, metrics and device context functions; user32's ANSI menu and text functions,
  the MDI child default procedure and `WaitForInputIdle`; `OpenFile`, dbghelp's older
  module and symbol calls, `Shell_NotifyIconA`, and faultrep.dll, whose `ReportFault`
  reports that there is no error reporting client; the window-message calls of Windows
  Sockets, `WSASendDisconnect`, and `TraceMessage` without a session;
  `SHGetDesktopFolder` with a small `IShellFolder`; and the msvcrt.dll names that D3DX
  and the redistributables' setups import.
- Processes and native calls (M11, D1220 to D1222), in both widths: a new process answers
  questions about its image at once, running or suspended, and `EnumProcesses` lists the
  prefix's processes. A thread-pool wait whose handle the program closes is lost and no
  longer stops the thread's other waits or uses a core. 32-bit programs have the native
  calls that 64-bit ones have, `NtCreateUserProcess`, `NtSetTimerEx`,
  `NtQueryDirectoryObject` and `NtQueryOpenSubKeysEx` included.
- Two processes that create one named event, mutex, semaphore or file mapping at the same
  moment get one object (M11, D1257), in both widths. Before, one of the creates could
  fail, and with it `WaitForInputIdle`.
- comctl32's up-down control with `CreateUpDownControl`, its hot key control (M11, D1223)
  and `ComboBoxEx32` (M11, D1224), in both widths; corrected after a run on Windows
  (D1232, D1233, D1234). comctl32's window classes are there once the DLL is loaded,
  before any `InitCommonControlsEx` (D1231).
- Tab controls, toolbars, tooltips and headers of a 32-bit program whose item texts the
  parent gives when it is asked, `LPSTR_TEXTCALLBACK` (M11, D1347).
- A tree view that its parent destroys while the tree view tells it of an item it deletes
  (M11, D1348), in both widths. Before, the program ended there.
- A combo box with an edit control takes its keys there (M11, D1235), in both widths: F4,
  the arrows, the page keys, ALT with an arrow, and RETURN and ESC while the list is open,
  which a dialog's buttons then do not get. The extended user interface works, and TAB in
  a dialog goes on from the edit control (D1236).
- `gameux.dll` (M11, D1209, D1264), in both widths: the Games Explorer's class, which BioShock
  asks at its start whether the user may play it. It answers S_OK to every call, as Windows
  Server 2025 does. Registered games are kept in the registry
  (seed level 23); no window lists them, and there are no parental controls. Threads and
  programs that register games at once register each one once (D1360).
- A process registers up to 4096 window classes (M11, D1226); BioShock needs 65.
- The report of a fault in 32-bit code has the registers, the callers and the stack's words
  that point into a module, and in both widths what an access violation did and where
  (M11, D1227).
- The registers of other 32-bit threads (M11, D1190 to D1194, D1250 to D1254): `GetThreadContext` and
  `SetThreadContext` on a thread that runs, waits or has not started,
  `Wow64GetThreadContext` and `Wow64SetThreadContext`, extended contexts, the process
  instrumentation callback, stack walks of other threads, and `MiniDumpWriteDump` in the
  32-bit dbghelp.dll. In both widths a thread changed while it is in a call keeps the
  call's result, and a minidump has every thread of the process.
- Threads that others end or send elsewhere (M11, D1216, D1218, D1219), in both widths:
  `TlsFree` after `TerminateThread`, a thread sent out of an address wait, and programs
  that set the alignment-check or nested-task flag no longer crash or hang.
- `SendInput`, `keybd_event` and `mouse_event` (M11, D1208), in both widths: keys,
  characters and pointer events into the program's own windows, through the low-level
  hooks, DirectInput and raw input. Input for another program is refused.
  `GetAsyncKeyState` has the press since the last call in its low bit (D1263). Cases
  `m11_sendinput` and `m11_wow64_sendinput`.
- What the two 32-bit games' files import besides (M11, D1230), in both widths: msvcrt's
  descriptor table `__pioinfo` and class `exception`, setupapi's
  `SetupDiGetDeviceInterfaceDetailA`, `CM_Get_Device_IDA` and `CM_Get_Parent`, shlwapi's
  `PathRemoveBlanksA/W`, and advapi32's `InitiateSystemShutdown*`, which refuse. Cases
  `m11_msvcrt_exception`, `m11_setup_imports` and their `m11_wow64_` twins.
- Two 32-bit games from Steam reach their menus at 62 frames per second (M11): BioShock,
  and Batman: Arkham City GOTY, which reached it with parts set up by hand (see "Open").
  [`m11-evidence/wow64-games/README.md`](m11-evidence/wow64-games/README.md) has each step.
- API targets up to M11 are declared (D100). Coverage is in
  [`api-coverage.md`](api-coverage.md) and [`../api/STATUS.md`](../api/STATUS.md).
- P05 (D1300): token objects and the object namespace, in both widths. A program opens
  its own token with every right, copies, restricts and changes tokens, and runs access
  checks by object type. It makes object directories, symbolic links and private
  namespaces (`CreatePrivateNamespace`), which other processes of the family open too.
  D1401 corrects packages P02, P05 and P08 by what native run 51923981536 showed, and
  D1417 these, P09, P18, dbghelp, wininet and wintrust by run 52106714478.
- P05, second half (D1301), in both widths: a file's extended attributes, mailslots by the
  NT calls, sections made larger, reserve objects, `NtSuspendProcess` with the state
  change objects, the global atoms by the NT calls, and 37 calls ntdll makes of others.
- P01 (D1271, D1272, D1400): the C runtime names of ntdll and what ucrtbase lacked, in both
  widths. ntdll exports 158 more: the string, memory, wide-string, `_s`,
  number, character-class, printf, scanf, sorting and path functions, without
  a locale or an invalid parameter handler, and a per-thread `_errno`.
  ucrtbase exports 87 more: the character classes with a locale,
  `c16rtomb`/`c32rtomb`, the `intmax_t` conversions, `tmpnam` and `_tempnam`,
  `_heapwalk`, the rotations, and the C++ runtime names it has beside
  vcruntime140 (RTTI, `_is_exception_typeof`, `_set_se_translator`, the
  purecall and unexpected handlers). A failed `dynamic_cast` to a reference
  still ends the process.
- P16 (D1322, D1323, D1402): msvcrt exports 404 more names in both widths (`_isnanf` in
  64-bit only), its strings, character classes, multibyte and number-text
  functions, conversions, wide formatting and scanning, over the bodies ucrtbase
  uses (the crate `crt-text`). Text to numbers and dates follow the runtimes
  before Visual Studio 2015. `_atoldbl` reads decimal text to the full 80 bits in both runtimes.
- ntdll's containers and algorithms (P03, D1275, D1400, D1416): bitmaps, splay, AVL and
  red-black trees, generic tables, prefix tables, dynamic hash tables, private
  atom tables, handle tables, `RTL_RESOURCE` locks, memory zones and block
  lookasides, MD4, SHA-1, CRC-32, CRC-32C, CRC-64, and LZNT1, XPRESS and
  XPRESS_HUFF compression, in 64-bit and 32-bit programs.
- The rest of ntdll's helpers (P04, D1277, D1400, D1416), in both widths: IPv4, IPv6 and
  Ethernet address text, GUID and OEM strings, custom code pages, 8.3, computer
  and locale names; `RtlQueryRegistryValues` and the other registry helpers, and
  the image file execution options; ntdll's own DLL directories, search paths
  and default search flags, which kernelbase's functions now use; DLL
  notifications, modules by name and mapping, API set queries, relocation
  blocks and image checksums; NT paths back to DOS ones, counted full paths and
  searches, environment blocks from strings and other code pages, process
  parameters from a template; registered waits, work items and the older timer
  calls, which kernelbase's now use, and a pool's base priority; the other event
  writes, classic trace providers and thread activity ids, still without a
  session; the time zone, elapsed and cutover times, and what the system, the
  session and the calling process and thread are; many heap blocks at once, how
  full a heap is, zeroed and read-only heaps; secure memory callbacks, sections
  of images locked in memory, and the trace of the last 64 unloaded DLLs;
  activation contexts in a program's own stack frames, user stacks, and
  `RtlCreateUserProcess`; the file a DLL name stands for in
  the active activation context, failed assertions, verifier stops and loads,
  and a token's object directory.
- P19 runtime (D1329): msvcrt exports 238 more names in both widths, over the
  bodies ucrtbase uses: the mathematics and floating-point control, the clock,
  calendar and time zone, the environment and program data, wildcards in
  `__getmainargs`, the spawn, exec and `system` families, `_heapwalk` and the
  aligned blocks, sorting and searching, threads and signals, `_setmbcp` with the
  double-byte pages, the locale and class tables, and C++ exceptions, casts and
  the terminate family. `_heapset` fills nothing, and a failed `dynamic_cast` to a
  reference ends the process. In both runtimes a `SIGFPE` handler gets the `_FPE_*` codes, and closed
  streams, short reads, `_tzset`, `_ecvt` and its kin, `errno` of the mathematics and the
  descriptors a child gets are as native run 51923981536 has them. Programs that
  clang built with `-fasync-exceptions` can catch what a catch block rethrows.
- gdi32's regions, paths, curves, palettes, bitmaps and fonts (P10, D1310), in
  64-bit and 32-bit programs: polygon and elliptic regions, meta regions, paths
  and what is made of them, text in paths too, Bézier curves and arcs,
  parallelogram blits, DIB pattern brushes, logical palettes, transforms put
  together and read back, fonts added from files and memory and removed again, a
  font's tables and characters, character and ABC widths, kerning pairs,
  character spacing and justification, and more ANSI forms. Kerning pairs that a
  font has only in its GPOS table are not reported.
- Metafiles (P11, D1312, D1313), in 64-bit and 32-bit programs: Windows and enhanced
  metafiles recorded from every drawing function of gdi32 and from user32's,
  played, scaled, enumerated, copied, read from and written to files, and
  converted into each other. Colour spaces and colour management for sRGB, the
  display's profile; other profiles are refused. There is no printer: a print job
  does not start and says so. Text with `TA_UPDATECP` is drawn at the current
  position and moves it.
- Calendars, date and duration formats, a string's scripts, IsTextUnicode and gdi32's
  regions, paths, shapes and text spacing answer as a native Windows run did (D1404), in
  both widths: TextOut does not kern and DrawText does, arcs and round regions have
  Windows' points, and small ellipses are closed. `GetCharWidthInfo` is new.
- A second native Windows run (52106714478, D1418) corrected msvcrt and ucrtbase, calendars
  and formats, shlwapi's and shcore's paths, URLs and registry functions, and gdi32's error
  codes, bounds and scaled text, in both widths. msvcrt still refuses Unicode text streams
  (`ccs=`, `_O_U8TEXT`), which Windows opens.
- P12 (D1314): more of user32, in 64-bit and 32-bit programs: the multiple-document
  interface with its window menu, tiling and cascading; `UpdateLayeredWindow`; directory lists
  in list and combo boxes; tabbed, grayed and disabled text; menus from templates in memory and
  more ANSI forms; title-bar, thread and window queries; where an icon came from, and system
  cursors; broadcasts to every program's windows, power notifications, and the window station's
  security; DPI hosting; `PrintWindow`, `ScrollDC` and message boxes that time out; system
  colours, the caret's rate and swapped mouse buttons, for the program that sets them.
  `LockWorkStation`, `SoundSentry` and `DrawAnimatedRects` fail with `ERROR_NOT_SUPPORTED`.

## Open

- 32-bit programs (WoW64, M11) lack:
  - Direct3D 12 (D1155) and type libraries for i686;
  - MSXML, in both widths, which `VC_redist.x86.exe` 14.52's bootstrapper needs;
  - most of the Visual C++ 2005 C++ library, and that runtime's MFC and ATL, without their
    redistributable (D1637);
  - in thread contexts, as 64-bit ones: AVX state, and the threads of other processes
    (D78, D83, D278).
- Performance counters of memory, disks, networks and other processes (D1639); credentials for
  HTTP servers and proxies, and Windows Runtime classes (D1640); 45 names that an API set
  sends to a DLL of minwine's that lacks them, while another has them (D1641, D1644).
- .NET Framework programs (D1621) lack:
  - `mscoree.dll`'s hosting interfaces and other functions, and COM objects written in .NET;
  - .NET Framework 3.5's own setup: it ends with 5100, because its rules refuse Windows 8 and
    later (inferred: the same on Windows 10 and 11). Batman's script tries it at every start,
    which takes about 3.5 of the step's 6 seconds;
  - in `fusion.dll` (D1634): the check of a strong name's signature, who installed an
    assembly, assemblies of more than one file, and the cache of .NET Framework 4;
  - about 350 of GDI+'s functions, among them paths, gradients, metafiles, arcs, curves, pen
    styles, caps and rotation: a program that calls one gets `EntryPointNotFoundException`;
  - WPF and Direct3D from .NET were not tried.
- Setup programs (D1626 to D1634) lack:
  - property sheets and wizards in `comctl32.dll`: `DXSETUP.exe` without `/silent`, as BioShock
    starts it, ends with 0xC0000002, and the step goes on;
  - per-user Windows Installer packages (D926): AMD's Dual-Core Optimizer ends with 1603;
  - in `msi.dll`: the comparison of a product key with `PIDTemplate`;
  - in `cabinet.dll`: cabinet sets that go over several files, and making cabinets;
  - in `setupapi.dll`: the directives of an INF section other than those D1629 lists, files
    compressed singly, and copies put off to the next start;
  - in `urlmon.dll`: all but the download to a file.
- The programs and games for the target set are chosen once minwine can run
  them (D99).
- Share modes, delete-on-close, the delete disposition and the replace check
  of a rename coordinate across minwine processes in one prefix through its
  share catalog (D293, D295, M9 Task 15 step 4); byte-range locks do too
  (D289, step 3). M9 Task 15 is done; its open differences from Windows
  (a directory renamed with a file open inside, a dead process's pending
  delete carried out late, a file left by a full catalog, processes outside
  the prefix) are listed under "Recorded differences" in
  [`m9-implementation-tasks.md`](m9-implementation-tasks.md) (D293, D295).
- The prefix registry storage exists (M9 Task 18, D304): `<prefix>/registry/`
  holds the machine, user and user-classes hives as checkpoints plus
  journals; every process of the prefix commits under a file lock and sees
  others' commits through a shared change sequence; volatile keys last until
  the host reboots; `minwine run` creates the store with its seeds and a
  per-prefix user SID. No program reaches it yet: the key APIs are Task 19.
  Format: [`registry.md`](registry.md).
- Directory change notifications (`ReadDirectoryChangesW`/`ExW`,
  `FindFirst/Next/CloseChangeNotification`, `NtNotifyChangeDirectoryFile(Ex)`)
  run over inotify, read in the background by the reactor (D297, D298, D299,
  M9 Task 16); the extended records of `ReadDirectoryChangesExW` too (D300,
  not yet compared natively). M9 Task 16 is done; its open differences from
  Windows (an inherited directory handle's own watch, the
  first subtree walk under the NT-layer lock, no `MODIFIED` for a
  subdirectory's contents, the reactor-time race inside a new subdirectory,
  no order between two waiting requests, one inotify instance per watching
  handle) are listed under "Recorded differences" in
  [`m9-implementation-tasks.md`](m9-implementation-tasks.md).
- advapi32's security, token, account and privilege functions (P08, D1281, D1282, D1284), in
  both widths: access list and SID editing, descriptors in both forms, private objects'
  descriptors, trustees, explicit entries and effective rights, the source of inherited
  entries, access lists set over a tree of files or keys, conditional entries (in descriptor
  strings too; the access check works them out, but no token has claims, D1401), privilege and account names in ANSI, impersonation of a
  named pipe's client, `RegRenameKey` and `RegUnLoadKey`. The audit functions fail with
  `ERROR_PRIVILEGE_NOT_HELD`. Tokens are copied, changed, restricted and checked
  (`DuplicateToken(Ex)`, `SetTokenInformation`, `PrivilegeCheck`, `AdjustTokenGroups`,
  `CreateRestrictedToken`, `ImpersonateAnonymousToken`, `AccessCheckByType(ResultList)`)
  over P05's token objects (D1301).
- advapi32's services (P09, D1308), in both widths: services created, configured, listed,
  secured and deleted in the prefix's registry, and notifications of a program's own changes.
  Nothing starts a service: `StartService` fails with `ERROR_SERVICE_NO_THREAD`.
- advapi32's LSA policy functions (P09, D1308), in both widths: names, SIDs and privileges
  looked up, accounts and rights stored in the prefix, private data (protected by the
  prefix's own DPAPI only) and the policy of a computer in a workgroup. A stored right
  changes no token.
- advapi32's credential functions (P09, D1308), in both widths: credentials written, read,
  listed and deleted in the prefix's registry, domain credentials chosen by a server's
  names, marshaled and protected text. A secret is protected by the prefix's own DPAPI
  only.
- advapi32's event logs (P09, D1308), in both widths: events kept in `.evt` files of the
  prefix, read in both directions, backed up and cleared. A log has 1 MB and drops its
  oldest events.
- advapi32's event tracing (P09, D1308), in both widths: providers register and write as
  without a trace session. There are no sessions: `StartTrace` fails with
  `ERROR_NO_SYSTEM_RESOURCES`, and `.etl` files are not read.
- advapi32's logons, shutdowns and file encryption (P09, D1308), in both widths, never act on
  the host: `LogonUser` and `InitiateShutdown` are refused, the file system has no
  encryption. `CreateProcessAsUser` starts processes for the user's own token.
- advapi32's CryptoAPI (P09, D1309), in both widths: session keys and RSA pairs made,
  derived, imported, exported and duplicated, RC2, RC4, DES, 3DES and AES, HMAC, PKCS #1
  signatures, key containers in the prefix's registry (protected by its own DPAPI only) and
  default providers.
- shlwapi's string functions (P17, D1324), in both widths: the searches, copies,
  comparisons (`StrCmpLogicalW` too), numbers, trimming, sizes and times as text,
  `wnsprintf`, `STRRET` and the menu mnemonic.
- shlwapi's path functions (P17, D1324), in both widths: common prefixes, relative
  paths, components and arguments, name and character classes, shortening to a
  width or a count, the search along PATH, environment strings, content types and
  empty folders. A folder cannot be made a system folder: the file layer keeps no
  attributes for folders, and the call says so.
- shlwapi's URL functions (P17, D1324), in both widths: canonical form, combining
  (RFC 3986), escape sequences, file URLs and paths, parts, comparison, tests of
  a URL's kind, guessing and repairing its scheme. `UrlHash` and `HashData` give
  Windows' values (D1452).
- shlwapi's registry functions (P17, D1324), in both widths: values, paths and
  Booleans by key and name, copying and deleting trees, and the user-specific keys
  (`SHRegOpenUSKey` and the rest) that read the user's value before the machine's.
- shlwapi's streams and threads (P17, D1324): `IStream` over memory
  (`SHCreateMemStream`), files and registry values, the `IStream_*` helpers,
  `SHCreateThread` with its flags, thread references, string conversions, and
  shared memory within one process (`SHAllocShared`).
- shlwapi's file associations (P17, D1324): commands, programs, names, icons, DDE
  texts and other strings of a file type, scheme, class or program
  (`AssocQueryString`, `AssocQueryKey`, `IQueryAssociations`), perceived types and
  `AssocIsDangerous`, from the registry. The user's default programs do not exist.
- shlwapi's message box that can be turned off (`SHMessageBoxCheck`),
  `ShellMessageBox`, dates as the shell writes them (`SHFormatDateTime`), `QISearch`,
  `ConnectToConnectionPoint` and small window helpers (P17, D1324).
  `SHAutoComplete` is refused: there is no AutoComplete object.
- the rest of Winsock (P17, D1325), in both widths: `WSAAccept` with its condition
  function, `WSAConnectByList` and `WSAConnectByName`, `WSARecvFrom`, `WSASendTo` and
  `WSASendMsg` in overlapped form, the protocol and provider lists, `GetAddrInfoEx`
  with asynchronous lookups that can be cancelled, and `WSALookupService` for host
  names, addresses and ports, and the lookups that answer by a window message
  (`WSAAsyncGetServByName` and the rest). Registering a service, multipoint sockets and the
  blocking hooks are refused.
- ole32's structured storage and property sets (P14, D1318), in both widths: compound files on disk,
  in memory and over a program's `ILockBytes`, with transactions, copies and enumerators; the class,
  format and conversion stamps of embedded objects; `IPropertySetStorage` and `IPropertyStorage`, simple
  and with streams, the document summary's two sets, and stand-alone sets in a stream.
- ole32's monikers, OLE clipboard and embedding (P14, D1319), in both widths: file, item, class,
  pointer, anti, composite and object reference monikers, `MkParseDisplayName`, bind contexts, the
  process's running object table; the clipboard with delayed data, shared menus and accelerators;
  OLE's registry functions; call contexts, cancellation and message filters; advise holders, the
  data cache, the default handler, links, static pictures and `OleCreate*`, `OleLoad` and `OleSave`.
  Objects of servers in other processes stay unloaded (`REGDB_E_CLASSNOTREG`), and OLE data on the
  clipboard and running objects are seen within their process only. Windows and enhanced metafiles
  (D1414) are copied, cached, drawn, saved and loaded, make static objects, and are the pictures of
  icons with a label (`OleGetIconOfClass`, `OleGetIconOfFile`, `OleMetafilePictFromIconAndLabel`).
- oleaut32's Automation (P15, D1320, D1321), in both widths: conversions, arithmetic, comparison,
  dates, number parsing and Visual Basic formats, which follow the user's locale; every safe array
  function, records included; name hashes, colours, cursors and active objects of the same process;
  the standard font and picture (BMP, GIF, JPEG, ICO and CUR files; no metafiles); type
  libraries read, made, saved and registered; calls through type information (`DispInvoke`,
  `DispCallFunc`, `CreateStdDispatch`); `IRecordInfo`; property frames. Only the Gregorian calendar
  is there, and files of 16-bit Automation are refused.
- kernel32's computer names, error report and old program functions (P07, D1305, D1416), in both widths:
  a program may name the computer for its prefix, from the next start on, and give it alternate
  names; blocks, files, metadata and processes for error reports, and the recovery callback, are
  kept and told back (minwine makes no reports); `GetBinaryType`, `LoadModule`,
  `CreateProcessInternalA`, `InitAtomTable`; the callbacks for secured and for bad memory.
- `ReadFile`, `WriteFile`, `DeviceIoControl` and the other calls without an `OVERLAPPED` on a handle
  opened for overlapped requests end with their own request, not with another one of the file; what a
  thread's requests would write to its stack is dropped when the thread ends (D1415).
- P07, first half (D1304, D1416), in both widths: volumes, DOS device names and mounted folders of
  the prefix (`DefineDosDevice`, `SetVolumeMountPoint`, `SetVolumeLabel` and the functions
  that list them), mailslots, LZ files, the names of a file with hard links, and
  `BackupRead`, `BackupWrite` and `BackupSeek`. The host's mounts and labels do not change.
- P19 files (D1328): msvcrt exports 270 more names in both widths: the printf and
  scanf families with their `_l`, `_p`, `_s`, `_c`, wide and console forms, the wide,
  secure and older stream functions, low-level files with locks and pipes, searches and
  file status in the 32-bit and 64-bit structures, directories, drives, paths and
  temporary names, the console, and `_popen`. Streams and descriptors are msvcrt's own;
  the rest shares ucrtbase's bodies. msvcrt's `printf` has the format language and the 17
  digits of the C runtimes before Visual Studio 2015, a child gets its creator's open
  descriptors, and a closed stream is refused instead of hanging the program. `_popen` needs a `ComSpec` program, since no command
  interpreter ships. Unicode text streams (`ccs=`) are refused; `_winput_s` and
  `_woutput_s` are missing. `ReadConsoleInput` and `PeekConsoleInput` now give 32-bit
  programs the number of records.
- P18 (D1326): a process debugs another of its prefix, in both widths. A debugger
  starts a program with `DEBUG_PROCESS` or attaches with `DebugActiveProcess`, gets
  every event with `WaitForDebugEvent`, reads and writes the debuggee's memory, stops
  its threads and changes their contexts, and passes exceptions back or not. A 64-bit
  debugger takes 32-bit programs. `OutputDebugString` and `DbgPrint` reach the
  debugger. `PssCaptureSnapshot` keeps a process's handles, threads and address space.
  Another prefix's processes and a debugger for a 64-bit program in a 32-bit one are
  missing. A program without a debugger pays one check per
  exception.
- Serial ports (P07, D1305, D1412), in both widths: a port the user names in the prefix's
  `HKLM\SOFTWARE\minwine\SerialPorts` (`COM1` = `/dev/ttyUSB0`), or a pseudoterminal by its path, is one with the
  communication functions, overlapped requests that really wait, and its settings back at the end.
  Terminals in use, consoles and ports nobody named stay refused. There are no automatic COM names.
- user32's Dynamic Data Exchange, WinEvents, desktops and pointer functions (P13, D1316, D1317), in both
  widths: DDE and its management library between the threads and processes of a prefix (not a
  monitor, no bitmap or metafile data between processes); `SetWinEventHook` for the events windows,
  menus, scroll bars, dialogs and the foreground raise, and a program's own; shell hook windows;
  `CallMsgFilter`; named window stations and desktops, of which only `WinSta0\Default` has windows and
  input (`SetThreadDesktop` and `SwitchDesktop` fail for the others); touch, pointer and gesture
  functions as on a PC without a touch screen; `GetMouseMovePointsEx`; `BlockInput` for the program's own
  windows, never the host's input.
- ole32, user32 (lists, layered windows, broadcasts, DDE, hooks, WinEvents, desktops, pointers) and
  uxtheme answer as native run r2 shows (D1419), which also names what stays unconfirmed.
- One `CreateStreamOnHGlobal` stream, or a stream and its clones, can be used by several threads at once,
  and copied onto itself; a message filter can register another one while it is registered (D1480).
- The first small typed DLLs (D1420): a program that commits memory when it is first touched can give it to
  `ProcessPrng`; `DsGetSpnA` and `DsMakeSpnA` read each name once, so one that changes meanwhile stays inside
  the result; a TBS context can be closed while another thread uses it. Cases `m11_first_dlls` and
  `m11_wow64_first_dlls`.
- `BCryptGenRandom` fills memory that a program commits when it is first touched, as `ProcessPrng` does (D1422).
  Cases `m11_first_dlls` and `m11_wow64_first_dlls`.
- C++ exceptions (vcruntime140, vcruntime140_1, ucrtbase, msvcrt; D1460): an object that is thrown again and
  handled inside its own catch block lives until the outer handler ends, and is destroyed once;
  `__uncaught_exceptions` is right after a structured exception leaves a destructor; vcruntime140 can be
  unloaded while threads that used it live.
- The small system DLLs (D1440, D1442), in both widths, answer as native runs L1 and B1 to B3 show:
  imagehlp reads the certificates of a file that other threads are reading through the same handle; an
  avrt association ends once, from any thread, and a bad `TaskIndex` no longer hangs the next call;
  `IcmpCloseHandle` leaves a program's other handles alone; cfgmgr32, mpr, userenv, powrprof and wtsapi32
  refuse bad arguments with Windows' codes. Cases `m11_small_edges` and `m11_wow64_small_edges`.
- The small system DLLs (D1440), in both widths: imagehlp reads the certificates of a file that other
  threads are reading through the same handle; an avrt association belongs to its thread, ends with it,
  and a bad `TaskIndex` no longer hangs the next call; `IcmpSendEcho` refuses a handle that is none.
  Case `m11_small_edges`.
- advapi32 with several threads and processes at once (D1421), in both widths: services, event logs, LSA
  accounts and credentials have one writer at a time in a prefix; security descriptors, ACLs and texts
  that change during a call stay inside their blocks; the CryptoAPI can be called while the program holds
  its heap. About 350 answers are compared with Windows' line by line. Cases `m11_advapi32_races`,
  `m11_advapi32_own`, `m11_advapi32_answers` and their `m11_wow64_` forms.
- A hash, key or secret of bcrypt.dll that another thread destroys, replaces or changes during a call (D1424), in
  both widths: the call keeps to the object it began with or is `STATUS_INVALID_HANDLE`, and a copy or an export
  stays inside its buffer; keys and hashes can be used while the program holds its heap. Cases
  `m11_bcrypt_races`, `m11_bcrypt_own` and their `m11_wow64_` forms.
- An algorithm handle of bcrypt.dll that another thread closes during `BCryptSetProperty` (D1433), in both widths:
  the algorithm that has the handle next keeps its settings. A signature or a decryption that a bad pointer ends
  leaves no copy of the private key in the heap. The same cases.
- A bad output pointer leaves no plaintext, private key or derived key of bcrypt.dll's in the heap, and nothing is
  written to a key's buffer once `BCryptDestroyKey` has returned (D1434), in both widths. The same cases.
- A bad pointer leaves nothing of bcrypt.dll's in the heap (D1435), in both widths: no algorithm, hash, key, key pair
  or secret whose handle could not be written, no list, and no copy of what the call had read. Windows itself leaves
  most of them. Cases `m11_bcrypt_faults`, `m11_bcrypt_faults_own` and their `m11_wow64_` forms.
- C++ exceptions leave the program's code as native runs show (D1462): which destructors run for a structured
  exception, what a copy constructor or destructor that throws does, and a `throw;` of nothing, which reaches the
  unhandled-exception filter.
- The C runtimes' shared functions (ucrtbase, msvcrt; D1461): `signal`, `_putenv`, `getenv`, `_tzset` and `_spawn`
  hold when several threads call them; `strcoll` works in a UTF-8 locale; `errno`, the invalid parameter handler,
  signal handlers of a thread, the environment at start and the module a thread runs in are as native runs show.
- COM's runtime (combase; D1481), in both widths: any number of apartments, class objects and marshalled
  objects; a thread can register, marshal, unmarshal or disconnect while others do; an apartment that ends
  answers the calls it still gets; the free-threaded marshaler's data holds the references Windows' does; a
  class object can be revoked only by its own apartment, and a thread's error object goes with its apartment.
  `PropVariantCopy` and `PropVariantClear` answer as Windows' for each type (D1487).
  Cases `m11_typed_combase`, `m11_typed_object` and their 32-bit twins.
- COM's storages, property sets, monikers, data cache, clipboard and embedded objects (ole32; D1482 to D1486), in both
  widths: two threads can use one stream, set, table or cache; a program's own site, sink, stream or drop target may
  call back and may wait for another thread; after a crash in the program's memory or code, which it catches, the
  object goes on. Cases `m11_typed_ole32` and `m11_wow64_typed_ole32`.
- Windows Sockets (ws2_32, wsock32; D1441), in both widths, answer as native runs B4 to B17 show: overlapped
  calls of a socket are served in the order they were made and end with their socket, their thread or the last
  `WSACleanup`; a new socket never loses data to a closed one's calls; ws2_32 can be unloaded with calls
  pending; `WSAPoll` goes on when one socket of many is closed; socket options, flags, texts of addresses,
  names of services and the errors of bad arguments. `CancelIo` and `CancelIoEx` end a socket's overlapped calls,
  also through another handle of it; a cancelled send resets the connection; `CancelIoEx` for all calls also ends a
  blocked `recv` or `accept` (D1453, D1454; native runs B46 and B47). Cases `m11_socket_edges`, `m11_socket_unload`,
  `m11_cancel_sockets`, `m11_cancel_sockets_own` and their 32-bit twins.
- Sockets on completion ports (D1657), in both widths: every overlapped call of a socket posts its packet, and so
  does its cancel or its close; the skip on success, the low bit of `hEvent` and a thread pool's I/O work on a socket.
  `WSAIoctl` gives `AcceptEx`, `GetAcceptExSockaddrs`, `ConnectEx`, `DisconnectEx`, `TransmitFile`, `WSARecvMsg` and
  `WSASendMsg`. The calls run in the process's io_uring reactor, as those of files and pipes, and no thread of
  ws2_32 waits for them. There is no `mswsock.dll`. Crimson Desert, which exits without these functions, comes past
  its network start. Cases `m11_socket_ports` and `m11_wow64_socket_ports`.
- kernel32's own functions (D1443), in both widths, hold with several threads: two programs can write one INI
  file at the same time and no key is lost; resource updates, LZ files, backups and searches of mounted folders
  have handles that name nothing once they are closed; a list of heaps is whole; a bad pointer leaves nothing open. A
  compressed file that is cut short gives what it has. Cases `m11_kernel32_edges`, `m11_kernel32_own`,
  `m11_kernel32_directory` and their 32-bit twins.
- ntdll's locks and waits (D1425), in both widths: a wait or a barrier whose memory another thread frees, a list
  entry that is popped and freed during a pop, and any number of threads with fiber-local values; `FlsFree` waits
  for a callback that an ending thread runs, and each value gets one callback; `TryEnterCriticalSection` of a
  32-bit program no longer gets a held section; section flags, run-once statuses and wrong releases answer as
  native runs show. Cases `m11_ntdll_locks` and `m11_wow64_ntdll_locks`.
- Automation's strings, VARIANTs and arrays (oleaut32; D1489), in both widths: a VARIANT is empty before its object is
  released; threads can lock one array at once; the arithmetic functions ask objects for their default property in
  Windows' order, with Windows' errors. Cases `m11_typed_oleaut32` and `m11_wow64_typed_oleaut32`.
- The C runtime of today's programs (ucrtbase; D1463), in both widths: several threads can use one descriptor or
  stream, and close or reopen it; `exit` runs every function that is left; the DLL can be unloaded; `setlocale` takes the
  names Windows takes, `en-US.UTF-8` too. Errors, open modes, wide and multibyte text, code page 932, `printf` and
  `scanf` answer as native runs C8 to C30 show; the decision lists what stays different. `memcmp` gives -1, 0 or 1, and
  the letters of `iswctype` and `GetStringTypeW` are those of Windows (D1465). Cases `m11_crt_io_races`,
  `m11_crt_unload`, `m11_crt_repairs` and their 32-bit twins.
- JPEG files as Automation's standard picture (oleaut32; D1490), in both widths: `OleLoadPicture` and its relatives read
  baseline and progressive files in colour and grey, with the pixels of Windows, and write them back as they were. A
  damaged file is refused or shown as far as it goes. Cases `m11_typed_jpeg` and `m11_wow64_typed_jpeg`.
- The C runtime of older programs (msvcrt; D1464), in both widths: several threads can use one descriptor or stream, as with
  ucrtbase; a bad pointer that the program catches leaves no file or lock blocked, in either runtime. Formats, scans,
  `errno`, `setlocale`, `tmpnam` and `_tempnam` answer as native runs C8 to C36 show; the decision lists what stays
  different. Cases `m11_msvcrt_repairs`, `m11_crt_held`, `m11_crt_io_races` and their 32-bit twins.
- ntdll's heaps, environment, paths and process state (D1426), in both widths: the current directory, the
  environment and the process parameters stay whole when threads change them at once, and a bad pointer in a call
  for them leaves nothing locked; any number of heaps; a 32-bit program whose address space is full gets memory
  from what it freed; paths, searches, environments and DLL directories answer as native runs show. Cases
  `m11_ntdll_state`, `m11_ntdll_state_own` and their 32-bit twins, `m11_wow64_ntdll_high_heap` and
  `m11_wow64_ntdll_full_heap`.
- kernelbase's files, searches, volumes and environment (D1444), in both widths: two threads can read or close one
  search, and searches have handles that name nothing once they are closed; a cancelled copy deletes its own file only;
  a UTF-8 process gets its command line and long names whole; any number of data files that nobody else may write; names
  that are empty or missing, and texts that do not fit, answer as native runs show. Cases `m11_kernelbase_files_edges`,
  `m11_kernelbase_files_own` and their 32-bit twins.
- kernelbase's memory, waits, threads, processes and modules (D1445), in both widths: no lock count of `GlobalLock` is
  lost; a bad pointer stops no later call and loses no process, debug event or snapshot; the name of a module that another
  thread frees is its own or none. Cases `m11_kernelbase_threads_edges`, `m11_kernelbase_modules_edges`,
  `m11_kernelbase_security_edges`, those with `_own`, and their 32-bit twins.
- kernelbase's activation contexts, resources and file versions (D1446), in both widths: `VerQueryValueA` reads the
  strings of a block that `GetFileVersionInfoW` made; a manifest may name two versions of one private assembly; names of
  resources may be long in UTF-8. Cases `m11_kernelbase_resources_edges`, `m11_kernelbase_resources_own` and their
  32-bit twins.
- Automation's standard fonts and pictures and the property frame (oleaut32; D1491), in both widths: several threads can use
  one picture; listeners are told as Windows tells them; a picture destroys what it owns. Cases `m11_typed_controls`,
  `m11_b_p15_frame` and their 32-bit twins.
- Type libraries, records and calls through them (oleaut32; D1493, D1497), in both widths: libraries can be loaded, read and changed
  by several threads, for either width; records hold references and arrays as Windows' do; records and C arrays by value are
  refused as on Windows. Cases `m11_typed_typelib` and `m11_wow64_typed_typelib`.
- shcore's streams, command lines, registry helpers and thread references (D1466), in both widths: they hold when another
  thread changes a text during the call, and a bad pointer leaves nothing open or locked. Streams over memory, files and
  registry values, cut texts, stored paths and numbers, and `SHReleaseThreadRef` answer as native runs C37 to C40 show; the
  decision lists what stays different. Cases `m11_shcore_repairs`, `m11_shcore_races` and their 32-bit twins.
- ntdll's thread pool, timer queues, registered waits, threads, stacks, processes and tracing (D1427), in both widths:
  a pool lives until its last object is closed, a signal is not lost when a wait is armed again, a timer may delete
  itself while its queue is deleted, a thread that holds the process heap does not stop the pool, and a bad pointer
  leaves nothing behind; `RtlCreateUserThread` writes a 32-bit program's ids in their size; unusual arguments are
  answered or raised as native runs A31 to A33 show. Cases `m11_ntdll_pool`, `m11_ntdll_pool_own`,
  `m11_ntdll_threads` and their 32-bit twins.
- `PlaySound` of data that the process cannot read faults in the call, and a `CreateFX` that faults leaves no effect behind
  (D1408), in release builds too. Cases `m11_sound_places` and `m11_wow64_sound_places`.
- kernelbase's registry (D1447), in both widths: what the functions answer when a room is too small, a pointer is bad or a
  value is missing is what native runs show, and a stored text gets no NUL that the program did not have; a predefined
  key that is replaced while another thread uses it stays open for that thread; names and values are whole in a UTF-8
  process; two threads can close one `HUSKEY`; `RegCopyTree` of a key below itself ends. Cases
  `m11_kernelbase_registry_edges`, `m11_kernelbase_registry_own` and their 32-bit twins.
- shlwapi's paths, texts, associations, message boxes and shared memory (D1467), in both widths: they hold when another
  thread changes a text or a key during the call, and a bad pointer leaves nothing behind. What a file type's command,
  program, icon and name are, dates, sizes, colours, short paths, patterns and the boxes with "do not show me this again"
  are as native runs C41 to C49 show; the decision lists what stays different. Cases `m11_shlwapi_races`,
  `m11_shlwapi_strict`, `m11_shlwapi_closed_key`, `m11_shlwapi_new_key`, `m11_shlwapi_utf8`, the `m11_b_p17_*_learn` cases
  and their 32-bit twins.
- gdi32 (D1468), in both widths: a picture's header, polygons, gradients and metafiles hold when another thread changes them
  during the call; a bad pointer leaves nothing behind and does not stop a metafile that is being made; a metafile that is
  deleted while it is played is played to its end; a palette stays while a DC has it; a metafile without a frame ends at
  its last pixel, as native runs C50 and C51 show. Cases `m11_gdi32_races`, `m11_gdi32_strict` and their 32-bit twins.
- kernelbase's texts, locales and code pages (D1448), in both widths: `CompareString`, `lstrcmp` and `lstrcmpi` order texts
  as Windows does, under each flag too but `SORT_DIGITSASNUMBERS`; case mapping agrees with Windows for every character of
  the basic plane; a picture, a time or a text that another thread changes during a call writes nothing past the program's
  room; long texts and UTF-8 are compared whole; odd arguments answer as native runs show. Cases
  `m11_kernelbase_text_edges`, `m11_kernelbase_text_own`, their 32-bit twins and `k32_collation_windows`.
- kernelbase's shell functions (D1450), in both widths: `StrXxx`, `PathXxx`, `PathCchXxx`, `UrlXxx` and `QISearch` hold
  when another thread changes a text during the call, and a bad pointer leaves nothing behind; what they answer to odd
  paths, addresses, NULL and small rooms is what native runs B38 and B39 show, but for some broken
  addresses. Cases `m11_kernelbase_shell_edges`, `m11_kernelbase_shell_own` and their 32-bit twins.
- kernelbase's `FormatMessage`, console calls and last registry answers (D1451), in both widths: `FormatMessageA` works in
  a UTF-8 process; a bad pointer faults or fails with error 998 as native run B43 shows, leaves nothing behind and loses
  no input record; a console title may change during a call; there is no limit of 64 control handlers;
  `SHRegDeleteUSValue`, `SHRegGetBoolUSValue` and the end of `RegEnumValue` and `RegEnumKeyEx` answer as Windows. The
  decision lists what stays different. Cases `m11_kernelbase_rest_edges`, `m11_kernelbase_rest_own` and their 32-bit twins.
- user32's windows, messages, texts, hooks, WinEvents, properties, styles and painting (D1499), in both widths: a window
  procedure, a hook, a callback or another thread may destroy or change the window while a call runs; a window can be
  destroyed again in its own WM_DESTROY; the style of another thread's window can be changed; a low-level hook that is late
  stays; texts between the character sets fit the program's buffer; the last error is what native runs D35 to D38 show.
  Cases `m11_typed_user32` and `m11_wow64_typed_user32`.
- `D3DReflect` says of shaders of the models 4 and 5, of level 9 and of 5.1 what Windows says, classes and interfaces
  included, and refuses a shader that claims more than it has (D1506). The other small DLLs are repaired where two
  threads or a bad pointer lost something, and `DwmSetWindowAttribute` takes the sizes and values that Windows takes.
  Cases `m11_typed_small`, `m11_d3dreflect_shaders`, their 32-bit twins, `m11_typed_small_amd` and `m11_dwm_values`.
- ntdll's module lists, load notices, delayed loads, resources, messages and activation contexts (D1428), in both widths:
  a module found by name is the one that was asked for even when other threads load and free DLLs, and a DLL that another
  thread is unloading gives no reference; satellites stay while they are read, any number of them; a bad pointer leaves no
  reference, view, context or lock behind; unusual arguments are answered as native runs A35 to A38 show, and the
  decision lists what stays different. Cases `m11_ntdll_loader`, `m11_ntdll_loader_own` and their 32-bit twins.
- ntdll's SIDs, access lists, security descriptors, object security, token helpers, boundary descriptors, names and
  registry queries (D1429), in both widths: a SID, list, descriptor or text that another thread changes during a call
  writes nothing past the end of a block; a bad pointer or a query routine that raises leaves no block, key or token
  handle behind; `RtlValidSid`, `RtlValidAcl` and `RtlValidSecurityDescriptor` answer FALSE for memory that is not there;
  damaged lists and descriptors are answered as native runs A40 to A45 show. Cases `m11_ntdll_security`,
  `m11_ntdll_security_own` and their 32-bit twins.
- ntdll's texts, conversions, atom tables, memory zones, trees, tables, hash tables, compression, address texts and
  times (D1430), in both widths: a text that grows during a call is not written past its buffer; a bad pointer leaves no
  block or lock behind; a tree or list whose links are broken ends the process as on Windows, and links that go round do
  so too, where Windows never comes back; bad places are answered as native runs A46 and A47 show. Cases
  `m11_ntdll_texts`, `m11_ntdll_texts_own` and their 32-bit twins.
- ntdll's exceptions, unwinding, function tables, vectored handlers and extended contexts (D1431): a function table is
  not read any more once it is deleted; an exception in code whose table cannot be read reaches the program once and as
  itself; `RtlVirtualUnwind` walks another thread's stack; a vectored handler that is taken out during an exception is not
  called, and there may be any number; a 32-bit chain of handlers that goes round ends the process as on Windows; bad
  places are answered as native runs A48 and A49 show. Throwing and catching takes 16 to 28 % less time in 64-bit
  programs. Cases `m11_ntdll_except`, `m11_ntdll_except_own` and `m11_wow64_ntdll_except`.
- ntdll's system calls, integer texts, memory comparisons and loader calls (D1432), in both widths: a
  `RegNotifyChangeKeyValue` that an APC or an alert ends writes nothing into its caller's stack later, leaves no handle
  open, and the key's next call works; `LdrGetProcedureAddress` that finds nothing writes NULL; bad places and unusual
  numbers are answered as native runs A51 to A56 show. `RtlCompareMemory` and `RtlIsZeroMemory` take about a tenth of the
  time for long buffers. Cases `m11_ntdll_calls`, `m11_ntdll_calls_own` and their 32-bit twins.
- ntdll's C runtime (D1436), in both widths: `_snprintf` ends where its buffer is full and reads no text behind that; what
  was printed before a pointer that cannot be read stays in the buffer; `%lZ` and a `%wZ` of an odd length are as on
  Windows; the `_s` functions write nothing past their size when another thread changes the text; bad arguments are
  answered as native runs E2 to E4 show. `strcmp`, `strcpy` and `wcslen` take about half the time or less, `qsort` about
  a quarter. Cases `m11_ntdll_crt_bounds`, `m11_ntdll_crt_bounds_own` and their 32-bit twins.
- The C runtimes of ntdll, ucrtbase and msvcrt where memory ends (D1646), in both widths: what `printf` and its forms
  wrote before a pointer that cannot be read is in the buffer, or in the file; `scanf` answers a lone sign, `%%`, an open
  set and a text without an end as native run E5 shows for each DLL; `memcmp` touches nothing behind the first
  difference. The 32-bit `memcmp` and `strlen` take about a sixth of the time for 64 bytes.
- .NET Framework programs (D1620 to D1625), 64-bit and 32-bit, from a clean prefix with no step before: the shipped Wine
  Mono runs them, started by minwine's own `mscoree.dll`. Console programs, their configuration files, libraries,
  threads, exceptions and P/Invoke work, and so do Windows Forms windows with their usual controls. DLLs of managed and
  native code (C++/CLI) load. The launcher of Batman: Arkham City, once
  the game's own installer has put the Visual C++ 2008 runtime in the prefix, shows its window, saves its settings and
  writes the user's ini files that the game reads. A DLL finds its imports by its own manifest. Cases `m11_dotnet_console`,
  `m11_dotnet_unhandled`, `m11_dotnet_forms`, `m11_dotnet_drawing` and their 32-bit twins. Under "Open": what is missing.
- A program finds Windows modules as its callers (D1642): kernel32's `BaseThreadInitThunk` calls the entry point and every
  thread's routine; in 64-bit programs ntdll calls TLS callbacks, `DllMain` and other callbacks, and no register holds a
  host address there. A 64-bit program that looks for kernel32 or ntdll from its return address finds it. Cases `m11_thread_entry` and
  `m11_wow64_thread_entry`. The loader data, the PEB lock, the loader lock and the TLS bitmaps that the PEB points at
  are in ntdll's image (D1643). Cases `m11_peb_ntdll` and `m11_wow64_peb_ntdll`.
- `gdiplus.dll` has 222 functions (D1623): pictures from files and streams, pixel formats, regions, matrices, fonts,
  texture brushes and text of several lines. `CreateIconIndirect` takes DIB sections and alpha.

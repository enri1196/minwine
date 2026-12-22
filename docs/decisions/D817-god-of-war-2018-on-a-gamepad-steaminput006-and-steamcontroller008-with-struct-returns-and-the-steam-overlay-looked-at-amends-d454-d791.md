# D817. God of War (2018) on a gamepad, SteamInput006 and SteamController008 with struct returns, and the Steam overlay looked at (amends D454, D791)

- **Status:** active
- **Recorded:** 2026-12-11
- **Milestone:** M11
- **Amended by:** D915, D1036, D1039, D1043, D1044, D1045, D1046
- **Superseded by:** —

**Decision.** Step 3 of replacing Proton for God of War (2018) covers
input and the Steam calls still missing.

- A gamepad reaches the game through minwine's existing XInput. That
  path needed no change.
- The gamepad test script gains a `follow` line, so a harness can drive
  a virtual pad while the game runs.
- The Steam bridge gains struct returns (`sret-<n>`), SteamInput006,
  SteamController008, two SteamUtils010 answers and three callback
  layouts.
- DirectSound is D818's.
- The Steam overlay was only looked at; nothing about it changes here.

## What God of War reads (observed)

- **XInput.** `GoW.exe` imports `XINPUT1_4.dll` by ordinal: 2
  (`XInputGetState`) and 3 (`XInputSetState`). It never calls
  `XInputEnable`.
- **Sony pads.** `libScePad.dll` imports `HID.DLL` (`HidD_*`, `HidP_*`),
  `SETUPAPI` and `WINMM`, for DualShock and DualSense pads over HID.
  minwine's setupapi lists no HID interfaces (D770), so that path finds
  no device. This is unchanged.
- **Steam's interfaces.** Its `steam_api64.dll` asks for SteamInput005
  and SteamController008.
- **No other input APIs.** Neither binary imports Windows.Gaming.Input or
  raw-input HID for pads.

The game reads the pad through `xinput1_4.dll`, then operation 112, then
the SDL gamepad service (D452 to D456), as on Windows, where XInput is
the Xbox pad's interface. With the pad scripted below, the game showed
its Xbox glyphs ("Press RB to swing the Leviathan Axe"). So it detected
an XInput pad.

## The script's `follow` line (amends D454)

- **The problem.** D454's script advances one step at each
  `XInputEnable(TRUE)`. A game never calls that.
- **The rule.** `follow` ends the steps. At start, the gamepad part
  opens the file named by `MINWINE_TEST_GAMEPADS` again. At every pump
  it applies each complete line after `follow`: first those already in
  the file, then those appended later. `sync` is ignored. A failed line
  is logged as before (`gamepad-test FAIL <line> (<reason>)`).
- **The code.** `platform::gamepad::Script::follow`, `follow_lines`,
  and `SdlBackend::follow_script` in `crates/platform/src/service.rs`.
- **Scope.** Tests only, like the rest of the script. `docs/abi.md`
  describes it.

## Test isolation (test harness, not minwine)

Pad runs use `target/gow-work/launch.sh` (and `launch-compat.sh`) with
`PADS=<script>`. The user's devices cannot be reached:

- **The namespace.** The game runs in a private user and mount namespace:
  - a tmpfs covers `/dev/input`, `/dev/bus/usb` and `/run/udev`;
  - `/dev/null` is bind-mounted over every `/dev/hidraw*`.
- **SDL.** `SDL_JOYSTICK_DISABLE_UDEV=1` and `SDL_JOYSTICK_HIDAPI=0`.
- **minwine.** D454's virtual-only mode also opens only scripted pads.
- **Checked on run p1** (minwine's process):
  - no open input, hidraw or USB descriptor;
  - its mountinfo lists the tmpfs mounts and the hidraw binds;
  - `/dev/input` is empty.
- **No uinput.** No uinput device was made, and no system permission was
  changed.

**Run p1** (`target/gow-work/prefix`, never the shared compat prefix,
so no Proton save slot was touched):

1. The script attaches an "Xbox 360 Controller" (045e:028e) and then
   follows.
2. `target/gow-work/pad.sh` appended the presses: d-pad down and up on
   the main menu, south for NEW GAME, south for the difficulty.
3. In gameplay, right shoulder three times.
4. The axe swing hit the tree.

The frames are in `docs/m11-evidence/input/`. No `gamepad-test FAIL`
line was logged.

## Struct returns, `sret-<n>` (amends D791)

**MSVC.** MSVC returns every struct from a C++ instance method through a
hidden pointer passed after `this`. God of War's flat wrappers show this
(observed):

- `SteamAPI_ISteamInput_GetDigitalActionData` does
  `lea 0x30(%rsp),%rdx` before `call *0x88(%rax)`;
- it then reads the struct through `rax`.

D791 described slot 17 as `forward u32 int int`. That was wrong: it
shifted the arguments by one.

**System V.** It returns:

- up to 8 bytes in `rax`;
- 9 to 16 bytes of integer-class members in `rax:rdx`;
- larger structs through a hidden pointer before `this`.

**The new return kind, `sret-<n>`** (n at most 64, `Ret::Sret`):

- **Guest.** The thunk passes the guest's pointer in the block slot after
  the arguments.
- **Host.** The host makes the Linux call by size class:
  - `call_method` for up to 8 bytes;
  - `call_method_wide`, returning `u128`, for up to 16;
  - `call_method_sret`, with a host buffer first, above that.
- **The result.** The host writes the bytes at the pointer and answers
  the pointer.
- **Failure.** A NULL or unwritable pointer is `STATUS_ACCESS_VIOLATION`,
  and the thunk zeroes the struct.
- **The limit.** The 16-byte case assumes integer-class members. The
  analog struct `{int eMode; float x; float y; bool bActive}` fits:
  each eightbyte holds an int.

**The SteamInput005 changes:**

- slot 17 `GetDigitalActionData` is `sret-2`;
- slot 21 `GetAnalogActionData` is `sret-16`;
- slot 29 `GetMotionData` is `sret-40`;
- slot 4 `BWaitForData` is forwarded (it blocks in the client and holds
  no bridge lock);
- slot 36 `ShowBindingPanel` is now unbridged (below).

## SteamInput006 and SteamController008

- **Where the slots come from.**
  - SteamInput006: God of War Ragnarök's flat exports. It has 48 slots,
    the same as 005 plus `SetDualSenseTriggerEffect` at 47.
  - SteamController008: both God of War games' flat exports. It has 34
    slots.
  - Neither interface has overloads.
  - Signatures are from the public API reference.
- **What is forwarded.** Reads and action queries: action sets and
  layers, handles, action data, origins, strings, input types and gamepad
  indexes. Haptics, vibration and LED colour are forwarded too: they act
  on the pad, not on settings.
- **Unbridged, configuration writes:**
  - `ShowBindingPanel` in SteamInput005 and 006 (slot 36) and in
    SteamController008 (slot 25). It opens Steam's binding editor in the
    overlay, where the user's Steam Input configuration for the game is
    changed. The overlay draws nothing here anyway (below).
- **Unbridged for other reasons:**
  - `SetInputActionManifestFilePath`: a host path, not converted
    (D788).
  - `EnableActionEventCallbacks`: a guest function.
  - The glyph functions: they return host file paths.
  - `SetDualSenseTriggerEffect`: its `ScePadTriggerEffectParam` is not
    described yet.
- **Not checked live.** No run shows Steam Input active for God of War.
  Steam turns it on per game and per pad, and the scripted pad is not a
  Steam device. The forwarding has unit tests only:
  `struct_returns_are_written_at_the_guests_pointer` and
  `struct_returns_by_size_class`.

## SteamUtils010 and the callbacks

- **The two SteamUtils010 answers.** `GetIPCountry` (slot 4) and
  `IsSteamRunningOnSteamDeck` (slot 34) are forwarded.
  - The client's answers stand for Windows'. This is inferred: it is the
    same client logic for the same account and machine. The country
    comes from Steam's servers, and the Deck answer from the client's
    running mode.
  - The country string stays in the client's memory, where the guest
    reads it.
- **Three new callback layouts.** The ids come from the "no layout" lines
  of God of War's runs; the members are from the public API reference.
  - 304 `PersonaStateChange_t`
  - 336 `FriendRichPresenceUpdate_t`
  - 1101 `UserStatsReceived_t`
- **Four ids left without layouts.** 1040011, 1040044, 1270003 and
  1270025 are the client's internal ids. A byte search finds none of
  them in `GoW.exe` or `steam_api64.dll`, so nothing in the game
  registers for them. They are dropped unread, as before.

## The Steam overlay (looked at, not changed)

**Run o1, observed.** It was a stand-in for Steam's launch:

- headless and silent, `launch-compat.sh` with Steam's `LD_PRELOAD` and
  `ENABLE_VK_LAYER_VALVE_steam_overlay_1=1`;
- a scratch compatdata under `target/gow-work/ovl`, so nothing under
  `~/.local/share/Steam` was written;
- `VK_LOADER_DEBUG=layer`.

What it showed:

- **The layer is inserted.** The Vulkan loader inserted
  `VK_LAYER_VALVE_steam_overlay_64` as an instance layer and as a device
  layer on minwine's Vulkan instance (the fossilize layer too, D814).
  The 32-bit manifest was skipped as "wrong bit-type".
- **The libraries are mapped.** minwine's child process maps both
  `steamoverlayvulkanlayer.so` and `ubuntu12_64/gameoverlayrenderer.so`.
- **Nothing is drawn.** The frame at 40 s shows the game's first-run
  brightness screen with no overlay notice. Steam starts its overlay UI
  process only for a game it launches itself, and o1 was not launched
  by Steam.
- **Not checked.** Whether the overlay draws, and whether Shift+Tab
  reaches it, under a real Steam launch. That needs the user to press
  Play.

**What a Windows-side path would need.** This was not built and is
inferred. Linux Steam ships a Windows `GameOverlayRenderer64.dll` at its
root and in `legacycompat/`; `steam_api64.dll` does not name it.

- **Loading.** The DLL must be loaded into the guest by whatever loads it
  on Windows. That is inferred to be the Steam client at launch, which
  minwine's query-only bridge does not do.
- **Hooks.** Its D3D11/DXGI present hooks must work on minwine's DXGI
  through DXVK.
- **IPC.** It must reach Steam's overlay UI over the Windows client's
  shared memory and pipes, which the Linux client serves to Proton's
  processes and not to minwine.

The host layer that already attaches is the shorter route.

## Consequences

- The bridge table has 17 interfaces and 5 callbacks
  (`cargo xtask steam-gen`).
- `docs/abi.md` describes `sret-<n>` and `follow`.
- **Evidence:** `docs/m11-evidence/input/` (frames and README) and
  `docs/m11-evidence/audio/gow-a7-stats.txt` (D818).

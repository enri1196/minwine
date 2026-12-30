# D791. M11: God of War (2018) under the Steam bridge, SteamClient020, SteamUser021 and SteamInput005, and PEB.LoaderLock (amends D73, D790)

- **Status:** active
- **Recorded:** 2026-12-10
- **Milestone:** M11
- **Amended by:** D799, D808, D817, D842, D1013, D1046, D1643
- **Superseded by:** —

**Decision.** Slice 5 of the Steam client bridge takes God of War (2018)
(app 1593500, the D3D11 target) as far as the bridge and the Win32 layer
allow. The game passes its SteamStub, `SteamAPI_Init` (the plain
export), and DXVK's D3D11 start. It ends where God of War Ragnarok now
ends too: in Santa Monica's crash client (`crs-client.dll`), at
`BuildSecurityDescriptorW` for the trustee `CURRENT_USER`. That needs the
user SID of minwine's token, which minwine does not model (D738 item 12,
`limit token-user`). What that SID should be is the user's decision. See
"Where the games stop".

## The three interfaces

`api/steam/interfaces.txt` describes the three interfaces God of War
asks for that the bridge lacked. Each slot comes from the game's own
`steam_api64.dll`, by the flat-export analysis of D789
(`target/steam-layer/tools/flat_slots.py`), checked against the order of
Proton's `ug.h` parameter structs (read for behaviour only):

- **SteamClient020** (41 slots). The same methods as SteamClient021,
  without the ones 021 adds:
  - slot 34 is `Set_SteamAPI_CCheckCallbackRegisteredInProcess`, found
    from the init code that calls it (0x13b406e0d);
  - slots 20, 25, 32 and 33 stay anonymous, since nothing calls them.
- **SteamUser021** (32 slots):
  - `GetHSteamUser`, `BLoggedOn` and `GetSteamID` are forwarded
    (`GetSteamID` as `sret-u64`);
  - the rest are unbridged. Tickets, voice and encrypted app tickets are
    for a later slice.
- **SteamInput005** (47 slots):
  - the functions on plain integers, handles and strings are forwarded;
    `GetDigitalActionData` returns its two-byte struct packed in a `u32`;
  - unbridged: `SetInputActionManifestFilePath` (a host path),
    `BWaitForData`, `EnableActionEventCallbacks`,
    `GetAnalogActionData`, `GetMotionData`, and the glyph functions
    (slots 23 to 25 and 41).

`steam-gen` regenerated `crates/nt-types/src/steam/table.rs`,
`guest-dlls/steamclient64/src/thunks.rs` and its `exports.def`. It now
reports 14 interfaces, 41 exports and 2 callbacks. God of War asks for no
other interface: no "not bridged" line appears in its runs.

## Win32 pieces the game needs

- **`d3dcompiler_47.dll`** gets the `synth` flag (`docs/known-dlls.txt`,
  D54). God of War imports only `D3DReflect` from it, which fails closed
  until a run reaches it.
- **`set_unexpected`** (vcruntime140). It keeps a per-thread handler and
  returns the previous one. `ThreadExceptionBlock` grows to 32 bytes
  (`crates/crt/src/abi.rs`). MSVC never calls `unexpected`, so the
  handler is only stored.
- **`PEB.ImageSubsystemMajorVersion`/`MinorVersion`.** The loader now
  fills them from the image's optional header (`PebInfo.subsystem_version`).
  Windows fills them; minwine had left them zero.

## PEB.LoaderLock

Both games' crash clients test whether the calling thread holds the
loader lock, before they enter it:

- they read `PEB.LoaderLock` (PEB + 0x110);
- they compare its `OwningThread` with `TEB.ClientId.UniqueThread`;
- the code is `mov rdx, [peb+0x110]; cmp [rdx+0x10], rcx`, at
  `crs-client.dll` 0x180010bdb and 0x180010ef3.

Minwine left the field NULL, so Ragnarok faulted there at
0x101A0BE6 (slice 5 run r1). God of War faulted the same way.

The decision: ntdll's process init allocates an `RTL_CRITICAL_SECTION`
on its heap, next to `FastPebLock` (`guest-dlls/ntdll/src/process.rs`),
and points `PEB.LoaderLock` at it. The lock itself stays the runtime's
(D73's `LoaderLock`). It is held across loads, unloads, attach and
detach, and owned by a guest thread id. The runtime now also writes each
change into the guest's section (`LoaderLock::publish`):

- `OwningThread` is the owner's thread id, 0 when free;
- `RecursionCount` is the depth;
- `LockCount` is -2 while held, -1 when free.

No guest code enters the section, so nothing can disagree with the
runtime's lock. A program that enters it with `RtlEnterCriticalSection`
would get a separate lock. Windows' loader really uses that section. No
program met so far does this; record it here if one does.

Inferred: the `LockCount` values. The encoding since Vista keeps the low
bit clear while the lock is held. Minwine writes -2 as held with no
waiter; this comes from public descriptions, not a native run.
`m11_peb_loader_lock` prints them as "observe" lines.

**Test.** `tests/conformance/m11_peb_loader_lock` (self-checking, no
display) checks that inside `LdrLockLoaderLock` the section names the
calling thread, that nesting adds one, and that unlocking frees it. A
unit test in `crates/runtime/src/threads.rs` covers the writes, and that
nothing is written before ntdll has made the section.

## The launch script and the crash handler

`target/gow-work/launch.sh` follows the Ragnarok script (D790):

- headless, silent, host network;
- the game folder read-only, frames captured;
- `SteamAppId` 1593500.

`exec/crs-handler.exe` and `exec/crs-uploader.exe` are hidden as D790
hides Ragnarok's. Each is a read-only bind of an empty file in the
script's private mount namespace, and nothing on disk changes.

`crs-client.dll` is not hidden:

- Ragnarok imports it statically, so hiding it stops the game's load;
- God of War loads it itself, and with `PEB.LoaderLock` both now get
  past the fault.

## The suspended-thread context pattern

God of War hits the same pattern as Ragnarok, as the coordinator
expected. Before `PEB.LoaderLock` existed, slice 5 run d1 faulted in
vcruntime140's `memcpy` (`rep movsb` at 0x3FF80401809E) with RDI at
0xFFFFFFFFFFFF0000. That is Ragnarok's fault from a zeroed thread
context (D790 "Where the game stops"). D792 implements getting and
setting the context of a thread that has not started, and no later run
of either game shows that fault.

## The version the game checks

With `crs-client.dll` hidden (run e1), God of War went further. It
stopped at its own message box "You need at least Windows 10."
(`IsWindows10OrGreater`, through `VerifyVersionInfoW`). The exe has
`MajorSubsystemVersion` 10 and no `supportedOS` manifest entry.
Minwine's rule (D59, D314, D595) reports Windows 8 to an unmanifested
program, as native runs r1 and r2 observed for an exe with subsystem
version 6.0.

A trial build that treated subsystem version 10 or above as declaring
Windows 10 got past the message box (run e2). It then stopped at
`kernel32!CreateFiber`, which minwine does not implement. The trial was
reverted, and the rule is unchanged.

The game runs on Windows, so Windows must report 10 to it. Either
subsystem version 10 counts as a declaration, or an AppCompat shim
applies. Which one is not observed, and the answer decides the rule. A
native probe would settle it: an exe with subsystem version 10.0 and no
manifest, calling `VerifyVersionInfoW(10.0)` and `GetVersionExW`.

## Where the games stop

| Game | Furthest point | Frames |
|---|---|---|
| God of War (2018), run f1 (final build) | `advapi32!BuildExplicitAccessWithNameW`, then `BuildSecurityDescriptorW(CURRENT_USER, GENERIC_ALL, GRANT_ACCESS)` over the SDDL descriptor of D793, in `crs-client.dll`; before any window | none (earlier: `target/gow-work/frames/d3-t060.png`, `d3-t085.png` window; `e1-*.png` the version box; `g3-*.png` black) |
| God of War Ragnarok, run r4 (final build) | the same call in its `crs-client.dll` | none |

The next step for both is the token's user SID (`limit token-user`). It
is a machine-specific identity (S-1-5-21-…-1001 on Windows). Whether
minwine makes one per prefix, and how, is the user's decision.

# D852. M11: xinput1_3, xinput1_2 and xinput1_1 as minwine guest DLLs over xinput1_4, and three absent DLLs for Hogwarts Legacy (amends D444, D770)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D855, D858, D902
- **Superseded by:** —

**Decision.** `xinput1_3.dll`, `xinput1_2.dll` and `xinput1_1.dll`, the
XInput DLLs of the DirectX June 2010 redistributable, are minwine guest
DLLs over minwine's `xinput1_4.dll`, as `xinput9_1_0.dll` is (D770). They
are not the copies Steam downloads. The user decided this on 2026-12-13:
xinput1_4 is aliased to also be xinput1_3, xinput1_2 and xinput1_1.
`msvcp140_2.dll`, `x3daudio1_7.dll` and `xapofx1_5.dll` become absent DLLs
(D735), so Hogwarts Legacy's bootstrap can load the first and its main exe
can load the other two.

## Why minwine's own DLLs, not Steam's copies

D444 item 2 lets minwine load Microsoft redistributables that Steam has
downloaded, `xinput1_3` among them, with the way they are found and
unpacked left to a later decision. For XInput that plan changes here:

- xinput1_4 already answers every function these DLLs have, over
  minwine's own pads (D452 to D456). A copy of Microsoft's 2007 DLL would
  talk to an XUSB driver that minwine does not have.
- One implementation serves all five XInput names, so a pad behaves the
  same whichever DLL a game imports.

D444 still governs the other redistributables (d3dx9, XAudio 2.7,
X3DAudio, XAPOFX and the VC++ runtimes); only XInput leaves its tier 2.

## The export tables (observed)

The x64 cabs of Steam's copy of the redistributable
(`Steamworks Shared/_CommonRedist/DirectX/Jun2010`) were extracted and
only their export tables read (`docs/m11-evidence/xinput-redist/observation.txt`,
which has the hashes). `APR2007_xinput_x64.cab` holds xinput1_3,
`AUG2006_xinput_x64.cab` xinput1_2, `Apr2006_xinput_x64.cab` xinput1_1,
and `Oct2005_xinput_x64.cab` xinput9_1_0. The xinput9_1_0 table matches
task29 run r1's.

- **xinput1_3:** ordinal base 1. The names are DllMain 1,
  `XInputGetState` 2, `XInputSetState` 3, `XInputGetCapabilities` 4,
  `XInputEnable` 5, `XInputGetDSoundAudioDeviceGuids` 6,
  `XInputGetBatteryInformation` 7 and `XInputGetKeystroke` 8. Ordinals
  100, 101, 102 and 103 have no name. Hogwarts Legacy's main exe imports
  ordinals 2 and 3.
- **xinput1_2 and xinput1_1** (the same table): DllMain 1, `XInputEnable`
  2, `XInputGetCapabilities` 3, `XInputGetDSoundAudioDeviceGuids` 4,
  `XInputGetState` 5 and `XInputSetState` 6.

## What minwine's DLLs export

Each DLL exports those names at those ordinals, with no DllMain (D11).
Each export is an entry that jumps through the import of xinput1_4's
function of the same name (D770's form; `own_entry!`'s import form, D738).

- `XInputGetDSoundAudioDeviceGuids` is the exception. xinput1_4 does not
  have it, so the code moves from xinput9_1_0 into a guest library crate,
  `guest-dlls/xinput-legacy`, which all four DLLs link. Its behaviour is
  unchanged (D770).
- xinput1_3's ordinal 100 is exported without a name. It is xinput1_4's
  ordinal 100 (`XInputGetStateEx`, D453), imported by ordinal.
  guest-build now keeps `NONAME` on an alias given an ordinal
  (`Name = label @N NONAME` becomes `-export:Name=label,@N,NONAME`).
- xinput1_3's ordinals 101 to 103 are not exported, because xinput1_4
  does not export its own 101 to 104 either (D453). By the names the
  community gives them (inferred, none observed: the table has no names)
  they are the guide-button waits and the power-off call. A program that
  looks one up gets NULL and `ERROR_INVALID_ORDINAL`.

**Version differences.** Learn ("XInput Versions") documents two:

- XInput 1.4 has `XInputGetAudioDeviceIds` and not
  `XInputGetDSoundAudioDeviceGuids`, so the older DLLs have the latter.
- XInput 9.1.0's `XInputGetCapabilities` always reports the gamepad
  subtype and never `XINPUT_CAPS_WIRELESS`. This applies to xinput9_1_0,
  not to these DLLs. Learn says 1.3 has "correct subtype reporting".

Learn also says 1.4 "provides improved device capabilities reporting"
(the WIRELESS, FFB_SUPPORTED, PMD_SUPPORTED and NO_NAVIGATION flags).
Whether xinput1_3 sets these flags for a connected pad is not observed,
so minwine's 1_x DLLs answer as xinput1_4 does. This differs only for a
connected wireless or force-feedback pad, and is open. xinput9_1_0 still
jumps to xinput1_4's `XInputGetCapabilities` (D770), which reports
SDL's subtype and flags; the fixed answer Learn describes is a
difference that stays open there too.

**Bases** (`docs/abi.md`): xinput1_3 `0x3FF8_3C00_0000`, xinput1_2
`0x3FF8_3D00_0000`, xinput1_1 `0x3FF8_3E00_0000`. Each imports only
xinput1_4 (xtask's `GUEST_DLLS`).

**Fixture.** Case `m9_xinput` compares the probe's output with native run
r1, whose runner had no redistributable (`load-xinput1_3 absent 126`). A
new rule, REDIST, accepts "loaded 0" for these three DLLs and does not
compare their export lines. The new case `m11_xinput_redist` checks those
lines against the tables above.

## The bootstrap's prerequisite check (observed)

Hogwarts Legacy's UE4 bootstrap (`docs/m11-evidence/hogwarts-bootstrap/prerequisite-check.txt`)
reports the Visual C++ runtime missing unless all of these hold:

- `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64` opens with
  `KEY_READ`;
- its DWORD values `Major`, `Minor`, `Bld` and `Rbld` (a missing one
  counts as 0) are at least 14.24.28127.4;
- `msvcp140_2.dll` and `vcruntime140_1.dll` load (`LoadLibraryW`, then
  from the bootstrap's folder).

It reports DirectX missing unless `XINPUT1_3.DLL` loads.

With this decision the DLLs load. minwine's registry has no such key, so
the Visual C++ line still shows. Whether to add the key, and with which
values, is left to the user and is not decided here.

## The absent DLLs (D735)

`docs/absent-dlls.txt` gains three entries:

- `msvcp140_2.dll`: the bootstrap loads it and calls nothing in it.
- `x3daudio1_7.dll`: the main exe imports `X3DAudioInitialize` and
  `X3DAudioCalculate`. Run r3 ended with "x3daudio1_7.dll not found".
- `xapofx1_5.dll`: the main exe imports `CreateFX`.

**Ledger.** As D735 requires, x3daudio1_7 and xapofx1_5 get `tier later`
and `plan * later` lines and rules `absent-x3daudio1_7` and
`absent-xapofx1_5`. msvcp140_2 gets none: no reference list has its
exports, so it has no ledger rows, and the generator refuses a rule that
owns no row. The three XInput DLLs are tracked `later`, with their
reference exports planned for M11, under the POST rule `input-m11`, as
xinput9_1_0 is under `input-m10`.

## Rules out

- Loading Steam's `xinput1_*.dll` copies, now or under a later D444
  decision.
- Exporting xinput1_3's ordinals 101 to 103 before xinput1_4 has them.
- Success stubs for X3DAudio or XAPOFX. A call to them ends the process
  through D735's thunk, which shows how far the game gets. Implementing
  them is separate work.
- A VC++ runtime registry key without the user's decision.

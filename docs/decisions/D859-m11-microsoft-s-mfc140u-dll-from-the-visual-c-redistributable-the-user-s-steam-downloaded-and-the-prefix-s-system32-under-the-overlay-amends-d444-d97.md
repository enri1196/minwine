# D859. M11: Microsoft's mfc140u.dll from the Visual C++ redistributable the user's Steam downloaded, and the prefix's System32 under the overlay (amends D444, D97)

- **Status:** active
- **Recorded:** 2026-12-13
- **Milestone:** M11
- **Amended by:** D928, D1140, D1198, D1215
- **Superseded by:** —

Under `minwine run --steam`, minwine takes Microsoft's own `mfc140u.dll`
from the Visual C++ v14 x64 redistributable that the user's Steam
downloaded (`Steamworks Shared/_CommonRedist/vcredist/<year>/VC_redist.x64.exe`),
unpacks it in Rust, and puts it in the prefix's `C:\Windows\System32`,
where Microsoft's installer puts it. minwine never ships or downloads a
Microsoft redistributable. Without Steam, or without that file, nothing
is unpacked and MFC stays missing, as before: the loader reports the
missing DLL. Under the `--system32` overlay (D97), the guest's
`C:\Windows\System32` now also answers, read-only, for the names the
overlay lacks, from the prefix's own System32: minwine's own DLL set
still wins for every name it has. The user made the call on 2026-12-13:
build D444 item 2 now, starting with `mfc140u.dll`, and do not rewrite
MFC.

This is the decision D444 item 2 promised: "how they are found and
unpacked gets its own decision when built". D444 is amended.

## Why

The Last of Us Part I calls a NULL function pointer that belongs to its
bundled Razer `CChromaEditorLibrary64.dll` (r21, the D854 report; D857's
open notes). That DLL imports 224 functions from `mfc140u.dll`, which
minwine did not have, so it did not load (inferred from its import table
and the loader's missing-DLL report). On Windows, `mfc140u.dll` comes
with the Visual C++ redistributable, which Steam installs for the game
from that folder.

## Finding the bundle (`crates/steam`, `common_redist`)

- **The Steam roots:** `$STEAM_COMPAT_CLIENT_INSTALL_PATH` (what Steam
  gives a compatibility tool, D813), then `~/.steam/root` and
  `~/.local/share/Steam`, links resolved, each once.
- **The library folders:** each root, then the `"path"` values of its
  `steamapps/libraryfolders.vdf`.
- **The file:** `steamapps/common/Steamworks Shared/_CommonRedist/vcredist/<year>/VC_redist.x64.exe`
  of any library; the highest year folder that has it wins, the first
  library on a tie. Year folders without that file (2012 and 2013 hold
  `vcredist_x64.exe`, an older runtime without MFC 14) are skipped.
- **Only read.** Steam's files are never changed.

## Unpacking (`crates/redist`)

The layout relied on is the one observed in Steam's copy, which is
Microsoft's 14.52.37025.0 bundle (the same SHA-256 as D855's download):
`docs/m11-evidence/vc-redist/steam-copy.txt`. Nothing comes from Wine or
from Wine's sources; the MSI database is not read.

- **The Burn bundle** (`burn`): a PE image with a `.wixburn` section
  (magic `0x00F14300`, version 2, container format 1 = cabinet, the
  containers' sizes). Container 0 starts at the stub size. The others
  start where the original signature ends (its offset and size are in
  the section) and follow each other. Each must start with `MSCF`. A
  different magic, version or format is refused.
- **The cabinets** (`cab`, [MS-CAB]): one cabinet, not part of a set;
  folders stored or MSZIP ([MS-MCI]). LZX and Quantum are refused. A
  signed cabinet's trailing signature is ignored (`cbCabinet` bounds it).
  Block checksums are not checked: the DLL is checked instead. The
  `CFHEADER`, `CFFOLDER`, `CFFILE` and `CFDATA` structures are typed
  (`nt_types::abi_struct!`, offsets from [MS-CAB]), as D716 and D721
  require of byte layouts.
- **MSZIP** is decoded with `zune-inflate` 0.2.54 (MIT, Apache-2.0 or
  Zlib, pure Rust), already in the workspace through `zune-png` and now a
  direct dependency of `crates/redist`, pinned, no default features. It
  has no preset-dictionary API, so each block's stream is decoded with
  the folder's last 32 KiB of output in front as a stored deflate block.
  The user's rule "reuse base crates, ask before new" is kept: no crate
  is added to `Cargo.lock`.
- **The DLL** (`vc`): from the payload containers, the first package
  cabinet whose files include `<name>_amd64` (the MSI `File` key, as the
  observed package cabinets name them; the ARM64 package has
  `<name>_arm64`). It must start as a PE32+ x64 DLL. Its file version is
  read from its `VS_FIXEDFILEINFO`.

## Which DLLs

Only `mfc140u.dll`, MFC's Unicode library, which the Razer DLL imports.
Not taken: `mfc140.dll` (the MBCS library; no target imports it),
`mfcm140*.dll` (C++/CLI; .NET is a non-goal), the `mfc140<lang>.dll`
resource DLLs (MFC falls back to the resources in `mfc140u.dll` itself),
and the C runtime DLLs, which minwine implements (`msvcp140.dll`,
`vcruntime140*.dll`, D855). Adding a DLL is a change to
`redist::vc::MFC` with a note here.

## Where it goes, and when

- **The prefix's `C:\Windows\System32`** (`drive_c/Windows/System32`),
  the folder Microsoft's installer writes. Under `--system32`, that
  folder was hidden by the overlay; now a name the overlay lacks is
  looked up there (open, attributes, directory listings), so programs
  see one System32. The overlay keeps every name it has (minwine's own
  DLL set wins, D821's set is unchanged), a new file still goes to the
  overlay, and D848's hidden names stay hidden. Without the overlay the
  prefix's System32 is the guest's, as before.
- **Not a minwine cache:** a cache outside System32 would need a loader
  search step Windows does not have, and `GetModuleFileName` would name
  a path no Windows install has.
- **When:** at every `minwine run --steam`, after the Steam client DLLs
  (D787). A marker beside `drive_c`, `.redist-vc-x64`, records the
  bundle's path, size, modification time and SHA-256, and each DLL's
  name, version and SHA-256. While the path, size and time match and the
  DLLs are there, the bundle is not read, so the step costs a `stat`.
  Otherwise the bundle is hashed; an unchanged hash only updates the
  marker, a new one is unpacked (about 0.04 s in release), so a Steam
  update of the redistributable is taken at the next launch.
- **Never over a file no bundle gave:** the DLL is written where
  missing, and replaced only when the prefix's file is the one an
  earlier bundle gave (its SHA-256 is in the marker). Another file of
  that name stays, and the run says so.
- **Failures don't stop the run.** A bundle that cannot be read is one
  line on standard error (`minwine: redist: ...; MFC stays missing
  (D859)`), and the program starts without MFC.

## Consequences

- `mfc140u.dll` 14.52.37025.0 is in the TLOU prefix's System32. Its
  imports that minwine lacks are not implemented here. Missing static
  imports bind to logging thunks that end the process when called
  (invariant 5); delay-loaded ones fail when called. Of 1004 imports,
  299 are missing (198 static, 101 delay-loaded): the summary is in
  `docs/m11-evidence/vc-redist/steam-copy.txt`, the full list in
  `mfc140u-missing-imports.tsv` beside it.
- TLOU's first run with it (r22) gets past the missing DLL: the run
  ends at `kernel32.dll!GetProfileIntW is not implemented`, an import
  only `mfc140u.dll` has among the game's modules. Implementing MFC's
  missing imports is separate work.
- Runs without `--steam` (tests, conformance, `minwine run` of a plain
  program) are unchanged.
- A future redistributable (DirectX June 2010's `d3dx9_*`, XAudio 2.7)
  reuses `burn` and `cab` where its layout matches, and gets its own
  entry for what is taken.

## Rules out

- Shipping, downloading or caching Microsoft DLLs anywhere but the
  user's prefix.
- Running the installer, or reading its MSI tables for install rules.
- Writing to Steam's folders.
- Rewriting MFC in minwine.

## Amends

- **D444** item 2: the finding and unpacking rules above.
- **D97**: `--system32 DIR` is no longer the whole of
  `C:\Windows\System32`; the prefix's System32 answers for the names it
  lacks.

# D878. M11: `msvcp140_1.dll` joins `mfc140u.dll` from the Visual C++ redistributable the user's Steam downloaded (amends D859)

- **Status:** active
- **Recorded:** 2026-12-14
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

Under `minwine run --steam`, minwine takes Microsoft's `msvcp140_1.dll`
from the same Visual C++ v14 x64 redistributable as `mfc140u.dll` (D859),
and puts it in the prefix's `C:\Windows\System32` beside it. The DLL list
in `redist::vc::MFC` gets this one entry. The user made the call on
2026-12-14 ("Yes, load it from the redist"), after the first launch of the
test program ended with the missing DLL.

This is the note D859 asks for when a DLL is added: "Adding a DLL is a
change to `redist::vc::MFC` with a note here."

## Why

The launch of the test program under the minwine compatibility tool ended
with the log line `minwine: msvcp140_1.dll not found` (a launch log in the
tool's compatibility data folder). A DLL in the program's folder imports
`MSVCP140_1.dll` (checked with the MinGW objdump, the import table of each
DLL in that folder). minwine ships `msvcp140.dll`, `msvcp140_2.dll`,
`vcruntime140.dll` and `vcruntime140_1.dll`, but not `msvcp140_1.dll`, so
that DLL fails to load.

The redistributable has it: `msvcp140_1.dll_amd64` is in the package cabinet
`a4` of Steam's copy (14.52.37025.0, the same bundle D859 reads), beside
`msvcp140.dll_amd64`. The cabinet listing was checked with `cabextract -l`.

## Why it is a list entry, not a new mechanism

The redistributable is read in place, never run, as D859 requires. Running
the installer, or the MSI, stays out of scope (D874 covers installers a
program runs, not this). Taking the next DLL is a line in `MFC` plus a test,
and `install_vc_redist` takes every name in that list at each launch, so
the DLL arrives on the next `minwine run --steam` without a new step.

## Consequences

- The prefix's `System32` gets `msvcp140_1.dll` 14.52.37025.0 (name and
  version as the bundle gives them). It is not minwine's own DLL: minwine has
  no `msvcp140_1.dll` in its guest set, so the name is taken from the
  redistributable, as `mfc140u.dll` is.
- The marker `.redist-vc-x64` lists the new DLL. A prefix written before this
  decision has no entry for it, so `install_vc_redist` unpacks the bundle on
  its next launch: one `redist:` line per DLL is printed, as before.
- Its imports that minwine lacks bind to logging thunks (invariant 5), as
  D859 describes for `mfc140u.dll`. The program may still fail later on a
  missing export. The launch does not prove that the DLL loads.
- A Steam update of the redistributable is taken at the next launch, as
  before.

## Rules out

- Shipping or downloading `msvcp140_1.dll` outside the user's prefix.
- Writing our own `msvcp140_1.dll` as a guest DLL for this launch. That is a
  separate decision if the redistributable's copy proves unworkable.
- Taking any other DLL from the redistributable without a note here.

## Amends

- **D859**: `redist::vc::MFC` lists `msvcp140_1.dll` beside `mfc140u.dll`.
  D859's text stays as it was decided; the list in this entry is the
  current one.

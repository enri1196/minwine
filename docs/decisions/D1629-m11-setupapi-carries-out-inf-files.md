# D1629. setupapi.dll carries out INF files, over crates/inf (amends D764, D1187)

- **Status:** active
- **Recorded:** 2026-12-30
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** minwine's `setupapi.dll` reads INF files and carries out their
install sections, commits file queues and opens cabinets. `crates/inf` has the
parser and the rules of which file goes where, tested on the host. With it
Microsoft's DirectX setup of June 2010 installs its DLLs, which D1187 left open
(`docs/m11-evidence/dxsetup/README.md`).

- **Directives:** `CopyFiles`, `RenFiles`, `DelFiles`, `DelReg` and `AddReg`. A
  section that asks for any other directive that changes something (`LogConfig`,
  `UpdateInis`, `UpdateIniFields`, `Ini2Reg`, `BitReg`, `RegisterDlls`,
  `UnregisterDlls`, `ProfileItems`, `CopyINF`, `Needs`) fails with
  `ERROR_CALL_NOT_IMPLEMENTED` before anything is changed, and the log names it.
- **Versions.** A copy that compares versions takes a source that is still in its
  cabinet out into a temporary file first. A source that cannot be taken out is an
  error of the copy, and the target is not written over.
- **Registry views.** The `64KEY` and `32KEY` flags hold for the deletion of keys as
  for everything else.
- **Where the files go.** System32 and SysWOW64 of the prefix (D859). minwine's own
  DLLs go on winning over a file of the same name there (D859, D1215).
- **No signature is asked** of an INF or its files, since minwine keeps no
  catalogues. Windows warns about or refuses an unsigned driver package; the
  sections run here are applications' ones.
- **The default callback** shows no window. An error ends the queue, except for a
  file to delete or rename that is not there; a newer target stays. Windows asks the
  user.

**From Microsoft's documentation:** the syntax, the directives, the `SP_COPY_*`
styles, the notifications and their order, and the flags of `AddReg` and `DelReg`.

**Inferred, not observed on Windows:**
- an `AddReg` line with `FLG_ADDREG_DELREG_BIT` (0x8000) is carried out as a
  `DelReg` line: the flag's name and `setupapi.h` say so, Learn does not;
- `FLG_DELREG_MULTI_SZ_DELSTRING` compares without case, takes out every equal
  string, and leaves an empty `REG_MULTI_SZ` where none is left;
- an unknown `DelReg` operation gives error 120, and the line `delreg-operations`
  in the log;
- a source without a version counts as older than any.

**Not here** (`docs/status.md`): the directives above, files compressed on their own
(`name.dl_`), `SPFILENOTIFY_NEEDMEDIA`, a copy put off to the next start, cabinets
in a set, and `SetupQueryRegisteredOsComponent` with its two relatives, which
DirectX's setup looks up and does without.

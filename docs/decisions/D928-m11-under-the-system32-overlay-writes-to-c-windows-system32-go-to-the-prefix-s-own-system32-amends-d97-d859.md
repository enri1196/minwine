# D928. M11: under the System32 overlay, writes to C:\Windows\System32 go to the prefix's own System32 (amends D97, D859)

- **Status:** active
- **Recorded:** 2026-12-15
- **Milestone:** M11
- **Amended by:** D1140, D1215
- **Superseded by:** —

**Decision.** Under the `--system32` overlay, a change to a name directly in `C:\Windows\System32` is made in the prefix's own `drive_c/Windows/System32`, never in the overlay directory. That covers a new file or folder, an open that can write the file (write or append access, or a superseding or overwriting disposition), and an open with `DELETE` access (a delete, a delete on close, the source of a rename). A rename or hard link whose target is such a name also lands in the prefix. Which file a read sees does not change: the overlay's file wins for every name it has, and the prefix's answers for the rest (D859). The user made the call on 2026-12-15, after the VC++ runtime run of slice 3e below.

## Why

`steam-compat` always runs a game with `--system32 <tool>/guest/system32` (`crates/cli/src/compat.rs`). Before this entry, the VFS resolved every `C:\Windows\System32\<name>` in the overlay, for writes too. Installer slice 3e ran `msiexec /i vc_runtimeMinimum_x64.msi /quiet NOVSUI=1 MSIFASTINSTALL=7` (D921's exit) under the overlay, with a scratch copy of the build's `guest/system32`. The install succeeded, and it changed that directory:

- it replaced minwine's own `msvcp140_2.dll`, which has no version resource (D925's versioning rules: a versioned file replaces an unversioned one);
- it added 9 of Microsoft's DLLs (`concrt140.dll`, `vcomp140.dll` and the rest).

That directory is minwine's installation, shared by every prefix. D97 calls the overlay a development overlay for testing builds "without changing installed files"; D859 already made the prefix's System32 answer, read-only, for names the overlay lacks, so that Microsoft's DLLs placed in the prefix load. Writes going to the prefix is the other half of that rule.

The three options put to the user:
- the prefix, as above (chosen);
- the prefix for new names, but `STATUS_ACCESS_DENIED` for a write to a name the overlay has, which fails the VC++ install at `msvcp140_2.dll`;
- no change, with 3e run only against a scratch copy of the overlay.

## How it works (`crates/nt-layer/src/vfs.rs`)

- **A new name** directly in `System32` is created in the prefix's System32.
- **An existing name the overlay has**, opened to change it, is first copied into the prefix's System32 (the whole file, or an empty file for a superseding or overwriting disposition, whose content is replaced anyway). The open then works on that copy. The guest sees `FILE_OVERWRITTEN` or `FILE_SUPERSEDED`, as for any existing file.
- **A name only the prefix has** is opened there, as D859 already did.
- **A rename or hard link** to a name directly in `System32` makes the name in the prefix's System32.
- **Walking a path below `System32`**: a first component the overlay lacks is looked up in the prefix's System32, so a folder an installer creates there can be used (`System32\<folder>\<file>`). The overlay has no folders today.

Consequences:
- After a change to a name the overlay has, a read of that name still finds the overlay's file. An installer's `msvcp140_2.dll` sits in the prefix, unused while minwine has its own. Without the overlay, or once minwine drops the name, the prefix's file is the one found.
- A delete of a name only the overlay has deletes the prefix's copy it makes first, so the name is still there afterwards. minwine's own DLLs cannot be removed from inside a prefix.
- Without an overlay nothing changes: `C:\Windows\System32` is the prefix's folder (D97).

## What this rules out

- Writing to the overlay directory from a guest. A developer who wants a changed DLL in it rebuilds, as before.
- Copying the whole overlay into the prefix. Only the names a guest changes are copied.

# D424. Family sections as arena objects, and the arena version in D421 and D423

- **Status:** active
- **Recorded:** 2026-11-27
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** D421's named sections are built for families, as follows:
- **The backing file.** Every named pagefile section of a process whose
  prefix has a `run/sections/` directory is backed by a file there, not a
  memfd: `O_EXCL`, mode 0600, named by a 64-bit id (the host pid in the high
  half, a per-process counter in the low one) as 16 hex digits.
- **The arena object.** In a family, the section is an arena object of a
  new kind, `Section` (5). Its slot holds the protection in `O_A`, the file
  id in `O_X0` and the exact size in `O_X1`. Its name is entered in the
  catalog (D273), and a member's reference is a bit of the object's
  reference bitmap, as for events.
- **Promotion.** A named section made before the family exists enters the
  catalog when the family is made, as named events do. Its file already
  exists, so the views it has keep working.
- **Opening.** `NtOpenSection`, or `NtCreateSection` with `OBJ_OPENIF`, of
  another member's section takes a reference under the arena lock, then
  opens the file in the lock-free phase that creation already used, so no
  host call runs under the NT-layer lock.
- **The file goes with the last reference:**
  - the family's, for a section in the catalog: the member that drops the
    last reference unlinks it, and so does the sweep of a dead member;
  - the process's own last handle, for one that never entered a catalog.

This also corrects D421 and D423, whose bodies stay as written:
- The arena is at layout version 2 (D276, D277), not 1.
- D423's two member fields (bytes 20 to 31 of a member slot) and this
  entry's object kind 5 do not change the version: version-2 code never read
  those bytes, and treats an unknown kind as no sync object.

## Context

The launcher fixture's B3 check (a named section shared both ways between
launcher and game, `docs/launcher-plan.md` §6) failed under minwine. It now
passes and is off the case's `xfail` list.

## Known limits

- **Leaked files.** A file outlives its section if:
  - the only process holding a never-shared section is killed; or
  - every member of a family dies before any of them sweeps.

  Nothing removes such files yet. A cleanup is left for when the region
  moves to the prefix (D421), where every process of the prefix can check
  which files are still referenced.
- **A creation race.** Two members creating the same name at the same moment
  can both pass phase 1. The later one then gets
  `STATUS_OBJECT_NAME_COLLISION` in phase 3, even with `OBJ_OPENIF`, instead
  of opening the winner's section.
- **Write-back.** `run/sections/` is on the prefix's file system, so pages
  written through a shared view are written back to disk like any mapped
  file's. A tmpfs location would avoid that I/O; it is not chosen here,
  because D421 placed the files in the prefix.
- **Without the directory.** A process whose prefix cannot hold
  `run/sections/` keeps memfd-backed named sections, which stay in that
  process.

## Rules out

- A section shared between members by passing descriptors (D273).
- An arena version change for kind 5 or D423's fields.

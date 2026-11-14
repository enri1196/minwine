# D301. M9 Task 16: a removed name's extended record keeps its last known state (amends D300)

- **Status:** active
- **Recorded:** 2026-11-14
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** In a `FILE_NOTIFY_EXTENDED_INFORMATION` record of a name that
is gone (`FILE_ACTION_REMOVED` of a deleted name or of one moved out of the
watched tree), minwine reports the file's last known size, allocation,
attributes and times, as Windows does, not zeros as D300's default said. A
watch of the extended class keeps, with each cached name's device and inode,
a snapshot of the file's metadata, refreshed every time the watch sees the
name (created, moved in, renamed to, found by a scan, modified) and taken
for every name already there at the first walk. Allocation keeps minwine's
cluster rounding (D300's source, `files::sizes`). The user decided both on
2026-11-14. This amends D300 (its rule "the times, sizes and attributes are
0" for a name that is gone) by header only.

## Evidence

Native run `43623819638` of `m9-inherit-windows` (`programs=m9_dirnotify`),
built from `c036a43`, on `windows-2025` (Windows Server 2025 Datacenter 24H2,
build 10.0.26100.33674, runner image `win25-vs2026 20261103.298.1`);
`m9_dirnotify.exe` sha256
`d36b9f1f5f253cc37e3ae2c5215082551590a5686aed18741e029ec8ab3478fd`;
`m9 dirnotify: pass`, exit 0. Evidence `docs/m9-evidence/task16-s2-r1-windows/`.
The fixture's `extended` family removed `pre`, a 5-byte file that existed
before the watch: Windows printed `ext-03-size 5`, `ext-03-allocated 8`,
`ext-03-attributes 32`, `ext-03-times-nonzero 4`; minwine printed 0 for
each. Every other rule of D300 was confirmed by the same run: records at a
multiple of 8, `FileId` and `ParentFileId` equal to
`GetFileInformationByHandle`'s indexes (removed name included), the sizes on
both names of a rename, and the `ADDED` record of a file created and then
written showing size 0 (Windows' own value as well as minwine's race).

## The lag

The snapshot is the file's state at the watch's last sighting, not at its
removal. A file changed after it was last seen and then removed is
described as it was then. The watch sees a write only when its filter asks
for `SIZE` or `LAST_WRITE` (D297 asks inotify for `IN_MODIFY` only then) and
an attribute or time change only when its filter asks for one of the
attribute bits (`IN_ATTRIB`); with a filter of names only, the snapshot is
the one taken at the name's creation, move in, rename or the first walk.
Windows reports the state at the removal. The stat behind each snapshot is
made when minwine reads the event (D300's race): it may already show a
later state than the change that caused it.

## Recorded difference

**Allocation of a small file.** NTFS keeps a small file's data in its file
record and reports its allocation in 8-byte units: Windows printed
`ext-03-allocated 8` for the 5-byte file. minwine reports every file's
allocation in whole clusters (4,096 bytes for 1 to 4,096 bytes, as
`FileStandardInformation` and directory listings already do, D58), so it
would report 4096 there. The user decided on 2026-11-14 to keep the cluster
rounding and record this difference. The fixture prints that line as an
observe line; the size, attributes and times of the removed record are
checked.

## Consequences

- The inode cache (D300) becomes a cache of device, inode and metadata
  snapshot per name, with the same bound (2^20 names) and the same updates
  for renames, moves within the tree and removals.
- The snapshot is taken with the inode, so a cached name always has one; a
  name that was never cached (its stat failed, or the cache was full) still
  gets zeros and `FileId` 0, as D300 said.
- The fixture's `extended` family checks the removed record's size (5),
  attributes (32) and nonzero times (4) and keeps `allocated` as an observe
  line; a native run of the changed fixture is needed to confirm it.

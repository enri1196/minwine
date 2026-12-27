# D1413. M11: review of volumes, DOS devices, LZ files and backup streams

- **Status:** active
- **Recorded:** 2026-12-27
- **Milestone:** M11
- **Amended by:** D1416
- **Superseded by:** —

What the independent review of D1304 changed or found stated wrongly. It amends
D1304. Decided by the reviewing agent, and flagged for review in the pull
request.

## Corrections of D1304's text

- **A defined DOS device name lasts until the host restarts**, not until the
  prefix's last process ends: its key is volatile, and the registry drops
  volatile keys at the host's next start (D304). Windows keeps a name until the
  user logs off, so a program that defines a letter and ends finds it there on
  the next start. That is the nearer of the two and stays.
- **Mailslot names on other computers** (`\\computer\mailslot\...`) and
  broadcasts (`\\*\mailslot\...`) are not served: opening one fails with
  `ERROR_PATH_NOT_FOUND`. Learn describes both; minwine has no such network.

## Decisions

- **No volume is mounted among the host's files, whatever the path.** D1304
  refused only folders named by `Z:`. A folder below a mounted `Z:` or behind a
  host symbolic link of `C:` is one of the host's too, and `SetVolumeMountPoint`
  replaced that directory by a symbolic link. The host path of the folder's
  parent now decides (`ERROR_NOT_SUPPORTED`).
- **The list of mounted folders does not fill up.** Folders that are removed or
  moved leave their entry behind; when the 1024 are reached, those are dropped.
  Unmounting is never refused for want of room.
- **All defined names together take at most 4 MiB** in the registry; before, 1024
  names of 32000 characters made its file 59 MB for every process of the prefix.
- **`LZCopy` copies the size a plain file has when the copy begins.** A copy of a
  file to itself ends (it does under Wine; Learn does not speak of it).
- **`LZRead` into a buffer that cannot be written** raises the exception with the
  LZ handle usable, as under Wine. An LZ handle is no source for `LZInit`
  (`LZERROR_BADINHANDLE`, inferred).
- **`BackupSeek` into the eight offset bytes of a sparse block** makes the rest of
  the block be passed over: its place in the file is unknown (inferred).
- **Win32 codes** for `STATUS_INVALID_EA_NAME` (254), `STATUS_EA_LIST_INCONSISTENT`
  and `STATUS_EA_TOO_LARGE` (255) and `STATUS_EAS_NOT_SUPPORTED` (282), from the
  names in the SDK's `winerror.h`.

## Limits that stay

- A mounted folder that is moved goes on working and can be unmounted, but
  `FindFirstVolumeMountPoint` does not list it under its new name.
- `GetVolumePathName` of a path through a defined letter names the letter's root,
  also when a volume is mounted further down.
- `SetVolumeLabel` takes characters that no FAT label has (`*?/\|`); whether
  Windows does on NTFS is a question for the native run.

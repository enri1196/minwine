# D1304. M11: volumes, DOS devices, mailslots, LZ files, file names and backup streams

- **Status:** active
- **Recorded:** 2026-12-26
- **Milestone:** M11
- **Amended by:** D1413, D1416, D1443, D1444
- **Superseded by:** —

The first half of package P07 of the base API plan: 51 functions of kernel32,
NT calls 280 and 281, and more device names in the ones there were. Decided by
the agent building the package, and flagged for review in the pull request. The
other half (serial ports, computer names, recovery) is D1305. It amends D833,
D882 and D1196.

## Sources

Prototypes and structures are the SDK's and phnt's; behaviour is Microsoft
Learn's page of each function, with "Naming a Volume", "Creating a Backup
Application" and `WIN32_STREAM_ID`. The LZ file format is Stuart Caie's
description of SZDD
(<https://www.cabextract.org.uk/libmspack/doc/szdd_kwaj_format.html>). Which DLL
has which function is native run 49606840429's. What a `BACKUP_LINK` stream holds
is Microsoft's KB article Q234727's. No Wine or ReactOS source was opened. What
these do not say is marked *inferred* in the code, and the programs `m11_b_p07_*`
print much of it as `observe` lines, for a native run.

## What was decided

**Everything changes the prefix, never the host.** A device name, a mounted
folder and a volume label are values below `HKLM\SECURITY\minwine`
(`DosDevices`, volatile; `MountPoints`; `VolumeLabels`). The host's mounts,
file system labels and devices are not touched.

- **DOS device names** (amends D1196). `QueryDosDevice` lists C:, Z:, minwine's
  own names (`CON`, `CONIN$`, `CONOUT$`, `MAILSLOT`, `NUL`, `PIPE`), the volumes'
  and those that programs define. A name is defined for the whole prefix until
  its last process ends, one mapping on top of another (Learn). It may lead to
  any NT path, `\??\Z:\dev\...` too. It is looked up only when an open finds
  nothing by the name, through at most 32 names. `C:`, `Z:` and minwine's own
  names are `ERROR_ACCESS_DENIED`: Learn protects the names a system starts with
  from programs without administrator rights; that administrators cannot change
  them either is minwine's limit.
- **A drive letter a program defines** is a drive for `GetLogicalDrives`,
  `GetLogicalDriveStrings`, `GetDriveType` (`DRIVE_FIXED`) and
  `GetVolumePathName`. A letter that leads to a folder is no volume of its own.
- **Volume names** (amends D882). `\??\Volume{GUID}\...` and `\??\GLOBALROOT\...`
  open what they name.
- **Mounted folders** (amends D833). `SetVolumeMountPoint` makes an empty
  directory of C: a mount point reparse point (`IO_REPARSE_TAG_MOUNT_POINT`)
  that leads to C: or Z:. On the host it is a symbolic link with a marker of its
  own, so that it differs from a junction and from a link of the user's. Both volumes
  have their letter, so another letter is `ERROR_INVALID_PARAMETER` (Learn: a
  volume has one letter; the code is inferred). A folder of Z: is refused
  (`ERROR_NOT_SUPPORTED`), as it would change the host's files. Setting one, and
  listing them, needs an elevated token: Learn's Disk
  Management pages ask for an administrator; the code `ERROR_ACCESS_DENIED` is inferred.
- **Volume labels** are 32 characters at most (Learn) and need an elevated token
  (inferred).
- **`GetDiskSpaceInformation`** gives the host file system's numbers. What is
  the storage pool's is 0.
- **Mailslots** are D1301's. No name is `ERROR_PATH_NOT_FOUND` (known only from
  Wine), one that is no mailslot's `ERROR_INVALID_NAME`, one in use
  `ERROR_ALREADY_EXISTS` (both inferred).
- **LZ files.** 16 compressed files are open at once; their handles are small
  odd numbers, which no file's handle is. A file without the format's signature
  is read as it is. A position outside the file is `LZERROR_BADVALUE` and a file
  cut short `LZERROR_READ` (inferred). `LZCopy` does not copy file times.
- **The names of a file.** The host keeps how many names a file has, not which.
  `FindFirstFileNameW` therefore looks for them (`FSCTL_MINWINE_LINK_NAMES`): for
  a file of the prefix in the whole of its drive, for one of Z: only in its own
  directory, since a search of all the host's files takes too long. It stops when
  all are found, and logs when some were not. The name asked by comes first
  (inferred).
- **Short names.** minwine's drives have none: `AreShortNamesEnabled` says so,
  and `SetFileShortName` fails with `ERROR_SHORT_NAMES_NOT_ENABLED_ON_VOLUME`
  (inferred), but succeeds for the empty name (Learn).
- **Bandwidth.** No driver keeps reservations: both functions fail with
  `ERROR_INVALID_FUNCTION` (inferred).
- **`ReplaceFile`** without a letter, which Microsoft does not describe, is taken
  to be `ReplaceFileW` (inferred).
- **Backup streams.** `BackupRead` gives the security (without the audit list),
  the extended attributes, then the reparse point of a link opened as one or
  else the data, in this order (inferred). It reads a sparse file as plain data
  and tells no other names of a file. `BackupWrite` takes these, sparse blocks and
  links. Alternate data, object identifiers and what else the drives cannot keep
  is `ERROR_NOT_SUPPORTED`, logged; `BackupSeek` passes over it. A header may be
  moved in pieces, though Learn asks for a buffer larger than it.

## Limits

- No `WM_SETTINGCHANGE` is sent when a drive letter comes or goes.
- `NtOpenSymbolicLinkObject` does not see the names programs define.
- A program's own names do not hide `C:` or `Z:`, nor a file that is there.
- The handle that set a reparse point does not see it (D833): the host's link takes
  the directory's place. A new handle does.

## Left out

- `LZCloseFile` and `LZCreateFileW`: Microsoft documents neither.
- `OpenFile` stays as D1202 and D1240 have it.

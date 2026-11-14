# D58. Files, volumes and handles in the broker, M4 (M4)

- **Status:** active
- **Recorded:** —
- **Milestone:** M4
- **Amended by:** D302, D303
- **Superseded by:** —

- **Ids.** File ids (`FileInternalInformation`, `FileIdInformation`, directory entries) are synthetic, from 0x10000 in the order files are first seen, and stable for a process; host inode numbers never reach the guest. The volume is a fixed virtual one: serial 0x4D57494E, 64 GiB with 32 GiB free, 512-byte sectors, 4 KiB clusters, `NTFS` with case-preserved and Unicode names, on a `FILE_DEVICE_DISK` (the oracle says `FILE_DEVICE_DISK_FILE_SYSTEM`, so the type is in `ntdll_selfcheck`). Host disk sizes never reach the guest.
- **Attributes.** `FILE_ATTRIBUTE_DIRECTORY`, else `ARCHIVE`, plus `READONLY` when the owner-write bit is clear; setting `READONLY` clears it. Other attributes are not stored. Times come from the host and can be set.
- **Listings.** `NtQueryDirectoryFile(Ex)` lists `.` and `..`, then the entries in NTFS order (upcased, ordinal), at most `MAX_LISTING` (65536) per directory, with the six directory classes. The pattern is taken on the first call or a restart. `SL_INDEX_SPECIFIED` is `STATUS_NOT_SUPPORTED`.
- **Deletion and renames.** Delete-on-close needs `DELETE` access (`STATUS_INVALID_PARAMETER` otherwise); the file is unlinked when its last handle closes, if it is still the same host file. Disposition and rename classes, with and without `Ex`, work in `C:\work`; renames use `renameat2`, with `RENAME_NOREPLACE` unless replacing.
- **Locks.** `NtLockFile`/`NtUnlockFile` keep at most `MAX_LOCKS` (4096) byte ranges per process. Reads and writes respect them as on Windows: another file object's exclusive lock stops both, a shared lock stops every write. A lock that would have to wait is `STATUS_NOT_IMPLEMENTED` until M6 (one thread). The oracle's `NtLockFile` refuses an `IO_STATUS_BLOCK` and its reads ignore locks, so those checks are self-checks.
- **Handles.** `NtDuplicateObject` grants at most the source's access; `DUPLICATE_CLOSE_SOURCE` closes the source even on failure, as Windows does. Handles carry the inherit and protect-from-close flags (`NtQueryObject`/`NtSetInformationObject` `ObjectHandleFlagInformation`); closing a protected handle is `STATUS_HANDLE_NOT_CLOSABLE`. `NtQueryObject` answers basic, name, type and handle-flag information.
- **Information classes.** The file classes kernelbase and programs use are answered for files, directories, std streams (from the host fd's metadata) and devices; see `api/status.txt` for the list. Process: basic and cookie. System: basic and processor information.
- **Namespace.** A missing name directly in `C:\` or `C:\Windows\` (which exist on Windows) is `STATUS_OBJECT_NAME_NOT_FOUND`; deeper paths outside the roots stay `STATUS_OBJECT_PATH_NOT_FOUND`. `C:\` and `C:\Windows` themselves cannot be opened, so they cannot be the current directory.
- **Status mapping.** The new statuses' Win32 codes were taken from the oracle (`ntdll_rtl`); exception codes such as `STATUS_ILLEGAL_INSTRUCTION` map to themselves, as on Windows.

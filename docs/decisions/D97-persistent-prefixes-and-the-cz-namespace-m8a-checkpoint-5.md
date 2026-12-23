# D97. Persistent prefixes and the C:/Z: namespace (M8a, checkpoint 5)

- **Status:** active
- **Recorded:** —
- **Milestone:** M8a
- **Amended by:** D289, D293, D859, D928, D1084
- **Superseded by:** —

- Default prefix: `$HOME/.local/share/minwine/prefix`, independent of XDG_DATA_HOME;
  `--prefix DIR` selects another persistent directory. Missing, empty or
  relative HOME is an error without an explicit prefix. No runtime cleanup
  deletes a prefix. Directory creation is idempotent across invocations.
- C: maps to `drive_c`; Z: maps to `/`. Initial cwd is the executable's real
  directory, translated to C: when inside drive_c, otherwise Z:. Image,
  command line, DLL search and PEB/LDR names use this same translation.
  Host paths must be representable as Windows UTF-16 paths; reject invalid
  UTF-8 and Windows-invalid components instead of lossy conversion.
- Initialize Windows/System32, Windows/Temp, Users/<name>/AppData/Local/Temp,
  ProgramData and Program Files. A Windows-compatible USER supplies <name>,
  otherwise use minwine. USERNAME/USERPROFILE/TEMP/TMP reflect this layout;
  --env remains the final case-insensitive override. Host library variables
  stay in the host environment and are not copied into the Windows block.
- On ordinary launches, install missing minwine DLL names from the build's
  guest/system32 directory using complete temporary copies and atomic
  no-replace links. Existing names (including case variants and user DLLs)
  are retained, never refreshed or overwritten. An installed prefix can run
  without the build DLL directory. --system32 DIR remains an explicit
  development overlay at C:\Windows\System32, bypassing installation; use it
  to test newer/debug builds without changing installed files.
- --work-dir DIR retains its explicit C:\work overlay and initial cwd.
  Without it there is no artificial app/work mount or temporary work tree.
  --keep is accepted as a deprecated no-op with a diagnostic: prefixes always
  persist. Options still stop at the executable.
- Ordinary openat follows host symlinks, including targets outside drive_c.
  Remove the containment-only Policy hook and root write restrictions;
  NT access masks, sharing, dispositions and file semantics remain enforced.
  NT dot components remain invalid; DOS normalization resolves them first.
  Unsupported streams remain STATUS_OBJECT_NAME_INVALID. Exact Linux spelling
  wins, otherwise choose the smallest bytewise case-insensitive match.
  Cache directory name lists using inode/device and nanosecond mtime/ctime;
  validate on lookup and invalidate after runtime mutations. External changes
  refresh the list. The namespace is not a security boundary.
- Conformance owns explicit disposable prefixes, puts exe/support DLLs in
  drive_c/app and uses the C:\work override. Pin its historical guest env
  explicitly, also in the oracle, to keep existing goldens. Benchmark and CLI
  fixtures likewise use runner-owned prefixes. No arbitrary prefix is cleaned.
  New namespace probes use only disposable fixture data. This checkpoint does
  not complete M8a or implement CRT, RWX/cache or benchmark comparisons.

The namespace audit found that the old NT layer validated ShareAccess bits but
never enforced conflicts. This checkpoint adds symmetric read/write/delete
sharing checks over live file objects by host device/inode, including narrowed
duplicates and C:/Z:/symlink aliases. Attribute-only opens do not participate.
A denied overwrite leaves contents intact; truncation happens only after the
sharing check. NtDeleteFile and replacement rename also check sharing. See
[Microsoft's NtCreateFile contract](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ntifs/nf-ntifs-ntcreatefile).
This remains per minwine process: neither sharing nor the existing byte-range
locks coordinate independent invocations or native Linux opens. Cross-process
NT object coordination remains future work. Host rename across filesystems
returns STATUS_NOT_SAME_DEVICE. The existing current-directory/LDR storage
bounds remain; overly long module names are rejected instead of silently
truncating PEB/LDR names. No syscall or structure layout changes.

Drive discovery and volume helpers also enumerate/accept C: and Z:.
NtQueryObject names use HarddiskVolume1 for C:, HarddiskVolume2 for Z:;
those native names can be reopened. Final-path DOS/NT/no-volume formatting
uses the handle's logical drive instead of always prepending C:. The existing
synthetic volume information is retained; Linux mount/subvolume topology is
not exposed. Normalized final paths still use the recorded logical file name;
resolving symlink targets to a different final DOS name remains unsupported.
The new oracle case checks volume roots and volume-relative name suffixes:
Wine sees this checkout as a separate Btrfs mount and may strip that mount
prefix for VOLUME_NAME_NONE. No host mount paths enter goldens. See
[GetVolumePathName](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getvolumepathnamew).

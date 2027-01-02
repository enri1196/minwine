# Registry storage of a prefix (format version 2)

This page specifies the files of `<prefix>/registry/` and the rules for
reading and writing them. The decisions behind them are in
[D304](decisions/D304-m9-task-18-prefix-registry-storage-hive-files-journal-checkpoints-and-cross-process-commits.md).
The code is `crates/registry`. NT semantics on top (handles, statuses,
predefined keys, `HKEY_CLASSES_ROOT` precedence, links) belong to M9 Task 19.

All integers are little-endian. A *name* (`str16`) is a `u16` count of UTF-16
units followed by the units, kept exactly as given: lone surrogates and NULs
included. *Bytes* (`bytes32`) are a `u32` length followed by the bytes. An
*optional* field is a `u8` (0 absent, 1 present) followed by the field when
it is present. Checksums are CRC-32C (Castagnoli, reflected polynomial
`0x82F63B78`, initial value and final XOR `0xFFFFFFFF`; `"123456789"` gives
`0xE3069283`).

## Files

| File | What it is |
|---|---|
| `shared` | 4 KiB, mapped shared by every process: change sequences, change counters, locks |
| `machine.hive`, `machine.log` | `\REGISTRY\MACHINE` (`HKEY_LOCAL_MACHINE`) |
| `user.hive`, `user.log` | `\REGISTRY\USER\<SID>` (`HKEY_CURRENT_USER`) |
| `classes.hive`, `classes.log` | `\REGISTRY\USER\<SID>_Classes`, the user's half of `HKEY_CLASSES_ROOT` |
| `authroot.stamp` | which CA bundle the `AuthRoot` store was imported from ([D1061](decisions/D1061-m11-an-unchanged-ca-bundle-is-imported-once-per-prefix-amends-d863.md)); not part of the format |
| `*.hive.tmp`, `*.log.tmp` | a checkpoint being written; a leftover is deleted by the next process that locks its hive |

`HKEY_CLASSES_ROOT` is the classes hive layered over the machine hive's
`SOFTWARE\Classes`. The user hive's `Software\Classes` is a link key whose
`SymbolicLinkValue` names the classes hive.

## `shared`

| Offset | Size | Field |
|---:|---:|---|
| 0 | 8 | magic `MWREGSHM` |
| 8 | 4 | version, 1 |
| 16 | 16 | the boot id the page was last reset in |
| 64 + 64·h | 8 | hive *h*'s published sequence (0 machine, 1 user, 2 classes) |
| 72 + 64·h | 4 | hive *h*'s change counter, a futex word |
| 76 + 64·h | 4 | hive *h*'s files generation: raised by whoever replaces the hive's checkpoint or journal (D311) |
| 48 | 4 | the store's change counter, raised by every commit of any hive, a futex word (D306) |

Locks are open-file-description locks on single bytes of this file. Byte 0
is the store lock (creation and the page's set-up). Byte 1 + *h* is hive
*h*'s lock: exclusive to commit, flush, checkpoint or repair; shared to
catch up. The page is only a cache. A process that finds another boot id
there zeroes the sequences and writes its boot id, under the store lock.

## Checkpoint (`<hive>.hive`)

| Field | Type |
|---|---|
| magic | 8 bytes `MWREGHIV` |
| version | `u32` 2 (1 is still read: no control flags and marks, D305) |
| hive kind | `u32` (0 machine, 1 user, 2 classes) |
| hive id | 16 bytes, random at creation; the journal must carry the same |
| sequence | `u64`: the last record the checkpoint contains |
| next key id | `u64` |
| boot id | 16 bytes: the boot it was written in |
| seed level | `u32` |
| key count | `u32` |
| identity | `str16`: the NT path the hive is mounted at |
| keys | *key count* keys, in preorder: the root first, every parent before its subkeys |
| checksum | `u32`: CRC-32C of every byte before it |

A key:

| Field | Type |
|---|---|
| id | `u64` (the root is 1) |
| parent | `u64` (0 for the root) |
| flags | `u32`: 1 volatile, 2 link |
| boot id | 16 bytes: a volatile key's boot (zero for a persistent key) |
| last write | `u64` FILETIME |
| user flags | `u32` |
| control flags | `u32` (version 2) |
| high-water marks | 4 × `u32` (version 2): longest subkey name and class (units), value name (units), value data (bytes) |
| name | `str16` (empty for the root) |
| class | optional `str16` |
| security descriptor | optional `bytes32` |
| value count | `u32` |
| values | each: name `str16` (empty is the default value), type `u32`, data `bytes32` |

## Journal (`<hive>.log`)

Header, 64 bytes:

| Offset | Size | Field |
|---:|---:|---|
| 0 | 8 | magic `MWREGLOG` |
| 8 | 4 | version, 2 (1 is still read) |
| 12 | 4 | hive kind |
| 16 | 16 | hive id |
| 32 | 8 | base sequence: the checkpoint's sequence it continues |
| 40 | 8 | durable length: the file's length at its last flush |
| 48 | 12 | zero |
| 60 | 4 | CRC-32C of bytes 0 to 59 |

Then records, back to back, from offset 64:

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | length of the whole record (44 to 80 MiB) |
| 4 | 4 | CRC-32C of bytes 8 to the end of the record |
| 8 | 8 | sequence: the previous record's plus one (the first is base + 1) |
| 16 | 16 | boot id of the writer |
| 32 | 8 | FILETIME of the commit: the last write time it sets |
| 40 | 4 | operation count |
| 44 | … | operations |

Operations, each a `u8` tag and its fields:

| Tag | Operation | Fields |
|---:|---|---|
| 1 | create key | id `u64`, parent `u64`, flags `u32`, name `str16`, class optional `str16` |
| 2 | delete key | id `u64` |
| 3 | rename key | id `u64`, name `str16` |
| 4 | set value | key `u64`, name `str16`, type `u32`, data `bytes32` |
| 5 | delete value | key `u64`, name `str16` |
| 6 | set last write | key `u64`, FILETIME `u64` |
| 7 | set user flags | key `u64`, flags `u32` |
| 8 | set security | key `u64`, optional `bytes32` |
| 9 | seed level | level `u32` |
| 10 | set control flags | key `u64`, flags `u32` (version 2) |

A record's operations apply all or none. Applying an operation also sets the
last write time of the key it changes to the record's FILETIME, and that of
the parent of a key created, deleted or renamed (D305): a value's set or
delete and user flags move the key's time; a rename moves only the parent's;
a write time is set as given; control flags and security move no time. A
value set to the type and bytes it already has is no change and is never
recorded.

## Keys, values and limits

- Names compare case-insensitively, unit by unit, through
  `RtlUpcaseUnicodeChar`'s table (Windows' own, D309). Subkeys are ordered
  persistent first, then volatile, each by upcased name (D305).
  Values are kept in creation order: a set of an existing value keeps its
  place, a delete closes the gap.
- A key id is never reused within a hive. A key with subkeys, and the root,
  cannot be deleted. Only volatile keys can be created below a volatile key.
- Limits (D305): a key name component of 1 to 256 units without `\`; a
  value name of up to 16,383 units; a class name of up to 32,767 units; 512
  keys deep below the root (the NT layer bounds the full path); a security
  descriptor of up to 64 KiB; value data of up to 1 GiB; a record of up to
  1 GiB + 1 MiB.
- Each key keeps the high-water marks of its subkeys' names and classes and
  its values' names and data: they grow, and a delete never lowers them.
- A volatile key lives until the host's boot id changes. Replay removes the
  volatile keys of other boots before it applies a record of a new boot, and
  loading removes those that are not of the current boot.

## Reading and writing

- **Read:** compare the hive's published sequence in `shared` with your own.
  If they are equal, your tree is current. Otherwise take the shared lock and
  catch up.
- **Catch up:** if `<hive>.hive` or `<hive>.log` is no longer the file you
  loaded (device and inode), load again. Otherwise apply the records from
  your position to the end of the file. Then raise the published sequence to
  yours if it is lower. The files need no look while the published sequence
  and the files generation are both what they were when you last found the
  files current: files are replaced only under the exclusive lock, which
  raises the generation, and only by a checkpoint after its commit is
  published or by the repair of one (D311). A process that loaded, without
  the exclusive lock, a checkpoint newer than its journal (step 4 of
  loading) loads again with the exclusive lock before it commits.
- **Commit:** take the exclusive lock, catch up, check the changes against
  that state, then append one record with one write. Raise the published
  sequence, add one to the change counter, wake its futex waiters, and
  unlock. Nothing is fsync'd.
- **Flush:** under the exclusive lock, `fdatasync` the journal, write the
  header with the new durable length, and `fdatasync` again. A process that
  committed flushes when it closes the store.
- **Checkpoint:** when a commit leaves the journal larger than 1 MiB and
  larger than the checkpoint, the writer, still under the lock:
  1. writes `<hive>.hive.tmp` and `fsync`s it;
  2. renames it over `<hive>.hive` and `fsync`s the directory;
  3. writes `<hive>.log.tmp` (header only, base = the checkpoint's sequence,
     durable length 64) and `fsync`s it;
  4. renames it over `<hive>.log` and `fsync`s the directory.

  Steps 2 and 4 each raise the files generation, as does the journal's
  replacement in step 4 of loading.

## Loading, recovery and corruption

1. Delete leftover `*.tmp` files (only with the exclusive lock).
2. Read the checkpoint. A bad magic, version, checksum or structure makes
   the hive **corrupt**.
3. Read the journal header. A bad header, another hive's id or kind, a base
   above the checkpoint's sequence, or a durable length past the end of the
   file makes it corrupt.
4. If the base is below the checkpoint's sequence, a checkpoint stopped
   between steps 2 and 4: the checkpoint holds everything. With the
   exclusive lock, replace the journal as in steps 3 and 4.
5. Otherwise apply the records in order. A record is *bad* in any of these
   cases: fewer than 44 bytes are left, its length is out of range, it runs
   past the end of the file, or its checksum fails. A bad record at or after
   the durable length ends the journal: with the exclusive lock, the file is
   cut there. Those commits are lost, as unflushed changes are lost on
   Windows. A bad record before the durable length, a record whose sequence
   does not follow, or one that does not apply makes the hive corrupt.
6. Remove the volatile keys that are not of the current boot.

A corrupt hive refuses every operation. Its files are never rewritten or
replaced. To start over, remove `<prefix>/registry/`.

**Creation**, under the store lock, when `machine.hive` is missing:

1. Remove every hive file left by a creation that never finished.
2. Draw the user SID, `S-1-5-21-a-b-c-1001` with random *a*, *b* and *c*.
3. Write the classes, user and machine hives, in that order. For each, write
   the journal (temporary file, then rename) and then the checkpoint
   (sequence 0, holding the seeds).
4. `fsync` the directory.

A missing file of a store whose `machine.hive` exists is corruption.
`minwine run` creates the store with the prefix when it is missing.

## Seeds (levels 1 and 2)

Seeds are added once per level, only where missing. They never overwrite a
value a program has set. Values of type `REG_SZ` and `REG_EXPAND_SZ` include
their terminating NUL; `REG_LINK` targets do not.

| Hive | Key | Values | Source |
|---|---|---|---|
| machine | `SOFTWARE`, `SYSTEM` | — | Microsoft Learn, "Registry Hives" |
| machine | `SOFTWARE\Classes` | — | Microsoft Learn, "HKEY_CLASSES_ROOT Key" |
| machine | `SOFTWARE\Microsoft\Windows NT\CurrentVersion` | `CurrentMajorVersionNumber` 10, `CurrentMinorVersionNumber` 0 (`REG_DWORD`); `CurrentVersion` "6.3", `ProductName` "Windows 10 Pro", `EditionID` "Professional", `InstallationType` "Client", `SystemRoot` "C:\Windows" (`REG_SZ`) | the emulated version, plan §4.4 and D59; the edition values are the Windows 11 Pro client's, as its run of `m9_version_probe` shows them (D604) |
| machine | `SOFTWARE\Microsoft\Windows NT\CurrentVersion` | `CurrentBuild`, `CurrentBuildNumber` "26100", `DisplayVersion` "24H2", `ReleaseId` "2009", `BuildBranch` "ge_release", `BuildLab` "26100.ge_release.240331-1435", `BuildLabEx` "26100.1.amd64fre.ge_release.240331-1435" (`REG_SZ`); level 8, replacing level 1's `CurrentBuild` and `CurrentBuildNumber` "19045" where a store still holds them | native run r1 of `m9_version_probe` (`registry-cv` lines, 10.0.26100); D595 |
| machine | `SOFTWARE\Microsoft\Windows NT\CurrentVersion` | `UBR` 8037, `BaseBuildRevisionNumber` 1 (`REG_DWORD`); `LCUVer` "10.0.26100.8037", `CompositionEditionID` "Enterprise", `CurrentType` "Multiprocessor Free", `SoftwareType` "System" (`REG_SZ`); level 9 | the client run of `m9_version_probe` (`registry-cv` lines, Windows 11 Pro, LCUVer 10.0.26100.8037); the update revision is the API set schema's; the client's build 26200 and `DisplayVersion` "25H2" are its enablement package's and not taken; no private value (`ProductId`, `DigitalProductId*`, `InstallDate`, `RegisteredOwner`, `BuildGUID`); D604 |
| machine | `SYSTEM\ControlSet001\Control\ProductOptions` | `ProductType` "WinNT" (`REG_SZ`), `ProductSuite` "Terminal Server" (`REG_MULTI_SZ`); level 9 | the client run (`registry-product-options` lines); D604 |
| machine | `…\CurrentVersion\ProfileList` | `ProfilesDirectory` "%SystemDrive%\Users" (`REG_EXPAND_SZ`) | the key: Microsoft Learn, Windows Client troubleshooting, "Renaming user account doesn't change profile path"; the value: to be compared natively by Task 19 |
| machine | `…\ProfileList\<SID>` | `ProfileImagePath` "C:\Users\\<user>" (`REG_EXPAND_SZ`), `Sid` (`REG_BINARY`) | the same article (`ProfileImagePath` under the SID's subkey); the prefix layout of D97 |
| machine | `SYSTEM\ControlSet001`; `SYSTEM\Select` | `Current`, `Default` 1 (`REG_DWORD`) | Windows' control-set layout; `Select`'s values to be compared natively by Task 19 |
| machine | `SYSTEM\CurrentControlSet` (link) | `SymbolicLinkValue` `\Registry\Machine\SYSTEM\ControlSet001` (`REG_LINK`) | Microsoft Learn, "HKLM\SYSTEM\CurrentControlSet\Control Registry Tree" (the key); [MS-RRP] "Symbolic Links" (link keys) |
| machine | `SYSTEM\ControlSet001\Hardware Profiles\0001` with its `Software` and `System` subkeys; `…\Hardware Profiles\Current` (link) | `SymbolicLinkValue` `\Registry\Machine\SYSTEM\ControlSet001\Hardware Profiles\0001` (`REG_LINK`); level 2 | Microsoft Learn, "HKEY_CURRENT_CONFIG" (an alias of `…\Hardware Profiles\Current`); D307 |
| machine | `SOFTWARE\Wow6432Node`, `SOFTWARE\Classes\Wow6432Node`; `SOFTWARE\Wow6432Node\Classes` (link) | `SymbolicLinkValue` `\Registry\Machine\SOFTWARE\Classes\Wow6432Node` (`REG_LINK`); level 2 | Microsoft Learn, "Registry Keys Affected by WOW64"; D305 |
| user | `Software` | — | Microsoft Learn, "Registry Hives" |
| user | `Software\Classes` (link) | `SymbolicLinkValue` `\REGISTRY\USER\<SID>_Classes` (`REG_LINK`) | Microsoft Learn, "HKEY_CLASSES_ROOT Key"; D304 |
| classes | `Wow6432Node`; level 2 | — | Microsoft Learn, "Registry Keys Affected by WOW64"; D305 |
| machine | `SYSTEM\ControlSet001\Control\MUI\UILanguages\en-US` | `LCID` 0x409, `Type` 0x111 (`REG_DWORD`); level 11 | native run r1 of `m9_uilang_probe` (`registry-hklm-mui-uilanguages-sub` lines, 10.0.26100); D667 item 2 |
| machine | `SYSTEM\ControlSet001\Control\Nls\Language` | `Default`, `InstallLanguage` "0409" (`REG_SZ`); level 11 | r1 (`registry-hklm-nls-language`); D667 item 2 |
| user | `Control Panel\Desktop\MuiCached` | `MachinePreferredUILanguages` (`REG_MULTI_SZ`, r1's 12 bytes: "en-US" and one NUL); level 11 | r1 (`registry-hkcu-desktop-muicached`); D667 item 2 |
| user | `Control Panel\International` | `LocaleName` "en-US", `Locale` "00000409", `sLanguage` "ENU", `iCountry` "1" (`REG_SZ`); level 11 | D107's locale as r1 holds it (`registry-hkcu-international`); D667 item 2 |
| user | `Control Panel\International\User Profile`; its `en-US` subkey | `Languages` "en-US" (`REG_MULTI_SZ`); `en-US`: `0409:00000409` 1 (`REG_DWORD`); level 11 | r1 (`registry-hkcu-international-userprofile`); D667 item 2 |
| machine | `SOFTWARE\Classes\CLSID\{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}`, `…\{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}`, each with `InprocServer32` | the default value "File Open Dialog" or "File Save Dialog" (`REG_SZ`); `InprocServer32`: the default value `%SystemRoot%\System32\comdlg32.dll` (`REG_EXPAND_SZ`), `ThreadingModel` "Apartment" (`REG_SZ`); level 12 | shobjidl.h's CLSIDs (SDK); the values are minwine's (inferred), so `CoCreateInstance` finds comdlg32's class object; D753 §4 |
| machine | `SOFTWARE\Classes\CLSID\{00021401-0000-0000-C000-000000000046}`, and under `SOFTWARE\Classes\Wow6432Node\CLSID` it and the two file dialog classes, each with `InprocServer32` | the default value "Shortcut", "File Open Dialog" or "File Save Dialog" (`REG_SZ`); `InprocServer32`: `%SystemRoot%\System32\shell32.dll`, in the 32-bit view `%SystemRoot%\SysWOW64\` with `shell32.dll` or `comdlg32.dll` (`REG_EXPAND_SZ`), `ThreadingModel` "Apartment" (`REG_SZ`); level 19 | [MS-SHLLINK] §2.1 (`LinkCLSID`); the values are minwine's (inferred), in level 12's shape; D1139 |
| machine | `SOFTWARE\Classes\Wow6432Node\CLSID\{BCDE0395-E52F-467C-8E3D-C4579291692E}` and its `InprocServer32` | the 64-bit key's values, with the server `%SystemRoot%\SysWOW64\MMDevApi.dll`; level 20 | the 64-bit view's source (D507, D512); the SysWOW64 path is inferred, D1147 |
| machine | `SOFTWARE\Classes\CLSID\{47D4D946-62E8-11CF-93BC-444553540000}` and `…\{3901CC3F-84B5-4FA4-BA35-AA8172B8A09B}`, and both under `SOFTWARE\Classes\Wow6432Node\CLSID`, each with `InprocServer32` | the default value `DirectSound Object` or `DirectSound 8.0 Object` (`REG_SZ`); the server `%SystemRoot%\System32\dsound.dll`, in the 32-bit view `%SystemRoot%\SysWOW64\dsound.dll` (`REG_EXPAND_SZ`), `ThreadingModel` `Both`; level 22 | `dsound.h` for the class identifiers; the rest inferred, D1188 |
| machine | `SOFTWARE\Classes\CLSID\{9A5EA990-3034-4D6F-9128-01F3C61022BC}` and the same under `SOFTWARE\Classes\Wow6432Node\CLSID`, each with `InprocServer32` | the default value `GameExplorer Class` (`REG_SZ`); the server `%SystemRoot%\System32\gameux.dll`, in the 32-bit view `%SystemRoot%\SysWOW64\gameux.dll` (`REG_EXPAND_SZ`), `ThreadingModel` `Both`; level 23 | `gameux.h` for the class identifier; the rest inferred, D1209 |
| machine | `SOFTWARE\Classes\CLSID\{B44392DA-499B-446B-A4CB-005FEAD0E6D5}` and the same under `SOFTWARE\Classes\Wow6432Node\CLSID`, each with `InprocServer32` | the default value `MFMediaEngineClassFactory` (`REG_SZ`); the server `%SystemRoot%\System32\mfmediaengine.dll`, in the 32-bit view `%SystemRoot%\SysWOW64\mfmediaengine.dll` (`REG_EXPAND_SZ`), `ThreadingModel` `Both`; level 25 | `mfmediaengine.h` for the class identifier; the rest inferred, D1660 |
| machine | `SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\X64` and `SOFTWARE\Wow6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\X64` | `Version` "v14.52.37025.00" (`REG_SZ`); `Installed` 1, `Major` 14, `Minor` 52, `Bld` 37025, `Rbld` 0 (`REG_DWORD`); level 15 | the Visual C++ v14 x64 redistributable 14.52.37025.0's Registry table (both components: the 32-bit and the 64-bit view), `docs/m11-evidence/vc-redist/observation.txt`; the version is `nt_types::redist::VC_RUNTIME`, which minwine's `msvcp140.dll`, `vcruntime140.dll` and `vcruntime140_1.dll` version resources also carry; D855 |
| machine | `SYSTEM\ControlSet001\Control\Session Manager\Environment` (`CurrentControlSet\Control\Session Manager\Environment`) | `PROCESSOR_ARCHITECTURE` "AMD64" (`REG_SZ`); level 16 | native run 49606840429 of `m11_msi_install_probe` (the fixture's AppSearch reads `ARCH` = `AMD64` from it); the host-dependent values of the key are not seeded; D929 |

# D305. M9 Task 19: NT registry keys, names, access and information classes (amends D304)

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** —
- **Superseded by:** —

**Decision.** The NT layer serves the registry calls of Windows 10 through a
new object type, `Key`, over the prefix store of D304. Its rules are the ones
measured on Windows in native runs r3 and r4 of M9 Task 19, not Wine's. The
runs are `43705079141`, `43706208473` and `43706215394`, with evidence under
`docs/m9-evidence/task19-*-windows/`. This entry also changes five rules of
D304's storage, by header amendment. The user's choices of 2026-11-15 apply:
the whole ledger of the task, an elevated administrator, and Windows' WOW64
redirection.

## Namespace

- `\REGISTRY` holds `MACHINE`, `USER` and `A`. `MACHINE` is the machine
  hive's root. `USER` holds the user hive as `<SID>` and the classes hive as
  `<SID>_Classes`. `A` holds application hives (D308). Loaded hives (D308)
  mount under `\REGISTRY\MACHINE` or `\REGISTRY\USER`.
  - Windows lists `.DEFAULT`, `S-1-5-18`, `S-1-5-19` and `S-1-5-20` under
    `USER` as well. minwine has no hives for those accounts and lists only
    the prefix user's two (a recorded difference).
  - `\REGISTRY`, `USER` and `A` are virtual keys. They can be opened,
    enumerated and queried by name, but not written.
- A name is resolved component by component, case-insensitively. Without
  `OBJ_CASE_INSENSITIVE` it is still case-insensitive (r3,
  `nt-open-upcased-no-ci`). Path rules:
  - An absolute name begins at `\REGISTRY`; `\??\HKLM` and anything else
    is `STATUS_OBJECT_NAME_NOT_FOUND`.
  - A relative name with no root is `STATUS_OBJECT_PATH_SYNTAX_BAD`.
  - A root that is not a key is `STATUS_OBJECT_TYPE_MISMATCH`.
  - An odd byte length is `STATUS_OBJECT_NAME_INVALID`. A bad
    `OBJECT_ATTRIBUTES` length or attribute bits are
    `STATUS_INVALID_PARAMETER`.
  - Empty components (`a\\b`) and a trailing `\` are skipped, while `.` and
    `..` are ordinary names.
  - `NtCreateKey` creates only the last component; a missing parent is
    `STATUS_OBJECT_NAME_NOT_FOUND`.
- **Links.** A key created with `REG_OPTION_CREATE_LINK` can hold only
  `SymbolicLinkValue` of type `REG_LINK`; any other value is
  `STATUS_ACCESS_DENIED`. Opening through a link follows its target, an
  absolute registry path, unless `REG_OPTION_OPEN_LINK` is given for the
  last component. A link from a user hive (user or classes) into the machine
  hive is `STATUS_ACCESS_DENIED`; the user-to-classes link is allowed (r3).
  At most 16 links are followed in one open, then
  `STATUS_NAME_TOO_LONG` (Windows' exact bound is not measured).
- **WOW64 (user).** `KEY_WOW64_32KEY` on an open or create sets the
  32-bit view, for that call and for every relative open through the handle
  it returns. Both flags together are `STATUS_INVALID_PARAMETER`.
  - In the 32-bit view, a component that names a redirected key goes to its
    `WOW6432Node` child: `SOFTWARE` becomes `SOFTWARE\Wow6432Node`, and
    `SOFTWARE\Classes\CLSID` and `Interface` become
    `SOFTWARE\Classes\WOW6432Node\…`. These are the cases measured in r3.
  - The shared keys are those of Microsoft's "Registry Keys Affected by
    WOW64": `SOFTWARE\Classes` itself and the others it lists.
  - The view bits are not part of the granted access. `RegQueryReflectionKey`
    reports reflection disabled, and `RegDisableReflectionKey` succeeds.

## Keys and storage (amends D304)

1. **Names** are 1 to 256 UTF-16 units: 257 is `STATUS_INVALID_PARAMETER`
   (r3), not D304's 255. Value names are up to 16,383 units, as D304 has it.
2. **Depth** counts the full path from `\REGISTRY`: at most 512 components
   (r3, `limits-depth-made-and-error`). D304's 512 keys below a hive's root
   become a bound per hive. The machine hive allows 510 below its root, the
   user and classes hives 509.
3. **Enumeration** lists the persistent subkeys by upcased name, then the
   volatile ones by upcased name (r3, r4). Values stay in creation order,
   as D304 has it, and a replace keeps the value's place and spelling.
4. **Times.** A subkey's create, delete or rename moves its parent's last
   write time. A value's set or delete moves its key's time. A change of
   user flags moves it too. A rename does not move the renamed key's own
   time. Setting a value to the type and bytes it already has changes
   nothing: no record, no time, no notification. A new type with the same
   bytes is a change (r3, r4).
5. **Kept per key:** the high-water marks of `RegQueryInfoKey` and
   `KeyFullInformation`. These are the longest subkey name and class, and
   the longest value name and data. They grow and are never lowered by a
   delete (r3: `buf-info-maxname-after-delete 40`). Also kept: the user
   flags (`KeyWow64FlagsInformation`) and the control flags
   (`KeyControlFlagsInformation`), each 32 bits. The checkpoint format
   becomes version 2 (the marks and control flags are stored with each
   key; a new journal operation sets the control flags). Stores written by
   version 1 exist (`minwine run` makes them since Task 18): version 1
   checkpoints and journals are still read, the marks computed from the
   key's contents at load, and the next checkpoint is version 2.
6. Value data has no 64 MiB bound: Windows accepted 64 MiB + 1 (r4). The
   bound becomes 1 GiB of data and 1 GiB + 1 MiB per record, which is still
   a recorded difference ("available memory" on Windows).

## Access

- An elevated administrator (user): no ACL denies, so every access a key's
  type defines can be granted. The rules below are about what is asked.
- The generic mapping is read `0x20019`, write `0x20006`, execute
  `0x20039`, all `0xF003F`. `MAXIMUM_ALLOWED` grants `0xF003F`.
- The following are `STATUS_ACCESS_DENIED`: an access of zero; any bit
  outside `0xF003F` once generic bits are mapped; `SYNCHRONIZE`; and
  `ACCESS_SYSTEM_SECURITY`. The WOW64 bits `0x100` and `0x200` are removed
  first (r3, r4).
- Each call checks the handle's granted access:
  - **`KEY_QUERY_VALUE`:** values, value enumeration, `RegQueryInfoKey`,
    and `KeyBasicInformation`, node, full and cached information.
  - **`KEY_SET_VALUE`:** setting or deleting a value, `NtRenameKey`
    (`KEY_WRITE` suffices) and `NtSetInformationKey`.
  - **`KEY_ENUMERATE_SUB_KEYS`:** subkey enumeration.
  - **`KEY_NOTIFY`:** notification.
  - **`READ_CONTROL` and `WRITE_DAC`/`WRITE_OWNER`:** security.
  - **`DELETE`:** `NtDeleteKey`.
- The following need no access: name and flags information, flush, close,
  and opening or creating relative to the handle (as Windows does).
- `NtDuplicateObject` cannot add rights to a key handle
  (`STATUS_ACCESS_DENIED`); a subset or a generic mapping of the source's
  rights is allowed.
- Waiting on a key is `STATUS_ACCESS_DENIED`, since no key handle holds
  `SYNCHRONIZE`.
- `REG_OPTION_BACKUP_RESTORE` needs the backup or restore privilege
  (D307). `NtCreateKey` options above `0x1F` are `STATUS_INVALID_PARAMETER`.
  `NtOpenKeyEx` takes only `OPEN_LINK`, `BACKUP_RESTORE` and
  `DONT_VIRTUALIZE`; any other option is `STATUS_INVALID_PARAMETER_4`.

## Deleted keys and other errors

- A handle keeps its key's id (D304). Once the key is deleted, every call
  through the handle is `STATUS_KEY_DELETED`, except close and a second
  `NtDeleteKey`, which succeeds. A new key of the same name is another key.
- A key with subkeys is `STATUS_CANNOT_DELETE`. A collision of
  `NtRenameKey` is `STATUS_CANNOT_DELETE` too, even for another case of the
  same name, which is refused. An empty name, or one with `\`, is
  `STATUS_INVALID_PARAMETER`.
- `NtCreateKey` of a persistent key below a volatile one is
  `STATUS_CHILD_MUST_BE_VOLATILE`. Opening an existing key ignores the
  options and the class.

## Information classes (r3, r4)

- **Lengths:** a length below a class's fixed part is
  `STATUS_BUFFER_TOO_SMALL`. A length that holds the fixed part but not the
  rest is `STATUS_BUFFER_OVERFLOW`, with the fixed part and as many
  following bytes as fit copied out. `ResultLength` is always the whole
  size, and a NULL `ResultLength` is `STATUS_ACCESS_VIOLATION`.
  `KeyFullInformation` and `KeyCachedInformation` are all fixed part:
  `STATUS_BUFFER_TOO_SMALL` below their whole size. A buffer that is not
  4-aligned for a value query is `STATUS_DATATYPE_MISALIGNMENT`. Unknown
  classes are `STATUS_INVALID_PARAMETER`.
- **Value classes:**
  - `KeyValueBasicInformation` (12 + name).
  - `KeyValueFullInformation` and `…Align64`: 20 + name. `DataOffset` is
    the name's end aligned to 8, and the data follows it.
  - `KeyValuePartialInformation` (12 + data) and `…Align64` (8 + data).
  - `TitleIndex` is always 0.
- **Key classes:**
  - Basic (16 + name).
  - Node (24 + name, then the class at the name's end aligned to 4;
    `ClassOffset` 0xFFFFFFFF when there is none).
  - Full: 44, then the class at 44. It holds counts, high-water marks in
    bytes, and the class.
  - Name: the full path in Windows' spelling, `\REGISTRY\MACHINE\…`.
  - Cached (40).
  - Flags (12: user flags, key flags with 1 for volatile and 2 for link,
    control flags).
  - Virtualization, handle tags and trust (4 each).
- **`NtEnumerateKey` and `NtEnumerateValueKey`:** past the end is
  `STATUS_NO_MORE_ENTRIES`. `NtEnumerateKey` with the name class is
  `STATUS_INVALID_PARAMETER`.
- **`NtSetInformationKey`:** write time (8 bytes), WOW64 flags, control
  flags, virtualization, debug and handle tags (4 bytes) are accepted.
  Another length is `STATUS_INFO_LENGTH_MISMATCH`; classes 6 and up are
  `STATUS_INVALID_INFO_CLASS`. The handle tags are kept per handle, and the
  Win32 layer uses them (D307).
- **`NtQueryMultipleValueKey`** packs the data without padding. A short
  buffer is `STATUS_BUFFER_OVERFLOW` with the required length. A missing
  value is `STATUS_OBJECT_NAME_NOT_FOUND`.
- `NtQueryObject` reports the type name `Key` and the key's full path.

## The calls

The calls get syscall numbers 108 to 136, appended (docs/abi.md, "M9
registry calls"):

- the key calls: `NtCreateKey`, `NtOpenKey`, `NtOpenKeyEx`, `NtQueryKey`,
  `NtEnumerateKey`, `NtDeleteKey`, `NtFlushKey`, `NtRenameKey`,
  `NtSetInformationKey`;
- the value calls: `NtQueryValueKey`, `NtEnumerateValueKey`,
  `NtSetValueKey`, `NtDeleteValueKey`, `NtQueryMultipleValueKey`;
- notification: `NtNotifyChangeKey`, `NtNotifyChangeMultipleKeys` (D306);
- `NtCreateKeyTransacted` (D307);
- the hive-file calls: `NtLoadKey`, `NtLoadKeyEx`, `NtUnloadKey`,
  `NtUnloadKeyEx`, `NtSaveKey`, `NtSaveKeyEx`, `NtRestoreKey`,
  `NtReplaceKey`, `NtCompactKeys`, `NtCompressKey`, `NtQueryOpenSubKeys`,
  `NtQueryOpenSubKeysEx` (D308).

The key calls run under the NT-layer lock, which holds no hive lock across
a guest copy. A key handle is not inheritable into a child process yet
(`STATUS_NOT_SUPPORTED` when a child is created with one marked
inheritable, D271); that is a recorded difference until a target needs it.

**Rules out:** Wine's registry server and files; case-sensitive registry
names; ACL-based denials of an administrator; a 32-bit view that aliases a
host directory.

Rests on D304, D89, D92, D95, D255, D271.

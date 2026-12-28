# D307. M9 Task 19: the Win32 registry functions, advapi32, predefined keys and HKCR

- **Status:** active
- **Recorded:** 2026-11-15
- **Milestone:** M9
- **Amended by:** D738, D782, D793, D794, D844, D1447
- **Superseded by:** —

**Decision.** The `Reg*` functions are written over our ntdll's key calls
(D305, D306, D308), in the DLLs where Windows 10 keeps them:
- the functions of `api-ms-win-core-registry-l1-1-*` (and
  `api-ms-win-downlevel-advapi32-l1-1-0`'s registry rows) in `kernelbase`;
- the rest (`api-ms-win-core-registry-l2-*`) in a new guest DLL,
  `advapi32`. It forwards the first group to `kernelbase`, as Windows'
  advapi32 does through the API sets.

`advapi32.dll` gets the preferred base `0x3FF8_0900_0000`. It exports only
registry functions in this task. Its other families (security, services,
event log, cryptography) stay unexported, so a static import of one of
them gets D54's logging thunk, as it does today through D54's synthesized
module. The behaviour below is what native runs r3 and r4 of M9 Task 19
measured.

## Predefined keys

- `HKEY_CLASSES_ROOT` to `HKEY_CURRENT_CONFIG` are the sign-extended values
  `0xFFFFFFFF80000000` and following. Each is opened once per process, on
  first use, and cached:
  - `HKEY_LOCAL_MACHINE` is `\REGISTRY\MACHINE`;
  - `HKEY_USERS` is `\REGISTRY\USER`;
  - `HKEY_CURRENT_USER` is `\REGISTRY\USER\<SID>`;
  - `HKEY_CURRENT_CONFIG` is
    `\REGISTRY\MACHINE\SYSTEM\CurrentControlSet\Hardware Profiles\Current`.
    It is seeded at level 2 (D304) as a link to `…\Hardware Profiles\0001`,
    as Windows lays it out.
  - `HKEY_CLASSES_ROOT` is described below.
- `RegOpenKeyEx(predefined, NULL or "")` returns the predefined value
  itself, not a new handle (r3: `same=1`). `RegCloseKey` of a predefined
  value succeeds and changes nothing. `RegOverridePredefKey` maps one for
  this process (NULL restores it); a handle that is not predefined is
  `ERROR_INVALID_HANDLE`. `RegDisablePredefinedCache(Ex)` succeeds.
- `RegOpenCurrentUser` and `RegOpenUserClassesRoot` return new handles to
  the user's hive and classes hive; options other than 0 are
  `ERROR_INVALID_PARAMETER`.
- `HKEY_PERFORMANCE_DATA`, `…_TEXT` and `…_NLSTEXT`: opening one is
  `ERROR_INVALID_HANDLE`, and `RegQueryInfoKey` succeeds with zeros, as r3
  measured. Their counter data is not provided, a recorded difference.
  `HKEY_DYN_DATA` is `ERROR_CALL_NOT_IMPLEMENTED`. Any other `0x8…` value is
  `ERROR_INVALID_HANDLE`.

## HKEY_CLASSES_ROOT (r3, r4)

Windows merges the two halves of HKCR in the Win32 layer, not in the
kernel. The NT calls on an HKCR handle see one key (r4). minwine does the
same in `kernelbase`, marking HKCR handles with the per-handle tags of
D305: 1 for the user half, 2 for the machine half.

- **Opens.** Opening `HKCR\path` (or `path` below an HKCR handle) gives the
  user half's key (`\REGISTRY\USER\<SID>_Classes\path`) if it exists, else
  the machine half's (`\REGISTRY\MACHINE\SOFTWARE\Classes\path`).
- **Value reads.** `RegQueryValueEx` and `RegGetValue` read the user key,
  then the machine counterpart of the same path.
- **Enumeration.** `RegEnumValue`, `RegEnumKeyEx` and `RegQueryInfoKey`
  merge both halves: the union by upcased name, the user's entry first,
  sorted by upcased name, and counts and maxima over the union.
- **Writes.**
  - A value set goes to the handle's own key.
  - A new subkey goes to the machine half, creating the path there, even
    below a key only the user half has (r4).
  - A delete of a value or a key takes the user half's when there is one,
    else the machine's.
- `RegOpenKeyEx(HKCR, "")` returns the predefined value. A handle to HKCR's
  root sees the user classes root merged with the machine's
  `SOFTWARE\Classes`.

## The functions' Win32 rules (r3)

- **Results:** the status maps through `RtlNtStatusToDosError`, whose table
  gains the registry statuses:
  - `STATUS_KEY_DELETED` 1018;
  - `STATUS_REGISTRY_CORRUPT` 1015;
  - `STATUS_REGISTRY_IO_FAILED` 1016;
  - `STATUS_KEY_HAS_CHILDREN` 1020;
  - `STATUS_CHILD_MUST_BE_VOLATILE` 1021;
  - `STATUS_INVALID_TRANSACTION` 6700.

  A key with subkeys gives `RegDeleteKey` `ERROR_ACCESS_DENIED`.
- **Argument errors:**
  - A non-zero reserved argument, a NULL result pointer of
    `RegOpenKeyEx`, data without a size, or a missing type flag of
    `RegGetValue`: `ERROR_INVALID_PARAMETER`.
  - A NULL result pointer or a NULL name of `RegCreateKeyEx`:
    `ERROR_BADKEY` (1010).
  - A leading `\`: `ERROR_BAD_PATHNAME`.
  - NULL data with a non-zero size for `RegSetValueEx`:
    `ERROR_NOACCESS`.
- **Buffers:**
  - `RegQueryValueEx`'s `ERROR_MORE_DATA` copies nothing and stores the
    size needed; `ERROR_FILE_NOT_FOUND` leaves the size untouched.
  - `RegEnumKeyEx` needs room for the NUL: a name that fits only without
    it is `ERROR_MORE_DATA`. The counts it reports are the ones r3
    printed.
  - `RegGetValue`:
    - a size query of a string reports the size plus 2;
    - it adds a missing terminator (two for `REG_MULTI_SZ`);
    - `RRF_RT_REG_EXPAND_SZ` needs `RRF_NOEXPAND`;
    - an expanded string reports the stored size;
    - `RRF_ZEROONFAILURE` zeroes the buffer;
    - a missing value reports type `REG_NONE`;
    - undefined high bits are ignored.
  - `RegQueryMultipleValues` packs the data. With a NULL buffer it is
    `ERROR_NOACCESS`.
- **The A functions** use the process's ANSI code page (1252, D48).
  - Writes: `REG_SZ`, `REG_EXPAND_SZ` and `REG_MULTI_SZ` data is converted,
    and a string without its NUL gets one.
  - Reads: these report and copy the ANSI size with the NUL, convert in
    the caller's buffer when the UTF-16 data fits there, and drop an odd
    trailing byte.
  - Names: value and key names convert with `?` for unmappable characters.
  - `RegQueryInfoKeyA` reports the data maximum in UTF-16 bytes.
- **The Win 3.1 functions:**
  - `RegQueryValue` of an absent default value is an empty string
    (size 2);
  - `RegSetValue` takes only `REG_SZ` and ignores `cbData`;
  - `RegOpenKey` with NULL or `""` returns the same handle;
  - `RegCreateKey` with NULL is `ERROR_BADKEY`.

## Privileges, transactions, remote registries

- **Privileges (user: elevated administrator).** The backup and restore
  privileges count as held and enabled; minwine has no token privileges
  yet. Windows refuses `RegSaveKey` with 1314 until `AdjustTokenPrivileges`
  enables them (r4), so a program that saves without enabling them
  succeeds here: a recorded difference.
- **Transactions.** minwine has no Kernel Transaction Manager, so no
  transaction handle can exist. The transacted functions with a NULL
  transaction are `ERROR_INVALID_TRANSACTION` (6700, r3); with any other
  handle they are `ERROR_INVALID_HANDLE`. `NtCreateKeyTransacted` is
  `STATUS_INVALID_TRANSACTION` or `STATUS_INVALID_HANDLE` likewise.
- **Remote registries.** `RegConnectRegistry(Ex)` with NULL, `""`, or this
  computer's name with or without `\\` opens the local key and returns a
  new handle (r3). Any other machine name is `ERROR_BAD_NETPATH` at once:
  there is no remote registry client (a recorded difference).

## Security

- `RegGetKeySecurity` and `RegSetKeySecurity` go through two private
  calls, `MinwineQueryKeySecurity` and `MinwineSetKeySecurity` (syscalls
  137 and 138), with `NtQuerySecurityObject`'s and `NtSetSecurityObject`'s
  arguments and statuses, on key handles only. Those two exports are
  post-M9 rows of the ledger and stay unexported. A key's
  descriptor is the one stored with it (D304). For a key that never got
  one, it is built as r3 measured:
  - the owner is Administrators;
  - the group is the user's primary group (`<user-domain-SID>-513`);
  - the DACL is copied from the nearest ancestor's inheritable entries
    (those with `CI`, flags kept). A hive root's own DACL is the one r3
    read for the user hive and for `SOFTWARE`.
- A SACL needs `SeSecurityPrivilege`, which is not held:
  `ERROR_ACCESS_DENIED`. A set without the part it names, or a NULL
  descriptor, is `ERROR_INVALID_PARAMETER`; a set of nothing succeeds.

**Rules out:** HKCR merging in the NT layer; Wine's predefined-key
handling; a fake remote registry; a KTM stand-in.

Rests on D305, D306, D304, D54, D48, D89.

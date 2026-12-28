# D1447. M11: kernelbase's registry is typed, and a key that is used stays open

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1449
- **Superseded by:** —

**Decision.** The fourth area of kernelbase.dll is converted as D1444 to D1446 did the first three: the registry, the computer's names, the time zones and shlwapi's user-specific keys. The registry functions answer as native runs B30 to B34 show Windows', and rules of D307 go with that. The runs are in `docs/m11-evidence/typed/`. It amends D307, D1305, D1324 and D1444.

**Types.** One function serves the A and the W form of an export; `Form` says where the two differ. `OpenKey` is a key of the DLL's own and closes itself. `Key` is what a program's handle stands for: the key itself, or the one that replaces a predefined key. `HUsKey` is no `HKey`. A value and its name are read in one call and owned.

**What changes in D307** (a run beside each):
- *Texts that are stored.* No NUL is added. When one is behind the text in the program's memory, but not in the size, it is stored too, in both forms and for all text types. A place behind the text that cannot be read does no harm (B30).
- *Reads.* The program's room is touched only when there is something to put there: with a bad room a missing value is error 2, one that is too long 234, and an index past the last 259 (B31, B32). A missing value makes the type `REG_NONE` in `RegQueryValueEx` too; a missing key leaves the type (B31).
- *`RegGetValue`.* It gives the data also when it refuses their type (B32). A `REG_EXPAND_SZ` asks for what is stored or for the expanded text, whichever is more; the A form asks for one byte more when the room is no larger than the text (B31).
- *Enumeration.* A name is given when only the data do not fit. `RegEnumValueA` cuts a name whose NUL does not fit. `RegEnumKeyExA` gives the name and the start of a class that does not fit; the W form gives nothing and 0 as the class's size (B30 to B32).
- *`RegQueryInfoKey`.* A class without room is no failure, one that does not fit is cut and error 234 (B30).
- *`RegQueryMultipleValues`.* No buffer is error 234 with the size, not `ERROR_NOACCESS`. The A form puts each value at a multiple of 4 and asks for the size in UTF-16 (B30).
- *Creating and opening.* A failure writes NULL to the program's place. No keys are made above a link that is to be made: error 2 (B30, B31).
- *`RegCopyTree`* of a key to one below it is error 87, after the key where the copy would meet itself has been made (B30, B32). It copies only between keys of one class, whose case does not count; otherwise it is error 87 and nothing is made (B33, B34).
- *Classes.* A key that is made with a class gives it to the keys above it that are made too (B34).
- *Long names.* 32,767 characters or more are error 206 in the W form and 14 in the A form (B30).

**D1444.** `FindFirstFile` finds `nul`, `con` and the other DOS devices, with the attributes 0x20; `FindNextFile` is then error 18. That those of the other devices are 0x20 was inferred and holds. A device's `\\.\` or `\\?\` name is error 123. `CreateFile` of a folder whose name ends in a backslash is error 3 (B31).

**D1324.** Of two threads that close one `HUSKEY` one does it, and the other is told `ERROR_INVALID_HANDLE`. The inferred rules that `m11_b_p17_registry` and `m11_b_p17_registry_learn` check hold on Windows (B31). A missing value's type is `REG_NONE`, as in `RegQueryValueEx`.

**D1305.** The functions for computer names have types; what they answer stays.

**Defects of the DLL before.** Each part named here is one of `m11_kernelbase_registry` and fails there, in both widths:
- A predefined key that is replaced while another thread uses it: the old key was closed under it (`K-override`).
- `RegQueryMultipleValues` with a count beyond memory wrote past a heap block (`K-count`).
- Two threads that close one `HUSKEY` freed it twice; the 64-bit heap was destroyed (`U-close`).
- In a UTF-8 process names and texts that need more bytes than units were cut or empty (`K-utf8`).
- `RegGetValueA` said error 234 for a value that grew between its two readings (`K-grow`).
- `RegCopyTree` of a key below itself went 507 keys deep (`K-self`).
- The keys above a new link were made as links (`K-link`).
- A bad pointer left keys and blocks behind in 21 functions of the registry and 6 for `HUSKEY`s (`L-registry`, `L-uskey`).

By reading only, with no failure of the old DLL to show: a 32-bit `HUSKEY` above 2 GB was sign-extended; a key below an open key of `HKEY_CLASSES_ROOT` went to the replaced root (`K-classes` guards it); the user's key was the first one of a user in `HKEY_USERS`, which another user's hive could be (`K-user` guards it, D794).

**What is Windows' own.** Windows destroys the heap in `U-close` and leaks in `L-registry` and `L-uskey`. These and `K-override` and `K-count` are the cases `m11_kernelbase_registry_own`, which are not asked of Windows.

**Locks.** A lock of its own guards the replaced keys: a pointer and a count, a few instructions. A key in use is counted and closed by the last who uses it, after the lock. The keys of the predefined roots are kept in atomics. No call and no access to the program's memory runs under a lock.

**Where minwine still differs from Windows.**
- `RegSetValueExW` with a name above 32,767 characters is error 87 there, 206 here.
- In a UTF-8 process `RegQueryMultipleValuesA` cuts a text to 3 bytes there, and a text of an odd size has the size 0; minwine gives both whole.
- Some bad places are an error there and a fault here, or the other way round: `RegOpenKeyExA` of a name nowhere (998 in 64 bits), `RegQueryMultipleValuesA` and `GetComputerNameW` without a buffer (a fault), `RegQueryMultipleValuesA` with room for a part of the last text (success past the room).
- In the NT layer, which this area does not change: `NtQueryMultipleValueKey` puts each value at a multiple of 4 and takes more than 4,096 (D305 says "without padding", from data whose sizes were multiples of 4); a link that leads nowhere opens here and is error 2 there; `GetFileAttributesEx` and `DeleteFile` of a device are error 87 there; hidden, system and temporary files lose their attributes here, and a name that ends in a backslash can make a file (`CREATE_NEW`, `OPEN_ALWAYS`) or gives 80, 87 or 123 where Windows says 3 or 267 (both `m11_kernelbase_files F-kept`, which holds on Windows, B33 and B34); the number and the exit code of the own process are given for a handle without the right to ask (`m11_kernelbase_threads P-rights`, which holds on Windows, B33).

**Inferred.** `RegEnumValueA` converts in place as `RegQueryValueExA` does, so that the end of the UTF-16 text stays behind the bytes. `RegCopyTree` copies when one of the two classes cannot be asked for.

**What it rules out.** A key in use that another thread closes. A block of the DLL's that is owned while the program's memory is touched, unless `ptr::keeping` holds it. Two readings of one value.

**Checks**, on release sets, after the shared branch (`8a53f62e0`) was merged:
- Every part of `m11_kernelbase_registry` was run by itself on the DLL before and on the new one, in both widths. On the new DLL all pass. Of the 11 parts that are asked of Windows, 5 pass on the DLL before; Windows passes all (run B34).
- Every conformance case: 1,298 cases, 1,218 ok, 78 failed, 2 excluded. 76 of the 78 are known failures of the machine that ran them, two are `m11_{,wow64_}kernelbase_modules_lock` (D1445). The rule of the classes came after that; 142 cases of the registry and of what uses it ran again with it, and all pass.
- With freed memory filled (D1406), 277 cases of kernelbase and its neighbours: 272 ok. Two are `modules_lock`; the two `m10_gl` cases pass on a display of their own. `m11_wow64_kernelbase_modules_references` counted one wrong reference of 160,072, for the known reason that its `case.txt` gives, and passes 6 of 6 when repeated.
- 54,054 answers to random calls, old DLL and new, in both widths. 3,514 differ, and a rule that names a repair above explains each, but for 6 that were read one by one: values that a refused copy between two classes did not bring.
- 11 misused types do not compile, among them a `HUSKEY` as an `HKEY`.
- `guest-clippy` in both widths, `check-guest-binaries`, `check-guest-unsafe`, `check-lints`, `api-status --check` and `decisions --check` pass.
- A correction of D1445, whose text stays: its "1,224 ok, 79 failed" is a wrong count. For the same 1,290 cases it was 1,209 ok, 79 failed and 2 excluded (`corpus-curl`, `corpus-gojq`).

# D1443. M11: kernel32 is typed, and its files, lists and handles hold with several threads

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** —
- **Superseded by:** —

**Decision.** kernel32's own functions (most of the DLL forwards to kernelbase) are converted as ws2_32 was (D1441; `docs/plans/typed-guest-dlls.md`, row B). An INI file is locked while it is read or changed. The handles that the DLL makes itself are numbers, no addresses, and one that is closed comes back only after 32,767 others in its place. What the program passes is read once, and nothing stays open, mapped or allocated when one of its pointers is bad. Native runs B19 to B24 (`docs/m11-evidence/typed/`) say what Windows does. It amends D798 and D1304.

**Types.**
- `UpdateHandle`, `FolderSearch`, `LzHandle`, `HFile`, `Atom`, `HTimerQueue`, `HTimer` and `Resource` are types of their own, next to guest-common's handles. `LzError` is one of the `LZERROR_` numbers, `Win32` an error.
- `Slots` is a table of things that a program holds a number for: resource updates, LZ files, searches and backups. A number has a place (16 bits, so 65,536 things of a kind at a time) and a generation (15 bits), so an old one finds nothing until the generations of its place are used up. What is lent to a call stays alive until the call ends, even if it is closed meanwhile.
- `Owned` and `File` close their handles. `Text` is a copy of a program's text, made in one reading and given back on every way out. `touch!` finds out before the first copy whether the program's memory is there.
- One function over the character type serves both forms of an export.

**INI files** (amends D798).
- An edit opens the file shared with everybody, locks its bytes, reads, changes and writes it, and lets go. A second writer waits; before, it failed with `ERROR_SHARING_VIOLATION` and its key was lost. A reader locks them shared. Windows locks them too (run B20). Error 32 is only for a file that the program itself holds open without sharing it.
- An edit that changes nothing of a file that is not there makes an empty file, which stays (run B19). Before, the file was deleted again by its name, and with it what another thread had written there.

**LZ files and strings** (amends D1304).
- A compressed file that is cut short gives what it has, and then `LZERROR_READ`; `LZCopy` writes it (runs B21 and B22). Windows keeps up to about a kilobyte of it back in `LZRead`, for which no reason was found; minwine gives all.
- A string's id has 16 bits in `LoadStringBaseW` and `LoadStringBaseExW`, and one that is not there empties the buffer (run B21). Ids from 0xFFFFF on faulted.

**Atom names in UTF-8.** A program can have UTF-8 as its code page (D314). A name of 255 units has up to 765 bytes there; the DLL before refused it, and `LZOpenFileW` opened an empty name. `GlobalGetAtomNameA` and `GetAtomNameA` without room for all of it answer 0 with error 234 and give the whole characters that fit (runs B23 and B24).

**Backups.** `BackupWrite` looks at a security descriptor before it gives it to `NtSetSecurityObject`, which is told no length. The errors are those of run B23. An access list that says it is longer than the data is accepted, as there; it finds zeros behind the data, not other memory.

**Defects of the DLL before**, each shown on it by `m11_kernel32_edges`:
- *Data lost or in the wrong place.* Two writers of one INI file lost keys (244 of 300), so did two processes (206), and a reader did not find a key that nobody changed (`P-writers`, `P-processes`, `P-reader`, `P-made`). `UpdateResource` wrote into the file of another update, and `LZRead` gave another file's bytes, if the handle was closed and given out again during the call (`U-handle`, `Z-again`). Alternate computer names were lost (`C-names`).
- *Memory.* `GetCalendarDateFormat` wrote 28 characters behind the buffer when the picture grew during the call (`D-picture`). A narrow text that changed was read past its end (`W-text`). Two threads that closed one search of mounted folders freed it twice, and a wrong handle was read as an address (`V-twice`, `V-wild`). After a fault in `BackupRead`, the next call used memory that was given back (`B-fault`, `B-stale`). The offsets in a damaged security descriptor were followed out of the block (`B-damaged`). In 32 bits, `WritePrivateProfileStruct` of 2 GB ended the process; it is error 87, as on Windows (`O-rest`).
- *Wrong lists.* A snapshot of the heaps had entries without a number while threads made heaps (`H-heaps`). `BeginUpdateResource` failed while another thread changed the directory (`R-directory`).
- *Leaks.* `LZClose` during `LZCopy` left the file open (`Z-close`). A bad pointer left files open, views mapped and copies of texts allocated (`G-files`, `H-views`, `L-texts`).

**Repaired after a review of the first typed form** (commit `5796f67c8`), besides what is said above: that form ended a UTF-8 process at a long atom name (part `A-utf8`), where the DLL before only failed. A length over 2^31 - 1 meant "to the NUL" to the function that converts, and our copy has none; it is error 87 (no test: it takes 8 GB). `UpdateResource` copied the records under a spin lock; `GetBinaryType` read the extension with the file open. No test shows these two either; `U-both` guards that two threads can change one update.

**What is Windows' own.** Windows has the defects of `U-handle` and `Z-again`, faults for `V-wild` and `B-stale`, and leaks in `H-views`, `L-texts` and at times `G-files`; it refuses some alternate names and loses others. minwine does better there and nothing depends on it, so these parts are a case of their own, `m11_kernel32_own`, which is not asked of Windows.

**Known failure.** `R-directory` still fails now and then here (1 to 7 of 2000 files, error 19). The cause is in ntdll: `cwd()` in `guest-dlls/ntdll/src/path.rs` reads the current directory without the PEB's lock. It was seen with a debug build; a release build passed it in 10 of 10 runs, which proves nothing. It is repaired with ntdll's types. Until then only `m11_kernel32_directory` and its 32-bit twin have this part.

**Locks.** Under a lock of kernel32 there is: in `Slots` (a spin lock), a few instructions and short copies into memory that is there already; for a change or the end of a resource update, a copy of its records and the heap (a sleeping lock); for the computer names, the registry calls of kernelbase; for an INI file, the reading and writing of that file, whose bytes other processes wait for; for the list of modules, the loader's lock, with the heap. None of them touches the program's memory, and none but the last asks the loader.

**Where minwine still differs from Windows.** Of two processes that add alternate computer names at the same time, the later one wins. An exception handler that a program registers twice counts twice, and `WerUnregisterRuntimeExceptionModule` does not exist; both are kernelbase's.

**Still numbers.** `check-lints` counts 12 pointers made from numbers and 67 raw addresses (D1407): the pointer fields of the SDK's structures, resource names that are numbers, `size_t` arguments and imports.

**What it rules out.** An address as a handle. A second reading of a text or picture that was measured. Opening an INI file for an edit without its lock.

**Checks.**
- `m11_kernel32_edges` (12 parts) and its 32-bit twin hold on Windows (runs B23 and B24); `m11_kernel32_own` has 12 more. The DLL before fails each part that names a defect. With a release set the six cases passed in eight runs each, `R-directory` included.
- Every conformance case, on a release set: 1,165 ok, 77 failed. 76 of these are known failures of the machine that ran them. The other, `m10_gl_window_lavapipe`, fails about as often with the old kernel32 (2 of 14 runs, 3 of 14 with the new one).
- With freed memory filled (`guest-dlls --release --fill-freed`, D1406) the six cases and 109 of kernel32's neighbours pass, but for `R-directory` in 32 bits (above) and one mailslot test that met its 64-bit twin, which uses the same name; alone it passed 25 of 25.
- About 120,000 answers to random calls, old DLL and new, in both widths. The differences are the repairs above: cut LZ files, the empty INI file, a string that is not there, the errors of a damaged descriptor.
- Nine misused types do not compile. `guest-clippy` in both widths, `check-guest-binaries`, `check-guest-unsafe`, `check-lints` and `api-status --check` pass.
- Not measured: the speed. The old set that was kept is a debug build.

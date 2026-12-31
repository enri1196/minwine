# D1444. M11: kernelbase's files and environment are typed, and a search is a number

- **Status:** active
- **Recorded:** 2026-12-28
- **Milestone:** M11
- **Amended by:** D1447, D1449, D1453
- **Superseded by:** —

**Decision.** The first area of kernelbase.dll is converted as kernel32 was (D1443; `docs/plans/typed-guest-dlls.md`, row B): files, searches, copies, links, notifications, pipes, serial ports, completion ports, volumes, device names, data files and the environment. A search's handle is a number, no address. A text or place of the program is looked at once, before anything is made that a fault would lose. Where Windows' answers were asked for, they are followed function by function. Native runs B25 to B30 (`docs/m11-evidence/typed/`) say what Windows does; run C11 of the C runtime's work has four more answers. The other areas are D1445 (memory, waits, threads, processes, modules, security) and D1446 (activation contexts, resources, versions, languages); registry, languages, console and the rest follow. It amends D1304.

**Types.**
- `SearchHandle` and `VolumeSearch` are types of their own next to guest-common's handles, so a search of files is no search for volumes and neither is a file.
- `guest-slots` is a crate of its own: the table of numbers that kernel32 made for D1443. Searches for files, streams, names and volumes are in it. A call takes its search out of the table and puts it back; another thread's call for the same search waits, so each entry is told once.
- `File`, `Owned` and `View` close what they hold. `Text` is a copy of a program's text made in one reading; one function over the character type serves both forms of an export.

**A pointer or handle that an import returns is read in its own width** (32-bit code). An import declared as a 64-bit number reads EDX:EAX, but a function that returns a pointer, a handle or a size sets EAX only, so the upper half was whatever EDX held. 242 import lines in 54 DLLs say now what the function returns (`-> Ptr as wide`, `-> SPtr as wide_s`), and `(SIZE_T)-1` is compared in its own width. This had to be done with this area, whose exports became typed and no longer happen to clear EDX.

**Defects of the DLL before.** Each part named here is one of `m11_kernelbase_files` and fails there, in both widths:
- *Another's file was deleted.* A cancelled copy deleted the file its target text named by then, which a progress routine or another thread can have changed (`C-cancel`). `GetTempFileName` made the file that the buffer named by then (`T-name`).
- *Searches.* Two threads that read one search got entries twice or not at all (`F-next`, `V-next`); two that closed it freed it twice (`F-close`, `V-close`); one that read while another closed used freed memory (`F-gone`); any wrong handle was read as an address (`F-wild`).
- *UTF-8 processes* (D314). `GetCommandLineA` gave memory behind its block (`U-line`). A name that needs more bytes than units came back empty, with success (`U-utf8`). A text that grew while it was converted was written past its block (`U-grow`).
- *The environment.* A thread that had the heap locked and asked for a variable, and one that copied the environment, waited for each other for ever (`E-heap`). Long values and names were cut or refused (`A-long`).
- *Only 64 data files* could be loaded that nobody else may write (`X-many`).
- *Leaks.* A bad pointer left files, pipes, searches and blocks behind in 45 calls that `L-files` makes.

**What is answered now as Windows does** (`A-paths`, `A-sizes`, `A-volumes`, `A-names`, `R-length`):
- No name and an empty one are error 3 in most functions, 87 in `CreateHardLink`, `ReplaceFile` and `LoadLibraryEx`. `CreateFile` of an empty name is error 3.
- `SetFileInformationByHandle(FileRenameInfo)` reads the new name to its NUL, whatever the length says.
- `ExpandEnvironmentStrings` takes a text of any length; the ANSI form asks for one more than it needs and empties a buffer that is too small.
- `GetTempFileName` of what is no directory is error 267. A file that is only for reading moves to another volume.
- `GetVolumePathName` keeps the name's prefix and its drive's case. `GetDiskSpaceInformation` takes any directory (D1304's test had inferred that it does not).
- `GetFileAttributes` finds the DOS devices. That they have the attribute 0x20 (archive) is known for `nul` and `con` and inferred for the others.

**What is Windows' own.** Windows has the defects of `F-close`, `F-gone`, `F-wild`, `T-name`, `U-grow`, `V-next`, `V-close` and most of `L-files`. minwine does better there and nothing depends on it; these parts are the cases `m11_kernelbase_files_own`, which are not asked of Windows.

**Locks.** The table of searches has a spin lock, under which there are a few instructions and copies inside it. A search that is lent belongs to one call: the directory is read into kernelbase's own block, and the program gets a copy when the search is back. Under the lock of the list of exclusive data files an entry is copied. The PEB's lock is D1445's.

**Where minwine still differs from Windows.**
- `CreateHardLinkA` without a new name is error 87, 3 on Windows. Several functions fault there for NULL and answer an error here (`SetEnvironmentVariable`, `CopyFile`, `WaitNamedPipe`, `GetVolumePathNamesForVolumeName`, and `GetTempPath`, `GetFullPathName` and `SearchPath` with a small size); others the other way round (`PeekNamedPipe`, `GetVolumeInformation`, `QueryDosDevice`, `ReadFile`, `GetFileInformationByHandleEx`).
- `GetFileAttributes` of 13 of 67 odd names has another error: `\\`, `\\a`, `\\.\none`, a stream that is not there, `kernel32.dll\`, and `COM` with a superscript digit. The answers come from the NT layer.
- `FlushFileBuffers` of `NUL` succeeds; Windows answers error 1 (runs B27 and B28).
- The characters that Windows' code pages 1252 and 437 take as "best fit" are missing. This needs a table that minwine has no source for.
- `CreateFile`'s template, the template's attributes in `CreateDirectoryEx` and `SetFileApisToOEM` (D48) are not looked at. `DefineDosDevice` without a name fails.

**Speed of kernel32's functions** (D1443 has no numbers): medians of 21 interleaved rounds, in µs, old set / new set, both release builds.

| call | 64 bits | 32 bits |
|---|---|---|
| `GetPrivateProfileStringW`, small file | 26.0 / 24.7 | 33.1 / 32.4 |
| the same, 100 KB | 91.5 / 103.9 | 102.0 / 121.8 |
| `WritePrivateProfileStringW`, small file | 47.5 / 51.2 | 58.2 / 65.9 |
| the same, 100 KB | 407 / 434 | 459 / 474 |
| `GlobalAddAtomW` and delete | 3.64 / 3.67 | 4.98 / 5.72 |
| `GlobalFindAtomA` | 2.36 / 2.41 | 3.03 / 3.77 |
| `GetAtomNameA` | 2.77 / 2.83 | 3.39 / 3.47 |
| `LZRead`, 4 KB | 16.3 / 16.9 | 18.3 / 18.5 |
| `BackupRead` | 3.07 / 3.14 | 4.07 / 4.12 |
| a snapshot of the heaps | 16.8 / 12.9 | 20.4 / 15.9 |

The lock of an INI file costs 6 µs, and a large one is read a second time.

**What it rules out.** An address as the handle of a search. A second reading of a name after a routine of the program ran. An import that returns a pointer or a handle declared as a 64-bit number.

**Checks.** See D1445, which has those of the first three areas together. `m11_kernelbase_files_edges` and its 32-bit twin hold on Windows; the last run that asked them all is B28, but for `A-sizes`, which was corrected after it.

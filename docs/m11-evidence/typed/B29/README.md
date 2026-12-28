# Native run B29 of the typing work

Run 52317987973 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (9a7e74683). The files are as the run made them,
`SHA256SUMS` included.

Asked: activation contexts, resources, versions and languages (`m11_kernelbase_resources`, D1446), the module
functions again with long and odd names (`m11_kernelbase_modules`, D1445), and the registry functions
(`m11_kernelbase_registry`, D1447), all in both widths.

Contexts, resources and versions:

- `CreateActCtx` looks at `cbSize` against the fields that the flags name, refuses an architecture above 14 and an
  empty directory with 87, and an empty source with 8. A manifest whose `optional` dependency is missing makes no
  context (14001); minwine makes one.
- The resource name `#7x` is 7 and `#x` is 0; `#` alone is error 87.
- `GetFileVersionInfoSize` of a block of 242 bytes is 492: twice the length rounded up to 4, plus 4. A buffer of 0 or
  1 bytes is error 122, a name that is NULL or empty 1812, and no flag is refused.
- `VerQueryValueA` finds a string in the block that the wide function made. The last error is 0 after success; what is
  not found is error 1813 with the length 0; a block of no length is error 13.
- `VerFindFileA` asks for too few bytes when the code page is UTF-8, so that check of `V-utf8` became an observation.
- `LoadStringW` with room for −1 characters, `GetFileVersionInfoW` without a buffer, `VerQueryValue` without a block, a
  path or a place, and `CreateActCtx(NULL)` fault. `FindResource` with bad places is error 87 in a 64-bit process and
  faults in a 32-bit one.
- `VerifyVersionInfo` with a type mask but no condition is error 1150. `SHLoadIndirectString(NULL)` is 0x80070057.
- Windows leaks in most parts of `L-resources`.

Modules:

- Paths of more than 1024 characters load, and the whole name is given.
- An ANSI name of 32,767 to 65,534 bytes is error 87, a longer one 206. `LoadLibraryW` takes no notice of spaces and
  dots behind a name; a single space is error 87.
- `AddDllDirectory`: error 87 for a relative directory, 206 from 260 characters, the directory's own error when it is
  missing. `NULL` faults.
- `GetDllDirectoryW(100, NULL)` faults with a lock held: the next call waited for ever, so `F-names` never ended.

Registry:

- Wide names from 32,767 characters are error 206 (`RegSetValueExW` 87 above that), ANSI ones from 32,767 bytes 8.
- `RegQueryValueExA` and `RegGetValueA` give the real length in UTF-8. `RegGetValueA` asks for one byte more than it
  then uses.
- `RegEnumValueA`, `RegEnumKeyExA` and `RegQueryInfoKeyA` with too little room are error 234 and give the whole
  characters that fit. `RegQueryMultipleValuesA` cuts a UTF-8 text and says success.
- `RegCopyTreeW` to a key below its source is error 87 at once.
- A string whose NUL is just behind the size that was said is stored with it. `RegQueryValueExW` of a missing value sets
  the type to 0. `RegGetValueW` of another type leaves the data written.
- `K-grow` and `K-override` hold on Windows; most parts of `L-registry` leak there.

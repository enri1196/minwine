# Native run B28 of the typing work

Run 52310886502 of `m11-three-games-windows.yml`, 2026-12-28, on GitHub's windows-2025 runner (Windows Server
2025). `source-revision.txt` names the commit of `typed/b-kernel` (f2b6ed42a). The files are as the run made them,
`SHA256SUMS` included.

Asked: what B27 left open about names, process creation, modules, the thread pool and waits
(`m11_kernelbase_questions`, D1445), the module and security functions (`m11_kernelbase_modules`,
`m11_kernelbase_security`, D1445), and the tests of the files and the threads again, all in both widths.

- `GetFullPathNameW(L"C:")` is the drive's directory without a backslash behind it.
- A name of an event may have 299 characters.
- `CreateProcessW`: 0x1800 (both flags of the 16-bit machine) is error 87. It does not look at `cb` when the
  attribute list is announced: it reads behind a `STARTUPINFOW`, and the 32-bit probe ended there.
- `UpdateProcThreadAttribute` with a place for the old value or the size: error 87 while the list has room. B27 had
  asked with a full list, which is error 31 whatever else is wrong.
- `GetProcAddress` does not wait for the loader's lock. The name NULL is error 87.
- `GetModuleHandleExW` stores NULL also for flags it refuses; the address NULL is error 87.
- `GetModuleFileNameA` cuts a UTF-8 name between two characters.
- `SetDllDirectoryW` of 32,767 characters is error 87, `LoadLibraryW` of such a path 206.
- `RemoveDllDirectory(NULL)` faults with a lock held: the next call waited for ever, so `F-names` never ended.
- `IsValidSid` is error 1337 for NULL and for a bad place, which it does not fault on. `EqualSid` compares SIDs that
  are not valid too.
- `CheckTokenMembership` without a SID or a place is error 87.
- A thread that ends as the fiber it was made into leaves no memory behind.
- `SetWaitableTimer` faults for a bad due time; `ReleaseSemaphore` with a bad place for the count does not release.
- Windows itself has the defects of `U-grow`, `F-close`, `F-gone`, `F-wild`, `T-name`, `V-next`, `V-close`, `N-lost`,
  `N-free`, `Y-ace`, and most of the `L-` parts. A SID that changes while `CopySid` copies it does no harm there.
- `P-module` and `D-apc` failed: a module's name is another one's now and then, and `WaitForDebugEvent` waits longer
  when APCs come. minwine does better in both, so they are its own parts now.
- `A-sizes` failed: `ExpandEnvironmentStringsA` writes a NUL into a buffer of no size. The test allows it.
- The 32-bit probe's part `Q-modules` ended with 0x40010006, the debugger's own exception, before its last line.
